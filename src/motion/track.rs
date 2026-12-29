//! Bakes body movement over the exposure into a table the GPU can look up at
//! any instant. Physical follow-through needs a simulation that runs forward
//! in time, while the exposure samples instants in scrambled order; the table
//! is what lets both be true.

use super::{body::{BodyMotion, BodyPose}, clip::Clip};
use crate::{render::BoneMatrix, splat::rig::*};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const RATE: f32 = 120.0;
/// Enough for a ten minute exposure at 27 poses a second.
const MAX_KEYS: usize = 16_384;
/// Let springs settle before the shutter opens.
const WARM_UP: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Follow {
    /// Springs in the joints: limbs arrive late and overshoot.
    pub springs: bool,
    /// Cycles per second. Lower is heavier.
    pub stiffness: f32,
    /// 1 settles without overshoot.
    pub damping: f32,
    /// Seconds that loose splats lag behind their bone.
    pub drag: f32,
    /// Metres that loose splats are blown.
    pub wind: f32,
    pub wind_direction: Vec3,
    pub gusts: f32,
}

impl Default for Follow {
    fn default() -> Self {
        Self { springs: false, stiffness: 2.5, damping: 0.45, drag: 0.12, wind: 0.0, wind_direction: Vec3::X, gusts: 0.6 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipUse {
    pub file: PathBuf,
    pub speed: f32,
    pub offset: f32,
    pub looped: bool,
    pub travel: bool,
}

impl Default for ClipUse {
    fn default() -> Self {
        Self { file: PathBuf::new(), speed: 1.0, offset: 0.0, looped: true, travel: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Figure {
    pub rest: Rest,
    pub motion: BodyMotion,
    /// Replaces the procedural motion when set.
    #[serde(default)]
    pub clip: Option<ClipUse>,
    #[serde(default)]
    pub follow: Follow,
}

pub struct BoneTrack {
    pub start: f32,
    pub step: f32,
    pub keys: usize,
    pub matrices: Vec<BoneMatrix>,
    joints: Vec<Rest>,
}

impl BoneTrack {
    /// `begin` is where scene time stands when the shutter opens. The track
    /// covers at least `before` seconds ahead of that.
    pub fn bake(figure: &Figure, clip: Option<&Clip>, begin: f32, window: f32, before: f32) -> Self {
        let rest = &figure.rest;
        let start = -(figure.follow.drag.max(0.0) + 0.02).max(before);
        let span = window - start;
        let keys = ((span * RATE).ceil() as usize + 1).clamp(2, MAX_KEYS);
        let step = span / (keys - 1) as f32;

        let target = |t: f32| match (&figure.clip, clip) {
            (Some(u), Some(c)) => {
                let t = (begin + t) * u.speed + u.offset;
                c.pose(rest, if u.looped { t.rem_euclid(c.duration) } else { t.clamp(0.0, c.duration) }, u.travel)
            }
            _ => figure.motion.pose(rest, begin + t),
        };

        let mut springs = Springs::new(target(start - if figure.follow.springs { WARM_UP } else { 0.0 }));
        if figure.follow.springs {
            let n = (WARM_UP / step).ceil().clamp(1.0, 400.0) as usize;
            let h = WARM_UP / n as f32;
            for i in 1..=n {
                springs.advance(&target(start - WARM_UP + i as f32 * h), h, &figure.follow);
            }
        }

        let mut matrices = Vec::with_capacity(keys * BONES);
        let mut joints = Vec::with_capacity(keys);
        for key in 0..keys {
            let mut pose = target(start + key as f32 * step);
            if figure.follow.springs {
                if key > 0 {
                    springs.advance(&pose, step, &figure.follow);
                }
                springs.apply(&mut pose);
            }
            let posed = pose.joints(rest);
            for bone in 0..BONES {
                let m = Mat4::from_translation(posed[bone]) * Mat4::from_quat(pose.turn[bone]) * Mat4::from_translation(-rest[bone]);
                matrices.push(BoneMatrix::from(m));
            }
            joints.push(posed);
        }
        Self { start, step, keys, matrices, joints }
    }

    pub fn joint(&self, joint: usize, t: f32) -> Vec3 {
        let k = ((t - self.start) / self.step).clamp(0.0, (self.keys - 1) as f32);
        let i = (k as usize).min(self.keys - 2);
        self.joints[i][joint].lerp(self.joints[i + 1][joint], k - i as f32)
    }
}

struct Springs {
    angle: [Quat; BONES],
    speed: [Vec3; BONES],
}

impl Springs {
    fn new(p: BodyPose) -> Self {
        Self { angle: p.turn, speed: [Vec3::ZERO; BONES] }
    }

    /// The hips and legs stay on target, or feet would slide. The further out
    /// along the spine and arms, the softer the joint.
    fn softness(bone: usize) -> Option<f32> {
        match bone {
            SPINE => Some(0.4),
            CHEST => Some(0.6),
            NECK | HEAD => Some(0.9),
            5 | 8 => Some(0.8),
            6 | 9 => Some(1.1),
            7 | 10 => Some(1.4),
            _ => None,
        }
    }

    fn advance(&mut self, target: &BodyPose, dt: f32, follow: &Follow) {
        let steps = (dt * 480.0).ceil().clamp(1.0, 64.0) as usize;
        let h = dt / steps as f32;
        for bone in 0..BONES {
            let Some(soft) = Self::softness(bone) else {
                self.angle[bone] = target.turn[bone];
                continue;
            };
            let omega = std::f32::consts::TAU * follow.stiffness.clamp(0.2, 30.0) / soft;
            let from = self.angle[bone];
            let goal = target.turn[bone];
            for _ in 0..steps {
                let mut error = goal * self.angle[bone].inverse();
                if error.w < 0.0 {
                    error = -error;
                }
                // Implicit in the speed, so it stays stable at any step.
                let pull = error.to_scaled_axis() * omega * omega;
                self.speed[bone] = (self.speed[bone] + pull * h) / (1.0 + 2.0 * follow.damping * omega * h + omega * omega * h * h);
                self.angle[bone] = (Quat::from_scaled_axis(self.speed[bone] * h) * self.angle[bone]).normalize();
            }
            if !self.angle[bone].is_finite() {
                self.angle[bone] = from;
                self.speed[bone] = Vec3::ZERO;
            }
        }
    }

    fn apply(&self, pose: &mut BodyPose) {
        for bone in 0..BONES {
            if Self::softness(bone).is_some() {
                pose.turn[bone] = self.angle[bone];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_settle_on_a_still_pose() {
        let figure = Figure {
            rest: template(1.75, 14.0),
            motion: BodyMotion::default(),
            clip: None,
            follow: Follow { springs: true, ..Default::default() },
        };
        let track = BoneTrack::bake(&figure, None, 0.0, 1.0, 0.0);
        assert!(track.joint(18, 1.0).distance(figure.rest[18]) < 0.02);
        assert_eq!(track.matrices.len(), track.keys * BONES);
    }
}
