//! Everything that can move while the shutter is open.

pub mod body;
pub mod camera;
pub mod clip;
pub mod flow;
pub mod fluid;
pub mod obstacles;
pub mod path;
pub mod physics;
pub mod track;

/// Smooth, bounded, repeatable wandering in about -1..1.
pub fn wander(t: f32, seed: f32) -> f32 {
    let p = seed * 12.9898;
    ((t * 1.0 + p).sin() + 0.55 * (t * 2.17 + p * 1.7).sin() + 0.3 * (t * 4.63 + p * 2.9).sin()) / 1.5
}
