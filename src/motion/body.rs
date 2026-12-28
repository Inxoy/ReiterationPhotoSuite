//! Body movement written as mathematics: gait, turning, gesture, restlessness.
//!
//! Feet are planted in the world and the legs solved to reach them, so a
//! standing foot is perfectly still while it carries weight. In a long
//! exposure that is what leaves sharp feet under a blurred body.

use super::wander;
use crate::splat::rig::*;
use glam::{Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Hip position plus the world rotation of every bone relative to rest.
#[derive(Clone, Copy)]
pub struct BodyPose {
    pub hips: Vec3,
    pub turn: [Quat; BONES],
}

impl BodyPose {
    pub fn joints(&self, rest: &Rest) -> Rest {
        // Parents before children; index order does not guarantee it for the tips.
        const ORDER: [usize; JOINTS] = [0, 1, 2, 3, 4, 17, 5, 6, 7, 18, 8, 9, 10, 19, 11, 12, 13, 20, 14, 15, 16, 21];
        let mut out = *rest;
        out[HIPS] = self.hips;
        for &j in &ORDER[1..] {
            let p = PARENT[j];
            out[j] = out[p] + self.turn[p] * (rest[j] - rest[p]);
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BodyMotion {
    pub walk: bool,
    /// Metres per second. Zero while walking steps on the spot.
    pub speed: f32,
    /// Steps per second.
    pub cadence: f32,
    pub step_height: f32,
    pub bounce: f32,
    /// Curve of the walked path, degrees per second.
    pub path_turn: f32,
    /// Turning about the own axis, degrees per second.
    pub spin: f32,
    pub lean: f32,
    /// 0 standing, 1 deep crouch.
    pub crouch: f32,
    /// Degrees.
    pub sway: f32,
    pub sway_rate: f32,
    pub twist: f32,
    pub head_shake: f32,
    pub head_nod: f32,
    pub head_rate: f32,
    /// 0 keeps the arms as captured, 1 lets them hang.
    pub arms_down: f32,
    pub arm_swing: f32,
    pub arm_raise: f32,
    pub arm_wave: f32,
    pub arm_rate: f32,
    pub elbow: f32,
    /// Unplanned movement everywhere, degrees.
    pub restless: f32,
    pub restless_rate: f32,
    pub phase: f32,
}

impl Default for BodyMotion {
    fn default() -> Self {
        Self {
            walk: false, speed: 0.0, cadence: 1.8, step_height: 0.09, bounce: 0.02, path_turn: 0.0, spin: 0.0, lean: 0.0,
            crouch: 0.0, sway: 0.0, sway_rate: 0.3, twist: 0.0, head_shake: 0.0, head_nod: 0.0, head_rate: 1.0, arms_down: 0.0,
            arm_swing: 0.0, arm_raise: 0.0, arm_wave: 0.0, arm_rate: 0.5, elbow: 0.0, restless: 0.0, restless_rate: 0.4, phase: 0.0,
        }
    }
}

pub const PRESETS: &[&str] = &["Still", "Breathing", "Swaying", "Walk", "Run", "Shaking head", "Whirl", "Dance", "Beating wings", "Walk in circles"];

impl BodyMotion {
    pub fn preset(name: &str) -> Self {
        let d = Self::default();
        match name {
            "Breathing" => Self { restless: 0.8, restless_rate: 0.25, sway: 0.5, ..d },
            "Swaying" => Self { sway: 9.0, sway_rate: 0.35, arms_down: 0.5, restless: 2.0, ..d },
            "Walk" => Self { walk: true, speed: 1.25, cadence: 1.85, lean: 3.0, twist: 7.0, arms_down: 1.0, arm_swing: 24.0, elbow: 14.0, ..d },
            "Run" => Self { walk: true, speed: 3.6, cadence: 2.8, step_height: 0.28, bounce: 0.05, lean: 12.0, twist: 11.0, arms_down: 1.0, arm_swing: 42.0, elbow: 85.0, crouch: 0.08, ..d },
            "Shaking head" => Self { head_shake: 58.0, head_rate: 1.3, restless: 0.6, ..d },
            "Whirl" => Self { spin: 200.0, arm_raise: 72.0, arms_down: 1.0, sway: 3.0, sway_rate: 0.55, ..d },
            "Dance" => Self { sway: 12.0, sway_rate: 0.6, twist: 22.0, arms_down: 1.0, arm_raise: 50.0, arm_wave: 45.0, arm_rate: 0.45, elbow: 25.0, restless: 11.0, restless_rate: 0.5, crouch: 0.12, ..d },
            "Beating wings" => Self { arms_down: 1.0, arm_raise: 80.0, arm_wave: 62.0, arm_rate: 0.9, ..d },
            "Walk in circles" => Self { walk: true, speed: 0.9, path_turn: 60.0, cadence: 1.6, arms_down: 1.0, arm_swing: 16.0, twist: 5.0, ..d },
            _ => d,
        }
    }

    /// Where the walked path has got to, and which way it faces there.
    /// `unit` is the length of a metre at the figure's own scale.
    fn path(&self, t: f32, unit: f32) -> (Vec3, Quat) {
        let speed = if self.walk { self.speed * unit } else { 0.0 };
        let w = self.path_turn.to_radians();
        let position = if w.abs() < 1e-4 {
            Vec3::Z * speed * t
        } else {
            Vec3::new(1.0 - (w * t).cos(), 0.0, (w * t).sin()) * (speed / w)
        };
        (position, Quat::from_rotation_y(w * t + self.spin.to_radians() * t))
    }

    pub fn pose(&self, rest: &Rest, t: f32) -> BodyPose {
        let h = height(rest);
        let floor = rest[20].y.min(rest[21].y);
        let origin = Vec3::new(rest[HIPS].x, floor, rest[HIPS].z);
        // Captures come in arbitrary units; read speeds as if the figure were 1.75 m tall.
        let unit = h / 1.69;
        let (travelled, yaw) = self.path(t, unit);
        let root = origin + travelled;

        let cycle = 2.0 / self.cadence.max(0.05);
        let gait = t / cycle + self.phase;
        let restless = |seed: f32| {
            let s = t * self.restless_rate * TAU;
            let r = self.restless.to_radians();
            Quat::from_rotation_x(wander(s, seed) * r) * Quat::from_rotation_z(wander(s, seed + 0.31) * r) * Quat::from_rotation_y(wander(s, seed + 0.62) * r)
        };

        // Hips
        let stride = if self.walk { 1.0 } else { 0.0 };
        let mut hip_height = rest[HIPS].y - floor - self.crouch * 0.24 * h;
        // The body drops when both feet are down and the legs are spread.
        let leg = rest[L_HIP].distance(rest[L_HIP + 1]) + rest[L_HIP + 1].distance(rest[L_HIP + 2]);
        let spread = (self.speed.abs() * unit * cycle * 0.3).min(leg * 0.6);
        let spread_drop = (leg - (leg * leg - spread * spread).sqrt()) * 0.6;
        hip_height -= stride * (0.015 * h + (self.bounce * h + spread_drop) * 0.5 * (1.0 + (gait * 2.0 * TAU).cos()));
        let sway_angle = (t * self.sway_rate * TAU).sin() * self.sway.to_radians();
        // Weight moves over the standing foot.
        let shift = sway_angle.sin() * 0.25 * h + stride * (gait * TAU - 0.6 * TAU / 2.0).cos() * 0.014 * h;
        let mut turn = [Quat::IDENTITY; BONES];
        let twist_wave = if self.walk { -(gait * TAU).cos() } else { (t * self.sway_rate * TAU * 1.5).sin() };
        let twist = twist_wave * self.twist.to_radians();
        let hips_turn = yaw * Quat::from_rotation_y(twist * 0.5) * Quat::from_rotation_z(-sway_angle * 0.3);
        turn[HIPS] = hips_turn;
        let hips = root + yaw * Vec3::new(shift, 0.0, 0.0) + Vec3::Y * hip_height;

        // Spine and head
        let bend = Quat::from_rotation_x((self.lean + self.crouch * 28.0).to_radians() * 0.5)
            * Quat::from_rotation_z(-sway_angle * 0.35)
            * Quat::from_rotation_y(-twist * 0.75);
        turn[SPINE] = turn[HIPS] * bend * restless(1.0);
        turn[CHEST] = turn[SPINE] * bend * restless(2.0);
        let head_phase = t * self.head_rate * TAU;
        let head = Quat::from_rotation_y(head_phase.sin() * self.head_shake.to_radians())
            * Quat::from_rotation_x((head_phase * 0.83 + 1.0).sin() * self.head_nod.to_radians() - (self.lean * 0.6).to_radians());
        turn[NECK] = turn[CHEST] * Quat::IDENTITY.slerp(head, 0.35) * restless(3.0);
        turn[HEAD] = turn[CHEST] * head * restless(3.0) * restless(4.0);

        // Arms: directions in the frame of the chest
        for (side, joint, seed) in [(1.0f32, L_SHOULDER, 5.0), (-1.0, R_SHOULDER, 7.0)] {
            // The left foot lands at gait 0, with the left arm furthest back.
            let swing = -side * (gait * TAU).cos() * self.arm_swing.to_radians() * stride;
            let raise = (self.arm_raise + self.arm_wave * (t * self.arm_rate * TAU + side * self.phase).sin()).to_radians();
            let hang = Vec3::new(side * 0.13, -1.0, 0.02).normalize();
            // Built up from separate turns, so an arm can pass straight
            // overhead without flipping over.
            let aim = |rest_dir: Vec3, forward: f32| {
                let base = rest_dir.lerp(hang, self.arms_down).normalize_or(hang);
                Quat::from_rotation_x(-forward) * Quat::from_rotation_z(side * raise) * Quat::from_rotation_arc(rest_dir, base)
            };
            let upper = (rest[joint + 1] - rest[joint]).normalize_or(hang);
            let fore = (rest[joint + 2] - rest[joint + 1]).normalize_or(hang);
            let bend = self.elbow.to_radians();
            turn[joint] = turn[CHEST] * aim(upper, swing) * restless(seed);
            turn[joint + 1] = turn[CHEST] * aim(fore, swing + bend) * restless(seed) * restless(seed + 1.0);
            turn[joint + 2] = turn[joint + 1] * restless(seed + 0.5);
        }

        // Legs
        let body = BodyPose { hips, turn };
        let facing = yaw * Vec3::Z;
        for (joint, offset) in [(L_HIP, 0.0f32), (R_HIP, 0.5)] {
            let ankle_rest = rest[joint + 2] - origin;
            let (ankle, foot_turn) = if self.walk { self.step(gait + offset, offset, cycle, unit, ankle_rest, origin) } else { (root + yaw * ankle_rest, yaw) };
            let start = body.hips + body.turn[HIPS] * (rest[joint] - rest[HIPS]);
            let (thigh, shin) = solve_leg([rest[joint], rest[joint + 1], rest[joint + 2]], start, ankle, facing);
            turn[joint] = thigh;
            turn[joint + 1] = shin;
            turn[joint + 2] = foot_turn;
        }
        BodyPose { hips, turn }
    }

    /// Ankle position and foot rotation for one leg.
    fn step(&self, gait: f32, offset: f32, cycle: f32, unit: f32, ankle: Vec3, origin: Vec3) -> (Vec3, Quat) {
        const STANCE: f32 = 0.6;
        let n = gait.floor();
        let f = gait - n;
        let plant = |n: f32| {
            // Middle of the stance: the body is right above the foot.
            let t = (n + STANCE * 0.5 - offset - self.phase) * cycle;
            let (p, r) = self.path(t, unit);
            (origin + p + r * ankle, r)
        };
        let (from, r0) = plant(n);
        if f < STANCE {
            return (from, r0);
        }
        let (to, r1) = plant(n + 1.0);
        let k = (f - STANCE) / (1.0 - STANCE);
        let eased = k * k * (3.0 - 2.0 * k);
        let lift = (k * std::f32::consts::PI).sin();
        let toes_down = Quat::from_rotation_x(lift * 0.6 * (1.0 - 1.4 * k));
        (from.lerp(to, eased) + Vec3::Y * lift * self.step_height * unit, r0.slerp(r1, eased) * toes_down)
    }
}

/// Two-bone solve: thigh and shin rotations that put the ankle on its target
/// with the knee bending towards `forward`.
fn solve_leg(rest: [Vec3; 3], hip: Vec3, ankle: Vec3, forward: Vec3) -> (Quat, Quat) {
    let (a, b) = (rest[0].distance(rest[1]).max(1e-4), rest[1].distance(rest[2]).max(1e-4));
    let reach = ankle - hip;
    let d = reach.length().clamp((a - b).abs() * 1.01 + 1e-4, (a + b) * 0.9995);
    let dir = reach.normalize_or(Vec3::NEG_Y);
    let along = (a * a - b * b + d * d) / (2.0 * d);
    let out = (a * a - along * along).max(0.0).sqrt();
    let pole = (forward - dir * forward.dot(dir)).normalize_or(Vec3::Z);
    let knee = hip + dir * along + pole * out;
    let end = hip + dir * d;
    (
        align(rest[1] - rest[0], Vec3::Z, knee - hip, forward),
        align(rest[2] - rest[1], Vec3::Z, end - knee, forward),
    )
}

/// Rotation taking one direction to another, with a second direction as a
/// guide so there is no free twist.
fn align(from: Vec3, from_pole: Vec3, to: Vec3, to_pole: Vec3) -> Quat {
    let frame = |d: Vec3, pole: Vec3| {
        let d = d.normalize_or(Vec3::NEG_Y);
        let p = (pole - d * pole.dot(d)).normalize_or(d.any_orthonormal_vector());
        Mat3::from_cols(d, p, d.cross(p))
    };
    Quat::from_mat3(&(frame(to, to_pole) * frame(from, from_pole).transpose())).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standing_foot_does_not_slide() {
        let rest = template(1.75, 14.0);
        let m = BodyMotion::preset("Walk");
        let cycle = 2.0 / m.cadence;
        let ankle = |f: f32| m.pose(&rest, f * cycle).joints(&rest)[L_HIP + 2];
        assert!(ankle(0.15).distance(ankle(0.45)) < 0.01);
    }

    #[test]
    fn still_means_still() {
        let rest = template(1.75, 14.0);
        let out = BodyMotion::default().pose(&rest, 3.0).joints(&rest);
        for j in 0..JOINTS {
            assert!(out[j].distance(rest[j]) < 0.01, "{} moved", NAMES[j]);
        }
    }
}
