//! Built-in subjects, so there is something to photograph without a capture.

use super::{rig, Cloud, Splat, GLOWS};
use glam::{Mat3, Quat, Vec3};

/// Small deterministic generator, so a saved project always looks the same.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }

    pub fn direction(&mut self) -> Vec3 {
        let z = self.range(-1.0, 1.0);
        let a = self.f() * std::f32::consts::TAU;
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * a.cos(), r * a.sin(), z)
    }
}

/// Light baked into the surfaces, as it would be in a capture.
pub fn studio_light(normal: Vec3) -> f32 {
    let key = normal.dot(Vec3::new(-0.55, 0.65, 0.52).normalize()).max(0.0);
    let rim = normal.dot(Vec3::new(0.8, 0.25, -0.55).normalize()).max(0.0);
    0.05 + 0.10 * (normal.y * 0.5 + 0.5) + 0.75 * key + 0.35 * rim
}

/// A disc lying on a surface, with `shade` as the light baked into it.
pub fn disc(position: Vec3, normal: Vec3, size: f32, albedo: Vec3, shade: f32) -> Splat {
    Splat { position, rotation: Quat::from_rotation_arc(Vec3::Z, normal), scale: Vec3::new(size, size, size * 0.15), color: albedo * shade, shade, alpha: 0.95, ..Default::default() }
}

pub const MANNEQUIN_HEIGHT: f32 = 1.75;
pub const MANNEQUIN_ARMS: f32 = 14.0;

/// A plain figure, optionally with long hair and a skirt that trail behind it.
pub fn mannequin(dress: bool) -> Cloud {
    let mut rng = Rng::new(7);
    let rest = rig::template(MANNEQUIN_HEIGHT, MANNEQUIN_ARMS);
    let h = MANNEQUIN_HEIGHT;
    let mut splats = Vec::new();
    const SIZE: f32 = 0.0075;

    for bone in 0..rig::BONES {
        let (a, b) = (rest[bone], rest[rig::TIP[bone]]);
        let r0 = rig::RADIUS[bone] * h;
        // Taper towards the next bone along the limb.
        let r1 = if (5..rig::BONES).contains(&bone) { r0 * 0.72 } else { r0 * 0.92 };
        let axis = (b - a).normalize_or(Vec3::Y);
        let frame = Mat3::from_quat(Quat::from_rotation_arc(Vec3::Y, axis));
        let length = a.distance(b);
        let area = std::f32::consts::TAU * r0 * length + 4.0 * std::f32::consts::PI * r0 * r0;
        let skin = if dress && !matches!(bone, 3..=10 | 12 | 13 | 15 | 16) { 0.10 } else { 0.55 };
        for _ in 0..(area / (SIZE * SIZE) * 1.1) as usize {
            // Caps and barrel in proportion to their area.
            let n = rng.direction();
            let along = rng.range(-r0, length + r1);
            let (centre, normal, radius) = if along < 0.0 {
                (a, frame * Vec3::new(n.x, -n.y.abs(), n.z), r0)
            } else if along > length {
                (b, frame * Vec3::new(n.x, n.y.abs(), n.z), r1)
            } else {
                let flat = Vec3::new(n.x, 0.0, n.z).normalize_or(Vec3::X);
                (a + axis * along, frame * flat, r0 + (r1 - r0) * along / length)
            };
            let mut offset = normal * radius;
            if bone <= rig::CHEST {
                // Torsos are wider than deep.
                offset.x *= 1.12;
                offset.z *= 0.72;
            }
            let tone = skin * rng.range(0.93, 1.07);
            splats.push(disc(centre + offset, normal, SIZE, Vec3::new(1.05, 0.95, 0.88) * tone, studio_light(normal)));
        }
    }

    if dress {
        let waist = rest[rig::HIPS].y + 0.03 * h;
        for _ in 0..26_000 {
            let drop = rng.f().sqrt();
            let angle = rng.f() * std::f32::consts::TAU;
            let fold = 1.0 + 0.09 * drop * (angle * 11.0).sin();
            let radius = h * (0.085 + 0.135 * drop) * fold;
            let out = Vec3::new(angle.cos(), 0.0, angle.sin());
            let normal = (out + Vec3::Y * 0.35).normalize();
            let position = Vec3::new(0.0, waist - drop * 0.40 * h, 0.0) + out * radius;
            let mut s = disc(position, normal, 0.010, Vec3::splat(0.62 * (0.8 + 0.2 * (angle * 11.0).cos())), studio_light(normal));
            s.bone = rig::HIPS as u8;
            s.loose = drop * drop;
            splats.push(s);
        }
        for _ in 0..14_000 {
            // Strands fall from the back of the head.
            let drop = rng.f();
            let angle = rng.range(0.10, 0.90) * std::f32::consts::PI;
            let out = Vec3::new(angle.cos(), 0.0, -angle.sin());
            let top = rest[rig::HEAD] + Vec3::Y * 0.075 * h;
            let position = top + out * h * (0.052 + 0.02 * drop) - Vec3::Y * drop * 0.28 * h;
            let mut s = disc(position, out, 0.006, Vec3::splat(0.10 * rng.range(0.6, 1.4)), studio_light(out));
            s.scale.y = 0.022;
            s.bone = rig::HEAD as u8;
            s.loose = drop;
            splats.push(s);
        }
    }
    Cloud { splats }
}

/// A floorboard stage with a row of columns, for the camera to smear.
pub fn stage() -> Cloud {
    let mut rng = Rng::new(21);
    let mut splats = Vec::new();
    const STEP: f32 = 0.032;
    const HALF: f32 = 6.0;
    let cells = (2.0 * HALF / STEP) as i32;
    for ix in 0..cells {
        let board = Rng::new(1000 + (ix / 6) as u64).f();
        for iz in 0..cells {
            let p = Vec3::new(-HALF + (ix as f32 + rng.f()) * STEP, 0.0, -HALF + (iz as f32 + rng.f()) * STEP);
            let gap = if ix % 6 == 0 { 0.35 } else { 1.0 };
            let pool = (-(p.x * p.x + p.z * p.z) / 14.0).exp();
            splats.push(disc(p, Vec3::Y, STEP * 0.62, Vec3::splat((0.10 + 0.16 * board) * gap), 0.12 + pool));
        }
    }
    for column in 0..5 {
        let centre = Vec3::new(-4.0 + 2.0 * column as f32, 0.0, -4.0);
        for _ in 0..14_000 {
            let angle = rng.f() * std::f32::consts::TAU;
            let normal = Vec3::new(angle.cos(), 0.0, angle.sin());
            let position = centre + normal * 0.18 + Vec3::Y * rng.range(0.0, 3.4);
            splats.push(disc(position, normal, 0.02, Vec3::splat(0.42 * rng.range(0.9, 1.1)), studio_light(normal)));
        }
    }
    Cloud { splats }
}

/// A small glowing ball. Moving it draws a line of light.
pub fn orb(radius: f32) -> Cloud {
    let mut splats = Vec::new();
    glow(&mut splats, &mut Rng::new(3), Vec3::ZERO, Vec3::splat(radius), 160);
    Cloud { splats }
}

/// Fill an ellipsoid with splats that give light.
pub fn glow(out: &mut Vec<Splat>, rng: &mut Rng, centre: Vec3, radii: Vec3, count: usize) {
    out.extend((0..count).map(|_| Splat {
        position: centre + rng.direction() * radii * rng.f().cbrt(),
        scale: radii * 0.3,
        alpha: 0.9,
        shade: GLOWS,
        ..Default::default()
    }));
}

pub fn mannequin_rest() -> rig::Rest {
    rig::template(MANNEQUIN_HEIGHT, MANNEQUIN_ARMS)
}
