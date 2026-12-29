//! What is in the way of water and smoke: a coarse grid that tells how far
//! the nearest surface is.

use glam::Vec3;

const MOST_CELLS: f32 = 300_000.0;

#[derive(Default, Clone)]
pub struct Grid {
    pub corner: Vec3,
    pub cell: f32,
    /// Zero when there is nothing in the way.
    pub size: [usize; 3],
    pub distance: Vec<f32>,
}

impl Grid {
    /// An empty grid over a box. Fill it with `mark`, then call `spread`.
    pub fn over(lo: Vec3, hi: Vec3) -> Marks {
        let size = (hi - lo).max(Vec3::splat(0.05));
        let cell = (size.element_product() / MOST_CELLS).cbrt().max(0.02);
        let n = [size.x, size.y, size.z].map(|s| (s / cell).ceil() as usize + 1);
        Marks { corner: lo, cell, size: n, nearest: vec![None; n[0] * n[1] * n[2]] }
    }
}

pub struct Marks {
    pub corner: Vec3,
    pub cell: f32,
    pub size: [usize; 3],
    /// The nearest known point of a surface for each grid point.
    nearest: Vec<Option<Vec3>>,
}

impl Marks {
    fn at(&self, index: usize) -> Vec3 {
        let [nx, ny, _] = self.size;
        self.corner + Vec3::new((index % nx) as f32, (index / nx % ny) as f32, (index / (nx * ny)) as f32) * self.cell
    }

    fn offer(&mut self, index: usize, p: Vec3) {
        let here = self.at(index);
        if self.nearest[index].is_none_or(|old| old.distance_squared(here) > p.distance_squared(here)) {
            self.nearest[index] = Some(p);
        }
    }

    pub fn mark(&mut self, p: Vec3) {
        let cell = ((p - self.corner) / self.cell).round();
        let [nx, ny, nz] = self.size;
        if cell.cmplt(Vec3::ZERO).any() || !cell.is_finite() || cell.x >= nx as f32 || cell.y >= ny as f32 || cell.z >= nz as f32 {
            return;
        }
        self.offer(cell.x as usize + nx * (cell.y as usize + ny * cell.z as usize), p);
    }

    /// Points on a triangle, close enough together to leave no gaps.
    pub fn triangle(&mut self, t: [Vec3; 3]) {
        let hi = self.corner + Vec3::from_array(self.size.map(|n| n as f32)) * self.cell;
        if t[0].max(t[1]).max(t[2]).cmplt(self.corner).any() || t[0].min(t[1]).min(t[2]).cmpgt(hi).any() {
            return;
        }
        let long = t[0].distance(t[1]).max(t[0].distance(t[2])).max(t[1].distance(t[2]));
        let n = ((long / (self.cell * 0.7)).ceil() as usize).clamp(1, 400);
        for i in 0..=n {
            for j in 0..=n - i {
                let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                self.mark(t[0] + (t[1] - t[0]) * u + (t[2] - t[0]) * v);
            }
        }
    }

    /// A rounded stick, such as an arm.
    pub fn capsule(&mut self, a: Vec3, b: Vec3, radius: f32) {
        let reach = radius + self.cell * 2.0;
        let clamp = |p: Vec3| {
            let c = (p - self.corner) / self.cell;
            [c.x, c.y, c.z]
        };
        let (lo, hi) = (clamp(a.min(b) - reach), clamp(a.max(b) + reach));
        let from: [usize; 3] = std::array::from_fn(|k| lo[k].max(0.0) as usize);
        let to: [usize; 3] = std::array::from_fn(|k| (hi[k].max(-1.0) + 1.0) as usize);
        for z in from[2]..to[2].min(self.size[2]) {
            for y in from[1]..to[1].min(self.size[1]) {
                for x in from[0]..to[0].min(self.size[0]) {
                    let index = x + self.size[0] * (y + self.size[1] * z);
                    let p = self.at(index);
                    let along = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
                    let core = a.lerp(b, along);
                    self.offer(index, core + (p - core).normalize_or(Vec3::Y) * radius);
                }
            }
        }
    }

    /// Hand the nearest points on from neighbour to neighbour.
    pub fn spread(self) -> Grid {
        if self.nearest.iter().all(|n| n.is_none()) {
            return Grid::default();
        }
        let size = self.size;
        let [nx, ny, nz] = size;
        let places: Vec<Vec3> = (0..self.nearest.len()).map(|i| self.at(i)).collect();
        // The square of the distance goes along, which saves working it out again.
        let mut nearest: Vec<(Vec3, f32)> = self.nearest.iter().zip(&places).map(|(n, here)| n.map_or((Vec3::ZERO, f32::INFINITY), |p| (p, p.distance_squared(*here)))).collect();
        fn pass_on(nearest: &mut [(Vec3, f32)], places: &[Vec3], from: usize, to: usize) {
            let (p, d) = nearest[from];
            if d < f32::INFINITY {
                let new = p.distance_squared(places[to]);
                if new < nearest[to].1 {
                    nearest[to] = (p, new);
                }
            }
        }
        let layer = nx * ny;
        for _ in 0..2 {
            // Layers do not need each other along x and y.
            let per_thread = nz.div_ceil(std::thread::available_parallelism().map_or(1, |n| n.get()).min(8)) * layer;
            std::thread::scope(|scope| {
                for (nearest, places) in nearest.chunks_mut(per_thread).zip(places.chunks(per_thread)) {
                    scope.spawn(move || {
                        for (nearest, places) in nearest.chunks_mut(layer).zip(places.chunks(layer)) {
                            for row in (0..layer).step_by(nx) {
                                (row + 1..row + nx).for_each(|i| pass_on(nearest, places, i - 1, i));
                                (row..row + nx - 1).rev().for_each(|i| pass_on(nearest, places, i + 1, i));
                            }
                            (nx..layer).for_each(|i| pass_on(nearest, places, i - nx, i));
                            (0..layer - nx).rev().for_each(|i| pass_on(nearest, places, i + nx, i));
                        }
                    });
                }
            });
            (layer..nearest.len()).for_each(|i| pass_on(&mut nearest, &places, i - layer, i));
            (0..nearest.len() - layer).rev().for_each(|i| pass_on(&mut nearest, &places, i + layer, i));
        }
        let distance = nearest.iter().map(|&(_, d)| if d < f32::INFINITY { d.sqrt() } else { 1e3 }).collect();
        Grid { corner: self.corner, cell: self.cell, size, distance }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_to_a_ball_are_right() {
        let mut marks = Grid::over(Vec3::splat(-1.0), Vec3::splat(1.0));
        marks.capsule(Vec3::ZERO, Vec3::ZERO, 0.3);
        let grid = marks.spread();
        let [nx, ny, _] = grid.size;
        for (i, d) in grid.distance.iter().enumerate() {
            let p = grid.corner + Vec3::new((i % nx) as f32, (i / nx % ny) as f32, (i / (nx * ny)) as f32) * grid.cell;
            assert!((d - (p.length() - 0.3).abs()).abs() < grid.cell * 1.5, "{p}: {d}");
        }
    }
}
