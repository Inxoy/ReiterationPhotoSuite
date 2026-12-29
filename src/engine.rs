//! Turns a description of a photograph into instants for the GPU.

use crate::{
    motion::{clip::Clip, flow::{Flow, MAX_FLOWS}, track::{BoneTrack, Figure}},
    nature::{self, base_matrix, FluidState, Nature},
    optics::{self, sample_pupil, OVERSCAN},
    project::{turn_quat, Object, Shot, Source},
    render::*,
    splat::{load, mesh::Model, model, pieces::{self, Piece}, procedural, rig, scans, solid, Cloud, Skin},
};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{mpsc, Arc},
};

type Loaded = (u64, Source, Result<Model, String>);

/// A model with everything derived from it.
pub(crate) struct Loadout {
    source: Source,
    mesh: bool,
    pub(crate) model: Option<Model>,
    pub(crate) gpu: Option<GpuModel>,
    bound_to: Option<rig::Rest>,
    /// The figure, moment and window the track was baked for.
    baked_for: Option<(Figure, f32, f32, f32)>,
    track: Option<BoneTrack>,
    /// How many pieces it was asked to break into.
    cuts: u32,
    pub(crate) pieces: Option<Vec<Piece>>,
    /// The simulation and the times its pieces were looked up for, and the
    /// start, rate and length of the table.
    fall: Option<([f32; 3], [f32; 3])>,
    pub(crate) fluid: Option<FluidState>,
    bounds: std::cell::OnceCell<(Vec3, Vec3)>,
}

/// Which slice of the exposure to look at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    /// One frozen moment, 0..1 through the exposure.
    Moment(f32),
    Exposure,
    /// The same exposure from its start to its end, to film how it fills up.
    #[cfg_attr(not(test), allow(dead_code))]
    InOrder,
}

pub struct Engine {
    pub renderer: Renderer,
    pub(crate) loadouts: HashMap<u64, Loadout>,
    pub(crate) nature: Option<Nature>,
    pub(crate) shapes: HashMap<u64, nature::Shape>,
    pub(crate) simulations: u64,
    /// Models that have finished loading.
    pub(crate) arrivals: u32,
    clips: HashMap<PathBuf, Option<Arc<Clip>>>,
    /// A small sheet of film to find out what is under the pointer.
    glass: Option<Film>,
    sender: mpsc::Sender<Loaded>,
    receiver: mpsc::Receiver<Loaded>,
    pub loading: usize,
    /// Show figures in their captured pose while the skeleton is being placed.
    pub rest_pose_of: Option<u64>,
    pub messages: Vec<String>,
}

fn on_shelf(model: Option<Model>, key: &str, messages: &mut Vec<String>) -> Option<Model> {
    if model.is_none() {
        messages.push(format!("this version has no built-in object called '{key}'"));
    }
    model
}

/// Does it need posing again for every instant?
fn moves(o: &Object) -> bool {
    o.figure.is_some() || !o.flows.is_empty() || o.attach.is_some() || o.path.kind != crate::motion::path::PathKind::Still || o.falls() || matches!(o.source, Source::Fluid(_))
}

impl Engine {
    pub fn new(renderer: Renderer) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self { renderer, loadouts: HashMap::new(), nature: None, shapes: HashMap::new(), simulations: 0, arrivals: 0, clips: HashMap::new(), glass: None, sender, receiver, loading: 0, rest_pose_of: None, messages: vec![] }
    }

    /// The splats of an object, or the corners of its mesh.
    pub fn cloud(&self, id: u64) -> Option<&Cloud> {
        self.loadouts.get(&id)?.model.as_ref().map(|m| m.body())
    }

    /// Of the model as it was made or loaded.
    pub fn bounds(&self, id: u64) -> Option<(Vec3, Vec3)> {
        let loadout = self.loadouts.get(&id)?;
        let model = loadout.model.as_ref()?;
        Some(*loadout.bounds.get_or_init(|| model.body().bounds()))
    }

    pub fn clip(&mut self, file: &PathBuf) -> Option<Arc<Clip>> {
        if !self.clips.contains_key(file) {
            let clip = match Clip::load(file) {
                Ok(c) => Some(Arc::new(c)),
                Err(e) => {
                    self.messages.push(format!("{}: {e:#}", file.display()));
                    None
                }
            };
            self.clips.insert(file.clone(), clip);
        }
        self.clips[file].clone()
    }

    /// Bring clouds, skeletons and movement up to date. True if anything the
    /// picture depends on has changed.
    pub fn sync(&mut self, shot: &Shot) -> bool {
        let mut changed = false;
        while let Ok((id, source, result)) = self.receiver.try_recv() {
            self.loading = self.loading.saturating_sub(1);
            let Some(loadout) = self.loadouts.get_mut(&id).filter(|l| l.source == source) else { continue };
            match result {
                Ok(model) => {
                    loadout.model = Some(model);
                    self.arrivals += 1;
                }
                Err(e) => self.messages.push(e),
            }
        }
        self.loadouts.retain(|id, _| shot.objects.iter().any(|o| o.id == *id));

        let window = shot.camera.window();
        for object in &shot.objects {
            let cuts = nature::cuts(object);
            if self.loadouts.get(&object.id).is_none_or(|l| l.source != object.source || l.mesh != object.mesh || l.cuts != cuts) {
                let solid = object.mesh;
                let model = match &object.source {
                    Source::Mannequin { dress } => Some(if solid { solid::mannequin(*dress).into() } else { procedural::mannequin(*dress).into() }),
                    Source::Stage => Some(if solid { solid::stage().into() } else { procedural::stage().into() }),
                    Source::Light { radius } => Some(procedural::orb(*radius).into()),
                    Source::Prop(prop) => Some(if solid { prop.model() } else { prop.cloud().into() }),
                    Source::Fluid(fluid) => Some(fluid.cloud().into()),
                    Source::Shape(shape) => Some(if solid { shape.model() } else { shape.cloud().into() }),
                    Source::Scan(key) => on_shelf(scans::scan(key).map(|s| if solid { s.model() } else { s.cloud().into() }), key, &mut self.messages),
                    Source::Person(key) => on_shelf(scans::person(key).map(|p| if solid { p.model() } else { p.cloud().into() }), key, &mut self.messages),
                    Source::File { path, turn } => {
                        self.load_in_background(object.id, path.clone(), *turn);
                        None
                    }
                };
                let loadout = Loadout { source: object.source.clone(), mesh: solid, model, gpu: None, bound_to: None, baked_for: None, track: None, cuts, pieces: None, fall: None, fluid: None, bounds: Default::default() };
                self.loadouts.insert(object.id, loadout);
                changed = true;
            }

            // Smoke from a hand was let go before the shutter opened.
            let trailing = shot.objects.iter().filter(|o| o.visible && o.attach.is_some_and(|a| a.object == object.id));
            let before = trailing.filter_map(|o| if let Source::Fluid(f) = &o.source { Some(f.longest() + 0.1) } else { None }).fold(0.0, f32::max);
            let clip = object.figure.as_ref().and_then(|f| f.clip.as_ref()).map(|c| c.file.clone()).and_then(|f| self.clip(&f));
            let loadout = self.loadouts.get_mut(&object.id).unwrap();
            let Some(model) = &mut loadout.model else { continue };
            if loadout.pieces.is_none() {
                loadout.pieces = match &object.source {
                    _ if cuts > 1 => Some(pieces::break_up(model, cuts as usize)),
                    Source::Shape(shape) => shape.pieces(),
                    _ => None,
                };
                if let (1, Some(pieces)) = (cuts, &loadout.pieces) {
                    pieces::assign(model, pieces);
                }
            }
            let in_pieces = loadout.pieces.is_some();

            let rest = object.figure.as_ref().map(|f| f.rest);
            if loadout.gpu.is_none() || loadout.bound_to != rest {
                loadout.bound_to = rest;
                loadout.baked_for = None;
                changed = true;
                match self.renderer.upload(model, |cloud| match rest {
                    Some(r) => Some(rig::bind(cloud, &r)),
                    None if in_pieces => Some(cloud.splats.iter().map(|s| Skin { bones: [s.bone, 0, 0, 0], weights: [255, 0, 0, 0], loose: s.loose.max(0.0) }).collect()),
                    None => None,
                }) {
                    Ok(gpu) => loadout.gpu = Some(gpu),
                    Err(e) => {
                        self.messages.push(format!("{}: {e:#}", object.name));
                        // Do not try again every frame.
                        loadout.model = None;
                        loadout.gpu = None;
                        continue;
                    }
                }
            }

            match &object.figure {
                Some(figure) => {
                    let wanted = Some((figure.clone(), shot.moment, window, before));
                    if loadout.baked_for != wanted {
                        let track = BoneTrack::bake(figure, clip.as_deref(), shot.moment, window, before);
                        self.renderer.set_track(loadout.gpu.as_mut().unwrap(), &track.matrices);
                        loadout.track = Some(track);
                        loadout.baked_for = wanted;
                        changed = true;
                    }
                }
                None => {
                    loadout.track = None;
                    loadout.baked_for = None;
                }
            }
        }
        self.simulate(shot);
        changed |= self.look_up_pieces(shot, window);
        changed | self.flow(shot)
    }

    /// Hands the simulated course of every piece to the graphics card.
    fn look_up_pieces(&mut self, shot: &Shot, window: f32) -> bool {
        const MOST_MATRICES: usize = 300_000;
        let mut changed = false;
        let version = self.nature.as_ref().map_or(0, |n| n.version) as f32;
        for o in shot.objects.iter().filter(|o| o.visible) {
            let Some(loadout) = self.loadouts.get(&o.id).filter(|l| l.gpu.is_some()) else { continue };
            let count = loadout.pieces.as_ref().map_or(0, |p| p.len());
            if count < 2 || !o.falls() {
                if loadout.fall.is_some() {
                    self.loadouts.get_mut(&o.id).unwrap().fall = None;
                    changed = true;
                }
                continue;
            }
            let wanted = [version, shot.moment, window];
            if loadout.fall.is_some_and(|(have, _)| have == wanted) {
                continue;
            }
            let keys = ((window * 60.0).ceil() as usize + 1).clamp(2, (MOST_MATRICES / count).max(2));
            let step = window / (keys - 1) as f32;
            let track = self.piece_track(o.id, shot.moment, step, keys);
            if track.is_empty() {
                continue;
            }
            let loadout = self.loadouts.get_mut(&o.id).unwrap();
            self.renderer.set_track(loadout.gpu.as_mut().unwrap(), &track);
            loadout.fall = Some((wanted, [0.0, 1.0 / step, keys as f32]));
            changed = true;
        }
        changed
    }

    fn load_in_background(&mut self, id: u64, path: PathBuf, turn: Vec3) {
        self.loading += 1;
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let read = || Ok(if model::is_model(&path) { model::load(&path, turn_quat(turn))?.into() } else { load::load(&path, turn_quat(turn))?.into() });
            let result = read().map_err(|e: anyhow::Error| format!("{}: {e:#}", path.display()));
            let _ = sender.send((id, Source::File { path, turn }, result));
        });
    }

    pub(crate) fn track(&self, id: u64) -> Option<&BoneTrack> {
        if self.rest_pose_of == Some(id) {
            return None;
        }
        self.loadouts.get(&id)?.track.as_ref()
    }

    /// Object to world, `t` seconds after the shutter opened.
    pub fn model(&self, shot: &Shot, object: &Object, t: f32) -> Mat4 {
        self.fallen(object, shot.moment + t).unwrap_or_else(|| {
            base_matrix(shot, object, shot.moment + t, &|host, joint, time| {
                let figure = host.figure.as_ref()?;
                Some(self.track(host.id).map_or(figure.rest[joint], |k| k.joint(joint, time - shot.moment)))
            })
        })
    }

    fn drawn<'a>(&'a self, shot: &'a Shot) -> impl Iterator<Item = (&'a Object, &'a GpuModel)> + 'a {
        shot.objects
            .iter()
            .filter(|o| o.visible)
            .filter_map(move |o| Some((o, self.loadouts.get(&o.id)?.gpu.as_ref()?)))
            .take(MAX_OBJECTS)
    }

    /// Add up to `count` more instants, out of `total` for the whole picture.
    pub fn expose(&self, film: &mut Film, shot: &Shot, view: View, count: u32, total: u32) {
        let mut left = count.min(total.saturating_sub(film.samples));
        let draws: Vec<DrawObject> = self
            .drawn(shot)
            .map(|(o, gpu)| DrawObject {
                gpu,
                moves: moves(o),
                rigid: o.figure.is_none() && o.flows.is_empty() && self.loadouts[&o.id].pieces.is_none() && !matches!(o.source, Source::Fluid(_)),
            })
            .collect();
        while left > 0 {
            let batch = left.min(MAX_BATCH as u32);
            let instants: Vec<Instant> = (0..batch).map(|k| self.instant(film, shot, view, film.samples + k, total)).collect();
            self.renderer.expose(film, &draws, &instants);
            left -= batch;
        }
    }

    /// The object at a place in the picture (0..1) and its distance. No object
    /// means scenery. Draws every object by itself, so nothing is guessed.
    pub fn pick(&mut self, shot: &Shot, view: View, u: f32, v: f32) -> Option<(Option<u64>, f32)> {
        let (w, h) = picture_size(&shot.camera, 900);
        let mut film = match self.glass.take().filter(|f| (f.width, f.height) == (w.max(16), h.max(16))) {
            Some(film) => film,
            None => self.renderer.film(w, h).ok()?,
        };
        let window = shot.camera.window();
        // Things that move are looked for all along their way.
        let times: &[f32] = if let View::Moment(k) = view { &[k] } else { &[0.0, 0.5, 0.25, 0.75, 1.0] };
        // Fully seen, or thin: a wire, or smoke.
        let (mut full, mut thin): (Option<(&Object, f32)>, Option<(&Object, f32)>) = (None, None);
        for (n, &k) in times.iter().enumerate() {
            let mut instant = self.instant(&film, shot, View::Moment(k), 0, 4);
            let state = shot.moves.at(&shot.camera, k * window, window);
            // Through the middle of the lens, where everything is sharp.
            let matrix = shot.camera.view_projection(&state.pose, state.focal, state.focus, Vec2::ZERO, Vec2::ZERO, OVERSCAN).to_cols_array_2d();
            (instant.camera.m0, instant.camera.m1) = (matrix, matrix);
            instant.camera.lamp_info = [[0.0; 4]; MAX_LAMPS];
            let camera_moves = shot.moves != Default::default();
            for (o, uniform) in self.drawn(shot).map(|(o, _)| o).zip(std::mem::take(&mut instant.objects)) {
                if n > 0 && !camera_moves && !moves(o) {
                    continue;
                }
                let Some(gpu) = self.loadouts.get(&o.id).and_then(|l| l.gpu.as_ref()) else { continue };
                film.samples = 0;
                instant.objects = vec![uniform];
                self.renderer.expose(&mut film, &[DrawObject { gpu, moves: true, rigid: true }], std::slice::from_ref(&instant));
                let distances = self.renderer.distances_at(&film, u, v);
                if distances.len() < 8 {
                    continue;
                }
                let d = distances[distances.len() / 2];
                let solid = distances.len() >= 64 && !matches!(o.source, Source::Fluid(_));
                let best = if solid { &mut full } else { &mut thin };
                if best.is_none_or(|(_, b)| d < b) {
                    *best = Some((o, d));
                }
            }
        }
        let found = match (full, thin) {
            // Thin things only count in front of scenery.
            (Some(a), Some(b)) if a.0.is_scenery() && b.1 < a.1 => Some(b),
            (Some(a), _) => Some(a),
            (None, b) => b,
        };
        let found = found.map(|(o, d)| ((!o.is_scenery()).then_some(o.id), d));
        self.glass = Some(film);
        found
    }

    fn instant(&self, film: &Film, shot: &Shot, view: View, index: u32, total: u32) -> Instant {
        let cam = &shot.camera;
        let lens = cam.lens();
        let breaks = cam.breaks();
        let (travel, across_x) = cam.curtain();
        let window = cam.window();
        let flash = shot.light.flash;

        // One in four instants belongs to the flash, each picture weighted so
        // both light sources come out at full strength.
        let flash_total = if flash.on { total / 4 } else { 0 };
        let is_flash = flash.on && index % 4 == 3;
        let (t0, t1, gain) = if is_flash {
            let pulse = index / 4;
            let t = match view {
                View::Moment(k) => k * window,
                View::Exposure => flash.time(pulse, cam.shutter, travel),
                View::InOrder => flash.time(pulse * flash.pulses.max(1) / flash_total.max(1), cam.shutter, travel),
            };
            let pulses = if matches!(view, View::Moment(_)) { 1 } else { flash.pulses.max(1) };
            let energy = flash.guide_number.powi(2) / (shot.light.scene_ev.exp2() * cam.shutter);
            (t, t, total as f32 / flash_total.max(1) as f32 * pulses as f32 * energy)
        } else {
            let strata = (total - flash_total).max(1);
            let nth = if flash.on { index - index / 4 } else { index };
            let gain = total as f32 / strata as f32;
            match view {
                View::Moment(k) => (k * window, k * window, gain),
                View::Exposure | View::InOrder => {
                    // Every slice of time is visited exactly once, in an order
                    // that covers the whole exposure from the first few.
                    let slice = if view == View::InOrder { nth.min(strata - 1) } else { scrambled(nth, strata) };
                    let width = window / strata as f32;
                    (slice as f32 * width, (slice + 1) as f32 * width, gain * window / cam.shutter)
                }
            }
        };

        // Where on the pupil, and where within the pixel.
        let [u, v, jx, jy] = quasi_random(index);
        let unit = sample_pupil(u, v, lens.blades, lens.roundness);
        // Flaws are measured at full aperture; an impossibly wide one keeps those.
        let full = unit * (lens.max_n / cam.f_number).min(1.0);
        let pupil_m = |focal: f32| unit * (focal / cam.f_number * 0.5 * 0.001) * breaks.depth_blur;
        let gate = cam.gate();
        let pixel_mm = gate.x / film.width as f32;
        // Diffraction, as a Gaussian of matching width (550 nm).
        let airy = 0.42 * 0.00055 * cam.effective_n();
        let [g0, g1, _, _] = quasi_random(index.wrapping_mul(7919).wrapping_add(13));
        let spread = Vec2::from_angle(g1 * std::f32::consts::TAU) * (-2.0 * (1.0 - g0).max(1e-6).ln()).sqrt() * airy;
        let jitter = Vec2::new(jx - 0.5, jy - 0.5) * pixel_mm + spread;

        let a = shot.moves.at(cam, t0, window);
        let b = shot.moves.at(cam, t1, window);
        let matrix = |s: &crate::motion::camera::CameraState| {
            cam.view_projection(&s.pose, s.focal, s.focus, pupil_m(s.focal), jitter, OVERSCAN).to_cols_array_2d()
        };
        let (dw, dh) = Renderer::draw_size(film);
        let lit = !is_flash;
        // Instants that share their shadows need the same lamps.
        let still = !self.drawn(shot).any(|(o, _)| moves(o));
        let shade = if still { index / SHARE } else { index };
        // Lamps are out while the flash fires.
        let [lamps0, lamps1, lamp_tint, lamp_info] = if lit { self.lamps(shot, t0, t1, shade) } else { [[[0.0; 4]; MAX_LAMPS]; 4] };
        let [z, around, spin, _] = quasi_random(shade.wrapping_add(1));
        let (z, around, spin) = (z * 2.0 - 1.0, around * std::f32::consts::TAU, spin * std::f32::consts::TAU);
        let axis = (Vec2::from_angle(around) * (1.0 - z * z).sqrt()).extend(z);
        let camera = CameraUniform {
            m0: matrix(&a),
            m1: matrix(&b),
            viewport: [dw as f32, dh as f32, lit as u32 as f32, is_flash as u32 as f32],
            eye: a.pose.position.extend(shot.light.room.exp2()).to_array(),
            lamps0,
            lamps1,
            lamp_tint,
            lamp_info,
            turn: Quat::from_rotation_arc(Vec3::Z, axis).mul_quat(Quat::from_rotation_z(spin)).to_array(),
        };

        let k = breaks.aberration;
        // In a frozen moment the shutter is simply open.
        let (s0, s1, open, curtain) = if matches!(view, View::Moment(_)) { (0.0, 0.0, 1.0, 0.0) } else { (t0, t1, cam.shutter, travel) };
        let lens_uniform = LensUniform {
            size: [film.width as f32, film.height as f32, dw as f32, dh as f32],
            gate: [gate.x * 0.5, gate.y * 0.5, cam.shift.x, cam.shift.y],
            pupil: [full.x, full.y, 1.0, lens.barrel],
            seidel: [lens.spherical * k, lens.coma * k, lens.astigmatism * k, lens.field_curve * k],
            shape: [lens.distortion * k, lens.chroma * k, lens.circle * 0.5, cam.image_distance(a.focal, a.focus)],
            shutter: [s0, s1, open, curtain],
            misc: [gain, across_x as u32 as f32, OVERSCAN, 0.0],
        };

        let objects = self.drawn(shot).map(|(o, _)| self.object_uniform(shot, o, t0, t1, window, index)).collect();
        let dark = if is_flash { 0.0 } else { shot.light.background as f64 };
        Instant { camera, lens: lens_uniform, objects, background: [dark; 3] }
    }

    /// Everything that throws light: at the start and end of the slice, and
    /// how it casts shadows.
    fn lamps(&self, shot: &Shot, t0: f32, t1: f32, index: u32) -> [[[f32; 4]; MAX_LAMPS]; 4] {
        let mut out = [[[0.0; 4]; MAX_LAMPS]; 4];
        let mut n = 0;
        for (o, _) in self.drawn(shot) {
            let Some(throw) = o.throw else { continue };
            let (a, b) = (self.model(shot, o, t0), self.model(shot, o, t1));
            let scale = o.placement.scale;
            let power = (o.emission + throw).exp2() * scale * scale;
            for (p, r) in o.lamps() {
                if n == MAX_LAMPS {
                    return out;
                }
                // Somewhere else on the lamp each time, which makes shadows soft.
                let mut rng = procedural::Rng::new(((index as u64) << 8 | n as u64) + 1);
                let shift = (0..3).map(|_| rng.direction()).last().unwrap() * r * scale;
                // A ball of radiance L and radius r lights a wall at distance d with L (r/d)^2.
                out[0][n] = (a.transform_point3(p) + shift).extend(power * r * r).to_array();
                out[1][n] = (b.transform_point3(p) + shift).extend(power * r * r).to_array();
                out[2][n] = o.tint.extend(0.0).to_array();
                // Twice its radius leaves out the glass and the wick.
                out[3][n] = [(2.0 * r * scale).max(0.002), o.shadows as u32 as f32, 0.0, 0.0];
                n += 1;
            }
        }
        out
    }

    fn object_uniform(&self, shot: &Shot, o: &Object, t0: f32, t1: f32, window: f32, index: u32) -> ObjectUniform {
        let resting = self.rest_pose_of == Some(o.id);
        let track = self.track(o.id);
        let mut flows = [FlowUniform::default(); 4];
        let active: &[Flow] = if resting { &[] } else { &o.flows[..o.flows.len().min(MAX_FLOWS)] };
        for (slot, flow) in flows.iter_mut().zip(active) {
            *slot = flow.uniform();
        }
        let loadout = self.loadouts.get(&o.id);
        let mut bones = track.map_or([0.0; 4], |k| [k.start, 1.0 / k.step, k.keys as f32, rig::BONES as f32]);
        if let Some(((_, [start, rate, keys]), pieces)) = loadout.and_then(|l| Some((l.fall?, l.pieces.as_ref()?))) {
            bones = [start, rate, keys, pieces.len() as f32];
        }
        if let Some(state) = loadout.and_then(|l| l.fluid.as_ref()) {
            flows = state.uniform;
            let [start, rate, keys] = state.keys;
            bones = [start, rate, keys, 1.0];
        }
        let follow = o.figure.as_ref().map(|f| f.follow).unwrap_or_default();
        ObjectUniform {
            model0: self.model(shot, o, t0).to_cols_array_2d(),
            model1: self.model(shot, o, t1).to_cols_array_2d(),
            time: [t0, t1, window, shot.moment],
            bones,
            fx: [follow.drag, if resting { 0.0 } else { follow.wind }, follow.gusts, o.splat_scale],
            wind: follow.wind_direction.normalize_or_zero().extend(0.0).to_array(),
            look: [o.gain.exp2(), o.opacity, o.highlights, o.emission.exp2()],
            counts: [packed(o.tint), active.len() as u32, index, o.id as u32],
            flows,
        }
    }

    /// World to clip space through the middle of the lens.
    pub fn picture_matrix(shot: &Shot, t: f32) -> Mat4 {
        let s = shot.moves.at(&shot.camera, t, shot.camera.window());
        shot.camera.view_projection(&s.pose, s.focal, s.focus, Vec2::ZERO, Vec2::ZERO, 1.0)
    }
}

/// A colour in one word, as `unpack4x8unorm` reads it.
fn packed(c: Vec3) -> u32 {
    let c = (c.clamp(Vec3::ZERO, Vec3::ONE) * 255.0).round();
    u32::from_le_bytes([c.x as u8, c.y as u8, c.z as u8, 255])
}

/// Step through 0..n in golden-ratio strides: a permutation whose every prefix
/// is spread evenly.
fn scrambled(i: u32, n: u32) -> u32 {
    fn gcd(a: u32, b: u32) -> u32 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    let mut stride = ((n as f64 * 0.618_033_988_75) as u32).max(1);
    while gcd(stride, n) != 1 {
        stride += 1;
    }
    (i as u64 * stride as u64 % n as u64) as u32
}

/// Four-dimensional additive recurrence (Roberts' R4).
fn quasi_random(i: u32) -> [f32; 4] {
    const PHI: f64 = 1.167_303_978_261_418_7;
    let mut a = 1.0;
    std::array::from_fn(|_| {
        a /= PHI;
        (0.5 + a * (i as f64 + 1.0)).fract() as f32
    })
}

/// Pixel size of a picture with the camera's proportions.
pub fn picture_size(camera: &optics::Camera, long_side: u32) -> (u32, u32) {
    let g = camera.gate();
    let k = long_side as f32 / g.x.max(g.y);
    ((g.x * k).round() as u32, (g.y * k).round() as u32)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn every_slice_of_time_is_used_once() {
        for n in [1u32, 2, 7, 96, 256, 1000] {
            let mut seen: Vec<u32> = (0..n).map(|i| scrambled(i, n)).collect();
            seen.sort_unstable();
            assert_eq!(seen, (0..n).collect::<Vec<_>>());
        }
    }

    /// None where there is no graphics card, as on a build server.
    pub fn engine() -> Option<Engine> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))?;
        let wanted = wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() };
        let (device, queue) = pollster::block_on(adapter.request_device(&wanted, None)).ok()?;
        Some(Engine::new(Renderer::new(device.into(), queue.into())))
    }

    fn picture(engine: &mut Engine, project: &crate::project::Project, long_side: u32, total: u32) -> (u32, u32, Vec<[f32; 3]>) {
        let shot = &project.shot;
        engine.sync(shot);
        assert!(engine.messages.is_empty(), "{:?}", engine.messages);
        let (w, h) = picture_size(&shot.camera, long_side);
        let mut film = engine.renderer.film(w, h).unwrap();
        engine.expose(&mut film, shot, View::Exposure, total, total);
        let settings = project.develop.uniform(&shot.camera, shot.light.scene_ev, w, h, film.samples as f32);
        (w, h, engine.renderer.print(&film, &settings).unwrap())
    }

    fn brightness(engine: &mut Engine, project: &crate::project::Project) -> f32 {
        let (_, _, pixels) = picture(engine, project, 240, 32);
        pixels.iter().map(|p| p[1]).sum::<f32>() / pixels.len() as f32
    }

    #[test]
    fn lamps_light_other_objects() {
        use crate::splat::props::Prop;
        let Some(mut engine) = engine() else {
            eprintln!("skipped: no graphics card");
            return;
        };
        let mut project = crate::project::Project::default();
        project.shot.light.room = -12.0;
        project.shot.light.background = 0.0;
        // Only the lit surfaces can brighten the picture: the lamp itself is unseen.
        let mut lamp = Object::new(9, "Lamp", Source::Light { radius: 0.02 });
        lamp.placement.position = Vec3::new(0.0, 1.5, 1.5);
        lamp.opacity = 0.0;
        let strength = lamp.throw.take();
        assert!(strength.is_some(), "new lamps light other things");
        project.shot.objects.push(lamp);
        let dark = brightness(&mut engine, &project);
        project.shot.objects[2].throw = strength;
        let lit = brightness(&mut engine, &project);
        // Most of the frame is empty and black, so compare rather than expect a level.
        assert!(lit > dark * 2.0, "dark {dark}, lit {lit}");
        project.shot.objects[2].placement.position.y = 12.0;
        let far = brightness(&mut engine, &project);
        assert!(far < dark + (lit - dark) * 0.3, "dark {dark}, lit {lit}, far {far}");
        project.shot.objects[2].visible = false;
        let off = brightness(&mut engine, &project);
        assert!((off - dark).abs() < dark * 0.1, "dark {dark}, switched off {off}");
        // Lamps that are part of a built-in object work the same way.
        project.shot.objects[2] = Object::from_shelf(9, Prop::StreetLamp);
        let street = brightness(&mut engine, &project);
        assert!(street > dark * 1.2, "dark {dark}, street lamp {street}");
    }

    #[test]
    fn lamps_cast_shadows() {
        use crate::splat::props::Prop;
        let Some(mut engine) = engine() else {
            eprintln!("skipped: no graphics card");
            return;
        };
        let mut project = crate::project::Project::default();
        project.shot.light.room = -12.0;
        project.shot.light.background = 0.0;
        project.shot.camera.pose.pitch = -0.2;
        project.shot.objects.remove(1);
        // Low, so that light grazes the floor, where false shadows show first.
        let mut lamp = Object::new(9, "Lamp", Source::Light { radius: 0.02 });
        lamp.placement.position = Vec3::new(0.0, 0.8, -1.5);
        lamp.opacity = 0.0;
        lamp.throw = Some(8.0);
        project.shot.objects.push(lamp);
        let mut both = |project: &mut crate::project::Project| {
            [false, true].map(|on| {
                project.shot.objects[1].shadows = on;
                brightness(&mut engine, project)
            })
        };
        let [without, with] = both(&mut project);
        assert!(with > without * 0.93, "the empty floor shadows itself: {without} became {with}");
        // Between the lamp and the camera, throwing its shadow forwards.
        let mut plinth = Object::from_shelf(10, Prop::Plinth);
        plinth.placement.position = Vec3::new(0.0, 0.0, -0.9);
        project.shot.objects.push(plinth);
        let [without, with] = both(&mut project);
        assert!(with < without * 0.9, "no shadow behind the plinth: {without} became {with}");
    }

    #[test]
    fn meshes_look_like_their_splats() {
        let Some(mut engine) = engine() else {
            eprintln!("skipped: no graphics card");
            return;
        };
        let mut project = crate::project::Project::default();
        project.shot.light.background = 0.0;
        project.shot.objects.push(Object::from_scan(9, scans::scan("cat").unwrap()));
        project.shot.objects.push(Object::from_person(10, scans::person("man_suit").unwrap()));
        // By room light, by a lamp with shadows, and by flash.
        let mut lamp = Object::new(11, "Lamp", Source::Light { radius: 0.03 });
        lamp.placement.position = Vec3::new(0.3, 1.8, 1.8);
        lamp.opacity = 0.0;
        for light in 0..3 {
            if light == 1 {
                project.shot.light.room = -12.0;
                project.shot.objects.push(lamp.clone());
            } else if light == 2 {
                project.shot.objects.pop();
                project.shot.light.flash.on = true;
            }
            let [splats, mesh] = [false, true].map(|mesh| {
                for o in &mut project.shot.objects {
                    o.mesh = mesh && o.source.has_both();
                }
                brightness(&mut engine, &project)
            });
            assert!((mesh / splats).log2().abs() < 0.6, "light {light}: splats {splats}, mesh {mesh}");
        }
    }

    /// Splats left, mesh right, in target/previews/both.
    fn compare(share: usize) {
        use crate::{optics::Pose, project::Project, splat::{props::*, shapes}};
        let mut engine = engine().expect("a graphics card");
        let folder = std::path::Path::new("target/previews/both");
        std::fs::create_dir_all(folder).unwrap();
        let mut all: Vec<(String, Project)> = vec![("default".into(), Project::default())];
        let empty = || {
            let mut p = Project::default();
            p.shot.objects.truncate(1);
            p.shot.camera.shutter = 0.3;
            p
        };
        for scan in scans::SCANS {
            let mut p = empty();
            p.shot.objects.push(Object::from_scan(9, scan));
            if scan.is_room() {
                p.shot.objects[0].visible = false;
                p.shot.camera.focal = 28.0;
                p.shot.camera.pose = Pose::look_at(Vec3::new(0.0, 1.6, 4.8), Vec3::new(0.0, 2.6, -5.0));
            } else if !scan.lamps().is_empty() {
                p.shot.light.room = -4.0;
            }
            all.push((scan.key.replace('/', "_"), p));
        }
        for person in scans::PEOPLE {
            let mut p = empty();
            p.shot.camera.shutter = 0.01;
            p.shot.light.room = 6.6;
            let mut o = Object::from_person(9, person);
            o.placement.position.x = 0.0;
            o.figure.as_mut().unwrap().motion = crate::motion::body::BodyMotion::preset("Walk");
            p.shot.objects.push(o);
            all.push((format!("person_{}", person.key), p));
        }
        for &shape in shapes::CHURCH.iter().chain(shapes::SHAPES) {
            let mut p = empty();
            p.shot.objects.push(Object::from_shape(9, shape));
            p.shot.camera.pose = Pose::look_at(Vec3::new(1.5, 2.2, 7.5), Vec3::new(0.0, 1.7, -1.0));
            if !shape.lamps().is_empty() {
                p.shot.light.room = -4.0;
            }
            all.push((format!("shape_{}", shape.name().replace(' ', "_")), p));
        }
        for &prop in THINGS.iter().chain(LAMPS).chain(SETS) {
            let mut p = empty();
            p.shot.objects.push(Object::from_shelf(9, prop));
            if LAMPS.contains(&prop) {
                p.shot.light.room = -4.0;
            }
            all.push((format!("prop_{prop:?}"), p));
        }
        let only = std::env::var("ONLY").unwrap_or_default();
        all.retain(|(name, _)| only.is_empty() || only.split(',').any(|o| o == name));
        for (name, mut p) in all.into_iter().skip(share).step_by(4) {
            let sides = [false, true].map(|mesh| {
                for o in &mut p.shot.objects {
                    o.mesh = mesh && o.source.has_both();
                }
                let picture = picture(&mut engine, &p, 480, 96);
                let mut film = engine.renderer.film(1100, 733).unwrap();
                engine.expose(&mut film, &p.shot, View::Exposure, 32, 32);
                engine.renderer.distance_at(&film, 0.5, 0.5);
                let start = std::time::Instant::now();
                engine.expose(&mut film, &p.shot, View::Exposure, 256, 288);
                engine.renderer.distance_at(&film, 0.5, 0.5);
                println!("{name}, {}: {:.2} ms per instant", if mesh { "mesh" } else { "splats" }, start.elapsed().as_secs_f32() * 1000.0 / 256.0);
                picture
            });
            let (w, h, _) = sides[0];
            let mut out = image::RgbImage::new(w * 2, h);
            for (k, (_, _, pixels)) in sides.iter().enumerate() {
                for (i, v) in pixels.iter().enumerate() {
                    out.put_pixel(i as u32 % w + k as u32 * w, i as u32 / w, image::Rgb(v.map(|v| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8)));
                }
            }
            out.save(folder.join(format!("{name}.png"))).unwrap();
        }
    }

    #[test]
    #[ignore = "makes pictures to look at"]
    fn compare_0() {
        compare(0);
    }

    #[test]
    #[ignore = "makes pictures to look at"]
    fn compare_1() {
        compare(1);
    }

    #[test]
    #[ignore = "makes pictures to look at"]
    fn compare_2() {
        compare(2);
    }

    #[test]
    #[ignore = "makes pictures to look at"]
    fn compare_3() {
        compare(3);
    }

    #[test]
    fn things_fall_and_break_in_the_picture() {
        use crate::{motion::physics::Physics, project::Project, splat::props::Prop};
        let Some(mut engine) = engine() else { return };
        for mesh in [false, true] {
            let mut p = Project::default();
            p.shot.objects.truncate(1);
            let mut bust = Object::from_shelf(7, Prop::Bust);
            bust.mesh = mesh;
            let (physics, lift) = Physics::preset("Drop and break", 1.6);
            bust.physics = Some(physics);
            bust.placement.position.y = lift;
            p.shot.objects.push(bust);
            engine.sync(&p.shot);
            assert!(!engine.sync(&p.shot), "nothing changes by itself");
            let loadout = &engine.loadouts[&7];
            assert!(loadout.pieces.as_ref().unwrap().len() > 30 && loadout.fall.is_some());
            let before = engine.model(&p.shot, &p.shot.objects[1], 0.0);
            assert!((before.w_axis.y - lift).abs() < 0.02);
            // In pieces on the ground, not in one place.
            let ends: Vec<Vec3> = {
                p.shot.moment = 4.0;
                engine.sync(&p.shot);
                let n = engine.nature.as_ref().unwrap();
                let count = n.simulation.pieces(7);
                (0..count).map(|i| n.simulation.moved(7, i, 4.0).unwrap().0.w_axis.truncate()).collect()
            };
            assert!(ends.iter().any(|e| e.distance(ends[0]) > 0.3));
        }
        engine.sync(&Project::default().shot);
        assert!(engine.nature.is_none());
    }

    #[test]
    fn dominoes_all_fall() {
        use crate::{project::Project, splat::shapes::LOOSE};
        let Some(mut engine) = engine() else { return };
        let mut p = Project::default();
        p.shot.objects = vec![Object::from_shape(7, LOOSE[0])];
        p.shot.moment = 6.0;
        engine.sync(&p.shot);
        let n = engine.nature.as_ref().unwrap();
        for i in 0..n.simulation.pieces(7) {
            let up = n.simulation.moved(7, i, 6.0).unwrap().0.transform_vector3(Vec3::Y);
            assert!(up.y < 0.7, "number {i} still stands");
        }
    }

    #[test]
    fn water_flows_and_goes_around_things() {
        use crate::{motion::{fluid, path::PathKind}, project::Project};
        let Some(mut engine) = engine() else { return };
        for name in fluid::PRESETS.iter().flat_map(|p| p.1) {
            let mut p = Project::default();
            p.shot.objects = vec![Object::from_fluid(7, name)];
            p.shot.light.background = 0.0;
            p.shot.moment = 10.0;
            let (_, _, there) = picture(&mut engine, &p, 160, 16);
            p.shot.objects[0].visible = false;
            let (_, _, gone) = picture(&mut engine, &p, 160, 16);
            assert!(there.iter().zip(&gone).any(|(a, b)| (0..3).any(|i| (a[i] - b[i]).abs() > 0.05)), "{name} is not seen");
        }
        let mut p = Project::default();
        p.shot.objects.push(Object::from_fluid(7, "Fountain"));
        assert!(engine.sync(&p.shot));
        assert!(!engine.sync(&p.shot), "nothing changes by itself");
        p.shot.objects.last_mut().unwrap().path.kind = PathKind::Lissajous;
        assert!(engine.sync(&p.shot));
        assert!(engine.loadouts[&7].fluid.as_ref().unwrap().keys[2] > 2.0, "it remembers where the opening was");
    }

    /// Everything that flows and falls, in target/previews/nature.
    fn natural(share: usize) {
        use crate::{motion::{fluid, physics::{self, Physics}}, optics::Pose, project::Project, splat::{props::Prop, shapes}};
        let mut engine = engine().expect("a graphics card");
        let folder = std::path::Path::new("target/previews/nature");
        std::fs::create_dir_all(folder).unwrap();
        let empty = |seconds: f32| {
            let mut p = Project::default();
            p.shot.objects.truncate(1);
            p.shot.objects[0].mesh = true;
            p.shot.camera.shutter = seconds;
            p.shot.camera.pose = Pose::look_at(Vec3::new(0.3, 1.5, 5.0), Vec3::new(0.3, 0.9, 0.0));
            p.shot.light.scene_ev = 3.3 - seconds.log2();
            p.develop.film = 10;
            p
        };
        let mut all: Vec<(String, Project)> = Vec::new();
        for name in fluid::PRESETS.iter().flat_map(|p| p.1) {
            for seconds in [0.02, 1.0] {
                let mut p = empty(seconds);
                p.shot.objects.push(Object::from_fluid(9, name));
                p.shot.moment = 10.0;
                if ["Fire", "Sparks"].contains(name) {
                    p.shot.light.room = -4.0;
                }
                if ["Fountain", "River of colours", "Smoke", "Rain", "Pouring paint"].contains(name) {
                    let mut ball = Object::from_shelf(8, Prop::Bust);
                    ball.mesh = true;
                    ball.placement.position = match *name {
                        "River of colours" => Vec3::new(0.2, -0.4, -0.5),
                        "Smoke" => Vec3::new(1.0, 0.4, -0.2),
                        "Pouring paint" => Vec3::new(1.0, -0.6, 0.0),
                        _ => Vec3::new(1.35, 0.0, -0.2),
                    };
                    p.shot.objects.push(ball);
                }
                all.push((format!("{name} {seconds}"), p));
            }
        }
        for name in physics::PRESETS {
            for (seconds, moment) in [(0.01, 0.45), (0.01, 0.9), (1.5, 0.0)] {
                let mut p = empty(seconds);
                let mut o = Object::from_shelf(9, Prop::Bust);
                o.mesh = true;
                o.placement.position = Vec3::new(0.2, 0.0, 0.0);
                let (physics, lift) = Physics::preset(name, 1.6);
                o.physics = Some(physics);
                o.placement.position.y += lift;
                p.shot.objects.push(o);
                p.shot.moment = moment;
                all.push((format!("{name} {seconds} at {moment}"), p));
            }
        }
        for &shape in shapes::LOOSE {
            for (seconds, moment) in [(0.01, 0.0), (0.01, 0.9), (0.01, 5.0), (3.0, 0.0)] {
                let mut p = empty(seconds);
                let mut o = Object::from_shape(9, shape);
                o.mesh = seconds < 1.0;
                p.shot.objects.push(o);
                if matches!(shape, shapes::Shape::Bricks { .. } | shapes::Shape::Tower { .. }) {
                    let mut ball = Object::from_shelf(10, Prop::Ball);
                    ball.placement.position = Vec3::new(-0.3, 0.9, 2.2);
                    ball.physics = Some(Physics { velocity: Vec3::new(0.6, 2.0, -7.0), density: 3000.0, ..Default::default() });
                    p.shot.objects.push(ball);
                }
                p.shot.moment = moment;
                all.push((format!("{} {seconds} at {moment}", shape.name()), p));
            }
        }
        let only = std::env::var("ONLY").unwrap_or_default();
        all.retain(|(name, _)| only.is_empty() || only.split(',').any(|o| name.starts_with(o)));
        for (name, p) in all.into_iter().skip(share).step_by(4) {
            let start = std::time::Instant::now();
            engine.sync(&p.shot);
            let ready = start.elapsed();
            let (w, h, pixels) = picture(&mut engine, &p, 600, 128);
            println!("{name}: {:.0} ms to prepare, {:.2} ms per instant", ready.as_secs_f32() * 1e3, (start.elapsed() - ready).as_secs_f32() * 1e3 / 128.0);
            let bytes = pixels.iter().flatten().map(|v| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8).collect();
            image::RgbImage::from_raw(w, h, bytes).unwrap().save(folder.join(format!("{}.png", name.replace(' ', "_")))).unwrap();
        }
    }

    #[test]
    #[ignore = "makes pictures to look at"]
    fn natural_0() {
        natural(0);
    }

    #[test]
    #[ignore = "makes pictures to look at"]
    fn natural_1() {
        natural(1);
    }

    #[test]
    #[ignore = "makes pictures to look at"]
    fn natural_2() {
        natural(2);
    }

    #[test]
    #[ignore = "makes pictures to look at"]
    fn natural_3() {
        natural(3);
    }

    /// `cargo test previews -- --ignored` puts pictures in target/previews.
    #[test]
    #[ignore = "makes pictures to look at"]
    fn previews() {
        use crate::{motion::path::PathKind, optics::Pose, project::Project, splat::{props::*, scans, shapes}};
        let mut engine = engine().expect("a graphics card");
        let folder = std::path::Path::new("target/previews");
        std::fs::create_dir_all(folder).unwrap();
        let mut save = |name: &str, project: &Project| {
            let (w, h, pixels) = picture(&mut engine, project, 720, 128);
            let bytes = pixels.iter().flatten().map(|v| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8).collect();
            image::RgbImage::from_raw(w, h, bytes).unwrap().save(folder.join(name)).unwrap();
        };
        save("default.png", &Project::default());
        let empty = || {
            let mut p = Project::default();
            p.shot.objects.truncate(1);
            p
        };
        for scan in scans::SCANS {
            let mut p = Project::default();
            p.shot.objects.push(Object::from_scan(9, scan));
            if scan.is_room() {
                p.shot.objects[0].visible = false;
                p.shot.camera.focal = 28.0;
                p.shot.camera.pose = Pose::look_at(Vec3::new(0.0, 1.6, 4.8), Vec3::new(0.0, 2.6, -5.0));
                save(&format!("{}_bright.png", scan.key.replace('/', "_")), &p);
            }
            if !scan.lamps().is_empty() {
                p.shot.light.room = -5.0;
            }
            save(&format!("scan_{}.png", scan.key.replace('/', "_")), &p);
        }
        for person in scans::PEOPLE {
            let mut p = empty();
            p.shot.camera.shutter = 0.01;
            p.shot.light.room = 6.6;
            let mut still = Object::from_person(8, person);
            still.placement.position.x = -0.8;
            let mut moving = Object::from_person(9, person);
            moving.placement.position.x = 0.7;
            moving.figure.as_mut().unwrap().motion = crate::motion::body::BodyMotion::preset("Walk");
            p.shot.moment = 0.3;
            p.shot.objects.extend([still, moving]);
            save(&format!("person_{}.png", person.key), &p);
        }
        for &shape in shapes::CHURCH.iter().chain(shapes::SHAPES) {
            let mut p = empty();
            p.shot.objects.push(Object::from_shape(9, shape));
            p.shot.camera.pose = Pose::look_at(Vec3::new(1.5, 2.2, 7.5), Vec3::new(0.0, 1.7, -1.0));
            if !shape.lamps().is_empty() {
                p.shot.light.room = -5.0;
            }
            save(&format!("shape_{}.png", shape.name().replace(' ', "_")), &p);
        }
        for room in [0.0, -4.0] {
            let mut p = Project::default();
            p.shot.objects[0].visible = false;
            p.shot.objects.extend(crate::project::church(20));
            p.shot.light.room = room;
            p.shot.camera.focal = 28.0;
            p.shot.camera.pose = Pose::look_at(Vec3::new(0.0, 1.6, 3.6), Vec3::new(0.0, 2.6, -6.0));
            p.shot.objects[1].placement.position.z = -2.5;
            save(&format!("church{room}.png"), &p);
        }
        for &prop in THINGS.iter().chain(LAMPS).chain(SETS) {
            let mut p = Project::default();
            p.shot.objects.push(Object::from_shelf(9, prop));
            if LAMPS.contains(&prop) || prop == Prop::Stars {
                p.shot.light.room = -5.0;
            }
            if prop == Prop::Stars {
                p.shot.camera.pose.pitch = 0.35;
            }
            save(&format!("{prop:?}.png"), &p);
        }
        for shadows in [false, true] {
            // Lit from behind and from the side, low and high.
            for (name, prop, at) in [("behind", Prop::Bulb, Vec3::new(0.6, 1.5, -1.6)), ("lantern", Prop::Lantern, Vec3::new(0.8, 0.0, -0.5)), ("side", Prop::Bulb, Vec3::new(-1.6, 1.6, 0.4))] {
                let mut p = Project::default();
                p.shot.light.room = -7.0;
                p.shot.camera.pose.pitch -= 0.06;
                p.shot.objects.push(Object::from_shelf(8, Prop::Bust));
                let mut lamp = Object::from_shelf(9, prop);
                lamp.placement.position = at;
                lamp.shadows = shadows;
                lamp.throw = Some(7.0);
                p.shot.objects.push(lamp);
                save(&format!("shadow_{name}_{}.png", if shadows { "on" } else { "off" }), &p);
            }
        }
        let mut p = Project::default();
        p.shot.light.room = -5.0;
        let mut light = Object::new(9, "Light", Source::Light { radius: 0.02 });
        light.placement.position = Vec3::new(0.0, 1.2, 0.8);
        light.path.kind = PathKind::Lissajous;
        p.shot.objects.push(light);
        save("light_drawing.png", &p);
    }
}
