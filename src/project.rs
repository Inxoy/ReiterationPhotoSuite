//! Everything that is saved with a photograph.

use crate::{
    film::Develop,
    motion::{body::BodyMotion, camera::CameraMove, flow::Flow, fluid::Fluid, path::Path, physics::Physics, track::{Figure, Follow}},
    optics::Camera,
    splat::{props::{Lamp, Prop}, rig, scans, shapes::Shape, Cloud},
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
    /// By key, from `splat::scans`.
    Scan(String),
    Person(String),
    Shape(Shape),
    Fluid(Fluid),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    pub position: Vec3,
    /// Degrees.
    pub rotation: Vec3,
    pub scale: f32,
}

impl Source {
    /// Can it be shown as triangles as well as splats?
    pub fn has_both(&self) -> bool {
        match self {
            Source::File { .. } | Source::Light { .. } | Source::Fluid(_) => false,
            Source::Prop(prop) => prop.has_mesh(),
            Source::Shape(shape) => shape.has_mesh(),
            Source::Mannequin { .. } | Source::Stage | Source::Scan(_) | Source::Person(_) => true,
        }
    }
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

fn white() -> Vec3 {
    Vec3::ONE
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub source: Source,
    /// Shown as a mesh of triangles instead of splats, where there are both.
    #[serde(default)]
    pub mesh: bool,
    /// Cannot be dragged.
    #[serde(default)]
    pub locked: bool,
    pub placement: Placement,
    pub path: Path,
    pub attach: Option<Attach>,
    pub figure: Option<Figure>,
    pub flows: Vec<Flow>,
    /// Falls, bounces and breaks. Figures cannot.
    #[serde(default)]
    pub physics: Option<Physics>,
    /// Water, smoke and falling things run into it.
    #[serde(default = "yes")]
    pub solid: bool,
    /// Stops above scene white, for the parts that glow.
    pub emission: f32,
    /// Colour of the glow, and of the light it throws.
    #[serde(default = "white")]
    pub tint: Vec3,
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
            mesh: false,
            locked: false,
            placement: Placement::default(),
            path: Path::default(),
            attach: None,
            figure: None,
            flows: Vec::new(),
            physics: None,
            solid: true,
            emission: 6.0,
            tint: Vec3::ONE,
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

    pub fn from_scan(id: u64, scan: &scans::Scan) -> Self {
        let mut o = Self::new(id, scan.name, Source::Scan(scan.key.into()));
        if scan.is_room() {
            if scan.key == "rooms/philips_pavilion" {
                // Seen from outside, where its shape shows.
                o.placement.position = Vec3::new(1.3, 0.0, -48.0);
                o.placement.rotation.y = -64.0;
            }
            if scan.key == "rooms/stair_tower" {
                // From corner to corner there is room for the camera.
                o.placement.rotation.y = -45.0;
            }
            return o;
        }
        o.placement.scale = scan.scale;
        o.set_down(&scan.cloud());
        o.placement.position.y = scan.lift;
        // Long things show themselves from the side.
        o.placement.rotation.y = match scan.key {
            "spinning_wheel" | "projector" => 60.0,
            "ray" | "shark" | "whale" | "bed" | "cannon" => -40.0,
            _ => 0.0,
        };
        o
    }

    pub fn from_fluid(id: u64, name: &str) -> Self {
        let fluid = Fluid::preset(name);
        let mut o = Self::new(id, name, Source::Fluid(fluid));
        (o.placement.position, o.placement.rotation) = Fluid::place(name);
        if name == "Fire" || name == "Sparks" {
            o.tint = Vec3::new(1.0, 0.56, 0.22);
            o.emission = if name == "Fire" { 2.6 } else { 6.0 };
        }
        o
    }

    /// Something to stand in or on. Clicks and drags go through it.
    pub fn is_scenery(&self) -> bool {
        match &self.source {
            Source::Stage | Source::Prop(Prop::Backdrop | Prop::Stars) | Source::Shape(Shape::Nave { .. } | Shape::Floor { .. }) => true,
            Source::Scan(key) => scans::scan(key).is_some_and(|s| s.is_room()),
            _ => false,
        }
    }

    /// Moves by physics.
    pub fn falls(&self) -> bool {
        self.physics.is_some() && self.figure.is_none() && self.is_thing()
    }

    /// Something to touch, not a fluid or the sky.
    fn is_thing(&self) -> bool {
        !matches!(self.source, Source::Fluid(_) | Source::Prop(Prop::Stars))
    }

    /// Stands in the way of others.
    pub fn is_solid(&self) -> bool {
        self.visible && self.solid && self.is_thing() && !self.is_light() && self.opacity > 0.05 && self.source != Source::Prop(Prop::FairyLights)
    }

    pub fn from_shape(id: u64, shape: Shape) -> Self {
        let mut o = Self::new(id, shape.name(), Source::Shape(shape));
        match shape {
            // Around the middle of the picture.
            Shape::Nave { .. } => o.placement.position.z = -3.5,
            Shape::Floor { .. } => {}
            Shape::Wall { .. } | Shape::Curtain { .. } | Shape::Organ { .. } | Shape::Arcade { .. } | Shape::Columns { .. } => o.placement.position.z = -2.0,
            Shape::Pipes { .. } => o.placement.position.z = -1.0,
            Shape::Bell { .. } => o.placement.position = Vec3::new(0.9, 1.4, -0.6),
            Shape::NeonRing { .. } => o.placement.position = Vec3::new(0.0, 0.7, -0.8),
            _ => o.set_down(&shape.cloud()),
        }
        if shape.pieces().is_some() {
            o.placement.position = Vec3::new(0.0, 0.0, -1.2);
            // Dominoes need a push, walls and towers something thrown at them.
            let (push, spin) = if let Shape::Dominoes { height, .. } = shape { crate::motion::physics::topple(height) } else { (Vec3::ZERO, Vec3::ZERO) };
            let bounce = if let Shape::Balls { .. } = shape { 0.7 } else { 0.05 };
            o.physics = Some(Physics { velocity: push, spin, bounce, ..Physics::default() });
        }
        if matches!(shape, Shape::Pipes { .. }) {
            o.emission = 3.5;
        }
        if matches!(shape, Shape::Window { .. }) {
            // Bright enough to glow, not so bright that the picture in it burns out.
            o.emission = 1.0;
            o.placement.position.y = 0.4;
        }
        o
    }

    pub fn from_person(id: u64, person: &scans::Person) -> Self {
        let mut o = Self::new(id, person.name, Source::Person(person.key.into()));
        let mut body = figure(person.rest(), BodyMotion { arms_down: 0.75, ..BodyMotion::preset("Breathing") });
        body.follow.springs = true;
        o.figure = Some(body);
        o.placement.position.x = -0.9;
        o
    }

    /// Beside a figure in the middle of the picture, or behind it when large.
    pub fn set_down(&mut self, cloud: &Cloud) {
        let (lo, hi) = cloud.bounds();
        let half = (hi - lo) * 0.5 * self.placement.scale;
        self.placement.position = if half.x > 0.8 { Vec3::new(0.0, 0.0, -1.0 - half.z) } else { Vec3::new(0.55 + half.x, 0.0, 0.2 - half.z) };
    }

    /// The points it can light other objects from, in its own space.
    pub fn lamps(&self) -> Vec<Lamp> {
        match &self.source {
            Source::Light { radius } => vec![(Vec3::ZERO, *radius)],
            Source::Prop(prop) => prop.lamps(),
            Source::Scan(key) => scans::scan(key).map_or(vec![], |s| s.lamps()),
            Source::Shape(shape) => shape.lamps(),
            Source::Fluid(fluid) => fluid.lamps(),
            _ => vec![],
        }
    }

    pub fn glows(&self) -> bool {
        // Any part of a model from a file may give light.
        let model = matches!(&self.source, Source::File { path, .. } if crate::splat::model::is_model(path));
        let burns = matches!(&self.source, Source::Fluid(f) if f.look == crate::motion::fluid::Look::Fire);
        model || burns || matches!(self.source, Source::Prop(Prop::Stars)) || !self.lamps().is_empty()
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

/// What acts on everything that falls or flows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct World {
    /// Metres per second squared. Negative falls upwards.
    pub gravity: f32,
    /// Metres per second. Moves water, smoke and snow.
    pub wind: Vec3,
    /// Solid ground at height 0, with or without something to see there.
    pub floor: bool,
}

impl Default for World {
    fn default() -> Self {
        Self { gravity: 9.81, wind: Vec3::ZERO, floor: true }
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
    #[serde(default)]
    pub world: World,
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

/// A whole church around the middle of the picture, with an organ at its end.
pub fn church(first_id: u64) -> Vec<Object> {
    let parts = [
        (Shape::Nave { bays: 5, width: 6.0, height: 7.5, bay: 3.0 }, Vec3::new(0.0, 0.0, -3.5), 0.0),
        (Shape::Organ { pipes: 41, towers: 3, width: 3.6, height: 5.4 }, Vec3::new(0.0, 0.3, -9.6), 0.0),
        (Shape::Window { width: 0.8, height: 3.4, panes: 6 }, Vec3::new(-2.4, 1.5, -10.8), 0.0),
        (Shape::Window { width: 0.8, height: 3.4, panes: 6 }, Vec3::new(2.4, 1.5, -10.8), 0.0),
        (Shape::Altar { width: 1.7, candles: 6 }, Vec3::new(0.0, 0.0, -6.2), 0.0),
        (Shape::Pews { rows: 5, length: 1.9, spacing: 0.95 }, Vec3::new(-1.75, 0.0, -1.0), 0.0),
        (Shape::Pews { rows: 5, length: 1.9, spacing: 0.95 }, Vec3::new(1.75, 0.0, -1.0), 0.0),
    ];
    let mut out = Vec::new();
    for (i, (shape, position, turn)) in parts.into_iter().enumerate() {
        let mut o = Object::from_shape(first_id + i as u64, shape);
        o.placement.position = position;
        o.placement.rotation.y = turn;
        out.push(o);
    }
    out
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
            shot: Shot { objects: vec![stage, dancer], camera, moves: CameraMove::default(), light: Light::default(), moment: 0.0, world: World::default() },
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
        old["shot"].as_object_mut().unwrap().remove("world").unwrap();
        for o in old["shot"]["objects"].as_array_mut().unwrap() {
            o.as_object_mut().unwrap().remove("throw").unwrap();
            o.as_object_mut().unwrap().remove("shadows").unwrap();
            o.as_object_mut().unwrap().remove("mesh").unwrap();
            for new in ["tint", "physics", "solid", "locked"] {
                o.as_object_mut().unwrap().remove(new).unwrap();
            }
        }
        assert_eq!(serde_json::from_value::<Project>(old).unwrap(), Project::default());
    }

    #[test]
    fn built_in_objects_survive_saving() {
        let mut p = Project::default();
        p.shot.objects.extend(church(10));
        p.shot.objects.push(Object::from_scan(90, &scans::SCANS[0]));
        p.shot.objects.push(Object::from_person(91, &scans::PEOPLE[0]));
        p.shot.objects.push(Object::from_fluid(92, "River of colours"));
        p.shot.objects.push(Object::from_shape(93, crate::splat::shapes::LOOSE[0]));
        let text = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Project>(&text).unwrap(), p);
        let mut ids: Vec<_> = p.shot.objects.iter().map(|o| o.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), p.shot.objects.len());
    }
}
