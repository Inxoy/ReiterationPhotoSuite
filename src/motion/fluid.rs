//! Water, smoke, fire and weather.
//!
//! A fluid is a cloud of particles that are born, move and vanish without end.
//! `fluid.wgsl` works out the whole life of each one again for every instant,
//! so any moment of the exposure can be asked for on its own. This is the
//! description, and the shape of the opening the particles come out of.

use super::obstacles::Grid;
use crate::{
    project::World,
    render::FlowUniform,
    splat::{props::Lamp, procedural::Rng, Cloud, Splat, GLOWS},
};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[repr(u32)]
pub enum Look {
    Water = 0,
    Smoke = 1,
    Fire = 2,
    /// Water that stays in its bed and shows waves.
    River = 3,
}

pub const LOOKS: &[(Look, &str)] = &[(Look::Water, "Drops"), (Look::Smoke, "Smoke"), (Look::Fire, "Glowing"), (Look::River, "River")];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fluid {
    pub look: Look,
    pub count: u32,
    /// Side by side in the opening. Movement mixes them.
    pub colors: Vec<Vec3>,
    /// Half the size of the opening, metres. It points along +Y.
    pub area: Vec3,
    /// Metres per second.
    pub speed: f32,
    /// Degrees away from straight.
    pub spread: f32,
    /// Seconds.
    pub life: f32,
    /// Metres.
    pub size: f32,
    /// Times larger at the end of its life, less one.
    pub growth: f32,
    pub density: f32,
    /// In shares of gravity. Negative rises.
    pub weight: f32,
    /// How fast it takes on the speed of the air, per second.
    pub drag: f32,
    /// Metres per second.
    pub turbulence: f32,
    /// Eddies in a few metres.
    pub detail: f32,
    /// How fast the eddies change.
    pub evolution: f32,
    /// Radians per second about the opening's axis.
    pub swirl: f32,
    pub bounce: f32,
    pub friction: f32,
    /// Fading after touching something, per second.
    pub fade: f32,
    /// How unevenly it comes out, 0 to 1.
    pub puffs: f32,
    /// Seconds of movement that a drop is drawn out by.
    pub stretch: f32,
    /// Metres.
    pub waves: f32,
    /// Scene time at which it is turned on. None has always been running.
    pub starts: Option<f32>,
}

const WATER: Vec3 = Vec3::new(0.62, 0.74, 0.80);

impl Default for Fluid {
    fn default() -> Self {
        Self {
            look: Look::Water, count: 40_000, colors: vec![WATER], area: Vec3::new(0.03, 0.0, 0.03), speed: 4.2, spread: 6.0,
            life: 1.7, size: 0.0055, growth: 0.6, density: 0.5, puffs: 0.0, weight: 1.0, drag: 0.15, turbulence: 0.15, detail: 3.0, evolution: 1.0,
            swirl: 0.0, bounce: 0.25, friction: 1.5, fade: 2.0, stretch: 0.012, waves: 0.0, starts: None,
        }
    }
}

const RED: Vec3 = Vec3::new(0.80, 0.03, 0.05);
const ORANGE: Vec3 = Vec3::new(0.90, 0.28, 0.02);
const YELLOW: Vec3 = Vec3::new(0.90, 0.62, 0.03);
const TEAL: Vec3 = Vec3::new(0.01, 0.42, 0.45);
const BLUE: Vec3 = Vec3::new(0.02, 0.09, 0.65);
const PINK: Vec3 = Vec3::new(0.85, 0.06, 0.38);
const VIOLET: Vec3 = Vec3::new(0.26, 0.04, 0.55);

/// Group and name.
pub const PRESETS: &[(&str, &[&str])] = &[
    ("Water and paint", &["Fountain", "Coloured fountain", "Water jet", "Waterfall", "River", "River of colours", "Pouring paint", "Ink in water"]),
    ("Smoke and fire", &["Smoke", "Coloured smoke", "Incense", "Steam", "Ground fog", "Fire", "Sparks"]),
    ("Weather", &["Rain", "Snow"]),
];

impl Fluid {
    pub fn preset(name: &str) -> Self {
        let d = Self::default();
        let smoke = Self {
            look: Look::Smoke, count: 12_000, colors: vec![Vec3::splat(0.55)], area: Vec3::new(0.05, 0.0, 0.05), speed: 0.4, spread: 10.0, life: 5.0,
            size: 0.014, growth: 4.5, density: 0.1, puffs: 0.7, weight: -0.09, drag: 1.5, turbulence: 0.55, detail: 8.0, evolution: 0.9, bounce: 0.0, friction: 0.5,
            fade: 0.0, stretch: 0.0, ..d.clone()
        };
        let fire = Self {
            look: Look::Fire, count: 12_000, colors: vec![Vec3::ONE], area: Vec3::new(0.15, 0.02, 0.15), speed: 0.3, spread: 6.0, life: 0.9, size: 0.02,
            growth: -0.6, density: 0.2, weight: -0.42, drag: 2.0, turbulence: 0.7, detail: 6.0, evolution: 3.0, ..smoke.clone()
        };
        match name {
            "Coloured fountain" => Self { colors: vec![RED, YELLOW, TEAL, BLUE], ..d },
            "Water jet" => Self { speed: 6.0, spread: 2.0, area: Vec3::new(0.015, 0.0, 0.015), life: 2.0, ..d },
            "Waterfall" => Self { count: 70_000, area: Vec3::new(0.9, 0.0, 0.05), speed: 0.9, spread: 5.0, life: 1.9, size: 0.008, turbulence: 0.25, bounce: 0.3, fade: 1.2, ..d },
            "River" | "River of colours" => Self {
                look: Look::River, count: 90_000, colors: if name == "River" { vec![Vec3::new(0.30, 0.42, 0.46)] } else { vec![TEAL, YELLOW, ORANGE, PINK, VIOLET, BLUE] },
                area: Vec3::new(1.3, 0.015, 0.0), speed: 0.9, spread: 0.0, life: 8.0, size: 0.022, growth: 0.0, density: 0.85, weight: 0.0, drag: 1.2,
                turbulence: 0.35, detail: 2.0, evolution: 0.05, waves: 0.03, fade: 0.0, friction: 0.0, bounce: 0.0, stretch: 0.03, ..d
            },
            "Pouring paint" => Self { count: 60_000, colors: vec![PINK, YELLOW, TEAL], area: Vec3::new(0.05, 0.0, 0.05), speed: 0.5, spread: 2.0, life: 3.2, size: 0.009, density: 0.95, turbulence: 0.05, bounce: 0.05, friction: 0.8, fade: 0.5, ..d },
            "Ink in water" => Self { count: 16_000, colors: vec![BLUE, VIOLET, PINK], area: Vec3::new(0.03, 0.0, 0.03), life: 4.5, size: 0.009, growth: 5.0, density: 0.18, weight: 0.08, drag: 2.0, turbulence: 0.36, detail: 8.0, evolution: 0.4, ..smoke },
            "Smoke" => smoke,
            "Coloured smoke" => Self { count: 16_000, colors: vec![PINK, ORANGE, BLUE], density: 0.15, ..smoke },
            "Incense" => Self { count: 7_000, area: Vec3::new(0.004, 0.0, 0.004), spread: 1.0, size: 0.003, growth: 8.0, density: 0.16, life: 4.0, turbulence: 0.26, detail: 5.0, evolution: 0.5, puffs: 0.3, weight: -0.07, ..smoke },
            "Steam" => Self { colors: vec![Vec3::splat(0.85)], life: 1.8, speed: 0.6, density: 0.028, puffs: 0.9, spread: 16.0, turbulence: 0.7, detail: 11.0, ..smoke },
            "Ground fog" => Self { count: 4_000, area: Vec3::new(3.2, 0.12, 3.2), speed: 0.0, life: 14.0, size: 0.12, growth: 0.6, density: 0.035, puffs: 0.0, weight: 0.0, turbulence: 0.14, detail: 1.1, evolution: 0.2, ..smoke },
            "Fire" => fire,
            "Sparks" => Self { count: 1_500, area: Vec3::new(0.03, 0.0, 0.03), speed: 4.2, spread: 30.0, life: 1.6, size: 0.0025, growth: -0.5, density: 1.0, puffs: 0.0, weight: 1.0, drag: 0.5, turbulence: 0.5, bounce: 0.45, friction: 0.4, fade: 0.6, stretch: 0.008, ..fire },
            "Rain" => Self { count: 26_000, area: Vec3::new(4.0, 1.2, 4.0), speed: 8.0, spread: 1.0, life: 0.85, size: 0.0022, growth: 0.0, weight: 0.0, drag: 0.0, turbulence: 0.0, bounce: 0.12, friction: 6.0, fade: 12.0, stretch: 0.012, density: 0.6, ..d },
            "Snow" => Self { count: 14_000, colors: vec![Vec3::splat(0.95)], area: Vec3::new(3.5, 1.0, 3.5), speed: 0.9, spread: 10.0, life: 6.5, size: 0.006, growth: 0.0, weight: 0.18, drag: 2.0, turbulence: 0.45, detail: 1.2, bounce: 0.0, friction: 20.0, fade: 0.4, stretch: 0.0, density: 0.95, ..d },
            _ => d,
        }
    }

    /// Where a new one goes, and how it is turned.
    pub fn place(name: &str) -> (Vec3, Vec3) {
        match name {
            "Water jet" => (Vec3::new(-1.8, 0.4, -0.6), Vec3::new(0.0, 0.0, -50.0)),
            "Waterfall" => (Vec3::new(0.0, 2.5, -2.0), Vec3::new(80.0, 0.0, 0.0)),
            "River" | "River of colours" => (Vec3::new(0.0, 0.06, -4.5), Vec3::new(90.0, 0.0, 0.0)),
            "Pouring paint" => (Vec3::new(1.0, 1.9, 0.0), Vec3::new(180.0, 0.0, 0.0)),
            "Ink in water" => (Vec3::new(1.0, 2.1, 0.0), Vec3::new(180.0, 0.0, 0.0)),
            "Ground fog" => (Vec3::new(0.0, 0.15, -0.8), Vec3::ZERO),
            "Rain" => (Vec3::new(0.0, 4.4, -0.5), Vec3::new(180.0, 0.0, 0.0)),
            "Snow" => (Vec3::new(0.0, 3.6, -0.5), Vec3::new(180.0, 0.0, 0.0)),
            _ => (Vec3::new(1.0, 0.03, -0.2), Vec3::ZERO),
        }
    }

    fn is_slit(&self) -> bool {
        self.area.x.max(self.area.z) > 3.0 * self.area.x.min(self.area.z)
    }

    /// The longest a particle can live.
    pub fn longest(&self) -> f32 {
        self.life.clamp(0.05, 60.0) * if self.look == Look::River { 1.0 } else { 1.3 }
    }

    /// Fire stands for a glowing ball a little above its opening. Sparks are too small.
    pub fn lamps(&self) -> Vec<Lamp> {
        let r = self.area.max_element();
        if self.look == Look::Fire && r > 0.05 { vec![(Vec3::Y * r * 2.0, r * 0.7)] } else { vec![] }
    }

    /// Every particle where it leaves the opening. `loose` is its place in the queue.
    pub fn cloud(&self) -> Cloud {
        let mut rng = Rng::new(900);
        let long = self.is_slit();
        // Uneven edges of the opening leave streaks that last.
        let streaks: Vec<f32> = (0..64).map(|_| rng.f()).collect();
        let white = [Vec3::ONE];
        let colors = if self.colors.is_empty() { &white[..] } else { &self.colors[..] };
        let count = self.count.clamp(1, 400_000);
        let splats = (0..count).map(|_| {
            let (u, v) = (rng.f(), rng.f());
            // Across a slit, or around a round opening.
            let (x, z) = if long { (2.0 * u - 1.0, 2.0 * v - 1.0) } else { ((u * TAU).cos() * v.sqrt(), (u * TAU).sin() * v.sqrt()) };
            let across = if long { if self.area.x >= self.area.z { u } else { v } } else { u };
            let band = (across + rng.range(-0.01, 0.01)).clamp(0.0, 0.9999) * colors.len() as f32;
            let mut color = colors[band as usize] * rng.range(0.75, 1.15);
            if matches!(self.look, Look::Water | Look::River) {
                let at = across * 63.0;
                let streak = streaks[at as usize] + (streaks[(at as usize + 1) % 64] - streaks[at as usize]) * at.fract();
                color *= 0.6 + 0.65 * streak;
                // Some drops catch the light.
                color += Vec3::splat(0.5 * rng.f().powi(12));
            }
            Splat {
                position: Vec3::new(x, rng.range(-1.0, 1.0), z) * self.area,
                scale: Vec3::splat(rng.range(0.6, 1.4)),
                color,
                alpha: 1.0,
                loose: rng.f(),
                shade: if self.look == Look::Fire { GLOWS } else { 1.0 },
                ..Default::default()
            }
        });
        Cloud { splats: splats.collect() }
    }

    /// A box that nearly all particles stay in, for openings at these places.
    pub fn reach(&self, openings: &[Mat4], world: &World) -> (Vec3, Vec3) {
        let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let slant = self.spread.to_radians().sin();
        let drag = self.drag.max(1e-3);
        for m in openings {
            let half = self.area.max_element() * m.x_axis.truncate().length();
            for lean in [Vec3::ZERO, Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
                let mut p = m.w_axis.truncate();
                let mut v = m.transform_vector3(Vec3::Y + lean * slant).normalize_or(Vec3::Y) * self.speed * 1.15;
                const STEPS: usize = 32;
                let h = self.longest() / STEPS as f32;
                for _ in 0..STEPS {
                    (lo, hi) = (lo.min(p - half), hi.max(p + half));
                    let keep = (-drag * h).exp();
                    let end = world.wind + Vec3::NEG_Y * world.gravity * self.weight / drag;
                    let next = end + (v - end) * keep;
                    p += (v + next) * 0.5 * h;
                    v = next;
                    if world.floor && p.y < 0.0 {
                        p.y = 0.0;
                        v.y = 0.0;
                    }
                }
            }
        }
        let extra = 0.15 + 0.3 * self.turbulence * self.life.min(4.0);
        let (lo, hi) = (lo - extra, hi + extra);
        let middle = (lo + hi) * 0.5;
        let half = ((hi - lo) * 0.5).min(Vec3::splat(8.0));
        (middle - half, middle + half)
    }

    pub fn uniform(&self, world: &World, grid: &Grid, keys: usize) -> [FlowUniform; 4] {
        // The gravity of a falling drop, and the speed of the air around it.
        let starts = self.starts.unwrap_or(-1e6);
        let [nx, ny, nz] = grid.size.map(|n| n as f32);
        [
            FlowUniform {
                a: [self.look as u32 as f32, self.life.clamp(0.05, 60.0), self.speed, self.spread.to_radians()],
                center: [-world.gravity * self.weight, self.drag.max(1e-3), self.turbulence, self.detail],
                axis: world.wind.extend(self.bounce).to_array(),
                b: [self.friction, self.growth.max(-0.95), self.stretch, self.fade],
            },
            FlowUniform {
                a: grid.corner.extend(grid.cell).to_array(),
                center: [nx, ny, nz, (keys * 3) as f32],
                axis: [starts, if world.floor { 0.0 } else { -1e6 }, self.size.max(1e-4), self.density],
                b: [self.waves, self.swirl, self.evolution, self.puffs.clamp(0.0, 1.0)],
            },
            FlowUniform { a: self.area.extend(self.is_slit() as u32 as f32).to_array(), ..Default::default() },
            FlowUniform::default(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_is_found_and_stays_near() {
        let world = World::default();
        for name in PRESETS.iter().flat_map(|p| p.1) {
            let f = Fluid::preset(name);
            assert!(*name == "Fountain" || f != Fluid::default(), "{name} is not known");
            assert_eq!(f.cloud().splats.len(), f.count as usize);
            let (at, _) = Fluid::place(name);
            let (lo, hi) = f.reach(&[Mat4::from_translation(at)], &world);
            assert!(lo.cmplt(hi).all() && (hi - lo).max_element() < 16.1, "{name}: {lo} to {hi}");
        }
    }
}
