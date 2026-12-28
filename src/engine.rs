//! Turns a description of a photograph into instants for the GPU.

use crate::{
    motion::{clip::Clip, flow::{Flow, MAX_FLOWS}, track::{BoneTrack, Figure}},
    optics::{self, sample_pupil, OVERSCAN},
    project::{turn_quat, Object, Shot, Source},
    render::*,
    splat::{load, procedural, rig, Cloud},
};
use glam::{Mat4, Vec2, Vec3};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{mpsc, Arc},
};

type Loaded = (u64, Source, Result<Cloud, String>);

/// A splat cloud with everything derived from it.
struct Loadout {
    source: Source,
    cloud: Option<Cloud>,
    gpu: Option<GpuObject>,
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

impl Engine {
    pub fn new(renderer: Renderer) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self { renderer, loadouts: HashMap::new(), clips: HashMap::new(), sender, receiver, loading: 0, rest_pose_of: None, messages: vec![] }
    }

    pub fn cloud(&self, id: u64) -> Option<&Cloud> {
        self.loadouts.get(&id)?.cloud.as_ref()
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
                Ok(cloud) => loadout.cloud = Some(cloud),
                Err(e) => self.messages.push(e),
            }
        }
        self.loadouts.retain(|id, _| shot.objects.iter().any(|o| o.id == *id));

        let window = shot.camera.window();
        for object in &shot.objects {
            if self.loadouts.get(&object.id).is_none_or(|l| l.source != object.source) {
                let cloud = match &object.source {
                    Source::Mannequin { dress } => Some(procedural::mannequin(*dress)),
                    Source::Stage => Some(procedural::stage()),
                    Source::Light { radius } => Some(procedural::orb(*radius)),
                    Source::File { path, turn } => {
                        self.load_in_background(object.id, path.clone(), *turn);
                        None
                    }
                };
                let loadout = Loadout { source: object.source.clone(), cloud, gpu: None, bound_to: None, baked_for: None, track: None };
                self.loadouts.insert(object.id, loadout);
                changed = true;
            }

            let clip = object.figure.as_ref().and_then(|f| f.clip.as_ref()).map(|c| c.file.clone()).and_then(|f| self.clip(&f));
            let loadout = self.loadouts.get_mut(&object.id).unwrap();
            let Some(cloud) = &loadout.cloud else { continue };

            let rest = object.figure.as_ref().map(|f| f.rest);
            if loadout.gpu.is_none() || loadout.bound_to != rest {
                let skin = rest.map(|r| rig::bind(cloud, &r));
                loadout.bound_to = rest;
                loadout.baked_for = None;
                changed = true;
                match self.renderer.upload(&cloud.pack(skin.as_deref())) {
                    Ok(gpu) => loadout.gpu = Some(gpu),
                    Err(e) => {
                        self.messages.push(format!("{}: {e:#}", object.name));
                        // Do not try again every frame.
                        loadout.cloud = None;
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
            let result = load::load(&path, turn_quat(turn)).map_err(|e| format!("{}: {e:#}", path.display()));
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

    fn drawn<'a>(&'a self, shot: &'a Shot) -> impl Iterator<Item = (&'a Object, &'a GpuObject)> + 'a {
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
        let camera = CameraUniform {
            m0: matrix(&a),
            m1: matrix(&b),
            viewport: [dw as f32, dh as f32, lit as u32 as f32, is_flash as u32 as f32],
            eye: a.pose.position.extend(0.0).to_array(),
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

    fn object_uniform(&self, shot: &Shot, o: &Object, t0: f32, t1: f32, window: f32, index: u32) -> ObjectUniform {
        let resting = self.rest_pose_of == Some(o.id);
        let track = self.track(o.id);
        let mut flows = [FlowUniform::default(); 4];
        let active: &[Flow] = if resting { &[] } else { &o.flows[..o.flows.len().min(MAX_FLOWS)] };
        for (slot, flow) in flows.iter_mut().zip(active) {
            *slot = flow.uniform();
        }
        let follow = o.figure.as_ref().map(|f| f.follow).unwrap_or_default();
        let count = self.cloud(o.id).map_or(0, |c| c.splats.len()) as u32;
        let stops = if o.is_light() { o.emission } else { o.gain };
        ObjectUniform {
            model0: self.model(shot, o, t0).to_cols_array_2d(),
            model1: self.model(shot, o, t1).to_cols_array_2d(),
            time: [t0, t1, window, shot.moment],
            bones: track.map_or([0.0; 4], |k| [k.start, 1.0 / k.step, k.keys as f32, rig::BONES as f32]),
            fx: [follow.drag, if resting { 0.0 } else { follow.wind }, follow.gusts, o.splat_scale],
            wind: follow.wind_direction.normalize_or_zero().extend(0.0).to_array(),
            look: [stops.exp2(), o.opacity, o.highlights, o.is_light() as u32 as f32],
            counts: [count, active.len() as u32, index, o.id as u32],
            flows,
        }
    }

    /// World to clip space through the middle of the lens.
    pub fn picture_matrix(shot: &Shot, t: f32) -> Mat4 {
        let s = shot.moves.at(&shot.camera, t, shot.camera.window());
        shot.camera.view_projection(&s.pose, s.focal, s.focus, Vec2::ZERO, Vec2::ZERO, 1.0)
    }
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
mod tests {
    use super::*;

    #[test]
    fn every_slice_of_time_is_used_once() {
        for n in [1u32, 2, 7, 96, 256, 1000] {
            let mut seen: Vec<u32> = (0..n).map(|i| scrambled(i, n)).collect();
            seen.sort_unstable();
            assert_eq!(seen, (0..n).collect::<Vec<_>>());
        }
    }
}
