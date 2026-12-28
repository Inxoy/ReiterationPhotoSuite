//! Fields that carry individual splats away from the surface they belong to.
//! The maths runs on the GPU, in `deform.wgsl`; this is the description.

use crate::render::FlowUniform;
use glam::Vec3;
use serde::{Deserialize, Serialize};

pub const MAX_FLOWS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[repr(u32)]
pub enum FlowKind {
    Smoke = 1,
    Vortex = 2,
    Attractor = 3,
    Drift = 4,
    Shatter = 5,
    Ripple = 6,
}

/// Kind, name, meaning of strength, meaning of extra.
pub const KINDS: &[(FlowKind, &str, &str, &str)] = &[
    (FlowKind::Smoke, "Smoke (divergence-free turbulence)", "Speed, m/s", "Evolution"),
    (FlowKind::Vortex, "Vortex", "Turn speed, rad/s", "Rise, m/s"),
    (FlowKind::Attractor, "Attractor", "Pull, 1/s", "Swirl, rad/s"),
    (FlowKind::Drift, "Drift and dissolve", "Speed, m/s", "Turbulence, m/s"),
    (FlowKind::Shatter, "Shatter", "Speed, m/s", "Gravity, m/s2"),
    (FlowKind::Ripple, "Ripple", "Height, m", "Rate, Hz"),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flow {
    pub kind: FlowKind,
    pub strength: f32,
    pub extra: f32,
    /// Detail of the field, in cycles per metre or so.
    pub scale: f32,
    pub center: Vec3,
    pub axis: Vec3,
    /// Metres of influence around the centre. Zero is everywhere.
    pub radius: f32,
    /// When it starts, as a fraction of the exposure.
    pub onset: f32,
    /// How unevenly splats let go, as a fraction of the exposure.
    pub spread: f32,
    /// Opacity lost per second of travel.
    pub fade: f32,
    /// 1 moves only loose splats: hair, hems, the edge of a body.
    pub loose_only: f32,
    /// Come back to the original shape by the end.
    pub reform: bool,
}

impl Default for Flow {
    fn default() -> Self {
        Self {
            kind: FlowKind::Smoke, strength: 0.3, extra: 0.2, scale: 2.5, center: Vec3::new(0.0, 1.0, 0.0), axis: Vec3::Y,
            radius: 0.0, onset: 0.3, spread: 0.3, fade: 0.0, loose_only: 0.0, reform: false,
        }
    }
}

pub const PRESETS: &[&str] = &["Turn to smoke", "Dissolve upwards", "Whirlwind", "Collapse inwards", "Shatter", "Breathe out and reform", "Heat ripple"];

impl Flow {
    pub fn preset(name: &str) -> Self {
        let d = Self::default();
        match name {
            "Dissolve upwards" => Self { kind: FlowKind::Drift, strength: 0.7, extra: 0.35, fade: 0.8, spread: 0.6, onset: 0.2, ..d },
            "Whirlwind" => Self { kind: FlowKind::Vortex, strength: 2.0, extra: 0.25, radius: 0.0, scale: 1.5, ..d },
            "Collapse inwards" => Self { kind: FlowKind::Attractor, strength: 0.9, extra: 1.5, ..d },
            "Shatter" => Self { kind: FlowKind::Shatter, strength: 1.1, extra: 1.0, onset: 0.5, spread: 0.05, ..d },
            "Breathe out and reform" => Self { strength: 0.35, reform: true, onset: 0.0, ..d },
            "Heat ripple" => Self { kind: FlowKind::Ripple, strength: 0.012, extra: 1.5, scale: 5.0, onset: 0.0, spread: 0.0, ..d },
            _ => Self { fade: 0.3, ..d },
        }
    }

    pub fn uniform(&self) -> FlowUniform {
        FlowUniform {
            a: [self.kind as u32 as f32, self.strength, self.scale, self.onset],
            center: self.center.extend(self.radius).to_array(),
            axis: self.axis.normalize_or(Vec3::Y).extend(self.extra).to_array(),
            b: [self.spread, self.reform as u32 as f32, self.fade, self.loose_only],
        }
    }
}
