//! Models made of triangles, drawn beside the splats.
//!
//! Each corner is stored as a flat splat, so that skeletons, wind and flows
//! move meshes with the same code.

use super::{Cloud, Splat, GLOWS};
use glam::{Quat, Vec2, Vec3};
use image::{imageops::FilterType, RgbaImage};
use serde::Deserialize;
use std::{collections::HashMap, io::Read, ops::Range};

pub struct Part {
    pub indices: Range<u32>,
    /// sRGB, with holes in the fourth channel.
    pub color: Option<RgbaImage>,
    /// Normal map, green pointing up.
    pub relief: Option<RgbaImage>,
    /// Smaller copies of the pictures that may be used.
    pub levels: u32,
}

#[derive(Default)]
pub struct Mesh {
    pub corners: Cloud,
    pub uv: Vec<Vec2>,
    pub indices: Vec<u32>,
    pub parts: Vec<Part>,
}

/// What an object looks like: splats, triangles, or a mesh with splats for its flames.
#[derive(Default)]
pub struct Model {
    pub splats: Cloud,
    pub mesh: Option<Mesh>,
}

impl From<Cloud> for Model {
    fn from(splats: Cloud) -> Self {
        Self { splats, mesh: None }
    }
}

impl From<Mesh> for Model {
    fn from(mesh: Mesh) -> Self {
        Self { splats: Cloud::default(), mesh: Some(mesh) }
    }
}

impl Model {
    /// The part that tells its size and carries a skeleton.
    pub fn body(&self) -> &Cloud {
        self.mesh.as_ref().map_or(&self.splats, |m| &m.corners)
    }
}

/// `even` is the part of the room light that comes from all sides, from 0 to
/// 1, or `GLOWS`. A thickness of zero tells the shaders that this is no splat.
pub fn corner(position: Vec3, normal: Vec3, color: Vec3, even: f32) -> Splat {
    let rotation = Quat::from_rotation_arc(Vec3::Z, normal.normalize_or(Vec3::Y));
    Splat { position, rotation, scale: Vec3::new(1.0, 1.0, 0.0), color, shade: even, ..Default::default() }
}

/// A loose triangle: places, normals if known, and places in the picture.
pub struct Triangle {
    pub at: [Vec3; 3],
    pub normal: Option<[Vec3; 3]>,
    pub uv: [Vec2; 3],
    pub color: [Vec3; 3],
}

impl Mesh {
    /// Add a part made of loose triangles, sharing the corners they have in common.
    pub fn push(&mut self, triangles: &[Triangle], even: f32, alpha: f32, color: Option<RgbaImage>, relief: Option<RgbaImage>) {
        let first = self.indices.len() as u32;
        let smooth = if triangles.iter().any(|t| t.normal.is_none()) { smooth_normals(triangles) } else { vec![] };
        let mut known: HashMap<[u32; 11], u32> = HashMap::new();
        for (i, t) in triangles.iter().enumerate() {
            let normals = t.normal.unwrap_or_else(|| smooth[i]);
            for k in 0..3 {
                let (p, n, c, uv) = (t.at[k], normals[k], t.color[k], t.uv[k]);
                let key = [p.x, p.y, p.z, n.x, n.y, n.z, c.x, c.y, c.z, uv.x, uv.y].map(f32::to_bits);
                let next = self.uv.len() as u32;
                let index = *known.entry(key).or_insert(next);
                if index == next {
                    self.corners.splats.push(Splat { alpha, ..corner(p, n, c, even) });
                    self.uv.push(uv);
                }
                self.indices.push(index);
            }
        }
        self.parts.push(Part { indices: first..self.indices.len() as u32, color: color.map(small_enough), relief: relief.map(small_enough), levels: 16 });
    }

    pub fn append(&mut self, other: Mesh) {
        let (corners, indices) = (self.uv.len() as u32, self.indices.len() as u32);
        self.corners.splats.extend(other.corners.splats);
        self.uv.extend(other.uv);
        self.indices.extend(other.indices.iter().map(|i| i + corners));
        self.parts.extend(other.parts.into_iter().map(|p| Part { indices: p.indices.start + indices..p.indices.end + indices, ..p }));
    }

    /// A .mesh from assets/, written by tools/pack_mesh.py.
    pub fn built_in(bytes: &[u8], even: f32) -> Self {
        #[derive(Deserialize)]
        struct Head {
            corners: usize,
            indices: usize,
            lo: Vec3,
            size: Vec3,
            uv: Vec2,
            pictures: [usize; 3],
        }
        let mut data = Vec::new();
        flate2::read::GzDecoder::new(bytes).read_to_end(&mut data).expect("built-in models are sound");
        let start = 4 + u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
        let heads: Vec<Head> = serde_json::from_slice(&data[4..start]).expect("built-in models are sound");
        let mut rest = &data[start..];
        let mut take = |n: usize| {
            let (a, b) = rest.split_at(n);
            rest = b;
            a
        };
        let mut out = Self::default();
        for head in heads {
            let n = head.corners;
            // Numbers are stored byte plane by byte plane.
            let indices = take(head.indices * 4);
            let positions = take(n * 6);
            let (normals, colors, uv) = (take(n * 3), take(n * 4), take(n * 4));
            let word = |a: &[u8], i: usize| u16::from_le_bytes([a[i], a[a.len() / 2 + i]]) as f32 / 65535.0;
            let (base, first) = (out.uv.len() as u32, out.indices.len() as u32);
            let mut index = 0i32;
            for i in 0..head.indices {
                let m = head.indices;
                index += i32::from_le_bytes([indices[i], indices[m + i], indices[2 * m + i], indices[3 * m + i]]);
                out.indices.push(base + index as u32);
            }
            for i in 0..n {
                let position = head.lo + head.size * Vec3::from_array(std::array::from_fn(|k| word(positions, i * 3 + k)));
                let normal = Vec3::from_array(std::array::from_fn(|k| normals[i * 3 + k] as i8 as f32));
                let c: [f32; 4] = std::array::from_fn(|k| colors[i * 4 + k] as f32 / 255.0);
                out.corners.splats.push(corner(position, normal, linear(Vec3::new(c[0], c[1], c[2])), if c[3] > 0.5 { GLOWS } else { even }));
                out.uv.push(head.uv * Vec2::new(word(uv, i * 2), word(uv, i * 2 + 1)));
            }
            let mut picture = |n: usize| {
                let bytes = take(n);
                (n > 0).then(|| image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).expect("built-in pictures are sound"))
            };
            let (color, relief, holes) = (picture(head.pictures[0]), picture(head.pictures[1]), picture(head.pictures[2]));
            let mut color = color.map(|c| c.into_rgba8());
            if let (Some(color), Some(holes)) = (&mut color, holes) {
                let holes = image::imageops::resize(&holes.into_luma8(), color.width(), color.height(), FilterType::Triangle);
                for (p, h) in color.pixels_mut().zip(holes.pixels()) {
                    p[3] = h[0];
                }
            }
            out.parts.push(Part { indices: first..out.indices.len() as u32, color, relief: relief.map(|r| r.into_rgba8()), levels: 16 });
        }
        out
    }
}

pub fn linear(c: Vec3) -> Vec3 {
    c.max(Vec3::ZERO).powf(2.2)
}

/// Pictures larger than this only cost memory.
fn small_enough(picture: RgbaImage) -> RgbaImage {
    const MOST: u32 = 2048;
    let (w, h) = picture.dimensions();
    if w.max(h) <= MOST {
        return picture;
    }
    let k = MOST as f32 / w.max(h) as f32;
    image::imageops::resize(&picture, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1), FilterType::Triangle)
}

/// For files without normals: faces that meet at a small angle blend.
fn smooth_normals(triangles: &[Triangle]) -> Vec<[Vec3; 3]> {
    const SHARP: f32 = 0.7;
    let key = |p: Vec3| [p.x, p.y, p.z].map(|v| (v + 0.0).to_bits());
    let faces: Vec<Vec3> = triangles.iter().map(|t| (t.at[1] - t.at[0]).cross(t.at[2] - t.at[0])).collect();
    let mut around: HashMap<[u32; 3], Vec<u32>> = HashMap::new();
    for (i, t) in triangles.iter().enumerate() {
        for p in t.at {
            around.entry(key(p)).or_default().push(i as u32);
        }
    }
    triangles
        .iter()
        .zip(&faces)
        .map(|(t, &own)| {
            let own = own.normalize_or(Vec3::Y);
            t.at.map(|p| {
                // Fans with thousands of spokes would take for ever.
                let near = around[&key(p)].iter().take(64).map(|&i| faces[i as usize]);
                (near.filter(|f| f.normalize_or_zero().dot(own) > SHARP).sum::<Vec3>()).normalize_or(own)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::splat::{procedural, props, scans, shapes, solid};

    /// The same thing in the same place, or lamps would float beside it.
    fn alike(name: &str, splats: &Cloud, model: &Model) {
        let mesh = model.mesh.as_ref().unwrap_or_else(|| panic!("{name} has no mesh"));
        assert_eq!(mesh.uv.len(), mesh.corners.splats.len(), "{name}");
        assert!(mesh.indices.iter().all(|&i| (i as usize) < mesh.uv.len()) && mesh.indices.len() % 3 == 0, "{name}");
        assert_eq!(mesh.parts.last().unwrap().indices.end as usize, mesh.indices.len(), "{name}");
        assert!(mesh.corners.splats.iter().all(|s| s.position.is_finite() && s.rotation.is_finite() && s.color.is_finite()), "{name}");
        let ends = |clouds: &[&Cloud]| {
            let all = clouds.iter().flat_map(|c| &c.splats).map(|s| s.position);
            all.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)))
        };
        let (a, b) = (ends(&[splats]), ends(&[&mesh.corners, &model.splats]));
        let slack = 0.03 + 0.06 * (a.1 - a.0).max_element();
        assert!(a.0.distance(b.0) < slack && a.1.distance(b.1) < slack, "{name}: splats fill {a:?}, triangles {b:?}");
        let glowing = |c: &Cloud| c.splats.iter().any(|s| s.shade < 0.0);
        assert_eq!(glowing(splats), glowing(&mesh.corners) || glowing(&model.splats), "{name}");
    }

    #[test]
    fn scans_and_people_match_their_splats() {
        for s in scans::SCANS {
            alike(s.key, &s.cloud(), &s.model());
        }
        for p in scans::PEOPLE {
            alike(p.key, &p.cloud(), &p.model());
        }
    }

    #[test]
    fn formulas_match_their_splats() {
        for &s in shapes::SHAPES.iter().chain(shapes::CHURCH).filter(|s| s.has_mesh()) {
            alike(s.name(), &s.cloud(), &s.model());
        }
        for &p in props::THINGS.iter().chain(props::LAMPS).chain(props::SETS).filter(|p| p.has_mesh()) {
            alike(p.name(), &p.cloud(), &p.model());
        }
        alike("stage", &procedural::stage(), &solid::stage().into());
        for dress in [false, true] {
            alike("mannequin", &procedural::mannequin(dress), &solid::mannequin(dress).into());
        }
    }
}
