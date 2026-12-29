//! Turns a description of a photograph into instants for the GPU.

use crate::{
    motion::{clip::Clip, flow::{Flow, MAX_FLOWS}, track::{BoneTrack, Figure}},
    optics::{self, sample_pupil, OVERSCAN},
    project::{turn_quat, Object, Shot, Source},
    render::*,
    splat::{load, mesh::Model, model, procedural, rig, scans, solid, Cloud},
};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{mpsc, Arc},
};

type Loaded = (u64, Source, Result<Model, String>);

/// A model with everything derived from it.
struct Loadout {
    source: Source,
    mesh: bool,
    model: Option<Model>,
    gpu: Option<GpuModel>,
    bound_to: Option<rig::Rest>,
    /// The figure, moment and window the track was baked for.
    baked_for: Option<(Figure, f32, f32)>,
    track: Option<BoneTrack>,
}

/// Which slice of the exposure to look at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    /// One frozen moment, 0..1 through the exposure.
    Moment(f32),
    Exposure,
}

pub struct Engine {
    pub renderer: Renderer,
    loadouts: HashMap<u64, Loadout>,
    clips: HashMap<PathBuf, Option<Arc<Clip>>>,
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

impl Engine {
    pub fn new(renderer: Renderer) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self { renderer, loadouts: HashMap::new(), clips: HashMap::new(), sender, receiver, loading: 0, rest_pose_of: None, messages: vec![] }
    }

    /// The splats of an object, or the corners of its mesh.
    pub fn cloud(&self, id: u64) -> Option<&Cloud> {
        self.loadouts.get(&id)?.model.as_ref().map(|m| m.body())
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
                Ok(model) => loadout.model = Some(model),
                Err(e) => self.messages.push(e),
            }
        }
        self.loadouts.retain(|id, _| shot.objects.iter().any(|o| o.id == *id));

        let window = shot.camera.window();
        for object in &shot.objects {
            if self.loadouts.get(&object.id).is_none_or(|l| l.source != object.source || l.mesh != object.mesh) {
                let solid = object.mesh;
                let model = match &object.source {
                    Source::Mannequin { dress } => Some(if solid { solid::mannequin(*dress).into() } else { procedural::mannequin(*dress).into() }),
                    Source::Stage => Some(if solid { solid::stage().into() } else { procedural::stage().into() }),
                    Source::Light { radius } => Some(procedural::orb(*radius).into()),
                    Source::Prop(prop) => Some(if solid { prop.model() } else { prop.cloud().into() }),
                    Source::Shape(shape) => Some(if solid { shape.model() } else { shape.cloud().into() }),
                    Source::Scan(key) => on_shelf(scans::scan(key).map(|s| if solid { s.model() } else { s.cloud().into() }), key, &mut self.messages),
                    Source::Person(key) => on_shelf(scans::person(key).map(|p| if solid { p.model() } else { p.cloud().into() }), key, &mut self.messages),
                    Source::File { path, turn } => {
                        self.load_in_background(object.id, path.clone(), *turn);
                        None
                    }
                };
                let loadout = Loadout { source: object.source.clone(), mesh: solid, model, gpu: None, bound_to: None, baked_for: None, track: None };
                self.loadouts.insert(object.id, loadout);
                changed = true;
            }

            let clip = object.figure.as_ref().and_then(|f| f.clip.as_ref()).map(|c| c.file.clone()).and_then(|f| self.clip(&f));
            let loadout = self.loadouts.get_mut(&object.id).unwrap();
            let Some(model) = &loadout.model else { continue };

            let rest = object.figure.as_ref().map(|f| f.rest);
            if loadout.gpu.is_none() || loadout.bound_to != rest {
                loadout.bound_to = rest;
                loadout.baked_for = None;
                changed = true;
                match self.renderer.upload(model, |cloud| rest.map(|r| rig::bind(cloud, &r))) {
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
                    let wanted = Some((figure.clone(), shot.moment, window));
                    if loadout.baked_for != wanted {
                        let track = BoneTrack::bake(figure, clip.as_deref(), shot.moment, window);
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

    fn track(&self, id: u64) -> Option<&BoneTrack> {
        if self.rest_pose_of == Some(id) {
            return None;
        }
        self.loadouts.get(&id)?.track.as_ref()
    }

    /// Object to world, `t` seconds after the shutter opened.
    pub fn model(&self, shot: &Shot, object: &Object, t: f32) -> Mat4 {
        self.model_inner(shot, object, t, true)
    }

    fn model_inner(&self, shot: &Shot, object: &Object, t: f32, follow: bool) -> Mat4 {
        let own = object.path.at(shot.moment + t) * object.placement.turn();
        let offset = Mat4::from_translation(object.placement.position);
        if let Some(attach) = object.attach.filter(|_| follow) {
            if let Some(host) = shot.objects.iter().find(|o| o.id == attach.object && o.id != object.id) {
                if let Some(figure) = &host.figure {
                    let joint = attach.joint.min(rig::JOINTS - 1);
                    let p = self.track(host.id).map_or(figure.rest[joint], |k| k.joint(joint, t));
                    let world = self.model_inner(shot, host, t, false).transform_point3(p);
                    return Mat4::from_translation(world) * offset * own;
                }
            }
        }
        offset * own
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
                moves: o.figure.is_some() || !o.flows.is_empty() || o.attach.is_some() || o.path.kind != crate::motion::path::PathKind::Still,
            })
            .collect();
        while left > 0 {
            let batch = left.min(MAX_BATCH as u32);
            let instants: Vec<Instant> = (0..batch).map(|k| self.instant(film, shot, view, film.samples + k, total)).collect();
            self.renderer.expose(film, &draws, &instants);
            left -= batch;
        }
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
            };
            let pulses = if matches!(view, View::Exposure) { flash.pulses.max(1) } else { 1 };
            let energy = flash.guide_number.powi(2) / (shot.light.scene_ev.exp2() * cam.shutter);
            (t, t, total as f32 / flash_total.max(1) as f32 * pulses as f32 * energy)
        } else {
            let strata = (total - flash_total).max(1);
            let nth = if flash.on { index - index / 4 } else { index };
            let gain = total as f32 / strata as f32;
            match view {
                View::Moment(k) => (k * window, k * window, gain),
                View::Exposure => {
                    // Every slice of time is visited exactly once, in an order
                    // that covers the whole exposure from the first few.
                    let slice = scrambled(nth, strata);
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
        // Lamps are out while the flash fires.
        let [lamps0, lamps1, lamp_tint, lamp_info] = if lit { self.lamps(shot, t0, t1, index) } else { [[[0.0; 4]; MAX_LAMPS]; 4] };
        let [z, around, spin, _] = quasi_random(index.wrapping_add(1));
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
        let follow = o.figure.as_ref().map(|f| f.follow).unwrap_or_default();
        ObjectUniform {
            model0: self.model(shot, o, t0).to_cols_array_2d(),
            model1: self.model(shot, o, t1).to_cols_array_2d(),
            time: [t0, t1, window, shot.moment],
            bones: track.map_or([0.0; 4], |k| [k.start, 1.0 / k.step, k.keys as f32, rig::BONES as f32]),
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
