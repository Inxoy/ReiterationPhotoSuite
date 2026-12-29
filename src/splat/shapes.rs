//! Shapes made from formulas, in any size: stairs, a pipe organ, a church.
//!
//! Everything is built from curved sheets that are scattered with discs. The
//! discs grow with the size of the whole, so a cathedral costs no more than a
//! footstool.

use super::{
    mesh::{Mesh, Model},
    pieces::{Form, Piece},
    procedural::{disc, glow, studio_light, Rng},
    props::{few, Lamp},
    sheets::{At, Baker, Cover},
    Cloud, Splat, GLOWS,
};
use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::{
    f32::consts::{PI, TAU},
    ops::RangeInclusive,
};

/// The kinds of pipe that Rysum shows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pipe {
    Metal,
    Wood,
    Reed,
    /// Glass, with a glowing collar for each harmonic.
    Voice,
}

/// Lengths in metres, angles in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Stairs { steps: u32, width: f32, rise: f32, run: f32 },
    SpiralStairs { steps: u32, radius: f32, rise: f32, turn: f32 },
    Organ { pipes: u32, towers: u32, width: f32, height: f32 },
    /// A row of pipes, each a semitone above the one before. The gap is
    /// counted in pipe widths.
    Pipes { kind: Pipe, count: u32, height: f32, gap: f32 },
    Pews { rows: u32, length: f32, spacing: f32 },
    Arcade { arches: u32, width: f32, height: f32, thickness: f32 },
    Nave { bays: u32, width: f32, height: f32, bay: f32 },
    Window { width: f32, height: f32, panes: u32 },
    Altar { width: f32, candles: u32 },
    Bell { height: f32 },
    Columns { count: u32, height: f32, radius: f32, spacing: f32 },
    Floor { width: f32, depth: f32, tile: f32 },
    Wall { width: f32, height: f32, thickness: f32 },
    Block { width: f32, height: f32, depth: f32 },
    Curtain { width: f32, height: f32, folds: u32 },
    Ring { radius: f32, thickness: f32 },
    NeonRing { radius: f32, thickness: f32 },
    /// In a curve that turns by this many degrees.
    Dominoes { count: u32, height: f32, gap: f32, turn: f32 },
    Bricks { across: u32, rows: u32, size: f32 },
    Balls { count: u32, radius: f32, height: f32 },
    Tower { floors: u32, size: f32 },
}

pub const CHURCH: &[Shape] = &[
    Shape::Organ { pipes: 37, towers: 3, width: 3.6, height: 4.2 },
    Shape::Pipes { kind: Pipe::Metal, count: 13, height: 2.4, gap: 0.3 },
    Shape::Pipes { kind: Pipe::Wood, count: 13, height: 1.8, gap: 0.3 },
    Shape::Pipes { kind: Pipe::Reed, count: 13, height: 2.4, gap: 0.3 },
    Shape::Pipes { kind: Pipe::Voice, count: 8, height: 1.8, gap: 3.0 },
    Shape::Pews { rows: 4, length: 2.4, spacing: 0.95 },
    Shape::Altar { width: 1.8, candles: 4 },
    Shape::Window { width: 1.1, height: 2.8, panes: 7 },
    Shape::Arcade { arches: 3, width: 1.6, height: 3.2, thickness: 0.35 },
    Shape::Nave { bays: 5, width: 6.0, height: 7.5, bay: 3.0 },
    Shape::Bell { height: 0.8 },
];

pub const SHAPES: &[Shape] = &[
    Shape::Stairs { steps: 9, width: 1.4, rise: 0.17, run: 0.28 },
    Shape::SpiralStairs { steps: 16, radius: 0.9, rise: 0.18, turn: 26.0 },
    Shape::Columns { count: 3, height: 2.6, radius: 0.16, spacing: 1.3 },
    Shape::Floor { width: 6.0, depth: 6.0, tile: 0.4 },
    Shape::Wall { width: 4.0, height: 2.6, thickness: 0.15 },
    Shape::Block { width: 0.5, height: 0.5, depth: 0.5 },
    Shape::Curtain { width: 2.4, height: 2.4, folds: 12 },
    Shape::Ring { radius: 0.5, thickness: 0.04 },
    Shape::NeonRing { radius: 0.6, thickness: 0.012 },
];

/// Made of loose parts, for physics.
pub const LOOSE: &[Shape] = &[
    Shape::Dominoes { count: 28, height: 0.3, gap: 0.13, turn: 150.0 },
    Shape::Bricks { across: 7, rows: 9, size: 0.24 },
    Shape::Balls { count: 60, radius: 0.07, height: 1.6 },
    Shape::Tower { floors: 14, size: 0.36 },
];

pub enum Dial<'a> {
    Length(&'a mut f32, RangeInclusive<f32>),
    Count(&'a mut u32, RangeInclusive<u32>),
}

const WOOD: Vec3 = Vec3::new(0.24, 0.13, 0.07);
const STONE: Vec3 = Vec3::new(0.52, 0.49, 0.44);
const TIN: Vec3 = Vec3::new(0.72, 0.73, 0.75);
const BRASS: Vec3 = Vec3::new(0.66, 0.48, 0.2);
const CLOTH: Vec3 = Vec3::new(0.78, 0.76, 0.72);
const WAX: Vec3 = Vec3::new(0.75, 0.72, 0.62);

impl Shape {
    pub fn name(&self) -> &'static str {
        match self {
            Shape::Stairs { .. } => "Stairs",
            Shape::SpiralStairs { .. } => "Spiral stairs",
            Shape::Organ { .. } => "Pipe organ",
            Shape::Pipes { kind: Pipe::Metal, .. } => "Metal pipes",
            Shape::Pipes { kind: Pipe::Wood, .. } => "Wooden pipes",
            Shape::Pipes { kind: Pipe::Reed, .. } => "Reed pipes",
            Shape::Pipes { kind: Pipe::Voice, .. } => "Vox humana",
            Shape::Pews { .. } => "Pews",
            Shape::Arcade { .. } => "Pointed arches",
            Shape::Nave { .. } => "Church nave",
            Shape::Window { .. } => "Stained glass window",
            Shape::Altar { .. } => "Altar with candles",
            Shape::Bell { .. } => "Bell",
            Shape::Columns { .. } => "Columns",
            Shape::Floor { .. } => "Chequered floor",
            Shape::Wall { .. } => "Wall",
            Shape::Block { .. } => "Block",
            Shape::Curtain { .. } => "Curtain",
            Shape::Ring { .. } => "Ring",
            Shape::NeonRing { .. } => "Neon ring",
            Shape::Dominoes { .. } => "Dominoes",
            Shape::Bricks { .. } => "Loose brick wall",
            Shape::Balls { .. } => "Coloured balls",
            Shape::Tower { .. } => "Wooden tower",
        }
    }

    /// What can be adjusted, and how far.
    pub fn dials(&mut self) -> Vec<(&'static str, Dial<'_>)> {
        use Dial::{Count, Length};
        match self {
            Shape::Stairs { steps, width, rise, run } => vec![
                ("steps", Count(steps, 1..=150)),
                ("width", Length(width, 0.2..=20.0)),
                ("step height", Length(rise, 0.03..=0.6)),
                ("step depth", Length(run, 0.05..=1.5)),
            ],
            Shape::SpiralStairs { steps, radius, rise, turn } => vec![
                ("steps", Count(steps, 2..=150)),
                ("radius", Length(radius, 0.3..=6.0)),
                ("step height", Length(rise, 0.05..=0.5)),
                ("turn per step", Length(turn, -60.0..=60.0)),
            ],
            Shape::Organ { pipes, towers, width, height } => vec![
                ("pipes in front", Count(pipes, 5..=151)),
                ("towers", Count(towers, 1..=9)),
                ("width", Length(width, 1.0..=16.0)),
                ("height", Length(height, 1.8..=16.0)),
            ],
            Shape::Pipes { count, height, gap, .. } => vec![
                ("pipes", Count(count, 1..=61)),
                ("longest pipe", Length(height, 0.2..=10.0)),
                ("gap", Length(gap, 0.05..=8.0)),
            ],
            Shape::Pews { rows, length, spacing } => vec![
                ("rows", Count(rows, 1..=40)),
                ("length", Length(length, 0.6..=10.0)),
                ("spacing", Length(spacing, 0.7..=2.0)),
            ],
            Shape::Arcade { arches, width, height, thickness } => vec![
                ("arches", Count(arches, 1..=30)),
                ("arch width", Length(width, 0.5..=8.0)),
                ("height", Length(height, 1.0..=16.0)),
                ("thickness", Length(thickness, 0.05..=2.0)),
            ],
            Shape::Nave { bays, width, height, bay } => vec![
                ("bays", Count(bays, 1..=20)),
                ("width", Length(width, 2.0..=20.0)),
                ("height", Length(height, 3.0..=30.0)),
                ("length of a bay", Length(bay, 1.5..=8.0)),
            ],
            Shape::Window { width, height, panes } => {
                vec![("width", Length(width, 0.3..=6.0)), ("height", Length(height, 0.5..=14.0)), ("panes across", Count(panes, 2..=24))]
            }
            Shape::Altar { width, candles } => vec![("width", Length(width, 0.8..=5.0)), ("candles", Count(candles, 0..=16))],
            Shape::Bell { height } => vec![("height", Length(height, 0.1..=4.0))],
            Shape::Columns { count, height, radius, spacing } => vec![
                ("columns", Count(count, 1..=40)),
                ("height", Length(height, 0.5..=20.0)),
                ("radius", Length(radius, 0.03..=1.5)),
                ("spacing", Length(spacing, 0.2..=8.0)),
            ],
            Shape::Floor { width, depth, tile } => {
                vec![("width", Length(width, 0.5..=40.0)), ("depth", Length(depth, 0.5..=40.0)), ("tile", Length(tile, 0.05..=3.0))]
            }
            Shape::Wall { width, height, thickness } => {
                vec![("width", Length(width, 0.2..=40.0)), ("height", Length(height, 0.2..=20.0)), ("thickness", Length(thickness, 0.02..=2.0))]
            }
            Shape::Block { width, height, depth } => {
                vec![("width", Length(width, 0.02..=10.0)), ("height", Length(height, 0.02..=10.0)), ("depth", Length(depth, 0.02..=10.0))]
            }
            Shape::Curtain { width, height, folds } => {
                vec![("width", Length(width, 0.3..=20.0)), ("height", Length(height, 0.3..=12.0)), ("folds", Count(folds, 0..=60))]
            }
            Shape::Ring { radius, thickness } | Shape::NeonRing { radius, thickness } => {
                vec![("radius", Length(radius, 0.05..=6.0)), ("thickness", Length(thickness, 0.004..=0.5))]
            }
            Shape::Dominoes { count, height, gap, turn } => vec![
                ("dominoes", Count(count, 2..=200)),
                ("height", Length(height, 0.03..=3.0)),
                ("gap", Length(gap, 0.01..=2.0)),
                ("curve", Length(turn, -330.0..=330.0)),
            ],
            Shape::Bricks { across, rows, size } => vec![("across", Count(across, 1..=20)), ("rows", Count(rows, 1..=24)), ("brick", Length(size, 0.05..=1.0))],
            Shape::Balls { count, radius, height } => vec![("balls", Count(count, 1..=200)), ("radius", Length(radius, 0.01..=0.6)), ("lowest", Length(height, 0.0..=10.0))],
            Shape::Tower { floors, size } => vec![("floors", Count(floors, 1..=60)), ("width", Length(size, 0.05..=3.0))],
        }
    }

    /// Inside its limits, whatever a project file says.
    fn sound(mut self) -> Self {
        for (_, dial) in self.dials() {
            match dial {
                Dial::Length(v, r) => *v = if v.is_finite() { v.clamp(*r.start(), *r.end()) } else { *r.start() },
                Dial::Count(v, r) => *v = (*v).clamp(*r.start(), *r.end()),
            }
        }
        self
    }

    pub fn lamps(&self) -> Vec<Lamp> {
        match self.sound() {
            Shape::Window { width, height, .. } => {
                // Glass sheds light from all of its area, so stand off from it a little.
                let r = (width * height).sqrt() * 0.07;
                [0.2, 0.4, 0.6, 0.8].map(|v| (Vec3::new(0.0, height * v, 0.12), r)).to_vec()
            }
            Shape::Altar { width, candles } => few(&flames(width, candles).map(|p| (p, 0.012)).collect::<Vec<_>>()),
            Shape::Pipes { kind: Pipe::Voice, count, height, gap } => {
                few(&rank(count, height, gap).into_iter().map(|(x, long, r)| (Vec3::new(x, long * 0.35, 0.0), r * 0.35)).collect::<Vec<_>>())
            }
            Shape::NeonRing { radius, thickness } => {
                (0..4).map(|i| (on_ring(radius, (i as f32 + 0.5) * TAU / 4.0), (thickness * radius).sqrt() * 0.4)).collect()
            }
            _ => vec![],
        }
    }

    /// Parts that move on their own.
    pub fn pieces(&self) -> Option<Vec<Piece>> {
        const LEAST: f32 = 0.0004;
        let block = |centre: Vec3, half: Vec3, turn: f32| Piece { centre, turn: Quat::from_rotation_y(turn), form: Form::Block(half) };
        Some(match self.sound() {
            Shape::Dominoes { count, height, gap, turn } => {
                let half = Vec3::new(height * 0.08, height * 0.5, height * 0.25);
                let step = gap + half.x * 2.0;
                let mut places = Vec::new();
                let (mut at, mut way) = (Vec3::Y * half.y, -turn.to_radians() * 0.5);
                for _ in 0..count {
                    places.push((at, way));
                    way += turn.to_radians() / count as f32;
                    at += Quat::from_rotation_y(way) * Vec3::X * step;
                }
                // Around the middle of its bounds.
                let (lo, hi) = places.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), (p, _)| (lo.min(*p), hi.max(*p)));
                let middle = ((lo + hi) * 0.5).with_y(0.0);
                places.into_iter().map(|(p, way)| block(p - middle, half, way)).collect()
            }
            Shape::Bricks { across, rows, size } => {
                let half = Vec3::new(size, size * 0.36, size * 0.48) * 0.5;
                let mut out = Vec::new();
                for row in 0..rows {
                    // Every other row has a half brick at each end.
                    let y = (2.0 * half.y + LEAST) * (row as f32 + 0.5);
                    let left = across as f32 * -0.5;
                    let ends: Vec<(f32, f32)> = if row % 2 == 0 || across == 1 {
                        (0..across).map(|i| (left + i as f32, 1.0)).collect()
                    } else {
                        let inner = (0..across - 1).map(|i| (left + 0.5 + i as f32, 1.0));
                        std::iter::once((left, 0.5)).chain(inner).chain(std::iter::once((-left - 0.5, 0.5))).collect()
                    };
                    for (from, long) in ends {
                        out.push(block(Vec3::new((from + long * 0.5) * size, y, 0.0), half * Vec3::new(long * 0.99, 1.0, 1.0), 0.0));
                    }
                }
                out.truncate(super::pieces::MOST);
                out
            }
            Shape::Balls { count, radius, height } => {
                let mut rng = Rng::new(61);
                let per_layer = 9;
                (0..count)
                    .map(|i| {
                        let (layer, k) = (i / per_layer, i % per_layer);
                        let jitter = Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.3, 0.3), rng.range(-1.0, 1.0)) * radius * 0.35;
                        let centre = Vec3::new((k % 3) as f32 - 1.0, layer as f32, (k / 3) as f32 - 1.0) * radius * 2.9 + Vec3::Y * (height + radius * 1.4);
                        Piece { centre: centre + jitter, turn: Quat::IDENTITY, form: Form::Ball(radius) }
                    })
                    .collect()
            }
            Shape::Tower { floors, size } => {
                let half = Vec3::new(size, size * 0.2, size * 0.32) * 0.5;
                (0..floors)
                    .flat_map(|floor| (0..3).map(move |i| (floor, i)))
                    .map(|(floor, i)| {
                        let turn = Quat::from_rotation_y(if floor % 2 == 0 { 0.0 } else { std::f32::consts::FRAC_PI_2 });
                        let at = turn * Vec3::Z * (i as f32 - 1.0) * size / 3.0 + Vec3::Y * (2.0 * half.y + LEAST) * (floor as f32 + 0.5);
                        Piece { centre: at, turn, form: Form::Block(half) }
                    })
                    .collect()
            }
            _ => return None,
        })
    }

    pub fn has_mesh(&self) -> bool {
        !matches!(self, Shape::NeonRing { .. })
    }

    pub fn model(&self) -> Model {
        let shape = self.sound();
        let (mesh, splats) = Maker::bake(&|m| shape.build(m));
        Model { splats: Cloud { splats }, mesh: Some(mesh).filter(|m| !m.indices.is_empty()) }
    }

    pub fn cloud(&self) -> Cloud {
        let shape = self.sound();
        // Measure first, then choose discs just small enough for the budget.
        let mut m = Maker::default();
        shape.build(&mut m);
        m.step = (m.area * COVER / BUDGET).sqrt().max(0.006);
        m.rng = Rng::new(500);
        m.out.clear();
        shape.build(&mut m);
        Cloud { splats: m.out }
    }

    fn build(&self, m: &mut Maker) {
        match *self {
            Shape::Stairs { steps, width, rise, run } => stairs(m, steps, width, rise, run),
            Shape::SpiralStairs { steps, radius, rise, turn } => spiral(m, steps, radius, rise, turn.to_radians()),
            Shape::Organ { pipes, towers, width, height } => organ(m, pipes, towers, width, height),
            Shape::Pipes { kind, count, height, gap } => {
                for (x, long, r) in rank(count, height, gap) {
                    let foot = Vec3::X * x;
                    match kind {
                        Pipe::Metal => metal_pipe(m, foot, long, r, long * 0.16),
                        Pipe::Wood => wood_pipe(m, foot, long, r),
                        Pipe::Reed => reed_pipe(m, foot, long, r),
                        Pipe::Voice => voice_pipe(m, foot, long, r),
                    }
                }
            }
            Shape::Pews { rows, length, spacing } => pews(m, rows, length, spacing),
            Shape::Arcade { arches, width, height, thickness } => {
                let foot = Vec3::X * arches as f32 * width * -0.5;
                arcade(m, foot, Vec3::X, Vec3::Z, arches, width, height, thickness, 0.78);
            }
            Shape::Nave { bays, width, height, bay } => nave(m, bays, width, height, bay),
            Shape::Window { width, height, panes } => window(m, width, height, panes),
            Shape::Altar { width, candles } => altar(m, width, candles),
            Shape::Bell { height } => bell(m, height),
            Shape::Columns { count, height, radius, spacing } => {
                for i in 0..count {
                    column(m, Vec3::X * (i as f32 - (count - 1) as f32 * 0.5) * spacing, height, radius);
                }
            }
            Shape::Floor { width, depth, tile } => floor(m, width, depth, tile),
            Shape::Wall { width, height, thickness } => {
                m.block(Vec3::Y * height * 0.5, Vec3::new(width, height, thickness) * 0.5, &|p| plaster(p));
            }
            Shape::Block { width, height, depth } => m.block(Vec3::Y * height * 0.5, Vec3::new(width, height, depth) * 0.5, &|_| Vec3::splat(0.5)),
            Shape::Curtain { width, height, folds } => {
                let deep = if folds == 0 { 0.0 } else { (width / folds as f32 * 0.35).min(0.25) };
                m.fine(4 + folds as usize * 6, 4, &|u, v| {
                    let a = u * folds as f32 * TAU;
                    // Gathered at the rail, wider and less regular at the hem.
                    let loose = 0.55 + 0.45 * (1.0 - v) + 0.12 * (a * 0.37).sin() * (1.0 - v);
                    Vec3::new((u - 0.5) * width, v * height, a.sin() * deep * loose)
                }, &|_, _| Some(Vec3::new(0.45, 0.06, 0.06)));
                m.tube(Vec3::new(-width * 0.52, height, 0.0), Vec3::new(width * 0.52, height, 0.0), 0.014, BRASS);
            }
            Shape::Dominoes { .. } | Shape::Bricks { .. } | Shape::Balls { .. } | Shape::Tower { .. } => {
                for (i, piece) in self.pieces().unwrap_or_default().iter().enumerate() {
                    loose_part(m, i, piece, matches!(self, Shape::Bricks { .. }), matches!(self, Shape::Tower { .. }));
                }
            }
            Shape::Ring { radius, thickness } => m.fine(48, 12, &|u, v| torus(radius, thickness, u, v), &|_, _| Some(BRASS)),
            Shape::NeonRing { radius, thickness } => {
                for _ in 0..(if m.step > 0.0 { 6_000 } else { 0 }) {
                    let position = torus(radius, thickness, m.rng.f(), m.rng.f());
                    m.out.push(Splat { position, scale: Vec3::splat((thickness * 0.6).max(radius * 0.002)), shade: GLOWS, ..Default::default() });
                }
            }
        }
    }
}

const BUDGET: f32 = 260_000.0;
/// Discs per step squared, enough to leave no holes.
const COVER: f32 = 1.35;

pub(super) struct Maker {
    out: Vec<Splat>,
    rng: Rng,
    /// Distance between discs. Zero while only measuring.
    step: f32,
    area: f32,
    alpha: f32,
    /// What is made next gives light itself.
    pub glows: bool,
    /// Makes triangles instead of discs.
    sheets: Option<Baker>,
}

impl Default for Maker {
    fn default() -> Self {
        Self { out: Vec::new(), rng: Rng::new(500), step: 0.0, area: 0.0, alpha: 1.0, glows: false, sheets: None }
    }
}

pub(super) type Paint<'a> = &'a (dyn Fn(Vec3) -> Vec3 + Sync);

/// A mesh from sheets alone.
pub(super) fn bake(build: impl Fn(&mut Maker)) -> Mesh {
    Maker::bake(&build).0
}

impl Maker {
    /// The triangles, and splats for the flames.
    fn bake(build: &dyn Fn(&mut Maker)) -> (Mesh, Vec<Splat>) {
        let mut m = Maker::default();
        build(&mut m);
        let mut m = Maker { step: 0.02, sheets: Some(Baker::new(m.area)), ..Maker::default() };
        build(&mut m);
        (m.sheets.unwrap().finish(), m.out)
    }

    /// How many corners there are so far.
    pub fn corners(&self) -> usize {
        self.sheets.as_ref().map_or(0, |s| s.corners.len())
    }

    /// Hang everything made since on a bone. Gets the place in the sheet, and
    /// gives the bone and how loose it is.
    pub fn bend(&mut self, first: usize, to: impl Fn(Vec3, Vec2) -> (u8, f32)) {
        if let Some(sheets) = &mut self.sheets {
            sheets.bend(first, to);
        }
    }

    /// Scatters discs over a curved sheet given as a function of two numbers
    /// in 0..1. It faces along (change with u) x (change with v). Paint gets
    /// the place and the direction, and can leave holes.
    pub fn fine(&mut self, across: usize, up: usize, at: At, paint: Cover) {
        if let Some(sheets) = &mut self.sheets {
            return sheets.sheet(across, up, at, paint, self.alpha, self.glows);
        }
        let (du, dv) = (1.0 / across as f32, 1.0 / up as f32);
        for i in 0..across {
            for j in 0..up {
                let (u, v) = (i as f32 * du, j as f32 * dv);
                let along = at(u + du, v + dv * 0.5) - at(u, v + dv * 0.5);
                let over = at(u + du * 0.5, v + dv) - at(u + du * 0.5, v);
                let area = along.cross(over).length();
                self.area += area;
                if self.step <= 0.0 {
                    continue;
                }
                let n = (area / (self.step * self.step) * COVER + self.rng.f()) as u32;
                let (a, b) = (self.rng.f(), self.rng.f());
                for k in 0..n {
                    // Even coverage without a visible grid.
                    let s = u + du * (a + k as f32 * 0.754_877_7).fract();
                    let t = v + dv * (b + k as f32 * 0.569_840_3).fract();
                    let e = 1e-3;
                    let normal = (at(s + du * e, t) - at(s - du * e, t)).cross(at(s, t + dv * e) - at(s, t - dv * e)).normalize_or(along.cross(over).normalize_or(Vec3::Y));
                    let p = at(s, t);
                    if let Some(color) = paint(p, normal) {
                        if self.glows {
                            self.out.push(Splat { color, shade: GLOWS, ..disc(p, normal, self.step * 0.8, color, 1.0) });
                            continue;
                        }
                        let color = color * self.rng.range(0.92, 1.08);
                        let s = disc(p, normal, self.step * 0.8, color, studio_light(normal).max(0.12));
                        self.out.push(Splat { alpha: s.alpha.min(self.alpha), ..s });
                    }
                }
            }
        }
    }

    /// A flat piece from a corner along two edges.
    pub fn flat(&mut self, corner: Vec3, a: Vec3, b: Vec3, paint: &(dyn Fn(Vec3) -> Option<Vec3> + Sync)) {
        self.fine(6, 6, &|u, v| corner + a * u + b * v, &|p, _| paint(p));
    }

    pub fn block(&mut self, centre: Vec3, half: Vec3, paint: Paint) {
        let (x, y, z) = (Vec3::X * half.x * 2.0, Vec3::Y * half.y * 2.0, Vec3::Z * half.z * 2.0);
        let (lo, hi) = (centre - half, centre + half);
        for (corner, a, b) in [(lo + z, x, y), (hi - y, -z, y), (hi - y - z, -x, y), (lo, z, y), (lo + y + z, x, -z), (lo, x, z)] {
            self.flat(corner, a, b, &|p| Some(paint(p)));
        }
    }

    /// Something turned on a lathe: height and radius along the outline, from
    /// bottom to top.
    pub fn lathe(&mut self, foot: Vec3, outline: &(dyn Fn(f32) -> (f32, f32) + Sync), up: usize, paint: Paint) {
        self.fine(12, up, &|u, v| {
            let (y, r) = outline(v);
            // Clockwise from above, so that it faces outwards.
            foot + Vec3::new((u * TAU).sin() * r, y, (u * TAU).cos() * r)
        }, &|p, _| Some(paint(p)));
    }

    pub fn tube(&mut self, from: Vec3, to: Vec3, radius: f32, color: Vec3) {
        let d = (to - from).normalize_or(Vec3::Y);
        let a = d.any_orthonormal_vector();
        let b = d.cross(a);
        self.fine(8, 6, &|u, v| from.lerp(to, v) + (a * (u * TAU).cos() + b * (u * TAU).sin()) * radius, &|_, _| Some(color));
    }

    fn flame(&mut self, at: Vec3) {
        if self.step > 0.0 {
            glow(&mut self.out, &mut self.rng, at, Vec3::new(0.006, 0.017, 0.006), 120);
        }
    }
}

const PAINTS: [Vec3; 6] = [
    Vec3::new(0.72, 0.05, 0.05),
    Vec3::new(0.85, 0.50, 0.04),
    Vec3::new(0.04, 0.35, 0.42),
    Vec3::new(0.75, 0.72, 0.66),
    Vec3::new(0.05, 0.10, 0.50),
    Vec3::new(0.62, 0.10, 0.34),
];

fn loose_part(m: &mut Maker, i: usize, piece: &Piece, brick: bool, wood: bool) {
    let mut rng = Rng::new(3000 + i as u64);
    let shade = rng.range(0.75, 1.15);
    let (at, turn) = (piece.centre, piece.turn);
    match piece.form {
        Form::Ball(r) => {
            // Half of each ball white, so that its turning shows.
            let (color, way) = (PAINTS[i % PAINTS.len()], rng.direction());
            m.fine(24, 14, &|u, v| {
                let (a, b) = (u * TAU, (v - 0.5) * PI);
                at + Vec3::new(a.sin() * b.cos(), b.sin(), a.cos() * b.cos()) * r
            }, &|p, _| Some(if (p - at).dot(way).abs() < r * 0.22 { Vec3::splat(0.8) } else { color }));
        }
        Form::Block(half) => {
            let color = if brick { Vec3::new(0.42, 0.13, 0.08) * shade } else { PAINTS[i % PAINTS.len()] };
            let paint = move |p: Vec3| {
                let q = turn.inverse() * (p - at);
                if wood { WOOD.lerp(Vec3::new(0.5, 0.33, 0.18), 0.7) * shade * (0.85 + 0.15 * (q.y * 260.0 + (q.x * 9.0).sin() * 2.0 + q.z * 90.0).sin()) } else { color }
            };
            let (x, y, z) = (turn * Vec3::X * half.x * 2.0, turn * Vec3::Y * half.y * 2.0, turn * Vec3::Z * half.z * 2.0);
            let (lo, hi) = (at - (x + y + z) * 0.5, at + (x + y + z) * 0.5);
            for (corner, a, b) in [(lo + z, x, y), (hi - y, -z, y), (hi - y - z, -x, y), (lo, z, y), (lo + y + z, x, -z), (lo, x, z)] {
                m.flat(corner, a, b, &|p| Some(paint(p)));
            }
        }
        Form::Hull(_) => {}
    }
}

fn on_ring(radius: f32, a: f32) -> Vec3 {
    Vec3::new(a.cos() * radius, radius + a.sin() * radius, 0.0)
}

/// Stands upright on the floor.
fn torus(radius: f32, thickness: f32, u: f32, v: f32) -> Vec3 {
    let (a, b) = (u * TAU, v * TAU);
    let out = Vec3::new(a.cos(), a.sin(), 0.0);
    Vec3::Y * (radius + thickness) + out * (radius + thickness * b.cos()) + Vec3::Z * thickness * b.sin()
}

/// Slow, repeatable unevenness in about -1..1.
fn mottle(p: Vec3) -> f32 {
    ((p.x * 3.1 + p.y * 1.3).sin() + (p.y * 4.7 - p.z * 2.9).sin() + (p.z * 5.3 + p.x * 2.2 + 1.0).sin()) / 3.0
}

fn plaster(p: Vec3) -> Vec3 {
    Vec3::splat(0.5 + 0.06 * mottle(p) + 0.03 * mottle(p * 5.0))
}

/// Coursed stone, with darker joints. `along` runs with the wall.
fn masonry(along: f32, y: f32) -> Vec3 {
    let (h, w) = (0.32, 0.62);
    let row = (y / h).floor();
    let x = along / w + if row.rem_euclid(2.0) < 1.0 { 0.0 } else { 0.5 };
    let edge = ((y / h).fract().min(1.0 - (y / h).fract()) * h).min((x - x.floor()).min(1.0 - (x - x.floor())) * w);
    let own = ((row * 12.9 + x.floor() * 78.2).sin() * 437.5).fract().abs();
    STONE * if edge < 0.012 { 0.55 } else { 0.85 + 0.25 * own }
}

fn grain(p: Vec3) -> Vec3 {
    WOOD * (1.0 + 0.1 * (p.y * 9.0 + (p.x * 60.0 + p.z * 50.0).sin() * 0.6).sin() * (p.x * 140.0 + p.z * 90.0).sin())
}

fn stairs(m: &mut Maker, steps: u32, width: f32, rise: f32, run: f32) {
    let (x, half) = (Vec3::X * width, width * 0.5);
    let paint = |p: Vec3| Some(STONE * (0.95 + 0.08 * mottle(p * 2.0)));
    for i in 0..steps {
        let (y, z) = (i as f32 * rise, -(i as f32) * run);
        m.flat(Vec3::new(-half, y, z), x, Vec3::Y * rise, &paint);
        m.flat(Vec3::new(-half, y + rise, z), x, -Vec3::Z * run, &paint);
        // Closed sides, down to the floor.
        let up = Vec3::Y * (y + rise);
        m.flat(Vec3::new(half, 0.0, z), -Vec3::Z * run, up, &paint);
        m.flat(Vec3::new(-half, 0.0, z - run), Vec3::Z * run, up, &paint);
    }
    m.flat(Vec3::new(half, 0.0, -run * steps as f32), -x, Vec3::Y * rise * steps as f32, &paint);
}

fn spiral(m: &mut Maker, steps: u32, radius: f32, rise: f32, turn: f32) {
    let top = steps as f32 * rise;
    let at = |a: f32, r: f32, y: f32| Vec3::new(a.sin() * r, y, a.cos() * r);
    let iron = Vec3::splat(0.12);
    m.tube(Vec3::ZERO, Vec3::Y * (top + 0.95), 0.05, iron);
    let wide = turn.abs().max(0.12) * 1.15;
    for i in 0..steps {
        let (a, y) = (i as f32 * turn, (i + 1) as f32 * rise);
        let thick = 0.045;
        m.fine(6, 6, &|u, v| at(a + (u - 0.5) * wide, 0.05 + v * (radius - 0.05), y), &|p, n| Some(grain(p * if n.y > 0.0 { 1.0 } else { 1.1 }) * 1.6));
        m.fine(6, 6, &|u, v| at(a - (u - 0.5) * wide, 0.05 + v * (radius - 0.05), y - thick), &|p, _| Some(grain(p) * 1.6));
        m.fine(6, 2, &|u, v| at(a + (u - 0.5) * wide, radius, y - thick + v * thick), &|p, _| Some(grain(p) * 1.6));
        for (edge, way) in [(0.5, -1.0f32), (-0.5, 1.0)] {
            m.fine(6, 2, &|u, v| {
                let r = if way > 0.0 { u } else { 1.0 - u };
                at(a + edge * wide, 0.05 + r * (radius - 0.05), y - thick + v * thick)
            }, &|p, _| Some(grain(p) * 1.6));
        }
        m.tube(at(a, radius - 0.03, y), at(a, radius - 0.03, y + 0.9), 0.009, iron);
    }
    let long = steps as f32 - 1.0;
    m.fine((steps as usize * 3).max(8), 8, &|u, v| {
        let (a, y) = (u * long * turn, (1.0 + u * long) * rise + 0.9);
        at(a, radius - 0.03 + 0.022 * (v * TAU).cos(), y + 0.022 * (v * TAU).sin())
    }, &|p, _| Some(grain(p) * 1.3));
}

/// Where each pipe of a row stands, how long it is and its radius.
fn rank(count: u32, height: f32, gap: f32) -> Vec<(f32, f32, f32)> {
    let mut out = Vec::new();
    let mut x = 0.0;
    for i in 0..count {
        let long = height * 2f32.powf(-(i as f32) / 12.0);
        // Short pipes are wider for their length, as organ builders make them.
        let r = height * 0.035 * (long / height).powf(0.75);
        x += r * (1.0 + gap);
        out.push((x, long, r));
        x += r * (1.0 + gap);
    }
    out.iter_mut().for_each(|p| p.0 -= x * 0.5);
    out
}

fn metal_pipe(m: &mut Maker, at: Vec3, tall: f32, r: f32, foot: f32) {
    m.lathe(at, &|v| (v * foot, r * (0.22 + 0.78 * v)), 5, &|_| TIN * 0.95);
    m.lathe(at + Vec3::Y * foot, &|v| (v * (tall - foot), r), 12, &|p| {
        let (dx, dy) = ((p.x - at.x) / r, p.y - at.y - foot);
        let faces = p.z > at.z;
        if faces && dx.abs() < 0.62 && dy < r * 0.45 {
            Vec3::splat(0.015)
        } else if faces && dx.abs() < 0.7 && dy < r * (0.45 + 2.0 * (1.0 - (dx / 0.7).powi(2)).max(0.0).sqrt()) {
            TIN * 1.15
        } else {
            TIN
        }
    });
    hollow(m, at + Vec3::Y * (tall - r * 0.4), r);
}

/// The dark inside of a pipe, seen over the rim.
fn hollow(m: &mut Maker, at: Vec3, r: f32) {
    m.fine(8, 3, &|u, v| at + Vec3::new((u * TAU).sin() * r * v, 0.0, (u * TAU).cos() * r * v), &|_, _| Some(Vec3::splat(0.03)));
}

/// Square and stopped: a foot, a body of boards, and a stopper with a handle.
fn wood_pipe(m: &mut Maker, at: Vec3, tall: f32, r: f32) {
    let (w, d) = (r * 0.85, r * 1.1);
    let (foot, cap) = (tall * 0.12, r * 0.45);
    let top = tall - cap * 2.3;
    let mut part = |from: f32, to: f32, w: f32, d: f32, paint: Paint| m.block(at + Vec3::Y * (from + to) * 0.5, Vec3::new(w, (to - from) * 0.5, d), paint);
    let board = |p: Vec3| grain(p) * 2.0;
    part(0.0, foot, w * 0.5, d * 0.5, &|p| grain(p) * 1.4);
    part(foot, top, w, d, &|p| {
        let y = p.y - at.y - foot;
        let mouth = p.z > at.z + d * 0.99 && (p.x - at.x).abs() < w * 0.75;
        if mouth && (w * 0.25..w * 0.8).contains(&y) {
            Vec3::splat(0.015)
        } else if mouth && (w * 0.8..w * 1.7).contains(&y) {
            // The lip is cut at a slant.
            board(p) * 1.35
        } else {
            board(p)
        }
    });
    part(top, top + cap, w * 1.12, d * 1.12, &|p| grain(p) * 1.4);
    part(top + cap, tall, w * 0.3, d * 0.2, &|p| grain(p) * 1.4);
}

/// A boot that holds the reed, and a funnel that widens to the top.
fn reed_pipe(m: &mut Maker, at: Vec3, tall: f32, r: f32) {
    let (tip, boot) = (tall * 0.04, tall * 0.2);
    m.lathe(at, &|v| (v * tip, r * (0.2 + 0.55 * v)), 3, &|_| TIN * 0.9);
    m.lathe(at + Vec3::Y * tip, &|v| (v * (boot - tip), r * 0.75), 6, &|_| TIN * 0.9);
    m.lathe(at + Vec3::Y * boot, &|v| (0.0, r * (0.75 - 0.59 * v)), 3, &|_| TIN * 0.9);
    m.lathe(at + Vec3::Y * boot, &|v| (v * (tall - boot), r * (0.16 + 0.99 * v)), 14, &|_| TIN);
    hollow(m, at + Vec3::Y * (tall - r * 0.6), r * 1.08);
}

/// Glass, closed at the top, with eight collars that glow: the wider, the
/// stronger that harmonic.
fn voice_pipe(m: &mut Maker, at: Vec3, tall: f32, r: f32) {
    m.alpha = 0.16;
    m.lathe(at, &|v| (v * tall, r), 10, &|_| Vec3::splat(0.85));
    m.lathe(at + Vec3::Y * tall, &|v| (r * 0.5 * (v * PI * 0.5).sin(), r * (v * PI * 0.5).cos()), 4, &|_| Vec3::splat(0.85));
    (m.alpha, m.glows) = (1.0, true);
    for j in 0..8 {
        let own = ((at.x * 37.0 + j as f32 * 2.4).sin() * 0.5 + 0.5) * 0.5 + 0.5;
        let strong = own / (1.0 + 0.4 * j as f32);
        let color = Vec3::splat(0.15 + 0.85 * strong);
        let foot = at + Vec3::Y * tall * (0.1 + 0.105 * j as f32);
        let (high, wide) = (tall * 0.04, r * (1.15 + 1.2 * strong));
        m.lathe(foot, &|v| (v * high, wide), 2, &|_| color);
        m.lathe(foot + Vec3::Y * high, &|v| (0.0, wide + (r - wide) * v), 2, &|_| color);
        m.lathe(foot, &|v| (0.0, r + (wide - r) * v), 2, &|_| color);
    }
    m.glows = false;
}

/// Front pipes with feet and mouths, set in a wooden case with towers, and a
/// console with two manuals.
fn organ(m: &mut Maker, pipes: u32, towers: u32, width: f32, height: f32) {
    let base = (height * 0.36).min(2.4);
    let deep = (width * 0.3).clamp(0.5, 1.8);
    let front = 0.0;
    let wood = |p: Vec3| {
        // Framed panels.
        let (x, y) = ((p.x / 0.55 + 0.5).rem_euclid(1.0), (p.y / 0.7).rem_euclid(1.0));
        let rail = x.min(1.0 - x) * 0.55;
        let stile = y.min(1.0 - y) * 0.7;
        let line = (rail.min(stile) - 0.07).abs();
        grain(p) * if line < 0.012 { 0.45 } else { 1.0 }
    };
    m.block(Vec3::new(0.0, base * 0.5, front - deep * 0.5), Vec3::new(width, base, deep) * 0.5, &wood);
    m.block(Vec3::new(0.0, base + 0.04, front - deep * 0.5 + 0.03), Vec3::new(width * 0.5 + 0.06, 0.05, deep * 0.5 + 0.06), &grain);
    // Back of the case, so that nothing shines through between the pipes.
    let crown = |x: f32| {
        let t = ((x / width + 0.5).clamp(0.0, 0.9999) * towers as f32).fract();
        let middle = 1.0 - (x / width * 2.0).abs();
        // Pipes rise to the middle of every tower, and the middle tower is the tallest.
        let tower = (1.0 - (t * 2.0 - 1.0).abs()).powf(0.7);
        (height - base - 0.25) * (0.52 + 0.3 * tower + 0.18 * if towers == 1 { tower } else { middle })
    };
    m.flat(Vec3::new(-width * 0.5, base, front - deep * 0.8), Vec3::X * width, Vec3::Y * (height - base), &|p| {
        (p.y < base + crown(p.x) + 0.1).then(|| grain(p) * 0.35)
    });

    let post = (width * 0.022).clamp(0.03, 0.12);
    for i in 0..=towers {
        let x = (i as f32 / towers as f32 - 0.5) * (width - post * 2.0);
        let near = x.clamp(-width * 0.49, width * 0.49);
        let h = crown(near + 0.01 * width).max(crown(near - 0.01 * width)) + 0.22;
        m.block(Vec3::new(x, base + h * 0.5, front - 0.04), Vec3::new(post, h * 0.5, post * 1.2), &grain);
        m.lathe(Vec3::new(x, base + h, front - 0.04), &|v| (v * post * 4.0, post * 1.1 * (v * PI).sin().max(0.0).powf(0.6) * (1.0 - 0.4 * v)), 8, &|_| BRASS);
    }

    let pitch = (width - post * 4.0) / pipes as f32;
    for i in 0..pipes {
        let x = (i as f32 + 0.5 - pipes as f32 * 0.5) * pitch;
        let tall = crown(x);
        let r = pitch * 0.44 * (0.72 + 0.28 * tall / (height - base));
        let foot = (tall * 0.16).max(r * 2.5);
        // Pipes stand proud of the case in the middle of a tower.
        let t = ((x / width + 0.5) * towers as f32).fract();
        let at = Vec3::new(x, base + 0.09, front - 0.04 + 0.5 * r + (0.12 * width / towers as f32).min(0.3) * (t * PI).sin());
        metal_pipe(m, at, tall, r, foot);
        if i % 2 == 0 {
            // A second rank behind, wooden and shorter.
            let h = tall * 0.8;
            m.lathe(Vec3::new(x + pitch * 0.5, base + 0.09, front - deep * 0.45), &|v| (v * h, r * 0.9), 6, &|p| grain(p) * 1.5);
        }
    }

    // Console, manuals, stop knobs, pedals and a bench.
    let (half, desk) = ((width * 0.2).clamp(0.42, 0.72), 0.78);
    let reach = front + 0.34;
    m.block(Vec3::new(0.0, desk * 0.5, front + 0.1), Vec3::new(half, desk * 0.5, 0.1), &wood);
    for (row, side) in [(0.0, -1.0f32), (0.0, 1.0)] {
        m.block(Vec3::new(side * (half - 0.025), desk * 0.5 + 0.12 + row, front + 0.2), Vec3::new(0.03, desk * 0.5 + 0.12, 0.2), &grain);
    }
    for manual in 0..2 {
        let lift = desk + manual as f32 * 0.075;
        let z = reach - manual as f32 * 0.13;
        let keys = 52.0;
        m.flat(Vec3::new(-half + 0.06, lift, z), Vec3::X * (half - 0.06) * 2.0, -Vec3::Z * 0.13, &|p| {
            let k = (p.x + half - 0.06) / (half * 2.0 - 0.12) * keys;
            let sharp = [true, true, false, true, true, true, false][(k + 0.5) as usize % 7] && (k + 0.5).fract().min(1.0 - (k + 0.5).fract()) < 0.27;
            Some(Vec3::splat(if (sharp && p.z < z - 0.045) || k.fract().min(1.0 - k.fract()) < 0.05 { 0.03 } else { 0.75 }))
        });
        m.block(Vec3::new(0.0, lift - 0.03, z - 0.065), Vec3::new(half - 0.05, 0.028, 0.065), &grain);
        for side in [-1.0f32, 1.0] {
            for k in 0..5 {
                let at = Vec3::new(side * (half - 0.09), desk + 0.2 + 0.05 * k as f32, front + 0.2 + 0.05 * manual as f32);
                m.fine(6, 4, &|u, v| at + Vec3::new((u * TAU).sin() * (v * PI).sin(), -(v * PI).cos(), (u * TAU).cos() * (v * PI).sin()) * 0.013, &|_, _| Some(Vec3::splat(0.75)));
            }
        }
    }
    // Music desk.
    m.flat(Vec3::new(-half * 0.6, desk + 0.2, front + 0.215), Vec3::X * half * 1.2, Vec3::new(0.0, 0.32, -0.06), &|p| Some(grain(p) * 1.4));
    for k in 0..25 {
        m.block(Vec3::new((k as f32 - 12.0) * half * 0.072, 0.05, front + 0.5), Vec3::new(half * 0.02, 0.012, 0.25), &|p| grain(p) * 1.5);
    }
    m.block(Vec3::new(0.0, 0.5, front + 0.72), Vec3::new(half * 0.9, 0.022, 0.15), &|p| grain(p) * 1.3);
    for side in [-1.0f32, 1.0] {
        m.block(Vec3::new(side * half * 0.82, 0.24, front + 0.72), Vec3::new(0.022, 0.24, 0.13), &grain);
    }
}

/// They look towards -Z, where the altar is.
fn pews(m: &mut Maker, rows: u32, length: f32, spacing: f32) {
    for i in 0..rows {
        let z = -(i as f32) * spacing;
        let half = length * 0.5;
        m.block(Vec3::new(0.0, 0.44, z - 0.2), Vec3::new(half, 0.018, 0.2), &grain);
        m.fine(8, 6, &|u, v| Vec3::new((u - 0.5) * length, 0.44 + v * 0.48, z + 0.02 + v * 0.07), &|p, _| Some(grain(p)));
        m.fine(8, 6, &|u, v| Vec3::new((0.5 - u) * length, 0.44 + v * 0.48, z - 0.005 + v * 0.07), &|p, _| Some(grain(p)));
        m.block(Vec3::new(0.0, 0.93, z + 0.08), Vec3::new(half, 0.02, 0.045), &grain);
        // A shelf for books, and a kneeler.
        m.block(Vec3::new(0.0, 0.72, z + 0.13), Vec3::new(half, 0.01, 0.06), &grain);
        m.block(Vec3::new(0.0, 0.16, z + 0.2), Vec3::new(half * 0.96, 0.025, 0.07), &grain);
        for side in [-1.0f32, 1.0] {
            // Ends with a rounded shoulder and a carved trefoil.
            for face in [-1.0f32, 1.0] {
                let x = side * half + face * 0.022;
                let outline = |z0: f32, y: f32| y < 0.62 || (z0 > 0.27 && (y < 0.9 || (z0 - 0.4).powi(2) + (y - 0.92).powi(2) < 0.13f32.powi(2)));
                m.flat(Vec3::new(x, 0.0, if face > 0.0 { z + 0.13 } else { z - 0.42 }), Vec3::Z * -face * 0.55, Vec3::Y * 1.05, &|p| {
                    let (a, y) = (p.z - z + 0.42, p.y);
                    let carved = (0..3).any(|k| {
                        let t = PI * 0.5 + k as f32 * TAU / 3.0;
                        ((a - 0.4 - t.cos() * 0.035).powi(2) + (y - 0.92 - t.sin() * 0.035).powi(2)).sqrt() < 0.034
                    });
                    outline(a, y).then(|| grain(p) * if carved { 0.35 } else { 1.0 })
                });
            }
            m.block(Vec3::new(side * half, 0.62, z - 0.29), Vec3::new(0.026, 0.012, 0.135), &grain);
        }
    }
}

/// Inside a pointed opening of the given width, standing on y = 0? Its sides
/// are straight up to `spring` and then lean together on circles as wide as
/// the opening.
fn pointed(x: f32, y: f32, width: f32, spring: f32) -> bool {
    y >= 0.0 && x.abs() < width * 0.5 && (y < spring || (x.abs() + width * 0.5).powi(2) + (y - spring).powi(2) < width * width)
}

/// Follows the edge of that opening, from the right foot over the tip to the left.
fn pointed_edge(u: f32, width: f32, spring: f32) -> (f32, f32) {
    let arc = width * PI / 3.0;
    let half = spring + arc;
    let s = u * half * 2.0;
    let (side, s) = if s < half { (1.0, s) } else { (-1.0, half * 2.0 - s) };
    if s < spring {
        (side * width * 0.5, s)
    } else {
        let a = (s - spring) / width;
        (side * (width * a.cos() - width * 0.5), spring + width * a.sin())
    }
}

/// How high the sides are when the tip of an opening is at `height`.
fn springing(width: f32, height: f32) -> f32 {
    (height - width * 0.866).max(0.0)
}

/// A wall of pointed arches on round piers. Runs from `foot` along `way`,
/// `out` is across it.
#[allow(clippy::too_many_arguments)]
fn arcade(m: &mut Maker, foot: Vec3, way: Vec3, out: Vec3, arches: u32, width: f32, height: f32, thickness: f32, opening: f32) {
    let clear = width * 0.8;
    let tip = height * opening;
    let spring = springing(clear, tip);
    for i in 0..arches {
        let middle = foot + way * (i as f32 + 0.5) * width;
        for side in [1.0f32, -1.0] {
            // Way the sheet is laid decides which way it faces.
            let flip = if way.cross(Vec3::Y).dot(out) * side > 0.0 { 1.0 } else { -1.0 };
            m.fine(12, 16, &|u, v| middle + way * (u - 0.5) * width * flip + Vec3::Y * v * height + out * side * thickness * 0.5, &|p, _| {
                let (x, y) = ((p - middle).dot(way), p.y - foot.y);
                if pointed(x, y, clear, spring) {
                    return None;
                }
                // A moulding around the opening.
                let rim = pointed(x, y, clear * 1.12, spring) && y > spring;
                Some(if rim { STONE * if pointed(x, y, clear * 1.05, spring) { 1.15 } else { 0.6 } } else { masonry((p - foot).dot(way), y) })
            });
        }
        let turn = if way.cross(Vec3::Y).dot(out) > 0.0 { 1.0 } else { -1.0 };
        m.fine(24, 4, &|u, v| {
            let (x, y) = pointed_edge(u, clear, spring);
            middle + way * x + Vec3::Y * y + out * (v - 0.5) * thickness * turn
        }, &|p, _| Some(masonry((p - foot).dot(out), p.y)));
    }
    // Half-round shafts on the piers, up to where the arches begin.
    for i in 0..=arches {
        for side in [1.0f32, -1.0] {
            let at = foot + way * i as f32 * width + out * side * thickness * 0.5;
            let r = width * 0.045;
            m.lathe(at, &|v| (v * spring.max(height * 0.3), r * if v < 0.04 || v > 0.96 { 1.6 } else { 1.0 }), 24, &|_| STONE);
        }
    }
    // Ends and top.
    let long = way * arches as f32 * width;
    let turn = if way.cross(Vec3::Y).dot(out) > 0.0 { 1.0 } else { -1.0 };
    let across = out * thickness;
    let start = foot - across * 0.5;
    let stone = |p: Vec3| Some(masonry(p.dot(out), p.y));
    if turn > 0.0 {
        m.flat(start, across, Vec3::Y * height, &stone);
        m.flat(start + long + across, -across, Vec3::Y * height, &stone);
        m.flat(start + Vec3::Y * height + across, long, -across, &stone);
    } else {
        m.flat(start + across, -across, Vec3::Y * height, &stone);
        m.flat(start + long, across, Vec3::Y * height, &stone);
        m.flat(start + Vec3::Y * height, long, across, &stone);
    }
}

/// Two arcades and a ribbed pointed vault. Open towards +Z, closed at the far end.
fn nave(m: &mut Maker, bays: u32, width: f32, height: f32, bay: f32) {
    let long = bays as f32 * bay;
    let (near, far) = (long * 0.5, -long * 0.5);
    let wall = springing(width, height).max(height * 0.45);
    let rise = height - wall;
    let thick = 0.35;
    for side in [-1.0f32, 1.0] {
        arcade(m, Vec3::new(side * (width + thick) * 0.5, 0.0, far), Vec3::Z, Vec3::X, bays, bay, wall, thick, 0.8);
    }
    // Height of the vault above its springing, at x across it.
    let curve = move |x: f32| ((width * width - (x.abs() + width * 0.5).powi(2)).max(0.0)).sqrt() / (width * 0.866) * rise;
    // Even steps along the arch. It rises steeply from the walls, where even
    // steps across would leave gaps.
    let across = move |u: f32| {
        let a = (1.0 - (2.0 * u - 1.0).abs()) * PI / 3.0;
        (u - 0.5).signum() * width * (a.cos() - 0.5)
    };
    // Seen from inside, so it faces down.
    m.fine(24, 8 * bays as usize, &|u, v| {
        let x = across(u);
        Vec3::new(x, wall + curve(x), far + v * long)
    }, &|p, _| Some(masonry(p.z, p.y - p.x.abs()) * 1.1));
    let rib = |m: &mut Maker, path: &(dyn Fn(f32) -> Vec3 + Sync)| {
        m.fine(24, 6, &|u, v| {
            let p = path(u);
            let d = (path(u + 0.01) - path(u - 0.01)).normalize_or(Vec3::X);
            let a = d.cross(Vec3::Y).normalize_or(Vec3::Z);
            let b = a.cross(d);
            p + (a * (v * TAU).cos() + b * (v * TAU).sin()) * width * 0.016
        }, &|_, _| Some(STONE * 1.2));
    };
    let over = move |x: f32, z: f32| Vec3::new(x, wall + curve(x) - width * 0.01, z);
    for i in 0..=bays {
        rib(m, &|u| over(across(u), far + i as f32 * bay));
    }
    for i in 0..bays {
        let z = far + (i as f32 + 0.5) * bay;
        for turn in [-1.0f32, 1.0] {
            rib(m, &|u| over(across(u), z + turn * across(u) / width * bay));
        }
    }
    rib(m, &|u| over(0.0, far + u * long));
    m.flat(Vec3::new(-width * 0.5, 0.0, far), Vec3::X * width, Vec3::Y * height, &|p| (p.y < wall + curve(p.x)).then(|| masonry(p.x, p.y)));
    m.flat(Vec3::new(-width * 0.5, 0.0, near), Vec3::X * width, -Vec3::Z * long, &|p| {
        // Worn flagstones.
        let (x, z) = ((p.x / 0.6).rem_euclid(1.0), (p.z / 0.6).rem_euclid(1.0));
        let joint = x.min(1.0 - x).min(z).min(1.0 - z) < 0.02;
        Some(STONE * if joint { 0.35 } else { 0.62 + 0.1 * mottle((p / 0.6).floor() * 7.0) })
    });
}

fn window(m: &mut Maker, width: f32, height: f32, panes: u32) {
    let spring = springing(width, height);
    let pane = width / panes as f32;
    let lead = (pane * 0.05).max(0.004);
    const GLASS: [Vec3; 6] = [
        Vec3::new(0.75, 0.06, 0.05),
        Vec3::new(0.05, 0.12, 0.75),
        Vec3::new(0.95, 0.62, 0.12),
        Vec3::new(0.06, 0.45, 0.16),
        Vec3::new(0.35, 0.08, 0.5),
        Vec3::new(0.85, 0.85, 0.75),
    ];
    let hash = |a: f32, b: f32| ((a * 127.1 + b * 311.7).sin() * 43758.547).fract().abs();
    let rose = Vec3::new(0.0, (spring + width * 0.22).min(height - width * 0.4), 0.0);
    let ring = width * 0.27;
    let glass = |p: Vec3| -> Option<Vec3> {
        let d = p - rose;
        let r = d.length();
        if r < ring {
            // A rose with eight petals.
            let a = d.y.atan2(d.x) / TAU * 8.0;
            let to_edge = (a - a.round()).abs() * TAU / 8.0 * r;
            let band = (r / ring * 3.0).floor();
            let on_band = ((r / ring * 3.0) - (r / ring * 3.0).round()).abs() * ring / 3.0;
            if ring - r < lead * 2.0 || on_band < lead || (band > 0.0 && to_edge < lead) {
                return None;
            }
            return Some(GLASS[(band as usize * 2 + a.round().rem_euclid(2.0) as usize) % 6]);
        }
        if r < ring + lead * 2.0 {
            return None;
        }
        // Lozenges elsewhere, with a plain border.
        if !pointed(p.x, p.y, width - pane * 0.9, spring) || p.y < pane * 0.45 {
            let k = (p.y / pane * 1.5).floor();
            let line = ((p.y / pane * 1.5).fract() * pane / 1.5) < lead;
            return (!line && (pointed(p.x, p.y, width - pane * 0.9 + lead * 2.0, spring) == pointed(p.x, p.y, width - pane * 0.9, spring))).then(|| GLASS[if k.rem_euclid(2.0) < 1.0 { 0 } else { 2 }]);
        }
        let (a, b) = (p.x / pane + p.y / pane * 0.6, p.x / pane - p.y / pane * 0.6);
        if (a - a.round()).abs().min((b - b.round()).abs()) * pane * 0.75 < lead {
            return None;
        }
        Some(GLASS[(hash(a.floor(), b.floor()) * 6.0) as usize % 6] * (0.55 + 0.45 * hash(b.floor(), a.floor() + 3.0)))
    };
    // Finer than the frame: the picture is in the glass.
    let area = width * height;
    m.area += area * 3.0;
    if m.sheets.is_some() {
        let (corner, x, y) = (Vec3::X * width * -0.5, Vec3::X * width, Vec3::Y * height);
        let inside = |p: Vec3| pointed(p.x, p.y, width, spring);
        m.glows = true;
        m.flat(corner, x, y, &|p| glass(p).filter(|_| inside(p)));
        m.glows = false;
        m.flat(corner, x, y, &|p| (inside(p) && glass(p).is_none()).then_some(Vec3::splat(0.03)));
    } else if m.step > 0.0 {
        let step = m.step * 0.55;
        for i in 0..(area / (step * step) * COVER) as u32 {
            let p = Vec3::new(((i as f32 * 0.754_877_7).fract() - 0.5) * width, (i as f32 * 0.569_840_3).fract() * height, 0.0);
            if !pointed(p.x, p.y, width, spring) {
                continue;
            }
            match glass(p) {
                Some(color) => m.out.push(Splat { color, shade: GLOWS, ..disc(p, Vec3::Z, step * 0.7, Vec3::ONE, 1.0) }),
                None => m.out.push(disc(p, Vec3::Z, step * 0.8, Vec3::splat(0.03), 0.4)),
            }
        }
    }
    // Stone around it.
    let rim = (width * 0.07).max(0.04);
    m.fine(48, 8, &|u, v| {
        let (x, y) = pointed_edge(u, width + rim, spring);
        // Square in section would look cut out; a round moulding catches light.
        let a = v * TAU;
        let out = Vec3::new(x, (y - spring).max(0.0), 0.0).normalize_or(Vec3::Y);
        Vec3::new(x, y, 0.0) + out * a.cos() * rim * 0.6 - Vec3::Z * a.sin() * rim * 0.9
    }, &|_, _| Some(STONE));
    m.block(Vec3::new(0.0, -rim * 0.4, 0.02), Vec3::new(width * 0.5 + rim * 1.4, rim * 0.5, rim * 1.2), &|_| STONE);
}

fn flames(width: f32, candles: u32) -> impl Iterator<Item = Vec3> {
    (0..candles).map(move |i| {
        // Half on either side of the cross, taller towards the middle.
        let left = i < candles / 2 + candles % 2;
        let of = if left { candles / 2 + candles % 2 } else { candles / 2 };
        let k = if left { i } else { i - candles / 2 - candles % 2 };
        let out = 0.22 + (k as f32 + 0.5) / of as f32 * (width * 0.46 - 0.22);
        Vec3::new(if left { -out } else { out }, 1.36 - 0.12 * k as f32 / of as f32, -0.12)
    })
}

fn altar(m: &mut Maker, width: f32, candles: u32) {
    let (top, deep) = (0.98, 0.7);
    m.block(Vec3::new(0.0, 0.06, 0.05), Vec3::new(width * 0.5 + 0.3, 0.06, deep * 0.5 + 0.35), &|p| masonry(p.x, p.z) * 0.9);
    m.block(Vec3::new(0.0, 0.52, 0.0), Vec3::new(width * 0.46, 0.4, deep * 0.44), &|p| {
        // Pointed blind arches along the front.
        let bay = width * 0.92 / (width / 0.36).round().max(1.0);
        let x = (p.x + width * 0.46).rem_euclid(bay) - bay * 0.5;
        STONE * if pointed(x, p.y - 0.2, bay * 0.7, 0.35) { 0.55 } else { 1.0 }
    });
    m.block(Vec3::new(0.0, top - 0.03, 0.0), Vec3::new(width * 0.5, 0.035, deep * 0.5), &|_| STONE);
    // A cloth that hangs over the front and sides.
    let (half, over) = (width * 0.5 + 0.012, 0.012);
    m.flat(Vec3::new(-half, top + over, deep * 0.5 + 0.01), Vec3::X * half * 2.0, -Vec3::Z * (deep + 0.02), &|_| Some(CLOTH));
    let lace = |x: f32| 0.24 + 0.025 * (x * 42.0).sin().abs();
    m.fine(32, 4, &|u, v| {
        let x = (u - 0.5) * half * 2.0;
        Vec3::new(x, top + over - (1.0 - v) * lace(x), deep * 0.5 + 0.012 + (1.0 - v) * 0.012 * (1.0 + (x * 18.0).sin()))
    }, &|_, _| Some(CLOTH));
    for side in [-1.0f32, 1.0] {
        m.fine(12, 4, &|u, v| {
            let z = -side * (u - 0.5) * deep;
            Vec3::new(side * (half + (1.0 - v) * 0.012 * (1.0 + (z * 20.0).sin())), top + over - (1.0 - v) * (lace(z) + 0.15), z)
        }, &|_, _| Some(CLOTH));
    }
    let cross = Vec3::new(0.0, top, -0.16);
    m.lathe(cross, &|v| (v * 0.09, 0.09 * (1.0 - v * 0.75)), 6, &|_| BRASS);
    m.block(cross + Vec3::Y * 0.36, Vec3::new(0.016, 0.29, 0.012), &|_| BRASS);
    m.block(cross + Vec3::Y * 0.47, Vec3::new(0.14, 0.016, 0.012), &|_| BRASS);
    for tip in flames(width, candles) {
        let foot = Vec3::new(tip.x, top + 0.012, tip.z);
        let candle = tip.y - 0.027 - foot.y;
        m.lathe(foot, &|v| (v * 0.1, 0.05 * (1.0 - v).powi(2) + 0.012 + 0.02 * smooth((v - 0.85) / 0.15)), 10, &|_| BRASS);
        m.lathe(foot + Vec3::Y * 0.1, &|v| (v * (candle - 0.1), 0.0125), 6, &|_| WAX);
        m.flame(tip);
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Hangs from its yoke, with the rim at the origin.
fn bell(m: &mut Maker, height: f32) {
    let r = height * 0.52;
    let bronze = Vec3::new(0.34, 0.24, 0.12);
    let body = move |v: f32| (v * height * 0.86, r * (0.5 + 0.5 * (1.0 - v).powf(2.6) + if v > 0.93 { -0.5 * ((v - 0.93) / 0.07).powi(2) } else { 0.0 }));
    m.lathe(Vec3::ZERO, &body, 28, &|p| {
        let y = p.y / height;
        bronze * if [0.06, 0.1, 0.62, 0.66].iter().any(|b| (y - b).abs() < 0.007) { 2.0 } else { 1.0 + 0.1 * mottle(p * 6.0) }
    });
    // Inside.
    m.fine(12, 12, &|u, v| {
        let (y, w) = body(v * 0.92);
        Vec3::new(-(u * TAU).sin() * w * 0.93, y, (u * TAU).cos() * w * 0.93)
    }, &|_, _| Some(bronze * 0.5));
    m.tube(Vec3::Y * height * 0.75, Vec3::Y * height * 0.02, height * 0.02, Vec3::splat(0.1));
    m.fine(10, 8, &|u, v| Vec3::new((u * TAU).sin() * (v * PI).sin(), -(v * PI).cos(), (u * TAU).cos() * (v * PI).sin()) * height * 0.06, &|_, _| Some(Vec3::splat(0.12)));
    m.block(Vec3::Y * height * 0.95, Vec3::new(height * 0.6, height * 0.07, height * 0.08), &grain);
    m.block(Vec3::Y * height * 0.87, Vec3::new(height * 0.08, height * 0.04, height * 0.05), &|_| bronze);
}

fn column(m: &mut Maker, foot: Vec3, height: f32, r: f32) {
    let (base, cap) = ((r * 1.1).min(height * 0.15), (r * 1.4).min(height * 0.2));
    let plinth = base * 0.4;
    m.block(foot + Vec3::Y * plinth * 0.5, Vec3::new(r * 1.45, plinth * 0.5, r * 1.45), &|_| STONE);
    m.lathe(foot + Vec3::Y * plinth, &|v| (v * (base - plinth), r * (1.12 + 0.24 * (v * PI).sin())), 10, &|_| STONE);
    let shaft = height - base - cap;
    m.fine(80, 6, &|u, v| {
        // Fluted, and slightly slimmer at the top.
        let w = r * (1.0 - 0.12 * v) * (1.0 - 0.06 * (u * TAU * 10.0).sin().abs());
        foot + Vec3::new((u * TAU).sin() * w, base + v * shaft, (u * TAU).cos() * w)
    }, &|p, _| Some(STONE * (1.0 + 0.06 * mottle(p * 3.0))));
    m.lathe(foot + Vec3::Y * (base + shaft), &|v| (v * cap * 0.7, r * (0.9 + 0.5 * v * v + 0.06 * (v * TAU * 3.0).sin())), 16, &|_| STONE);
    m.block(foot + Vec3::Y * (height - cap * 0.15), Vec3::new(r * 1.5, cap * 0.15, r * 1.5), &|_| STONE);
}

fn floor(m: &mut Maker, width: f32, depth: f32, tile: f32) {
    // Just above any other floor, which would otherwise show through.
    m.fine(16, 16, &|u, v| Vec3::new((u - 0.5) * width, 0.012, (0.5 - v) * depth), &|p, _| {
        let (x, z) = (p.x / tile, p.z / tile);
        let joint = (x - x.round()).abs().min((z - z.round()).abs()) * tile < 0.004;
        let dark = (x.floor() + z.floor()).rem_euclid(2.0) < 1.0;
        let vein = 1.0 + 0.12 * mottle(p * 4.0);
        Some(Vec3::splat(if joint { 0.12 } else if dark { 0.035 } else { 0.68 }) * vein)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every() -> impl Iterator<Item = Shape> {
        CHURCH.iter().chain(SHAPES).copied()
    }

    #[test]
    fn any_size_can_be_made_within_the_budget() {
        for shape in every() {
            // As offered, then with every dial at each end.
            for end in 0..3 {
                let mut s = shape;
                for (_, dial) in s.dials() {
                    match (dial, end) {
                        (Dial::Length(v, r), 1) => *v = *r.start(),
                        (Dial::Length(v, r), 2) => *v = *r.end(),
                        (Dial::Count(v, r), 1) => *v = *r.start(),
                        (Dial::Count(v, r), 2) => *v = *r.end(),
                        _ => {}
                    }
                }
                let cloud = s.cloud();
                let n = cloud.splats.len();
                assert!((10..400_000).contains(&n), "{s:?} has {n} splats");
                assert!(cloud.splats.iter().all(|s| s.position.is_finite() && s.rotation.is_finite() && s.color.is_finite() && s.scale.min_element() > 0.0), "{s:?}");
                // Light comes from something that is seen to glow.
                assert_eq!(s.lamps().is_empty(), !cloud.splats.iter().any(|s| s.shade < 0.0), "{s:?}");
            }
        }
    }

    #[test]
    fn surfaces_face_outwards() {
        for shape in [Shape::Block { width: 1.0, height: 1.0, depth: 1.0 }, Shape::Ring { radius: 0.5, thickness: 0.1 }, Shape::Columns { count: 1, height: 2.0, radius: 0.2, spacing: 1.0 }] {
            let cloud = shape.cloud();
            let (lo, hi) = cloud.bounds();
            let middle = (lo + hi) * 0.5;
            let wrong = cloud
                .splats
                .iter()
                .filter(|s| {
                    let n = s.rotation * Vec3::Z;
                    let from = match shape {
                        Shape::Ring { radius, .. } => {
                            let d = (s.position - middle) * Vec3::new(1.0, 1.0, 0.0);
                            s.position - middle - d.normalize_or(Vec3::X) * radius
                        }
                        Shape::Columns { .. } => (s.position - middle) * if n.y.abs() > 0.5 { Vec3::ZERO } else { Vec3::new(1.0, 0.0, 1.0) },
                        _ => s.position - middle,
                    };
                    n.dot(from) < -1e-3
                })
                .count();
            assert_eq!(wrong, 0, "{shape:?}: {wrong} of {} face inwards", cloud.splats.len());
        }
    }

    #[test]
    fn wild_numbers_from_a_file_are_tamed() {
        let s = Shape::Stairs { steps: u32::MAX, width: f32::NAN, rise: -3.0, run: f32::INFINITY };
        assert!(s.cloud().splats.iter().all(|s| s.position.is_finite()));
    }
}
