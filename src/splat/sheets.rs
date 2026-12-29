//! Turns the curved sheets that shapes are made of into triangles, with what
//! is painted on them baked into one picture.

use super::{mesh::{corner, Mesh, Part}, Splat, GLOWS};
use glam::{Vec2, Vec3};
use image::{Rgba, RgbaImage};

pub type At<'a> = &'a (dyn Fn(f32, f32) -> Vec3 + Sync);
pub type Cover<'a> = &'a (dyn Fn(Vec3, Vec3) -> Option<Vec3> + Sync);

/// Texels around each piece, so that neighbours do not bleed in.
const GUTTER: u32 = 4;
const WIDEST: u32 = 2040;
/// Light that reaches surfaces which face away from the studio lamps.
const EVEN: f32 = 0.07;

struct Tile {
    size: [u32; 2],
    pixels: Vec<Rgba<u8>>,
    corners: std::ops::Range<usize>,
}

pub struct Baker {
    /// Metres on the surface for each texel.
    texel: f32,
    tiles: Vec<Tile>,
    pub corners: Vec<Splat>,
    uv: Vec<Vec2>,
    indices: Vec<u32>,
}

impl Baker {
    /// For surfaces of this many square metres together.
    pub fn new(area: f32) -> Self {
        const TEXELS: f32 = 2.5e6;
        Self { texel: (area / TEXELS).sqrt().max(0.003), tiles: vec![], corners: vec![], uv: vec![], indices: vec![] }
    }

    /// See `Maker::fine`. `across` and `up` say how finely it may be curved.
    pub fn sheet(&mut self, across: usize, up: usize, at: At, paint: Cover, alpha: f32, glows: bool) {
        let flipped = |v: f32, u: f32| at(u, v);
        let (wide, mut nu) = steps(at, across);
        let (high, mut nv) = steps(&flipped, up);
        // A picture on one tall, tapering piece would bend at its diagonal.
        let width_at = |v: f32| length(&|s| at(s, v), across.max(4));
        if nu > 1 && (width_at(0.01) - width_at(0.99)).abs() > wide * 0.02 {
            nv = nv.max(up);
        }
        let height_at = |u: f32| length(&|s| at(u, s), up.max(4));
        if nv > 1 && (height_at(0.01) - height_at(0.99)).abs() > high * 0.02 {
            nu = nu.max(across);
        }

        let (du, dv) = (1.0 / nu as f32, 1.0 / nv as f32);
        // Slightly inside a cell, so that edges between cells stay sharp.
        let facing = |i: usize, j: usize, x: f32, y: f32| {
            let (u, v) = ((i as f32 + x) * du, (j as f32 + y) * dv);
            let (eu, ev) = (du * 0.02, dv * 0.02);
            (at(u + eu, v) - at(u - eu, v)).cross(at(u, v + ev) - at(u, v - ev))
        };
        let middle: Vec<Vec3> = (0..nu * nv).map(|k| facing(k % nu, k / nu, 0.5, 0.5).normalize_or(Vec3::Y)).collect();

        let texels = |length: f32| ((length / self.texel).ceil() as u32 + 1).clamp(2, WIDEST);
        let mut size = [texels(wide), texels(high)];
        let row = |y: usize, out: &mut [Rgba<u8>]| {
            let v = y as f32 / (size[1] - 1) as f32;
            let j = ((v * nv as f32) as usize).min(nv - 1);
            for (x, out) in out.iter_mut().enumerate() {
                let u = x as f32 / (size[0] - 1) as f32;
                let i = ((u * nu as f32) as usize).min(nu - 1);
                *out = match paint(at(u, v), middle[j * nu + i]) {
                    Some(c) => {
                        let c = (c.clamp(Vec3::ZERO, Vec3::ONE).powf(1.0 / 2.2) * 255.0).round();
                        Rgba([c.x as u8, c.y as u8, c.z as u8, 255])
                    }
                    None => Rgba([0; 4]),
                };
            }
        };
        let mut pixels = vec![Rgba([0; 4]); (size[0] * size[1]) as usize];
        let wide_rows = size[0] as usize;
        let threads = if pixels.len() < 50_000 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) };
        let share = (size[1] as usize).div_ceil(threads);
        if threads == 1 {
            pixels.chunks_mut(wide_rows).enumerate().for_each(|(y, out)| row(y, out));
        } else {
            std::thread::scope(|s| {
                for (k, rows) in pixels.chunks_mut(share * wide_rows).enumerate() {
                    let row = &row;
                    s.spawn(move || rows.chunks_mut(wide_rows).enumerate().for_each(|(y, out)| row(k * share + y, out)));
                }
            });
        }
        if pixels.iter().all(|p| *p == pixels[0]) {
            size = [2, 2];
            pixels.truncate(4);
        }

        let first = self.corners.len();
        for j in 0..nv {
            for i in 0..nu {
                let base = self.corners.len() as u32;
                for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                    let (u, v) = ((i as f32 + x) * du, (j as f32 + y) * dv);
                    let normal = facing(i, j, 0.03 + 0.94 * x, 0.03 + 0.94 * y).normalize_or(middle[j * nu + i]);
                    self.corners.push(Splat { alpha, ..corner(at(u, v), normal, Vec3::ONE, if glows { GLOWS } else { EVEN }) });
                    self.uv.push(Vec2::new(u, v));
                }
                self.indices.extend([0, 1, 2, 0, 2, 3].map(|k| base + k));
            }
        }
        self.tiles.push(Tile { size, pixels, corners: first..self.corners.len() });
    }

    /// See `Maker::bend`.
    pub fn bend(&mut self, first: usize, to: impl Fn(Vec3, Vec2) -> (u8, f32)) {
        for (s, &uv) in self.corners[first..].iter_mut().zip(&self.uv[first..]) {
            (s.bone, s.loose) = to(s.position, uv);
        }
    }

    pub fn finish(mut self) -> Mesh {
        // Shelves, tallest pieces first.
        let mut order: Vec<usize> = (0..self.tiles.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(self.tiles[i].size[1]));
        let width = 2048;
        let (mut x, mut y, mut shelf) = (0, 0, 0);
        let mut places = vec![[0u32; 2]; self.tiles.len()];
        for i in order {
            let [w, h] = self.tiles[i].size.map(|s| s + 2 * GUTTER);
            if x + w > width {
                (x, y, shelf) = (0, y + shelf, 0);
            }
            places[i] = [x + GUTTER, y + GUTTER];
            x += w;
            shelf = shelf.max(h);
        }
        let mut picture = RgbaImage::new(width, (y + shelf).max(1));
        let whole = Vec2::new(width as f32, picture.height() as f32);
        for (tile, [left, top]) in self.tiles.iter().zip(places) {
            let [w, h] = tile.size;
            for y in 0..h + 2 * GUTTER {
                for x in 0..w + 2 * GUTTER {
                    let inside = |v: u32, size: u32| v.saturating_sub(GUTTER).min(size - 1);
                    picture.put_pixel(left + x - GUTTER, top + y - GUTTER, tile.pixels[(inside(y, h) * w + inside(x, w)) as usize]);
                }
            }
            for uv in &mut self.uv[tile.corners.clone()] {
                *uv = (Vec2::new(left as f32, top as f32) + 0.5 + *uv * Vec2::new((w - 1) as f32, (h - 1) as f32)) / whole;
            }
        }
        let all = 0..self.indices.len() as u32;
        Mesh {
            corners: super::Cloud { splats: self.corners },
            uv: self.uv,
            indices: self.indices,
            parts: vec![Part { indices: all, color: Some(picture), relief: None, levels: 3 }],
        }
    }
}

fn length(line: &dyn Fn(f32) -> Vec3, n: usize) -> f32 {
    (0..n).map(|i| line(i as f32 / n as f32).distance(line((i + 1) as f32 / n as f32))).sum()
}

/// Length along the first number, and how many straight steps look the same.
fn steps(at: At, given: usize) -> (f32, usize) {
    const LINES: [f32; 3] = [0.07, 0.5, 0.93];
    let long = LINES.map(|v| length(&|u| at(u, v), given.max(4) * 2)).into_iter().fold(0.0, f32::max);
    let slack = (long * 0.0004).max(0.0005);
    let straight = LINES.iter().all(|&v| {
        let (a, b) = (at(0.0, v), at(1.0, v));
        let n = given.max(4) * 2 + 1;
        (1..n).all(|i| at(i as f32 / n as f32, v).distance(a.lerp(b, i as f32 / n as f32)) < slack)
    });
    if straight {
        return (long, 1);
    }
    let mut n = given.max(2);
    while n < given * 8 {
        let d = 1.0 / n as f32;
        let bend = |i: usize, v: f32| {
            let u = i as f32 * d;
            at(u + d * 0.5, v).distance((at(u, v) + at(u + d, v)) * 0.5)
        };
        if (0..n).all(|i| LINES.iter().all(|&v| bend(i, v) < slack)) {
            break;
        }
        n *= 2;
    }
    (long, n)
}
