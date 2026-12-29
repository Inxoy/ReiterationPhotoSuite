//! Photographs that use the camera in ways it was not meant for: numbers 41
//! and up in docs/photos. They were taken with PHOTO_INSTANTS=1536,
//! because sparks and slits need many instants to become smooth.

use crate::{
    motion::{body::BodyMotion, camera::{CameraMove, Timing}, flow::{Flow, FlowKind}, path::{Path, PathKind}},
    photos::{add, camera, dark, flowing, lamp, person, prop, room, scan, shape, standing, Photo},
    project::{Object, Project, Source},
    splat::{props::Prop, shapes::Shape},
};
use glam::{vec3, Vec3};

/// Nothing at all, not even a floor to see.
fn nowhere(light: f32) -> Project {
    let mut p = dark(light);
    p.shot.objects.clear();
    p
}

fn tinted(mut o: Object, tint: Vec3) -> Object {
    o.tint = tint;
    o
}

pub fn photos() -> Vec<Photo> {
    let mut all = Vec::new();
    let mut take = |name, project, tone| all.push(Photo { name, project, tone });

    // The camera slides along with the slit, so the slit always looks at the
    // same line in space while the head turns behind it.
    let mut p = nowhere(-2.0);
    let mut bust = prop(Prop::Bust, Vec3::ZERO, 0.0);
    bust.path = Path { kind: PathKind::Spin, rate: 0.24, phase: 0.52, ..Path::default() };
    add(&mut p, bust);
    add(&mut p, tinted(lamp(vec3(-2.4, 2.0, 1.6), 0.2, 9.0), vec3(1.0, 0.5, 0.25)));
    add(&mut p, tinted(lamp(vec3(2.4, 1.6, 1.6), 0.2, 9.0), vec3(0.2, 0.45, 1.0)));
    let (away, wide) = (1.55, 1.55 * 36.0 / 50.0);
    camera(&mut p, 1, 3, 50.0, 8.0, 0.08, vec3(wide * 0.5, 1.28, away), vec3(wide * 0.5, 1.28, 0.0));
    p.shot.camera.breaks.enabled = true;
    p.shot.camera.breaks.slit_scan = 5.0;
    p.shot.moves = CameraMove { travel: vec3(-wide, 0.0, 0.0), ..CameraMove::default() };
    p.develop.film = 10;
    take("41_unrolled", p, Some((0.8, 0.72)));

    let mut p = room("rooms/stair_tower", -1.0);
    add(&mut p, person("woman_dress", vec3(0.0, 0.0, -0.9), 0.0, standing()));
    add(&mut p, tinted(lamp(vec3(-1.2, 2.5, 0.5), 0.2, 8.0), vec3(1.0, 0.35, 0.1)));
    add(&mut p, tinted(lamp(vec3(1.2, 5.0, -1.0), 0.2, 9.0), vec3(0.1, 0.4, 1.0)));
    camera(&mut p, 0, 0, 21.0, 8.0, 4.0, vec3(0.0, 1.2, 2.2), vec3(0.0, 1.6, -0.9));
    p.shot.camera.breaks.enabled = true;
    p.shot.camera.breaks.free_lens = true;
    p.shot.moves = CameraMove { zoom: 2.6, roll: 200.0, timing: Timing::HoldThenMove, hold: 0.2, ..CameraMove::default() };
    p.develop.film = 12;
    take("42_vertigo", p, Some((0.85, 0.75)));

    // Backing away while zooming in: the person keeps their size, the church does not.
    let mut p = room("rooms/cathedral", 0.0);
    add(&mut p, person("woman_suit", vec3(0.0, 0.0, 1.5), 0.0, standing()));
    add(&mut p, tinted(lamp(vec3(-1.6, 2.2, 3.2), 0.2, 7.0), vec3(1.0, 0.45, 0.2)));
    camera(&mut p, 0, 0, 21.0, 8.0, 4.0, vec3(0.0, 1.35, 3.4), vec3(0.0, 1.35, 1.5));
    p.shot.camera.portrait = true;
    p.shot.camera.breaks.enabled = true;
    p.shot.camera.breaks.free_lens = true;
    p.shot.moves = CameraMove { travel: vec3(0.0, 0.0, -1.3), zoom: 3.2 / 1.9, focus_to: Some(3.2), ..CameraMove::default() };
    p.develop.film = 10;
    take("43_the_walls_retreat", p, Some((0.85, 0.75)));

    let mut p = nowhere(-14.0);
    add(&mut p, person("dancer", vec3(-3.4, 0.0, 0.0), 90.0, BodyMotion::preset("Run")));
    camera(&mut p, 7, 13, 90.0, 16.0, 1.9, vec3(0.0, 1.0, 4.4), vec3(0.0, 1.0, 0.0));
    p.shot.light.flash.on = true;
    p.shot.light.flash.pulses = 17;
    p.shot.light.flash.guide_number = 160.0;
    p.develop.film = 4;
    take("44_seventeen_moments", p, None);

    let mut p = dark(-9.0);
    p.shot.objects.clear();
    for i in 0..7 {
        let k = i as f32 / 6.0;
        let mut o = Object::new(1, "Pen of light", Source::Light { radius: 0.007 });
        o.placement.position = vec3(0.0, 1.45, 0.0);
        o.path = Path { kind: PathKind::Lissajous, size: vec3(0.55 + 0.9 * k, 0.95 - 0.35 * k, 0.8), rate: 0.31 + 0.013 * i as f32, phase: k * 0.45 };
        o.tint = vec3(0.5 + 0.5 * (k * 6.28).cos(), 0.5 + 0.5 * (k * 6.28 - 2.1).cos(), 0.5 + 0.5 * (k * 6.28 + 2.1).cos()) * 0.95 + 0.05;
        o.emission = 7.0;
        o.throw = if i % 2 == 0 { Some(8.0) } else { None };
        add(&mut p, o);
    }
    add(&mut p, person("man_suit", vec3(0.0, 0.0, 0.0), 180.0, standing()));
    camera(&mut p, 0, 2, 35.0, 8.0, 14.0, vec3(0.0, 1.3, 4.6), vec3(0.0, 1.35, 0.0));
    p.develop.film = 13;
    take("45_harmonograph", p, Some((0.93, 0.7)));

    let mut p = room("rooms/cathedral", 0.0);
    add(&mut p, scan("horse_statue", vec3(0.0, 0.0, 0.0), 0.0));
    add(&mut p, tinted(lamp(vec3(-1.5, 3.0, 1.0), 0.2, 8.0), vec3(1.0, 0.4, 0.15)));
    camera(&mut p, 0, 2, 35.0, 8.0, 8.0, vec3(0.3, 1.02, 2.3), vec3(0.0, 0.74, 0.0));
    p.shot.moves = CameraMove { orbit: 200.0, timing: Timing::HoldThenMove, hold: 0.12, ..CameraMove::default() };
    p.develop.film = 11;
    take("46_carousel", p, Some((0.85, 0.75)));

    let mut p = dark(-1.5);
    for i in 0..16 {
        let i = i as f32;
        let at = vec3((i * 0.618).fract() * 4.8 - 2.4, 0.05 + (i * 0.755).fract() * 2.4, -0.4 - 2.4 * (i * 0.57).fract());
        add(&mut p, shape(Shape::Balls { count: 9, radius: 0.04 + 0.08 * (i * 0.41).fract(), height: 0.1 }, at, i * 40.0));
    }
    add(&mut p, person("man_denim", vec3(0.0, 0.0, 0.2), 180.0, standing()));
    add(&mut p, lamp(vec3(-2.6, 2.6, 2.0), 0.3, 8.0));
    p.shot.world.gravity = -3.0;
    camera(&mut p, 0, 2, 35.0, 8.0, 0.2, vec3(0.0, 1.0, 4.4), vec3(0.0, 1.5, 0.0));
    p.shot.camera.portrait = true;
    p.shot.moment = 0.6;
    p.develop.film = 12;
    take("47_falling_up", p, Some((0.85, 0.7)));

    let mut p = nowhere(-3.0);
    for i in 0..5 {
        add(&mut p, shape(Shape::Window { width: 0.9, height: 3.0, panes: 7 }, vec3(-2.4 + 1.2 * i as f32, 0.4, -1.0), 0.0));
    }
    camera(&mut p, 0, 3, 50.0, 8.0, 2.0, vec3(0.1, 1.5, 1.2), vec3(0.1, 1.5, -1.0));
    p.shot.moves = CameraMove { tilt: 22.0, timing: Timing::Even, shake_angle: 0.4, shake_rate: 0.5, ..CameraMove::preset("Vertical drag") };
    p.develop.film = 12;
    take("48_colour_field", p, Some((0.85, 0.75)));

    let mut p = nowhere(-14.0);
    add(&mut p, person("old_man", vec3(0.0, 0.0, 0.0), -75.0, standing()));
    camera(&mut p, 9, 14, 150.0, 11.0, 2.0, vec3(0.0, 1.6, 1.1), vec3(0.0, 1.58, 0.0));
    p.shot.light.flash.on = true;
    p.shot.light.flash.pulses = 2;
    p.shot.light.flash.guide_number = 13.0;
    p.shot.moves = CameraMove { orbit: -75.0, ..CameraMove::default() };
    p.develop.film = 5;
    take("49_two_faces", p, None);

    // A Harris shutter: a red, a green and a blue lamp race past one after the
    // other. What stands still gets all three and looks white.
    let mut p = dark(-9.0);
    for (i, tint) in [vec3(1.0, 0.02, 0.02), vec3(0.02, 1.0, 0.05), vec3(0.03, 0.06, 1.0)].into_iter().enumerate() {
        let speed = 28.0;
        let mut o = tinted(lamp(vec3(-speed * (0.4 + 0.6 * i as f32), 2.6, 3.0), 0.3, 10.0), tint);
        o.path = Path { kind: PathKind::Line, size: vec3(speed, 0.0, 0.0), ..Path::default() };
        add(&mut p, o);
    }
    add(&mut p, person("dancer", vec3(-0.7, 0.0, -0.3), 0.0, BodyMotion::preset("Dance")));
    add(&mut p, person("woman_dress", vec3(0.8, 0.0, -0.6), 0.0, BodyMotion { spin: 60.0, arm_wave: 50.0, ..BodyMotion::preset("Whirl") }));
    camera(&mut p, 0, 2, 35.0, 8.0, 2.0, vec3(0.0, 1.2, 4.2), vec3(0.0, 1.15, -0.5));
    p.develop.film = 10;
    take("50_red_then_green_then_blue", p, Some((0.85, 0.75)));

    let mut p = nowhere(-14.0);
    for (i, (x, y, tint)) in [(-0.9, 0.2, vec3(0.2, 0.6, 1.0)), (0.7, 0.5, vec3(1.0, 0.3, 0.1)), (0.1, -0.6, vec3(0.4, 1.0, 0.5)), (-0.3, 0.8, vec3(1.0, 0.75, 0.3))].into_iter().enumerate() {
        let mut o = tinted(flowing("Sparks", vec3(x, 1.5 + y, 0.0)), tint);
        o.placement.rotation = vec3(90.0, 0.0, 0.0);
        if let Source::Fluid(f) = &mut o.source {
            (f.count, f.speed, f.spread, f.life, f.weight, f.drag, f.turbulence) = (110, 3.0, 88.0, 2.4, 0.0, 1.3, 0.05);
            (f.swirl, f.size, f.stretch, f.growth) = (if i % 2 == 0 { 5.0 } else { -4.0 }, 0.004, 0.0, -0.6);
        }
        add(&mut p, o);
    }
    camera(&mut p, 0, 3, 50.0, 8.0, 2.0, vec3(0.0, 1.5, 4.0), vec3(0.0, 1.5, 0.0));
    p.shot.moment = 4.0;
    p.develop.film = 13;
    take("51_bubble_chamber", p, Some((0.95, 0.75)));

    // Paper instead of darkness.
    let mut p = nowhere(-0.5);
    p.shot.light.background = 0.75;
    add(&mut p, person("dancer", Vec3::ZERO, 0.0, BodyMotion { arm_raise: 60.0, arms_down: 1.0, restless: 3.0, ..BodyMotion::default() }));
    for x in [-0.7, 0.0, 0.7] {
        let mut ink = flowing("Ink in water", vec3(x, 2.7, 0.0));
        if let Source::Fluid(f) = &mut ink.source {
            (f.life, f.count, f.weight, f.density) = (6.0, 26_000, 0.07, 0.14);
        }
        add(&mut p, ink);
    }
    camera(&mut p, 4, 11, 75.0, 8.0, 0.5, vec3(0.0, 1.3, 4.0), vec3(0.0, 1.3, 0.0));
    p.shot.moment = 9.0;
    p.develop.film = 12;
    take("52_ink", p, Some((0.5, 0.85)));

    let mut p = nowhere(-6.0);
    add(&mut p, shape(Shape::Curtain { width: 4.0, height: 3.0, folds: 14 }, vec3(0.0, 0.0, -1.2), 0.0));
    add(&mut p, person("man_suit", vec3(0.0, 0.0, 0.0), 0.0, BodyMotion { head_shake: 75.0, head_nod: 22.0, head_rate: 0.6, restless: 5.0, ..BodyMotion::preset("Shaking head") }));
    add(&mut p, tinted(lamp(vec3(-1.2, 2.3, 1.2), 0.15, 9.0), vec3(1.0, 0.3, 0.12)));
    add(&mut p, tinted(lamp(vec3(1.5, 1.3, 0.8), 0.15, 8.5), vec3(0.1, 0.55, 0.5)));
    camera(&mut p, 0, 5, 58.0, 2.8, 1.4, vec3(0.0, 1.62, 1.35), vec3(0.0, 1.55, 0.0));
    p.shot.camera.portrait = true;
    p.shot.camera.breaks.enabled = true;
    p.shot.camera.breaks.aberration = 3.0;
    p.develop.film = 11;
    take("53_study_of_a_head", p, Some((0.85, 0.7)));

    let mut p = nowhere(-6.0);
    let mut body = person("woman_dress", vec3(0.0, 0.0, 0.0), 0.0, BodyMotion::preset("Beating wings"));
    body.mesh = false;
    body.flows = vec![
        Flow { kind: FlowKind::Vortex, strength: 2.6, extra: 0.0, onset: 0.0, spread: 0.9, ..Flow::default() },
        Flow { kind: FlowKind::Smoke, strength: 0.25, onset: 0.1, spread: 0.6, fade: 0.0, ..Flow::default() },
    ];
    add(&mut p, body);
    add(&mut p, tinted(lamp(vec3(-2.0, 2.2, 1.0), 0.25, 9.0), vec3(1.0, 0.25, 0.4)));
    add(&mut p, tinted(lamp(vec3(2.0, 1.5, -1.0), 0.25, 9.0), vec3(0.1, 0.4, 1.0)));
    camera(&mut p, 0, 2, 35.0, 5.6, 3.0, vec3(0.0, 3.7, 2.9), vec3(0.1, 1.15, 0.0));
    p.develop.film = 12;
    take("54_galaxy", p, Some((0.93, 0.55)));

    let mut p = dark(-3.5);
    p.shot.objects.clear();
    add(&mut p, shape(Shape::Floor { width: 14.0, depth: 6.0, tile: 0.5 }, vec3(0.0, 0.0, -1.0), 0.0));
    for (i, key) in ["woman_suit", "man_hood", "cook", "woman_boots", "pilot", "old_man", "man_vest"].into_iter().enumerate() {
        let i = i as f32;
        // The slit looks along the street from left to right. Whoever goes
        // with it is drawn out, whoever comes towards it is squeezed.
        let along = i as u32 % 3 == 1;
        let (speed, side) = if along { (0.42, 1.0) } else { (0.85, -1.0) };
        let (met, sweep) = (-2.5 + 0.8 * i, 5.4 / 6.0);
        let start = met - side * speed * (met + 2.7) / sweep;
        let walk = BodyMotion { phase: i * 0.37, speed, cadence: if along { 1.0 } else { 1.7 }, ..BodyMotion::preset("Walk") };
        add(&mut p, person(key, vec3(start, 0.0, -0.4 - 0.25 * (i % 3.0)), 90.0 * side, walk));
    }
    add(&mut p, tinted(lamp(vec3(-4.0, 2.6, 2.0), 0.3, 10.0), vec3(1.0, 0.3, 0.25)));
    add(&mut p, tinted(lamp(vec3(0.0, 2.8, 2.4), 0.3, 8.5), vec3(1.0, 0.85, 0.4)));
    add(&mut p, tinted(lamp(vec3(4.0, 2.6, 2.0), 0.3, 10.0), vec3(0.2, 0.4, 1.0)));
    camera(&mut p, 7, 13, 90.0, 11.0, 0.06, vec3(0.0, 1.0, 2.6), vec3(0.0, 0.92, -0.6));
    p.shot.camera.breaks.enabled = true;
    p.shot.camera.breaks.slit_scan = 6.0;
    p.develop.film = 12;
    take("55_late_and_early", p, Some((0.9, 0.7)));

    let mut p = nowhere(-10.0);
    for (i, tint) in [vec3(1.0, 0.45, 0.15), vec3(0.2, 0.5, 1.0), vec3(1.0, 0.15, 0.4), vec3(0.3, 1.0, 0.7)].into_iter().enumerate() {
        let i = i as f32;
        add(&mut p, tinted(prop(Prop::FairyLights, vec3((i - 1.5) * 0.35, 1.0 + 0.3 * i, -0.7 * i), i * 9.0), tint));
    }
    camera(&mut p, 0, 4, 50.0, 0.95, 3.0, vec3(0.0, 1.5, 3.0), vec3(0.0, 1.5, 0.0));
    p.shot.camera.focus = 3.4;
    p.shot.camera.breaks.enabled = true;
    p.shot.camera.breaks.aberration = 5.0;
    p.shot.moves = CameraMove { focus_to: Some(1.2), roll: 25.0, ..CameraMove::default() };
    p.develop.film = 13;
    take("56_broken_lens", p, Some((0.92, 0.7)));

    all
}
