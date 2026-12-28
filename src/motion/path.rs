//! Rigid movement of whole objects, and of lights.

use super::wander;
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PathKind {
    Still,
    Line,
    Orbit,
    Spin,
    Lissajous,
    Pendulum,
    Tremble,
}

pub const KINDS: &[(PathKind, &str)] = &[
    (PathKind::Still, "Still"),
    (PathKind::Line, "Straight line"),
    (PathKind::Orbit, "Circle"),
    (PathKind::Spin, "Spin in place"),
    (PathKind::Lissajous, "Lissajous (light drawing)"),
    (PathKind::Pendulum, "Pendulum"),
    (PathKind::Tremble, "Tremble"),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Path {
    pub kind: PathKind,
    /// Metres per second for a line; extent in metres for the rest.
    pub size: Vec3,
    /// Cycles per second.
    pub rate: f32,
    pub phase: f32,
}

impl Default for Path {
    fn default() -> Self {
        Self { kind: PathKind::Still, size: Vec3::new(0.5, 0.5, 0.5), rate: 0.5, phase: 0.0 }
    }
}

impl Path {
    /// Applied about the object's own position, along world axes.
    pub fn at(&self, t: f32) -> Mat4 {
        let a = (t * self.rate + self.phase) * TAU;
        let s = self.size;
        match self.kind {
            PathKind::Still => Mat4::IDENTITY,
            PathKind::Line => Mat4::from_translation(s * t),
            PathKind::Orbit => Mat4::from_translation(Vec3::new(a.cos() * s.x, a.sin() * s.y, a.sin() * s.z)),
            PathKind::Spin => Mat4::from_rotation_y(a),
            PathKind::Lissajous => Mat4::from_translation(Vec3::new(a.sin() * s.x, (a * 1.5 + 0.7).sin() * s.y, (a * 0.5).cos() * s.z)),
            PathKind::Pendulum => Mat4::from_quat(Quat::from_rotation_z(a.sin() * s.x)),
            PathKind::Tremble => Mat4::from_translation(Vec3::new(wander(a, 1.0) * s.x, wander(a, 2.0) * s.y, wander(a, 3.0) * s.z) * 0.1),
        }
    }
}
