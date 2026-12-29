//! Joins the simulations to the scene: what falls, what is in the way, and
//! where water and smoke come out.

use crate::{
    engine::Engine,
    motion::{
        fluid::Fluid,
        obstacles::{Grid, Marks},
        path::PathKind,
        physics::{joints_at, Part, Scene, Simulation},
        track::BoneTrack,
    },
    project::{Attach, Object, Shot, Source, World},
    render::{BoneMatrix, FlowUniform},
    splat::{mesh::Model, pieces, rig, Splat},
};
use glam::{Mat4, Vec3};
use rapier3d::prelude as rp;
use std::collections::{HashMap, HashSet};

/// The parts of a scene that matter for movement. Compared to find out
/// whether something has to be worked out again.
#[derive(PartialEq, Clone)]
pub struct Setup {
    objects: Vec<Object>,
    world: World,
    /// Counts models that have finished loading.
    arrivals: u32,
}

impl Setup {
    pub fn of(shot: &Shot, arrivals: u32) -> Self {
        let plain = Object::new(0, "", Source::Stage);
        let objects = shot.objects.iter().map(|o| Object {
            name: String::new(),
            emission: 0.0,
            tint: Vec3::ONE,
            throw: None,
            shadows: true,
            gain: 0.0,
            highlights: 0.0,
            splat_scale: 1.0,
            opacity: (o.opacity > 0.05) as u32 as f32,
            flows: vec![],
            ..if o.visible { o.clone() } else { Object { id: o.id, visible: false, ..plain.clone() } }
        });
        Self { objects: objects.collect(), world: shot.world, arrivals }
    }
}

pub struct Nature {
    setup: Setup,
    pub simulation: Simulation,
    until: f32,
    /// New for every simulation, so that what depends on it can tell.
    pub version: u64,
}

/// A fluid as it is on the graphics card.
pub struct FluidState {
    setup: Setup,
    times: [f32; 2],
    pub uniform: [FlowUniform; 4],
    pub keys: [f32; 3],
}

/// Where an object would be without physics.
pub fn base_matrix(shot: &Shot, object: &Object, time: f32, joint: &dyn Fn(&Object, usize, f32) -> Option<Vec3>) -> Mat4 {
    let own = object.path.at(time) * object.placement.turn();
    let offset = Mat4::from_translation(object.placement.position);
    if let Some(Attach { object: id, joint: j }) = object.attach {
        if let Some(host) = shot.objects.iter().find(|o| o.id == id && o.id != object.id) {
            if let Some(p) = joint(host, j.min(rig::JOINTS - 1), time) {
                // Held by someone who may be walking a path, but is not held in turn.
                let there = Mat4::from_translation(host.placement.position) * host.path.at(time) * host.placement.turn();
                return Mat4::from_translation(there.transform_point3(p)) * offset * own;
            }
        }
    }
    offset * own
}

struct Baked<'a> {
    shot: &'a Shot,
    tracks: &'a HashMap<u64, BoneTrack>,
}

impl Scene for Baked<'_> {
    fn matrix(&self, id: u64, time: f32) -> Mat4 {
        let joint = |host: &Object, j: usize, t: f32| self.tracks.get(&host.id).map(|k| k.joint(j, t));
        self.shot.objects.iter().find(|o| o.id == id).map_or(Mat4::IDENTITY, |o| base_matrix(self.shot, o, time, &joint))
    }
}

/// Every surface of a model as triangles. Splats become small squares.
fn triangles(model: &Model, skip_ground: Option<f32>) -> Vec<[Vec3; 3]> {
    if let Some(mesh) = &model.mesh {
        let at = |i: u32| mesh.corners.splats[i as usize].position;
        return mesh.indices.chunks_exact(3).map(|t| [at(t[0]), at(t[1]), at(t[2])]).collect();
    }
    let cloud = model.body();
    let (lo, hi) = cloud.bounds();
    let cell = ((hi - lo).max_element() / 90.0).max(1e-4);
    let mut used = HashSet::new();
    let mut out = Vec::new();
    for s in cloud.splats.iter().filter(|s| s.alpha > 0.3) {
        if !used.insert((s.position / cell).round().as_ivec3()) {
            continue;
        }
        let n = facing(s);
        if skip_ground.is_some_and(|y| s.position.y < y && n.y.abs() > 0.9) {
            continue;
        }
        let a = n.any_orthonormal_vector() * cell * 0.65;
        let b = n.cross(a);
        let p = s.position;
        out.push([p - a - b, p + a - b, p + a + b]);
        out.push([p - a - b, p + a + b, p - a + b]);
    }
    out
}

fn facing(s: &Splat) -> Vec3 {
    let thin = if s.scale.z <= s.scale.x && s.scale.z <= s.scale.y { Vec3::Z } else if s.scale.y <= s.scale.x { Vec3::Y } else { Vec3::X };
    (s.rotation * thin).normalize_or(Vec3::Y)
}

/// A solid shape at the scale of its object, kept because it takes long to make.
pub struct Shape {
    of: (Source, bool, f32, f32),
    shape: Option<rp::SharedShape>,
}

fn solid_shape(o: &Object, model: &Model, floor: bool) -> Option<rp::SharedShape> {
    let scale = o.placement.scale;
    // The ground is there already, and even.
    let ground = floor.then(|| (0.015 - o.placement.position.y) / scale.max(1e-6));
    let all = triangles(model, ground);
    let mut points = Vec::with_capacity(all.len() * 3);
    let mut indices = Vec::with_capacity(all.len());
    for t in all {
        if (t[1] - t[0]).cross(t[2] - t[0]).length_squared() < 1e-16 {
            continue;
        }
        let first = points.len() as u32;
        points.extend(t.map(|p| rp::Vector::from_array((p * scale).to_array())));
        indices.push([first, first + 1, first + 2]);
    }
    if indices.is_empty() { None } else { rp::SharedShape::trimesh(points, indices).ok() }
}

/// How finely an object with physics has to be cut up before it is uploaded.
pub fn cuts(o: &Object) -> u32 {
    let own = matches!(&o.source, Source::Shape(s) if s.pieces().is_some());
    match &o.physics {
        Some(p) if o.falls() && !own => p.pieces.clamp(1, pieces::MOST as u32),
        _ => 1,
    }
}

impl Engine {
    /// Bring everything that falls up to date.
    pub(crate) fn simulate(&mut self, shot: &Shot) {
        if !shot.objects.iter().any(|o| o.visible && o.falls()) {
            self.nature = None;
            self.shapes.clear();
            return;
        }
        let setup = Setup::of(shot, self.arrivals);
        let until = (shot.moment + shot.camera.window()).max(0.0) + 0.05;
        let fresh = self.nature.as_ref().is_none_or(|n| n.setup != setup);
        if !fresh && self.nature.as_ref().is_some_and(|n| n.until >= until) {
            return;
        }
        let mut tracks = HashMap::new();
        for o in shot.objects.iter().filter(|o| o.visible) {
            let Some(figure) = &o.figure else { continue };
            let clip = figure.clip.as_ref().map(|c| c.file.clone()).and_then(|f| self.clip(&f));
            tracks.insert(o.id, BoneTrack::bake(figure, clip.as_deref(), 0.0, until + 0.1, 0.0));
        }
        self.shapes.retain(|id, _| shot.objects.iter().any(|o| o.id == *id));
        let mut simulation = match self.nature.take() {
            Some(n) if !fresh => n.simulation,
            _ => {
                let mut parts = Vec::new();
                for o in shot.objects.iter().filter(|o| o.visible) {
                    let Some(loadout) = self.loadouts.get(&o.id) else { continue };
                    let Some(model) = &loadout.model else { continue };
                    if o.falls() {
                        let whole = || vec![pieces::whole(model)];
                        let pieces = loadout.pieces.clone().unwrap_or_else(whole);
                        let own = cuts(o) == 1 && pieces.len() > 1;
                        let first_only = own && matches!(o.source, Source::Shape(crate::splat::shapes::Shape::Dominoes { .. }));
                        parts.push((o.id, Part::Free { physics: o.physics.unwrap_or_default(), pieces, joined: !own, first_only }));
                    } else if !o.is_solid() {
                        continue;
                    } else if let Some(figure) = &o.figure {
                        parts.push((o.id, Part::Figure { rest: figure.rest }));
                    } else {
                        let of = (o.source.clone(), o.mesh, o.placement.scale, o.placement.position.y);
                        if self.shapes.get(&o.id).is_none_or(|s| s.of != of) {
                            self.shapes.insert(o.id, Shape { shape: solid_shape(o, model, shot.world.floor), of });
                        }
                        if let Some(shape) = &self.shapes[&o.id].shape {
                            parts.push((o.id, Part::Solid { shape: shape.clone(), moves: o.path.kind != PathKind::Still || o.attach.is_some() }));
                        }
                    }
                }
                self.simulations += 1;
                Simulation::new(&shot.world, parts, &Baked { shot, tracks: &tracks })
            }
        };
        simulation.run_to(until, &Baked { shot, tracks: &tracks }, &|id, t| tracks.get(&id).map(|k| joints_at(k, t)));
        self.nature = Some(Nature { setup, simulation, until, version: self.simulations });
    }

    /// Where an object that was let go is now, if it has been.
    pub(crate) fn fallen(&self, o: &Object, time: f32) -> Option<Mat4> {
        if !o.falls() {
            return None;
        }
        let nature = self.nature.as_ref()?;
        let (moved, release) = nature.simulation.moved(o.id, 0, time)?;
        // Several pieces have a table of their own.
        Some(if nature.simulation.pieces(o.id) > 1 { release } else { moved * release })
    }

    /// A matrix for every piece at `keys` times, in the space of the object.
    pub(crate) fn piece_track(&self, id: u64, from: f32, step: f32, keys: usize) -> Vec<BoneMatrix> {
        let Some(nature) = &self.nature else { return vec![] };
        let count = nature.simulation.pieces(id);
        let mut out = Vec::with_capacity(keys * count);
        for key in 0..keys {
            for piece in 0..count {
                let moved = nature.simulation.moved(id, piece, from + key as f32 * step);
                out.push(moved.map_or(Mat4::IDENTITY, |(moved, release)| release.inverse() * moved * release).into());
            }
        }
        out
    }

    /// Bring everything that flows up to date.
    pub(crate) fn flow(&mut self, shot: &Shot) -> bool {
        let fluids: Vec<(&Object, &Fluid)> = shot.objects.iter().filter(|o| o.visible).filter_map(|o| if let Source::Fluid(f) = &o.source { Some((o, f)) } else { None }).collect();
        if fluids.is_empty() {
            return false;
        }
        let setup = Setup::of(shot, self.arrivals);
        let window = shot.camera.window();
        let times = [shot.moment, window];
        let mut changed = false;
        for (o, fluid) in fluids {
            let Some(loadout) = self.loadouts.get(&o.id) else { continue };
            if loadout.gpu.is_none() || loadout.fluid.as_ref().is_some_and(|f| f.setup == setup && f.times == times) {
                continue;
            }
            // Particles that are seen now were born up to a life ago.
            let start = -fluid.longest() - 0.05;
            let moves = o.attach.is_some() || o.path.kind != PathKind::Still;
            let keys = if moves { (((window - start) * 40.0) as usize).clamp(2, 1024) } else { 2 };
            let step = (window - start) / (keys - 1) as f32;
            let opening: Vec<Mat4> = (0..keys).map(|k| self.model(shot, o, start + k as f32 * step)).collect();
            let some: Vec<Mat4> = opening.iter().copied().step_by((keys / 24).max(1)).collect();
            let (lo, hi) = fluid.reach(&some, &shot.world);
            let mut marks = Grid::over(lo, hi);
            for other in shot.objects.iter().filter(|x| x.id != o.id && x.is_solid()) {
                self.mark(shot, other, window * 0.5, &mut marks);
            }
            let grid = marks.spread();
            let state = FluidState { setup: setup.clone(), times, uniform: fluid.uniform(&shot.world, &grid, keys), keys: [start, 1.0 / step, keys as f32] };
            let opening: Vec<BoneMatrix> = opening.into_iter().map(BoneMatrix::from).collect();
            let loadout = self.loadouts.get_mut(&o.id).unwrap();
            self.renderer.set_fluid(loadout.gpu.as_mut().unwrap(), &opening, &grid.distance);
            loadout.fluid = Some(state);
            changed = true;
        }
        changed
    }

    /// Everything of an object that is in the way at one moment.
    fn mark(&self, shot: &Shot, o: &Object, t: f32, marks: &mut Marks) {
        let place = self.model(shot, o, t);
        if let Some(figure) = &o.figure {
            let size = rig::height(&figure.rest) * o.placement.scale;
            let joints = self.track(o.id).map_or(figure.rest, |k| joints_at(k, t));
            for bone in 0..rig::BONES {
                let [a, b] = [joints[bone], joints[rig::TIP[bone]]].map(|p| place.transform_point3(p));
                marks.capsule(a, b, rig::RADIUS[bone] * size);
            }
            return;
        }
        let Some(loadout) = self.loadouts.get(&o.id) else { return };
        let Some(model) = &loadout.model else { return };
        let count = loadout.pieces.as_ref().map_or(0, |p| p.len());
        let moved: Vec<Mat4> = match &self.nature {
            Some(n) if count > 1 && o.falls() => {
                (0..count).map(|i| n.simulation.moved(o.id, i, shot.moment + t).map_or(place, |(moved, release)| moved * release)).collect()
            }
            _ => vec![],
        };
        let world = |s: &Splat| moved.get(s.bone as usize).unwrap_or(&place).transform_point3(s.position);
        // The floor is there anyway, and is flat.
        let above = |p: Vec3| !shot.world.floor || p.y > 0.02;
        if let Some(mesh) = &model.mesh {
            let at: Vec<Vec3> = mesh.corners.splats.iter().map(world).collect();
            for t in mesh.indices.chunks_exact(3) {
                let t = [at[t[0] as usize], at[t[1] as usize], at[t[2] as usize]];
                if t.iter().any(|&p| above(p)) {
                    marks.triangle(t);
                }
            }
        } else {
            model.splats.splats.iter().filter(|s| s.alpha > 0.3).map(world).filter(|&p| above(p)).for_each(|p| marks.mark(p));
        }
    }
}
