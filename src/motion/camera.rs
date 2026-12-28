//! Intentional camera movement over the course of one exposure.

use super::wander;
use crate::optics::{Camera, Pose};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Timing {
    Even,
    Ease,
    /// Stay still, then go: a crisp ghost with a tail.
    HoldThenMove,
    MoveThenHold,
    /// There and back.
    Return,
    Oscillate,
}

pub const TIMINGS: &[(Timing, &str)] = &[
    (Timing::Even, "Even"),
    (Timing::Ease, "Ease in and out"),
    (Timing::HoldThenMove, "Hold, then move"),
    (Timing::MoveThenHold, "Move, then hold"),
    (Timing::Return, "There and back"),
    (Timing::Oscillate, "Oscillate"),
];

/// Totals reached by the end of the exposure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraMove {
    pub timing: Timing,
    /// Fraction of the exposure spent still, for the hold timings.
    pub hold: f32,
    pub cycles: f32,
    /// Degrees.
    pub pan: f32,
    pub tilt: f32,
    pub roll: f32,
    /// Around the point of focus.
    pub orbit: f32,
    /// Metres: right, up, forward.
    pub travel: Vec3,
    /// Focal length multiplier at the end.
    pub zoom: f32,
    pub focus_to: Option<f32>,
    pub end_pose: Option<Pose>,
    /// Hand shake: degrees, metres, cycles per second.
    pub shake_angle: f32,
    pub shake_shift: f32,
    pub shake_rate: f32,
}

impl Default for CameraMove {
    fn default() -> Self {
        Self {
            timing: Timing::Even, hold: 0.5, cycles: 3.0, pan: 0.0, tilt: 0.0, roll: 0.0, orbit: 0.0, travel: Vec3::ZERO,
            zoom: 1.0, focus_to: None, end_pose: None, shake_angle: 0.0, shake_shift: 0.0, shake_rate: 2.0,
        }
    }
}

pub const PRESETS: &[&str] = &["Tripod", "Hand held", "Vertical drag", "Horizontal sweep", "Zoom burst", "Spin", "Orbit subject", "Ghost, then pull away"];

pub struct CameraState {
    pub pose: Pose,
    pub focal: f32,
    pub focus: f32,
}

impl CameraMove {
    pub fn preset(name: &str) -> Self {
        let d = Self::default();
        match name {
            "Hand held" => Self { shake_angle: 0.7, shake_shift: 0.008, shake_rate: 1.6, ..d },
            "Vertical drag" => Self { tilt: 14.0, timing: Timing::Ease, ..d },
            "Horizontal sweep" => Self { pan: 22.0, shake_angle: 0.15, ..d },
            "Zoom burst" => Self { zoom: 1.7, timing: Timing::HoldThenMove, hold: 0.35, ..d },
            "Spin" => Self { roll: 35.0, timing: Timing::HoldThenMove, hold: 0.3, ..d },
            "Orbit subject" => Self { orbit: 30.0, ..d },
            "Ghost, then pull away" => Self { travel: Vec3::new(0.25, 0.0, -1.2), pan: 6.0, timing: Timing::HoldThenMove, hold: 0.6, ..d },
            _ => d,
        }
    }

    fn progress(&self, u: f32) -> f32 {
        let u = u.clamp(0.0, 1.0);
        let hold = self.hold.clamp(0.0, 0.98);
        let smooth = |x: f32| x * x * (3.0 - 2.0 * x);
        match self.timing {
            Timing::Even => u,
            Timing::Ease => smooth(u),
            Timing::HoldThenMove => ((u - hold) / (1.0 - hold)).max(0.0).powf(1.6),
            Timing::MoveThenHold => 1.0 - (1.0 - u / (1.0 - hold)).max(0.0).powf(1.6),
            Timing::Return => (u * PI).sin(),
            Timing::Oscillate => (u * TAU * self.cycles).sin(),
        }
    }

    /// State at `t` seconds into an exposure lasting `window` seconds.
    pub fn at(&self, camera: &Camera, t: f32, window: f32) -> CameraState {
        let k = self.progress(t / window.max(1e-6));
        let mut pose = camera.pose;
        if let Some(end) = self.end_pose {
            // Turn the short way round.
            let turn = (end.yaw - pose.yaw + PI).rem_euclid(TAU) - PI;
            pose.position = pose.position.lerp(end.position, k);
            pose.yaw += turn * k;
            pose.pitch += (end.pitch - pose.pitch) * k;
            pose.roll += (end.roll - pose.roll) * k;
        }
        if self.orbit != 0.0 {
            let pivot = pose.position + pose.axes()[2] * camera.focus.min(100.0);
            let angle = (self.orbit * k).to_radians();
            pose.position = pivot + Quat::from_rotation_y(angle) * (pose.position - pivot);
            // Yaw is measured clockwise from above, rotation about Y the other way.
            pose.yaw -= angle;
        }
        let [right, up, forward] = pose.axes();
        pose.position += (right * self.travel.x + up * self.travel.y + forward * self.travel.z) * k;
        pose.yaw += (self.pan * k).to_radians();
        pose.pitch += (self.tilt * k).to_radians();
        pose.roll += (self.roll * k).to_radians();

        let s = t * self.shake_rate * TAU;
        let angle = self.shake_angle.to_radians();
        pose.yaw += angle * wander(s, 1.0);
        pose.pitch += angle * wander(s, 2.0);
        pose.roll += angle * 0.6 * wander(s, 3.0);
        pose.position += (right * wander(s, 4.0) + up * wander(s, 5.0) + forward * 0.5 * wander(s, 6.0)) * self.shake_shift;

        let lens = camera.lens();
        let mut focal = camera.focal * self.zoom.max(0.05).powf(k);
        if !camera.breaks().free_lens {
            focal = focal.clamp(lens.focal[0], lens.focal[1]);
        }
        let focus = match self.focus_to {
            // Focus rings are even in 1/distance.
            Some(to) => 1.0 / (1.0 / camera.focus + (1.0 / to.max(0.05) - 1.0 / camera.focus) * k).max(1e-5),
            None => camera.focus,
        };
        CameraState { pose, focal, focus }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_keeps_looking_at_the_subject() {
        let cam = Camera { focus: 5.0, ..Default::default() };
        let pivot = cam.pose.position + cam.pose.axes()[2] * 5.0;
        let s = CameraMove { orbit: 90.0, ..Default::default() }.at(&cam, 1.0, 1.0);
        let looking = s.pose.position + s.pose.axes()[2] * 5.0;
        assert!(looking.distance(pivot) < 1e-3);
    }
}
