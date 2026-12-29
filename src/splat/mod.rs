//! Gaussian splat clouds and meshes on the CPU side.

pub mod load;
pub mod mesh;
pub mod model;
pub mod pieces;
pub mod procedural;
pub mod props;
pub mod rig;
pub mod scans;
pub mod shapes;
mod sheets;
pub mod solid;

use crate::render::BaseSplat;
use glam::{Quat, Vec3};
use half::f16;

pub const NO_BONE: u8 = 255;
/// `shade` of a splat that gives light instead of receiving it.
pub const GLOWS: f32 = -1.0;

#[derive(Clone, Copy, Debug)]
pub struct Splat {
    pub position: Vec3,
    pub rotation: Quat,
    /// Standard deviations along the local axes.
    pub scale: Vec3,
    /// Linear light.
    pub color: Vec3,
    pub alpha: f32,
    /// Force a bone instead of finding one by distance.
    pub bone: u8,
    /// How freely it trails behind its bone. Negative means work it out.
    pub loose: f32,
    /// How much light is already in `color`, so that a lamp can light the bare
    /// surface. Unknown for captures, which count as evenly lit.
    pub shade: f32,
}

impl Default for Splat {
    fn default() -> Self {
        Self { position: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::splat(0.01), color: Vec3::ONE, alpha: 1.0, bone: NO_BONE, loose: -1.0, shade: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Skin {
    pub bones: [u8; 4],
    pub weights: [u8; 4],
    pub loose: f32,
}

#[derive(Default)]
pub struct Cloud {
    pub splats: Vec<Splat>,
}

impl Cloud {
    /// Robust bounds: ignores the stray floaters most captures have.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        if self.splats.is_empty() {
            return (Vec3::ZERO, Vec3::ONE);
        }
        let step = (self.splats.len() / 50_000).max(1);
        let mut lo = Vec3::ZERO;
        let mut hi = Vec3::ZERO;
        for axis in 0..3 {
            let mut v: Vec<f32> = self.splats.iter().step_by(step).map(|s| s.position[axis]).collect();
            v.sort_unstable_by(f32::total_cmp);
            lo[axis] = v[v.len() / 200];
            hi[axis] = v[(v.len() - 1) - v.len() / 200];
        }
        (lo, hi)
    }

    pub fn pack(&self, skin: Option<&[Skin]>) -> Vec<BaseSplat> {
        self.splats
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let skin = skin.map(|k| k[i]).unwrap_or(Skin { loose: s.loose.max(0.0), ..Default::default() });
                BaseSplat {
                    position: s.position.to_array(),
                    alpha: s.alpha,
                    rotation: s.rotation.to_array(),
                    scale: s.scale.to_array(),
                    loose: skin.loose,
                    rg: pack_half(s.color.x, s.color.y),
                    b: pack_half(s.color.z, s.shade),
                    bones: u32::from_le_bytes(skin.bones),
                    weights: u32::from_le_bytes(skin.weights),
                }
            })
            .collect()
    }
}

fn pack_half(a: f32, b: f32) -> u32 {
    f16::from_f32(a).to_bits() as u32 | (f16::from_f32(b).to_bits() as u32) << 16
}
