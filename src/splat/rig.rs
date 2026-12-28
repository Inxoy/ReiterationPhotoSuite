//! A 22-joint skeleton, and binding a captured person to it.

use super::{Cloud, Skin, NO_BONE};
use glam::Vec3;

pub const JOINTS: usize = 22;
/// The first 17 joints drive a bone; the rest only mark where limbs end.
pub const BONES: usize = 17;

pub const HIPS: usize = 0;
pub const SPINE: usize = 1;
pub const CHEST: usize = 2;
pub const NECK: usize = 3;
pub const HEAD: usize = 4;
pub const L_SHOULDER: usize = 5;
pub const R_SHOULDER: usize = 8;
pub const L_HIP: usize = 11;
pub const R_HIP: usize = 14;

pub const NAMES: [&str; JOINTS] = [
    "Hips", "Spine", "Chest", "Neck", "Head", "L shoulder", "L elbow", "L wrist", "R shoulder", "R elbow", "R wrist",
    "L hip", "L knee", "L ankle", "R hip", "R knee", "R ankle", "Head top", "L fingertips", "R fingertips", "L toes", "R toes",
];

pub const PARENT: [usize; JOINTS] = [0, 0, 1, 2, 3, 2, 5, 6, 2, 8, 9, 0, 11, 12, 0, 14, 15, 4, 7, 10, 13, 16];

/// The joint at the far end of each bone.
pub const TIP: [usize; BONES] = [1, 2, 3, 4, 17, 6, 7, 18, 9, 10, 19, 12, 13, 20, 15, 16, 21];

/// Typical body radius around each bone, as a fraction of height.
pub const RADIUS: [f32; BONES] = [
    0.085, 0.078, 0.088, 0.034, 0.055, 0.028, 0.023, 0.022, 0.028, 0.023, 0.022, 0.050, 0.034, 0.026, 0.050, 0.034, 0.026,
];

pub type Rest = [Vec3; JOINTS];

/// A standing person of the given height, feet at the origin, facing +Z.
/// The subject's left is +X. `arms` is the angle away from the body in degrees.
pub fn template(height: f32, arms: f32) -> Rest {
    let mut j = [Vec3::ZERO; JOINTS];
    j[HIPS] = Vec3::new(0.0, 0.53, 0.0);
    j[SPINE] = Vec3::new(0.0, 0.60, 0.0);
    j[CHEST] = Vec3::new(0.0, 0.70, 0.0);
    j[NECK] = Vec3::new(0.0, 0.83, 0.0);
    j[HEAD] = Vec3::new(0.0, 0.88, 0.005);
    j[17] = Vec3::new(0.0, 0.98, 0.005);
    let (s, c) = arms.to_radians().sin_cos();
    for (side, shoulder, hip, hand, toe) in [(1.0, L_SHOULDER, L_HIP, 18, 20), (-1.0, R_SHOULDER, R_HIP, 19, 21)] {
        let down = Vec3::new(side * s, -c, 0.0);
        j[shoulder] = Vec3::new(side * 0.105, 0.81, 0.0);
        j[shoulder + 1] = j[shoulder] + down * 0.17;
        j[shoulder + 2] = j[shoulder + 1] + down * 0.15;
        j[hand] = j[shoulder + 2] + down * 0.095;
        j[hip] = Vec3::new(side * 0.052, 0.51, 0.0);
        j[hip + 1] = Vec3::new(side * 0.052, 0.28, 0.006);
        j[hip + 2] = Vec3::new(side * 0.052, 0.045, 0.0);
        j[toe] = Vec3::new(side * 0.056, 0.012, 0.10);
    }
    j.map(|p| p * height)
}

/// First guess for a capture: stand the template inside its bounds.
pub fn fit(cloud: &Cloud, arms: f32) -> Rest {
    let (lo, hi) = cloud.bounds();
    let height = (hi.y - lo.y).max(1e-3);
    let foot = Vec3::new((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5);
    template(height, arms).map(|p| p + foot)
}

pub fn height(rest: &Rest) -> f32 {
    (rest[17].y - rest[20].y.min(rest[21].y)).abs().max(1e-3)
}

fn segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Weights fall off steeply with distance, measured in body radii, so joints
/// blend and limbs stay solid. Splats well outside the body (hair, hems) come
/// out loose and will trail.
pub fn bind(cloud: &Cloud, rest: &Rest) -> Vec<Skin> {
    let h = height(rest);
    cloud
        .splats
        .iter()
        .map(|s| {
            if s.bone != NO_BONE {
                return Skin { bones: [s.bone, 0, 0, 0], weights: [255, 0, 0, 0], loose: s.loose.max(0.0) };
            }
            let mut best = [(f32::INFINITY, 0u8); 4];
            for b in 0..BONES {
                let d = segment_distance(s.position, rest[b], rest[TIP[b]]) / (RADIUS[b] * h);
                if d < best[3].0 {
                    best[3] = (d, b as u8);
                    best.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                }
            }
            let raw = best.map(|(d, _)| (d + 0.15).powi(-6));
            let total: f32 = raw.iter().sum();
            let mut weights = raw.map(|w| (w / total * 255.0) as u8);
            // Rounding leftovers go to the strongest bone.
            weights[0] += 255 - weights.iter().map(|&w| w as u32).sum::<u32>() as u8;
            let loose = if s.loose >= 0.0 { s.loose } else { ((best[0].0 - 1.4) / 2.0).clamp(0.0, 1.0) };
            Skin { bones: best.map(|b| b.1), weights, loose }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::splat::Splat;

    #[test]
    fn weights_always_sum_to_one() {
        let rest = template(1.8, 20.0);
        let splats = rest.iter().map(|&position| Splat { position, ..Default::default() }).collect();
        for skin in bind(&Cloud { splats }, &rest) {
            assert_eq!(skin.weights.iter().map(|&w| w as u32).sum::<u32>(), 255);
        }
    }

    #[test]
    fn left_hand_follows_left_forearm_or_hand() {
        let rest = template(1.8, 20.0);
        let cloud = Cloud { splats: vec![Splat { position: rest[18], ..Default::default() }] };
        assert_eq!(bind(&cloud, &rest)[0].bones[0], 7);
    }
}
