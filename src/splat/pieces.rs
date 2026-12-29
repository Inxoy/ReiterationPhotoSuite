//! The solid parts of an object, for physics: one for most things, one for
//! each domino in a row, and many for something that breaks.

use super::{mesh::Mesh, procedural::Rng, Cloud, Splat};
use crate::splat::mesh::Model;
use glam::{Quat, Vec2, Vec3};
use std::collections::HashMap;

/// Pieces share one byte per splat.
pub const MOST: usize = 250;

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    Ball(f32),
    /// Half its size.
    Block(Vec3),
    /// Corners around the centre.
    Hull(Vec<Vec3>),
}

/// In the space of its object.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub centre: Vec3,
    pub turn: Quat,
    pub form: Form,
}

fn clouds(model: &mut Model) -> impl Iterator<Item = &mut Cloud> {
    std::iter::once(&mut model.splats).chain(model.mesh.as_mut().map(|m| &mut m.corners))
}

/// The corners that stick out furthest, seen from all sides.
fn hull(points: &[Vec3]) -> Piece {
    const VIEWS: usize = 110;
    let (lo, hi) = points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &p| (lo.min(p), hi.max(p)));
    let centre = (lo + hi) * 0.5;
    let size = (hi - lo).max_element().max(1e-4);
    let step = (points.len() / 40_000).max(1);
    let radii = points.iter().step_by(step).map(|p| p.distance(centre)).fold((f32::MAX, 0.0f32), |(lo, hi), r| (lo.min(r), hi.max(r)));
    if points.len() > 200 && radii.0 > radii.1 * 0.94 {
        return Piece { centre, turn: Quat::IDENTITY, form: Form::Ball(radii.1) };
    }
    let mut corners: Vec<Vec3> = Vec::new();
    for i in 0..VIEWS {
        let z = 1.0 - (2 * i + 1) as f32 / VIEWS as f32;
        let way = (Vec2::from_angle(i as f32 * 2.399_963) * (1.0 - z * z).sqrt()).extend(z);
        let out = points.iter().step_by(step).copied().max_by(|a, b| a.dot(way).total_cmp(&b.dot(way)));
        // Every piece has some thickness, or it would have no weight.
        let out = out.unwrap_or(centre) - centre + way * size * 0.004;
        if corners.iter().all(|c| c.distance_squared(out) > (size * 0.01).powi(2)) {
            corners.push(out);
        }
    }
    Piece { centre, turn: Quat::IDENTITY, form: Form::Hull(corners) }
}

pub fn whole(model: &Model) -> Piece {
    hull(&model.body().splats.iter().map(|s| s.position).collect::<Vec<_>>())
}

/// Says for every splat and corner which of these pieces it belongs to.
pub fn assign(model: &mut Model, pieces: &[Piece]) {
    let off = |p: Vec3, piece: &Piece| {
        let d = piece.turn.inverse() * (p - piece.centre);
        match &piece.form {
            Form::Ball(r) => d.length() / r,
            Form::Block(half) => (d.abs() / *half).max_element(),
            Form::Hull(_) => d.length(),
        }
    };
    for cloud in clouds(model) {
        for s in &mut cloud.splats {
            let nearest = (0..pieces.len()).min_by(|&a, &b| off(s.position, &pieces[a]).total_cmp(&off(s.position, &pieces[b])));
            s.bone = nearest.unwrap_or(0) as u8;
        }
    }
}

/// Cracks an object into about `count` pieces, each everything that is
/// nearest to one of as many points on it.
pub fn break_up(model: &mut Model, count: usize) -> Vec<Piece> {
    let mut rng = Rng::new(77);
    let points: Vec<Vec3> = model.body().splats.iter().map(|s| s.position).collect();
    let mut seeds: Vec<Vec3> = Vec::new();
    let areas = model.mesh.as_ref().map(running_area);
    for _ in 0..count.clamp(2, MOST) {
        // The best of a few, so that they are neither regular nor crowded.
        let tries = (0..6).map(|_| {
            if let (Some(areas), Some(mesh)) = (&areas, &model.mesh) {
                // Anywhere on a triangle: large flat sides have few corners.
                return somewhere(mesh, areas, &mut rng);
            }
            points[(rng.f() * points.len() as f32) as usize % points.len()]
        });
        let room = |p: Vec3| seeds.iter().map(|s| s.distance_squared(p)).fold(f32::MAX, f32::min);
        let best = tries.max_by(|a, b| room(*a).total_cmp(&room(*b))).unwrap();
        seeds.push(best);
    }
    let nearest = |p: Vec3| (0..seeds.len()).min_by(|&a, &b| seeds[a].distance_squared(p).total_cmp(&seeds[b].distance_squared(p))).unwrap() as u8;
    if let Some(mesh) = &mut model.mesh {
        cut(mesh, &nearest, seeds.len());
    }
    for s in &mut model.splats.splats {
        s.bone = nearest(s.position);
    }
    let mut parts: Vec<Vec<Vec3>> = vec![Vec::new(); seeds.len()];
    for cloud in clouds(model) {
        for s in &cloud.splats {
            parts[s.bone as usize].push(s.position);
        }
    }
    parts
        .iter()
        .zip(&seeds)
        .map(|(points, seed)| {
            let mut piece = if points.is_empty() { hull(&[*seed]) } else { hull(points) };
            // Neighbours must not start inside each other.
            match &mut piece.form {
                Form::Hull(corners) => corners.iter_mut().for_each(|c| *c *= 0.88),
                Form::Ball(r) => *r *= 0.88,
                Form::Block(half) => *half *= 0.88,
            }
            piece
        })
        .collect()
}

fn triangle(mesh: &Mesh, k: usize) -> [Vec3; 3] {
    [0, 1, 2].map(|i| mesh.corners.splats[mesh.indices[k * 3 + i] as usize].position)
}

/// The area of all triangles up to and including each.
fn running_area(mesh: &Mesh) -> Vec<f64> {
    let mut sum = 0.0;
    let areas = (0..mesh.indices.len() / 3).map(|k| {
        let t = triangle(mesh, k);
        sum += (t[1] - t[0]).cross(t[2] - t[0]).length() as f64;
        sum
    });
    areas.collect()
}

/// A random point, equally likely anywhere on the surface.
fn somewhere(mesh: &Mesh, areas: &[f64], rng: &mut Rng) -> Vec3 {
    let wanted = rng.f() as f64 * areas.last().copied().unwrap_or(0.0);
    let t = triangle(mesh, areas.partition_point(|&a| a < wanted).min(areas.len().saturating_sub(1)));
    let (u, v) = (rng.f().sqrt(), rng.f());
    t[0] * (1.0 - u) + t[1] * u * (1.0 - v) + t[2] * u * v
}

fn between(a: &Splat, b: &Splat) -> Splat {
    Splat {
        position: (a.position + b.position) * 0.5,
        rotation: Quat::from_rotation_arc(Vec3::Z, (a.rotation * Vec3::Z + b.rotation * Vec3::Z).normalize_or(a.rotation * Vec3::Z)),
        color: (a.color + b.color) * 0.5,
        alpha: (a.alpha + b.alpha) * 0.5,
        shade: (a.shade + b.shade) * 0.5,
        ..*a
    }
}

/// Splits triangles that lie across a crack, and gives every piece corners of its own.
fn cut(mesh: &mut Mesh, piece_at: &dyn Fn(Vec3) -> u8, pieces: usize) {
    let mut corners = std::mem::take(&mut mesh.corners.splats);
    let mut uv = std::mem::take(&mut mesh.uv);
    let old = std::mem::take(&mut mesh.indices);
    let (lo, hi) = corners.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), s| (lo.min(s.position), hi.max(s.position)));
    let fine = (hi - lo).max_element() / (pieces as f32).sqrt() / 9.0;
    let mut own: HashMap<(u32, u8), u32> = HashMap::new();
    let mut known: Vec<u8> = corners.iter().map(|s| piece_at(s.position)).collect();
    let mut out: Vec<Splat> = Vec::new();
    let mut out_uv: Vec<Vec2> = Vec::new();
    for part in &mut mesh.parts {
        let first = mesh.indices.len() as u32;
        for t in old[part.indices.start as usize..part.indices.end as usize].chunks_exact(3) {
            let mut waiting = vec![[t[0], t[1], t[2]]];
            while let Some(t) = waiting.pop() {
                let at = t.map(|i| corners[i as usize].position);
                let long = (0..3).max_by(|&a, &b| at[a].distance_squared(at[(a + 1) % 3]).total_cmp(&at[b].distance_squared(at[(b + 1) % 3]))).unwrap();
                let middle = piece_at((at[0] + at[1] + at[2]) / 3.0);
                let mixed = t.iter().any(|&i| known[i as usize] != middle);
                let length = at[long].distance(at[(long + 1) % 3]);
                // A long triangle can cross a piece without having a corner in it.
                if (mixed && length > fine) || length > fine * 6.0 {
                    let (a, b, c) = (t[long], t[(long + 1) % 3], t[(long + 2) % 3]);
                    let new = between(&corners[a as usize], &corners[b as usize]);
                    let half = corners.len() as u32;
                    known.push(piece_at(new.position));
                    corners.push(new);
                    uv.push((uv[a as usize] + uv[b as usize]) * 0.5);
                    waiting.extend([[a, half, c], [half, b, c]]);
                    continue;
                }
                for i in t {
                    let index = *own.entry((i, middle)).or_insert_with(|| {
                        out.push(Splat { bone: middle, ..corners[i as usize] });
                        out_uv.push(uv[i as usize]);
                        out.len() as u32 - 1
                    });
                    mesh.indices.push(index);
                }
            }
        }
        part.indices = first..mesh.indices.len() as u32;
    }
    mesh.corners.splats = out;
    mesh.uv = out_uv;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::splat::{props::Prop, shapes::Shape};

    #[test]
    fn broken_things_stay_whole_until_they_fall() {
        let block = Shape::Block { width: 1.0, height: 1.0, depth: 1.0 };
        for mut model in [Prop::Bust.model(), Model::from(Prop::Bust.cloud()), block.model()] {
            let area = |m: &Mesh| -> f32 {
                m.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|i| m.corners.splats[t[i] as usize].position)).map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length()).sum()
            };
            let before = model.mesh.as_ref().map(area);
            let pieces = break_up(&mut model, 30);
            assert_eq!(pieces.len(), 30);
            if let Some(mesh) = &model.mesh {
                assert!((area(mesh) / before.unwrap() - 1.0).abs() < 1e-3);
                assert_eq!(mesh.uv.len(), mesh.corners.splats.len());
                // No triangle hangs between two pieces.
                assert!(mesh.indices.chunks_exact(3).all(|t| t.iter().all(|&i| mesh.corners.splats[i as usize].bone == mesh.corners.splats[t[0] as usize].bone)));
            }
            let used: std::collections::HashSet<u8> = model.body().splats.iter().map(|s| s.bone).collect();
            assert!(used.len() > 25, "only {} pieces have something in them", used.len());
        }
    }

    #[test]
    fn balls_are_known_to_be_round() {
        assert!(matches!(whole(&Prop::Ball.model()).form, Form::Ball(r) if (r - 0.3).abs() < 0.01));
        assert!(matches!(whole(&Prop::Plinth.model()).form, Form::Hull(_)));
    }
}
