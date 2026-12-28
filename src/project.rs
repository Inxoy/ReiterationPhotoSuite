//! Everything that is saved with a photograph.

use crate::{
    film::Develop,
    motion::{body::BodyMotion, camera::CameraMove, flow::Flow, path::Path, track::{Figure, Follow}},
    optics::Camera,
    splat::{props::{Lamp, Prop}, rig},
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
    Prop(Prop),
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

fn yes() -> bool {
    true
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
    /// Stops above scene white, for the parts that glow.
    pub emission: f32,
    /// Light thrown on other objects, in stops above what a glowing ball of this
    /// size would really give. `None` only draws the glow.
    pub throw: Option<f32>,
    /// Does the light it throws cast shadows?
    #[serde(default = "yes")]
    pub shadows: bool,
    /// Stops of brightness correction.
    pub gain: f32,
    pub opacity: f32,
    pub splat_scale: f32,
    /// Extra energy for clipped highlights.
    pub highlights: f32,
}

impl Object {
    pub fn new(id: u64, name: impl Into<String>, source: Source) -> Self {
        let mut o = Self {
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
            throw: None,
            shadows: true,
            gain: 0.0,
            opacity: 1.0,
            splat_scale: 1.0,
            highlights: 0.0,
        };
        if !o.lamps().is_empty() {
            o.throw = Some(5.0);
        }
        o
    }

    pub fn from_shelf(id: u64, prop: Prop) -> Self {
        let mut o = Self::new(id, prop.name(), Source::Prop(prop));
        o.placement.position = prop.place();
        (o.placement.rotation.y, o.placement.scale) = prop.pose();
        if prop == Prop::Stars {
            // Turning slowly, so that they draw trails.
            o.path.kind = crate::motion::path::PathKind::Spin;
            o.path.rate = 0.02;
            o.emission = 6.5;
        }
        o
    }

    /// The points it can light other objects from, in its own space.
    pub fn lamps(&self) -> Vec<Lamp> {
        match &self.source {
            Source::Light { radius } => vec![(Vec3::ZERO, *radius)],
            Source::Prop(prop) => prop.lamps(),
            _ => vec![],
        }
    }

    pub fn glows(&self) -> bool {
        matches!(self.source, Source::Prop(Prop::Stars)) || !self.lamps().is_empty()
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
    /// Stops of change to the light that is already on everything. Lamps and
    /// flash are not affected.
    pub room: f32,
    pub flash: Flash,
}

impl Default for Light {
    fn default() -> Self {
        Self { scene_ev: 3.3, background: 0.004, room: 0.0, flash: Flash::default() }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_from_before_lamps_still_open() {
        let mut old = serde_json::to_value(Project::default()).unwrap();
        old["shot"]["light"].as_object_mut().unwrap().remove("room").unwrap();
        for o in old["shot"]["objects"].as_array_mut().unwrap() {
            o.as_object_mut().unwrap().remove("throw").unwrap();
            o.as_object_mut().unwrap().remove("shadows").unwrap();
        }
        assert_eq!(serde_json::from_value::<Project>(old).unwrap(), Project::default());
    }
}
