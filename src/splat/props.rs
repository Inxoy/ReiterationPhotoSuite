//! The shelf of built-in things: a few scans, and shapes made from formulas.
//!
//! The scans are CC0 models from Poly Haven, see assets/README.md.

use super::{
    load,
    procedural::{disc, glow, studio_light, Rng},
    Cloud, Splat, GLOWS,
};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Prop {
    Bust,
    Statue,
    Clock,
    RockingChair,
    CoveredCar,
    Tree,
    Ball,
    Plinth,
    Bulb,
    Candle,
    Lantern,
    StreetLamp,
    Tube,
    FairyLights,
    Backdrop,
    Stairs,
    Stars,
}

pub const THINGS: &[Prop] = &[Prop::Bust, Prop::Statue, Prop::Clock, Prop::RockingChair, Prop::CoveredCar, Prop::Tree, Prop::Ball, Prop::Plinth];
pub const LAMPS: &[Prop] = &[Prop::Bulb, Prop::Candle, Prop::Lantern, Prop::StreetLamp, Prop::Tube, Prop::FairyLights];
pub const SETS: &[Prop] = &[Prop::Backdrop, Prop::Stars];

pub(super) const PLINTH: Vec3 = Vec3::new(0.19, 0.5, 0.19);
pub(super) const TUBE: f32 = 1.2;

/// A point that throws light: where it is, and how large a glowing ball it stands for.
pub type Lamp = (Vec3, f32);

/// Every lamp costs time, so many small flames share a few points of light
/// that are as bright together.
pub fn few(all: &[Lamp]) -> Vec<Lamp> {
    const MOST: usize = 4;
    if all.len() <= MOST {
        return all.to_vec();
    }
    let stronger = (all.len() as f32 / MOST as f32).sqrt();
    (0..MOST).map(|i| all[(2 * i + 1) * all.len() / (2 * MOST)]).map(|(p, r)| (p, r * stronger)).collect()
}

impl Prop {
    pub fn name(self) -> &'static str {
        match self {
            Prop::Bust => "Marble bust",
            Prop::Statue => "Weathered statue",
            Prop::Clock => "Grandfather clock",
            Prop::RockingChair => "Rocking chair",
            Prop::CoveredCar => "Covered car",
            Prop::Tree => "Quiver tree",
            Prop::Ball => "Ball",
            Prop::Plinth => "Plinth",
            Prop::Bulb => "Hanging bulb",
            Prop::Candle => "Candle",
            Prop::Lantern => "Lantern",
            Prop::StreetLamp => "Street lamp",
            Prop::Tube => "Light tube",
            Prop::FairyLights => "Fairy lights",
            Prop::Backdrop => "Studio backdrop",
            Prop::Stairs => "Stairs",
            Prop::Stars => "Night sky",
        }
    }

    /// Where it goes when added: beside a figure in the middle, not inside it.
    pub fn place(self) -> Vec3 {
        match self {
            Prop::CoveredCar => Vec3::new(1.4, 0.0, -2.4),
            Prop::Stairs => Vec3::new(-1.8, 0.0, -1.0),
            Prop::Bulb => Vec3::new(0.5, 1.95, 0.6),
            Prop::FairyLights => Vec3::new(0.0, 2.1, -0.6),
            Prop::StreetLamp => Vec3::new(-1.3, 0.0, -1.2),
            Prop::Tube => Vec3::new(-0.9, 0.2, 0.3),
            Prop::Candle | Prop::Lantern => Vec3::new(0.7, 0.0, 0.7),
            Prop::Backdrop | Prop::Stars => Vec3::ZERO,
            _ => Vec3::new(1.2, 0.0, 0.0),
        }
    }

    /// Degrees about the vertical, and scale, when added.
    pub fn pose(self) -> (f32, f32) {
        match self {
            // Side on.
            Prop::CoveredCar => (90.0, 1.0),
            // Small enough for the head to be in the picture.
            Prop::StreetLamp => (0.0, 0.7),
            _ => (0.0, 1.0),
        }
    }

    pub fn lamps(self) -> Vec<Lamp> {
        match self {
            Prop::Bulb => vec![(Vec3::ZERO, 0.03)],
            Prop::Candle => vec![(Vec3::Y * 0.235, 0.012)],
            Prop::Lantern => vec![(Vec3::Y * 0.235, 0.014)],
            Prop::StreetLamp => vec![(Vec3::Y * 3.24, 0.09)],
            Prop::Tube => (0..4).map(|i| (Vec3::Y * TUBE * (i as f32 + 0.5) / 4.0, 0.018)).collect(),
            Prop::FairyLights => (0..4).map(|i| (string(i as f32 / 4.0 + 0.125), 0.024)).collect(),
            _ => vec![],
        }
    }

    /// Only the parts that glow, to go with a mesh.
    pub(super) fn flames(self) -> Cloud {
        let mut rng = Rng::new(50);
        let mut out = Vec::new();
        match self {
            Prop::Lantern | Prop::Candle => flame(&mut out, &mut rng, 0.235),
            Prop::StreetLamp => glow(&mut out, &mut rng, Vec3::Y * 3.24, Vec3::splat(0.05), 300),
            Prop::Bulb => glow(&mut out, &mut rng, Vec3::ZERO, Vec3::splat(0.03), 300),
            _ => {}
        }
        Cloud { splats: out }
    }

    pub fn cloud(self) -> Cloud {
        let mut rng = Rng::new(100 + self as u64);
        let mut out = Vec::new();
        match self {
            Prop::Bust => {
                out = load::built_in(include_bytes!("../../assets/bust.spz"));
                out.iter_mut().for_each(|s| s.position.y += PLINTH.y * 2.0);
                block(&mut out, &mut rng, Vec3::Y * PLINTH.y, PLINTH, 0.011, 0.5);
            }
            Prop::Statue => out = load::built_in(include_bytes!("../../assets/statue.spz")),
            Prop::Clock => out = load::built_in(include_bytes!("../../assets/clock.spz")),
            Prop::RockingChair => out = load::built_in(include_bytes!("../../assets/rocking_chair.spz")),
            Prop::CoveredCar => out = load::built_in(include_bytes!("../../assets/covered_car.spz")),
            Prop::Tree => out = load::built_in(include_bytes!("../../assets/tree.spz")),
            Prop::Lantern => {
                out = load::built_in(include_bytes!("../../assets/lantern.spz"));
                flame(&mut out, &mut rng, 0.235);
            }
            Prop::StreetLamp => {
                out = load::built_in(include_bytes!("../../assets/street_lamp.spz"));
                glow(&mut out, &mut rng, Vec3::Y * 3.24, Vec3::splat(0.05), 300);
            }
            Prop::Ball => {
                const R: f32 = 0.3;
                for _ in 0..16_000 {
                    let n = rng.direction();
                    out.push(disc(n * R + Vec3::Y * R, n, 0.008, Vec3::splat(0.6), studio_light(n)));
                }
            }
            Prop::Plinth => block(&mut out, &mut rng, Vec3::Y * PLINTH.y, PLINTH, 0.011, 0.5),
            Prop::Bulb => {
                glow(&mut out, &mut rng, Vec3::ZERO, Vec3::splat(0.03), 300);
                pipe(&mut out, &mut rng, Vec3::Y * 0.035, 0.07, 0.014, 0.003, 0.1);
                pipe(&mut out, &mut rng, Vec3::Y * 0.1, 1.6, 0.003, 0.0025, 0.05);
            }
            Prop::Candle => {
                pipe(&mut out, &mut rng, Vec3::ZERO, 0.21, 0.022, 0.0025, 0.75);
                lid(&mut out, &mut rng, 0.21, 0.022, 0.0025, 0.75);
                flame(&mut out, &mut rng, 0.235);
            }
            Prop::Tube => {
                for _ in 0..3_000 {
                    let a = rng.f() * TAU;
                    let position = Vec3::new(a.cos() * 0.011, rng.f() * TUBE, a.sin() * 0.011);
                    out.push(Splat { position, scale: Vec3::splat(0.006), shade: GLOWS, ..Default::default() });
                }
            }
            Prop::FairyLights => {
                for i in 0..2_400 {
                    let p = string((i as f32 + rng.f()) / 2_400.0);
                    out.push(disc(p, rng.direction(), 0.0018, Vec3::splat(0.05), 0.3));
                }
                for i in 0..28 {
                    glow(&mut out, &mut rng, string((i as f32 + 0.5) / 28.0) - Vec3::Y * 0.012, Vec3::splat(0.008), 24);
                }
            }
            Prop::Backdrop => backdrop(&mut out, &mut rng),
            Prop::Stairs => {
                const RISE: f32 = 0.17;
                const RUN: f32 = 0.28;
                for i in 0..9 {
                    // Each step reaches the floor, so the side is closed.
                    let half = Vec3::new(0.7, RISE * (i + 1) as f32 * 0.5, RUN * 0.5);
                    block(&mut out, &mut rng, Vec3::new(0.0, half.y, -RUN * i as f32), half, 0.02, 0.45);
                }
            }
            Prop::Stars => {
                for _ in 0..2_600 {
                    let mut d = rng.direction();
                    d.y = d.y.abs();
                    // Many faint, few bright, as in the real sky.
                    let power = 0.03 * (rng.f() + 0.02).powf(-1.1);
                    let color = Vec3::ONE.lerp(if rng.f() < 0.5 { Vec3::new(1.0, 0.75, 0.5) } else { Vec3::new(0.7, 0.8, 1.0) }, rng.f());
                    out.push(Splat { position: d * 40.0, scale: Vec3::splat(0.018), color: color * power, shade: GLOWS, ..Default::default() });
                }
            }
        }
        Cloud { splats: out }
    }
}

/// A slack string with three swags, from left to right.
fn string(u: f32) -> Vec3 {
    Vec3::new((u - 0.5) * 3.6, -0.28 * (u * 3.0 * PI).sin().abs(), 0.0)
}

fn flame(out: &mut Vec<Splat>, rng: &mut Rng, y: f32) {
    glow(out, rng, Vec3::Y * y, Vec3::new(0.0055, 0.016, 0.0055), 160);
}

/// A closed box.
fn block(out: &mut Vec<Splat>, rng: &mut Rng, centre: Vec3, half: Vec3, step: f32, albedo: f32) {
    for (n, u, v) in [(Vec3::X, Vec3::Y, Vec3::Z), (Vec3::Y, Vec3::X, Vec3::Z), (Vec3::Z, Vec3::X, Vec3::Y)] {
        let (hu, hv) = (half.dot(u), half.dot(v));
        let (nu, nv) = ((2.0 * hu / step).ceil() as i32, (2.0 * hv / step).ceil() as i32);
        for normal in [n, -n] {
            for i in 0..nu {
                for j in 0..nv {
                    let a = ((i as f32 + rng.f()) / nu as f32 * 2.0 - 1.0) * hu;
                    let b = ((j as f32 + rng.f()) / nv as f32 * 2.0 - 1.0) * hv;
                    let p = centre + normal * half.dot(n) + u * a + v * b;
                    out.push(disc(p, normal, step * 0.85, Vec3::splat(albedo * rng.range(0.93, 1.07)), studio_light(normal)));
                }
            }
        }
    }
}

/// An upright cylinder without ends.
fn pipe(out: &mut Vec<Splat>, rng: &mut Rng, foot: Vec3, height: f32, radius: f32, step: f32, albedo: f32) {
    for _ in 0..(TAU * radius * height / (step * step) * 1.6) as usize {
        let a = rng.f() * TAU;
        let n = Vec3::new(a.cos(), 0.0, a.sin());
        out.push(disc(foot + n * radius + Vec3::Y * rng.f() * height, n, step * 0.8, Vec3::splat(albedo), studio_light(n)));
    }
}

fn lid(out: &mut Vec<Splat>, rng: &mut Rng, y: f32, radius: f32, step: f32, albedo: f32) {
    for _ in 0..(PI * radius * radius / (step * step) * 1.6) as usize {
        let (a, r) = (rng.f() * TAU, rng.f().sqrt() * radius);
        out.push(disc(Vec3::new(a.cos() * r, y, a.sin() * r), Vec3::Y, step * 0.8, Vec3::splat(albedo), studio_light(Vec3::Y)));
    }
}

const FLOOR: f32 = 4.2;
const BEND: f32 = 1.0;
const WALL: f32 = 2.6;
const WIDTH: f32 = 6.0;

/// The paper as a sheet, across and then away from the camera and up.
pub(super) fn backdrop_at(u: f32, v: f32) -> Vec3 {
    paper(u * WIDTH - WIDTH * 0.5, v * (FLOOR + BEND * FRAC_PI_2 + WALL)).0
}

/// Place at `s` metres along the paper, and how far it has turned upwards.
fn paper(x: f32, s: f32) -> (Vec3, f32) {
    let turn = ((s - FLOOR) / BEND).clamp(0.0, FRAC_PI_2);
    let back = 2.4 - s.min(FLOOR) - BEND * turn.sin();
    let up = BEND * (1.0 - turn.cos()) + (s - FLOOR - BEND * FRAC_PI_2).max(0.0);
    // Just above any other floor, which would otherwise show through.
    (Vec3::new(x, up + 0.012, back), turn)
}

/// Seamless paper: floor, a curve, then wall.
fn backdrop(out: &mut Vec<Splat>, rng: &mut Rng) {
    const STEP: f32 = 0.03;
    let length = FLOOR + BEND * FRAC_PI_2 + WALL;
    let (across, along) = ((WIDTH / STEP) as i32, (length / STEP) as i32);
    for i in 0..across {
        for j in 0..along {
            let x = ((i as f32 + rng.f()) * STEP) - WIDTH * 0.5;
            let s = (j as f32 + rng.f()) * STEP;
            let (p, turn) = paper(x, s);
            let normal = Quat::from_rotation_x(turn) * Vec3::Y;
            out.push(disc(p, normal, STEP * 0.95, Vec3::splat(0.7), 0.35));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_on_the_shelf_can_be_made() {
        for &prop in THINGS.iter().chain(LAMPS).chain(SETS) {
            let cloud = prop.cloud();
            assert!(cloud.splats.len() > 1000, "{prop:?} has only {} splats", cloud.splats.len());
            assert!(cloud.splats.iter().all(|s| s.position.is_finite() && s.color.is_finite() && s.scale.min_element() > 0.0 && s.shade != 0.0), "{prop:?}");
            assert_eq!(prop.lamps().is_empty(), !LAMPS.contains(&prop), "{prop:?}");
            // The visible glow is where the light comes from.
            for (at, _) in prop.lamps() {
                assert!(cloud.splats.iter().any(|s| s.shade < 0.0 && s.position.distance(at) < 0.08), "{prop:?}");
            }
        }
    }

    #[test]
    fn backdrop_faces_the_camera() {
        for s in Prop::Backdrop.cloud().splats {
            let n = s.rotation * Vec3::Z;
            assert!(n.y > -1e-4 && n.z > -1e-4);
        }
    }
}
