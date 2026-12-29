//! Things that fall, bounce, topple and break.
//!
//! The simulation has to run forwards while the exposure visits time out of
//! order, so its course is written down as it goes and looked up later. It
//! starts at scene time 0 and is continued only when a later time is wanted.

use super::track::BoneTrack;
use crate::{
    project::World,
    splat::{
        pieces::{Form, Piece},
        procedural::Rng,
        rig::{self, Rest},
    },
};
use glam::{Mat4, Quat, Vec3};
use rapier3d::prelude as rp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Physics {
    /// Scene time at which it is let go. Until then it keeps to its path.
    pub starts: f32,
    /// Metres per second.
    pub velocity: Vec3,
    /// Degrees per second about each axis.
    pub spin: Vec3,
    /// Kilograms per cubic metre.
    pub density: f32,
    pub bounce: f32,
    pub friction: f32,
    /// Breaks into this many when more than one.
    pub pieces: u32,
    /// The change of speed that breaks it, m/s. Zero breaks it when let go.
    pub strength: f32,
    /// Speed at which pieces fly apart, m/s.
    pub burst: f32,
}

impl Default for Physics {
    fn default() -> Self {
        Self { starts: 0.0, velocity: Vec3::ZERO, spin: Vec3::ZERO, density: 600.0, bounce: 0.3, friction: 0.6, pieces: 1, strength: 2.0, burst: 0.0 }
    }
}

/// Name, and how far it is lifted first.
pub const PRESETS: &[&str] = &["Fall", "Tumble", "Bounce", "Throw to the right", "Throw to the left", "Topple", "Drop and break", "Explode", "Fall to pieces"];

/// Speed and spin that tip something of this height over its edge, to +X.
pub fn topple(height: f32) -> (Vec3, Vec3) {
    let height = height.max(0.01);
    let turn = 0.8 * (9.81 / height).sqrt();
    (Vec3::X * turn * height * 0.5, Vec3::NEG_Z * turn.to_degrees())
}

impl Physics {
    /// The settings for something of this height, and how far to lift it first.
    pub fn preset(name: &str, height: f32) -> (Self, f32) {
        let d = Self::default();
        match name {
            "Tumble" => (Self { velocity: Vec3::new(0.5, 0.6, 0.0), spin: Vec3::new(140.0, 60.0, -220.0), ..d }, 1.4),
            "Bounce" => (Self { velocity: Vec3::new(0.6, 0.0, 0.0), bounce: 0.85, friction: 0.3, ..d }, 1.4),
            "Throw to the right" => (Self { velocity: Vec3::new(4.0, 2.5, 0.0), spin: Vec3::new(0.0, 0.0, -300.0), ..d }, 0.6),
            "Throw to the left" => (Self { velocity: Vec3::new(-4.0, 2.5, 0.0), spin: Vec3::new(0.0, 0.0, 300.0), ..d }, 0.6),
            "Topple" => {
                let (velocity, spin) = topple(height);
                (Self { velocity, spin, ..d }, 0.0)
            }
            "Drop and break" => (Self { spin: Vec3::new(30.0, 0.0, 50.0), pieces: 60, bounce: 0.2, ..d }, 1.4),
            "Explode" => (Self { pieces: 90, strength: 0.0, burst: 3.5, ..d }, 0.0),
            "Fall to pieces" => (Self { pieces: 70, strength: 0.0, burst: 0.15, ..d }, 0.0),
            _ => (d, 1.4),
        }
    }
}

const STEP: f32 = 1.0 / 120.0;
/// Steps for each pose that is written down.
const PER_KEY: usize = 2;
const KEY: f32 = STEP * PER_KEY as f32;
/// After this everything has come to rest, or is far away.
const LONGEST: f32 = 60.0;

/// A turn, then a shift, from where a piece was when it was let go.
#[derive(Clone, Copy)]
struct Moved(Quat, Vec3);

impl Moved {
    fn matrix(self) -> Mat4 {
        Mat4::from_rotation_translation(self.0, self.1)
    }
}

fn give(v: Vec3) -> rp::Vector {
    rp::Vector::from_array(v.to_array())
}

fn take(v: rp::Vector) -> Vec3 {
    Vec3::from_array(v.to_array())
}

fn pose(at: Vec3, turn: Quat) -> rp::Pose {
    rp::Pose::from_parts(give(at), rp::Rotation::from_array(turn.to_array()))
}

fn placed(body: &rp::RigidBody) -> (Vec3, Quat) {
    (take(body.translation()), Quat::from_array(body.rotation().to_array()).normalize())
}

/// What takes part, with everything it needs from the scene.
pub enum Part {
    /// Moves by itself.
    Free { physics: Physics, pieces: Vec<Piece>, joined: bool, first_only: bool },
    /// In the way. The shape is in the object's own space, but at its scale.
    Solid { shape: rp::SharedShape, moves: bool },
    Figure { rest: Rest },
}

/// Where things would be without physics.
pub trait Scene {
    fn matrix(&self, id: u64, time: f32) -> Mat4;
}

struct Free {
    id: u64,
    physics: Physics,
    release: Mat4,
    /// Centres in the world, when let go.
    centres: Vec<Vec3>,
    shapes: Vec<rp::SharedShape>,
    bodies: Vec<rp::RigidBodyHandle>,
    /// All pieces are still one body.
    joined: bool,
    middle: Vec3,
    loose: bool,
    speed: Vec3,
    /// For a row in which only the first is pushed: the way it faces.
    row: Option<Quat>,
    keys: Vec<Vec<Moved>>,
}

pub struct Simulation {
    world: rp::PhysicsWorld,
    free: Vec<Free>,
    movers: Vec<(u64, Mat4, rp::RigidBodyHandle)>,
    figures: Vec<(u64, Vec<rp::RigidBodyHandle>)>,
    steps: usize,
}

fn rigid(m: Mat4) -> (f32, Quat, Vec3) {
    let (scale, turn, at) = m.to_scale_rotation_translation();
    (scale.x, turn, at)
}

/// Ends of a bone in the world.
fn bone_ends(joints: &Rest, bone: usize, m: Mat4) -> (Vec3, Vec3) {
    (m.transform_point3(joints[bone]), m.transform_point3(joints[rig::TIP[bone]]))
}

impl Simulation {
    pub fn new(settings: &World, parts: Vec<(u64, Part)>, scene: &dyn Scene) -> Self {
        let mut world = rp::PhysicsWorld::new();
        world.gravity = give(Vec3::NEG_Y * settings.gravity);
        world.integration_parameters.dt = STEP;
        if settings.floor {
            let floor = rp::ColliderBuilder::new(rp::SharedShape::halfspace(rp::Vector::Y)).friction(0.8);
            world.insert(rp::RigidBodyBuilder::fixed(), floor);
        }
        let mut out = Self { world, free: vec![], movers: vec![], figures: vec![], steps: 0 };
        for (id, part) in parts {
            match part {
                Part::Free { physics, pieces, joined, first_only } => out.add_free(id, physics, pieces, joined, first_only, scene),
                Part::Solid { shape, moves } => {
                    let m = scene.matrix(id, 0.0);
                    let (_, turn, at) = rigid(m);
                    let body = if moves { rp::RigidBodyBuilder::kinematic_position_based() } else { rp::RigidBodyBuilder::fixed() };
                    let (body, _) = out.world.insert(body.pose(pose(at, turn)), rp::ColliderBuilder::new(shape).friction(0.7));
                    if moves {
                        out.movers.push((id, m, body));
                    }
                }
                Part::Figure { rest } => {
                    let m = scene.matrix(id, 0.0);
                    let size = rig::height(&rest) * rigid(m).0;
                    let bodies = (0..rig::BONES).map(|bone| {
                        let (a, b) = bone_ends(&rest, bone, m);
                        let shape = rp::SharedShape::capsule_y(a.distance(b) * 0.5, rig::RADIUS[bone] * size);
                        let turn = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize_or(Vec3::Y));
                        let body = rp::RigidBodyBuilder::kinematic_position_based().pose(pose((a + b) * 0.5, turn));
                        out.world.insert(body, rp::ColliderBuilder::new(shape).friction(0.7)).0
                    });
                    let bodies = bodies.collect();
                    out.figures.push((id, bodies));
                }
            }
        }
        out.write_down();
        out
    }

    fn add_free(&mut self, id: u64, physics: Physics, pieces: Vec<Piece>, joined: bool, first_only: bool, scene: &dyn Scene) {
        let release = scene.matrix(id, physics.starts.max(0.0));
        let (scale, turn, _) = rigid(release);
        let shapes: Vec<_> = pieces
            .iter()
            .map(|p| match &p.form {
                Form::Ball(r) => rp::SharedShape::ball((r * scale).max(1e-3)),
                Form::Block(half) => {
                    let half = (*half * scale).max(Vec3::splat(1e-3));
                    rp::SharedShape::compound(vec![(pose(Vec3::ZERO, turn * p.turn), rp::SharedShape::cuboid(half.x, half.y, half.z))])
                }
                Form::Hull(corners) => {
                    let points: Vec<rp::Vector> = corners.iter().map(|&c| give(turn * (c * scale))).collect();
                    rp::SharedShape::convex_hull(&points).unwrap_or_else(|| {
                        let size = corners.iter().fold(Vec3::splat(1e-3), |s, c| s.max(c.abs())) * scale;
                        rp::SharedShape::ball(size.max_element().max(1e-3))
                    })
                }
            })
            .collect();
        let centres: Vec<Vec3> = pieces.iter().map(|p| release.transform_point3(p.centre)).collect();
        let joined = joined && pieces.len() > 1;
        let middle = centres.iter().sum::<Vec3>() / centres.len().max(1) as f32;
        let mut free = Free { id, physics, release, centres, shapes, bodies: vec![], joined, middle, loose: false, speed: Vec3::ZERO, row: first_only.then(|| turn * pieces[0].turn), keys: vec![] };
        let held = || rp::RigidBodyBuilder::kinematic_position_based().ccd_enabled(true).linear_damping(0.02).angular_damping(0.15);
        if joined {
            let body = self.world.insert_body(held().pose(pose(middle, Quat::IDENTITY)));
            for (shape, centre) in free.shapes.iter().zip(&free.centres) {
                self.world.insert_collider(material(shape, &physics).position(pose(*centre - middle, Quat::IDENTITY)), Some(body));
            }
            free.bodies.push(body);
        } else {
            for (shape, centre) in free.shapes.iter().zip(&free.centres) {
                free.bodies.push(self.world.insert(held().pose(pose(*centre, Quat::IDENTITY)), material(shape, &physics)).0);
            }
        }
        self.free.push(free);
    }

    /// Runs until this scene time. `joints` tells where the joints of a figure are.
    pub fn run_to(&mut self, time: f32, scene: &dyn Scene, joints: &dyn Fn(u64, f32) -> Option<Rest>) {
        let wanted = ((time.clamp(0.0, LONGEST) / KEY).ceil() as usize + 1) * PER_KEY;
        while self.steps < wanted {
            let now = self.steps as f32 * STEP;
            self.hold(now, scene, joints);
            self.world.step();
            self.steps += 1;
            self.crack();
            if self.steps % PER_KEY == 0 {
                self.write_down();
            }
        }
    }

    /// Moves everything that follows a path, and lets go of what is due.
    fn hold(&mut self, now: f32, scene: &dyn Scene, joints: &dyn Fn(u64, f32) -> Option<Rest>) {
        let next = now + STEP;
        for &(id, _, body) in &self.movers {
            let (_, turn, at) = rigid(scene.matrix(id, next));
            self.world.bodies[body].set_next_kinematic_position(pose(at, turn));
        }
        for (id, bodies) in &self.figures {
            let Some(rest) = joints(*id, next) else { continue };
            let m = scene.matrix(*id, next);
            for (bone, body) in bodies.iter().enumerate() {
                let (a, b) = bone_ends(&rest, bone, m);
                let turn = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize_or(Vec3::Y));
                self.world.bodies[*body].set_next_kinematic_position(pose((a + b) * 0.5, turn));
            }
        }
        for free in self.free.iter_mut().filter(|f| !f.loose) {
            let path = |t: f32| rigid(scene.matrix(free.id, t) * free.release.inverse());
            let release = free.physics.starts.max(0.0);
            let centres: &[Vec3] = if free.joined { std::slice::from_ref(&free.middle) } else { &free.centres };
            if next < release {
                let (_, turn, at) = path(next);
                for (body, c) in free.bodies.iter().zip(centres) {
                    self.world.bodies[*body].set_next_kinematic_position(pose(turn * *c + at, turn));
                }
                continue;
            }
            free.loose = true;
            // It keeps the speed that its path gave it.
            const DT: f32 = 0.005;
            let (_, turn, at) = path(release - DT);
            let spin = -turn.to_scaled_axis() / DT;
            for (i, (body, c)) in free.bodies.iter().zip(centres).enumerate() {
                let body = &mut self.world.bodies[*body];
                body.set_position(pose(*c, Quat::IDENTITY), true);
                body.set_body_type(rp::RigidBodyType::Dynamic, true);
                let mut speed = (*c - (turn * *c + at)) / DT;
                let mut turning = spin;
                let way = free.row.unwrap_or(Quat::IDENTITY);
                if free.row.is_none() || i == 0 {
                    speed += way * free.physics.velocity;
                    turning += way * free.physics.spin * (std::f32::consts::PI / 180.0);
                }
                body.set_linvel(give(speed), true);
                body.set_angvel(give(turning), true);
                free.speed = speed;
            }
            if free.joined && free.physics.strength <= 0.0 {
                shatter(&mut self.world, free, 0.0);
            }
        }
    }

    /// Breaks what was hit hard enough in the last step.
    fn crack(&mut self) {
        for free in self.free.iter_mut().filter(|f| f.loose && f.joined) {
            let speed = take(self.world.bodies[free.bodies[0]].linvel());
            let jolt = (speed - free.speed - take(self.world.gravity) * STEP).length();
            free.speed = speed;
            if jolt > free.physics.strength {
                shatter(&mut self.world, free, jolt);
            }
        }
    }

    fn write_down(&mut self) {
        for free in &mut self.free {
            let mut key = Vec::with_capacity(free.centres.len());
            for i in 0..free.centres.len() {
                let (body, c) = if free.joined { (free.bodies[0], free.middle) } else { (free.bodies[i], free.centres[i]) };
                let (at, turn) = placed(&self.world.bodies[body]);
                let moved = Moved(turn, at - turn * c);
                let sane = moved.0.is_finite() && moved.1.is_finite();
                key.push(if sane { moved } else { free.keys.last().map_or(Moved(Quat::IDENTITY, Vec3::ZERO), |k| k[i]) });
            }
            free.keys.push(key);
        }
    }

    fn free(&self, id: u64) -> Option<&Free> {
        self.free.iter().find(|f| f.id == id)
    }

    /// Where a piece has gone by then, in the world, and where the object was
    /// let go. None before that.
    pub fn moved(&self, id: u64, piece: usize, time: f32) -> Option<(Mat4, Mat4)> {
        let free = self.free(id)?;
        if time < free.physics.starts.max(0.0) {
            return None;
        }
        let k = (time / KEY).clamp(0.0, (free.keys.len() - 1) as f32);
        let i = (k as usize).min(free.keys.len().saturating_sub(2));
        let (a, b) = (free.keys[i][piece], free.keys[(i + 1).min(free.keys.len() - 1)][piece]);
        let f = k - i as f32;
        // Turn about the piece's own centre, not that of the world.
        let c = free.centres[piece];
        let turn = a.0.slerp(b.0, f);
        let at = (a.0 * c + a.1).lerp(b.0 * c + b.1, f);
        Some((Moved(turn, at - turn * c).matrix(), free.release))
    }

    pub fn pieces(&self, id: u64) -> usize {
        self.free(id).map_or(0, |f| f.centres.len())
    }
}

fn material(shape: &rp::SharedShape, physics: &Physics) -> rp::ColliderBuilder {
    rp::ColliderBuilder::new(shape.clone())
        .density(physics.density.max(1.0))
        .friction(physics.friction)
        .restitution(physics.bounce)
        .restitution_combine_rule(rp::CoefficientCombineRule::Max)
}

fn shatter(world: &mut rp::PhysicsWorld, free: &mut Free, jolt: f32) {
    let mut rng = Rng::new(free.id + 31);
    let whole = &world.bodies[free.bodies[0]];
    let (at, turn) = placed(whole);
    let speeds: Vec<Vec3> = free.centres.iter().map(|c| take(whole.velocity_at_point(give(at + turn * (*c - free.middle))))).collect();
    let spin = take(whole.angvel());
    world.remove_body(free.bodies[0]);
    free.bodies.clear();
    for ((shape, centre), speed) in free.shapes.iter().zip(&free.centres).zip(speeds) {
        let out = turn * (*centre - free.middle);
        let apart = out.normalize_or(Vec3::Y) * free.physics.burst * rng.range(0.4, 1.2) + rng.direction() * (jolt * 0.22 + free.physics.burst * 0.2);
        let tumble = rng.direction() * (free.physics.burst * 2.0 + jolt) * rng.f();
        let body = rp::RigidBodyBuilder::dynamic()
            .pose(pose(at + out, turn))
            .linvel(give(speed + apart))
            .angvel(give(spin + tumble))
            .linear_damping(0.05)
            .angular_damping(0.4)
            .ccd_enabled(true);
        free.bodies.push(world.insert(body, material(shape, &free.physics)).0);
    }
    free.joined = false;
}

/// Joints of a figure at any scene time up to the end of its track.
pub fn joints_at(track: &BoneTrack, time: f32) -> Rest {
    std::array::from_fn(|j| track.joint(j, time))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct At(Vec3);
    impl Scene for At {
        fn matrix(&self, _: u64, _: f32) -> Mat4 {
            Mat4::from_translation(self.0)
        }
    }

    fn ball(physics: Physics) -> Simulation {
        let pieces = vec![Piece { centre: Vec3::ZERO, turn: Quat::IDENTITY, form: Form::Ball(0.1) }];
        let part = Part::Free { physics, pieces, joined: true, first_only: false };
        Simulation::new(&World::default(), vec![(1, part)], &At(Vec3::Y * 2.0))
    }

    fn height(sim: &Simulation, t: f32) -> f32 {
        sim.moved(1, 0, t).unwrap().0.transform_point3(Vec3::Y * 2.0).y
    }

    #[test]
    fn a_ball_falls_as_galileo_said_and_comes_to_rest() {
        let mut sim = ball(Physics::default());
        sim.run_to(0.5, &At(Vec3::Y * 2.0), &|_, _| None);
        assert!((height(&sim, 0.5) - (2.0 - 0.5 * 9.81 * 0.25)).abs() < 0.04, "{}", height(&sim, 0.5));
        // Continuing later must not depend on how often it was asked.
        sim.run_to(6.0, &At(Vec3::Y * 2.0), &|_, _| None);
        assert!((height(&sim, 6.0) - 0.1).abs() < 0.01, "{}", height(&sim, 6.0));
        let mut once = ball(Physics::default());
        once.run_to(6.0, &At(Vec3::Y * 2.0), &|_, _| None);
        assert_eq!(height(&once, 3.0), height(&sim, 3.0));
    }

    #[test]
    fn nothing_moves_before_it_is_let_go() {
        let mut sim = ball(Physics { starts: 1.0, ..Default::default() });
        sim.run_to(1.5, &At(Vec3::Y * 2.0), &|_, _| None);
        assert!(sim.moved(1, 0, 0.9).is_none());
        assert!((height(&sim, 1.0) - 2.0).abs() < 0.01 && height(&sim, 1.5) < 1.0);
    }
}
