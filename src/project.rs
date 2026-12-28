//! Everything that is saved with a photograph.

use crate::{
    film::Develop,
    motion::{body::BodyMotion, camera::CameraMove, flow::Flow, path::Path, track::{Figure, Follow}},
    optics::Camera,
    splat::rig,
};
use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    /// `turn` stands the capture upright, facing +Z, in degrees.
    File { path: PathBuf, turn: Vec3 },
    Mannequin { dress: bool },
    Stage,
    Light { radius: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    pub position: Vec3,
    /// Degrees.
    pub rotation: Vec3,
    pub scale: f32,
}

impl Default for Placement {
    fn default() -> Self {
        Self { position: Vec3::ZERO, rotation: Vec3::ZERO, scale: 1.0 }
    }
}

impl Placement {
    pub fn turn(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(Vec3::splat(self.scale), turn_quat(self.rotation), Vec3::ZERO)
    }
}

pub fn turn_quat(degrees: Vec3) -> Quat {
    let r = degrees * (std::f32::consts::PI / 180.0);
    Quat::from_euler(EulerRot::YXZ, r.y, r.x, r.z)
}

/// Follow a joint of another object, for lights held in a hand.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attach {
    pub object: u64,
    pub joint: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub source: Source,
    pub placement: Placement,
    pub path: Path,
    pub attach: Option<Attach>,
    pub figure: Option<Figure>,
    pub flows: Vec<Flow>,
    /// Stops above scene white. Only for lights.
    pub emission: f32,
    /// Stops of brightness correction.
    pub gain: f32,
    pub opacity: f32,
    pub splat_scale: f32,
    /// Extra energy for clipped highlights.
    pub highlights: f32,
}

impl Object {
    pub fn new(id: u64, name: impl Into<String>, source: Source) -> Self {
        Self {
            id,
            name: name.into(),
            visible: true,
            source,
            placement: Placement::default(),
            path: Path::default(),
            attach: None,
            figure: None,
            flows: Vec::new(),
            emission: 6.0,
            gain: 0.0,
            opacity: 1.0,
            splat_scale: 1.0,
            highlights: 0.0,
        }
    }

    pub fn is_light(&self) -> bool {
        matches!(self.source, Source::Light { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flash {
    pub on: bool,
    /// Metres at ISO 100.
    pub guide_number: f32,
    pub pulses: u32,
    /// Position of the first and last pulse in the open time of the shutter.
    pub first: f32,
    pub last: f32,
}

impl Default for Flash {
    fn default() -> Self {
        Self { on: false, guide_number: 24.0, pulses: 1, first: 0.0, last: 1.0 }
    }
}

impl Flash {
    /// Seconds after the shutter starts to open. `travel` keeps the pulse
    /// inside the time the whole frame is uncovered, when there is one.
    pub fn time(&self, index: u32, shutter: f32, travel: f32) -> f32 {
        let n = self.pulses.max(1);
        let k = if n == 1 { self.first } else { self.first + (self.last - self.first) * (index % n) as f32 / (n - 1) as f32 };
        if shutter > travel { travel + (shutter - travel) * k } else { shutter * k }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Light {
    /// Brightness of the scene as an exposure value at ISO 100.
    pub scene_ev: f32,
    /// Brightness of empty space, relative to scene white.
    pub background: f32,
    pub flash: Flash,
}

impl Default for Light {
    fn default() -> Self {
        Self { scene_ev: 3.3, background: 0.004, flash: Flash::default() }
    }
}

/// What the exposure depends on. Changing any of it starts a new one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub objects: Vec<Object>,
    pub camera: Camera,
    pub moves: CameraMove,
    pub light: Light,
    /// Scene time at which the shutter opens: the decisive moment.
    pub moment: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub shot: Shot,
    pub develop: Develop,
    /// Long side of the final picture, pixels.
    pub picture_size: u32,
    /// Instants in the final picture.
    pub picture_samples: u32,
}

pub fn figure(rest: rig::Rest, motion: BodyMotion) -> Figure {
    Figure { rest, motion, clip: None, follow: Follow::default() }
}

impl Default for Project {
    fn default() -> Self {
        let stage = Object::new(1, "Stage", Source::Stage);
        let mut dancer = Object::new(2, "Dancer", Source::Mannequin { dress: true });
        let mut body = figure(crate::splat::procedural::mannequin_rest(), BodyMotion::preset("Dance"));
        body.follow.springs = true;
        dancer.figure = Some(body);
        let camera = Camera { shutter: 1.0, f_number: 5.6, focus: 5.0, ..Default::default() };
        Self {
            shot: Shot { objects: vec![stage, dancer], camera, moves: CameraMove::default(), light: Light::default(), moment: 0.0 },
            develop: Develop::default(),
            picture_size: 3000,
            picture_samples: 512,
        }
    }
}

impl Project {
    pub fn next_id(&self) -> u64 {
        self.shot.objects.iter().map(|o| o.id).max().unwrap_or(0) + 1
    }
}
