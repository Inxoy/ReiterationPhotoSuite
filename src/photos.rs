//! The photographs in docs/photos. `cargo test photos -- --ignored` takes them
//! again. Each is saved beside a project file that opens in the app.
//!
//! PHOTO_SIZE and PHOTO_INSTANTS make quick drafts in target/photos, and ONLY
//! takes a few of them, by number.

use crate::{
    engine::{picture_size, tests::engine, View},
    motion::{body::BodyMotion, camera::CameraMove, flow::Flow, path::PathKind, physics::Physics},
    optics::Pose,
    project::{church, Attach, Object, Project, Source},
    splat::{props::Prop, scans, shapes::{Pipe, Shape}},
};
use glam::{vec3, Vec3};

pub struct Photo {
    pub name: &'static str,
    pub project: Project,
    /// Print so that this share of the picture is darker than that tone.
    /// None keeps the brightness of the project, for pictures with flash.
    pub tone: Option<(f32, f32)>,
}

/// An empty, dark place. The first object is the stage.
pub fn dark(room: f32) -> Project {
    let mut p = Project::default();
    p.shot.objects.truncate(1);
    p.shot.objects[0].mesh = true;
    p.shot.light.room = room;
    p.shot.light.background = 0.0;
    p.picture_size = 3000;
    p
}

/// Inside one of the rooms, without the stage.
pub fn room(key: &str, light: f32) -> Project {
    let mut p = dark(light);
    p.shot.objects[0] = scan(key, Vec3::ZERO, 0.0);
    p.shot.objects[0].placement = Object::from_scan(1, scans::scan(key).unwrap()).placement;
    p
}

pub fn add(p: &mut Project, mut o: Object) -> &mut Object {
    o.id = p.next_id();
    p.shot.objects.push(o);
    p.shot.objects.last_mut().unwrap()
}

pub fn scan(key: &str, at: Vec3, turn: f32) -> Object {
    let mut o = Object::from_scan(1, scans::scan(key).unwrap_or_else(|| panic!("no {key}")));
    o.mesh = true;
    o.placement.position = at;
    o.placement.rotation.y = turn;
    o
}

pub fn prop(prop: Prop, at: Vec3, turn: f32) -> Object {
    let mut o = Object::from_shelf(1, prop);
    o.mesh = prop.has_mesh();
    o.placement.position = at;
    o.placement.rotation.y = turn;
    o
}

pub fn shape(shape: Shape, at: Vec3, turn: f32) -> Object {
    let mut o = Object::from_shape(1, shape);
    o.mesh = shape.has_mesh();
    o.placement.position = at;
    o.placement.rotation.y = turn;
    o
}

pub fn person(key: &str, at: Vec3, turn: f32, motion: BodyMotion) -> Object {
    let mut o = Object::from_person(1, scans::person(key).unwrap_or_else(|| panic!("no {key}")));
    o.mesh = true;
    o.placement.position = at;
    o.placement.rotation.y = turn;
    o.figure.as_mut().unwrap().motion = motion;
    o
}

pub fn standing() -> BodyMotion {
    BodyMotion { arms_down: 0.9, ..BodyMotion::default() }
}

pub fn flowing(name: &str, at: Vec3) -> Object {
    let mut o = Object::from_fluid(1, name);
    o.placement.position = at;
    o
}

/// An unseen lamp, as a photographer would hide one outside the picture.
pub fn lamp(at: Vec3, radius: f32, stops: f32) -> Object {
    let mut o = Object::new(1, "Hidden lamp", Source::Light { radius });
    o.placement.position = at;
    o.opacity = 0.0;
    o.throw = Some(stops);
    o
}

/// Body, lens, focal length, aperture and seconds, from where to where.
pub fn camera(p: &mut Project, body: usize, lens: usize, focal: f32, f: f32, seconds: f32, from: Vec3, to: Vec3) {
    let c = &mut p.shot.camera;
    (c.body, c.lens, c.focal, c.f_number, c.shutter) = (body, lens, focal, f, seconds);
    c.pose = Pose::look_at(from, to);
    c.focus = from.distance(to);
    c.constrain();
}

fn top(o: &Object) -> f32 {
    let Source::Scan(key) = &o.source else { panic!("not a scan") };
    scans::scan(key).unwrap().cloud().bounds().1.y * o.placement.scale + o.placement.position.y
}

pub fn photos() -> Vec<Photo> {
    let mut all = Vec::new();
    let mut take = |name, project, tone| all.push(Photo { name, project, tone });

    let mut p = room("rooms/cathedral", 0.0);
    add(&mut p, person("dancer", vec3(0.0, 0.0, 1.2), 0.0, BodyMotion { spin: 70.0, ..BodyMotion::preset("Whirl") }));
    camera(&mut p, 6, 11, 75.0, 8.0, 2.0, vec3(0.0, 1.0, 6.5), vec3(0.0, 2.9, -2.0));
    p.shot.camera.portrait = true;
    p.shot.camera.focus = 5.3;
    p.develop.film = 3;
    take("01_whirl_in_the_cathedral", p, Some((0.85, 0.8)));

    let mut p = room("rooms/cathedral", -0.5);
    let mut whale = scan("whale", vec3(0.0, 0.0, -7.0), 60.0);
    whale.placement.scale = 4.0;
    add(&mut p, whale);
    add(&mut p, person("woman_dress", vec3(-0.7, 0.0, -2.2), 175.0, standing()));
    camera(&mut p, 0, 0, 21.0, 8.0, 1.0, vec3(0.0, 1.2, 4.4), vec3(0.0, 3.4, -6.0));
    p.shot.camera.portrait = true;
    p.shot.camera.focus = 8.0;
    p.develop.tone = 1;
    take("02_the_whale", p, Some((0.85, 0.78)));

    let mut p = dark(-5.5);
    p.shot.objects = church(1);
    p.shot.objects.iter_mut().for_each(|o| o.mesh = true);
    add(&mut p, person("woman_skirt", vec3(0.0, 0.0, -4.4), 180.0, standing()));
    camera(&mut p, 0, 2, 35.0, 4.0, 4.0, vec3(0.0, 1.35, 2.6), vec3(0.0, 2.3, -5.0));
    p.shot.camera.portrait = true;
    p.develop.tone = 2;
    take("03_vespers", p, Some((0.88, 0.75)));

    let mut p = dark(-4.0);
    add(&mut p, shape(Shape::Pipes { kind: Pipe::Reed, count: 13, height: 2.4, gap: 0.3 }, vec3(0.0, 0.0, -1.0), 0.0));
    add(&mut p, lamp(vec3(-2.6, 2.2, 1.0), 0.12, 6.0));
    camera(&mut p, 0, 6, 85.0, 1.8, 0.5, vec3(-2.6, 0.7, 2.4), vec3(-0.5, 1.35, -0.95));
    p.develop.film = 4;
    take("04_reeds", p, Some((0.96, 0.85)));

    let mut p = dark(-9.0);
    let mut voices = shape(Shape::Pipes { kind: Pipe::Voice, count: 8, height: 1.8, gap: 3.0 }, vec3(0.0, 0.0, -1.6), 0.0);
    voices.emission = 4.0;
    voices.throw = Some(6.0);
    add(&mut p, voices);
    add(&mut p, person("man_suit", vec3(0.35, 0.0, -0.7), 205.0, standing()));
    add(&mut p, lamp(vec3(2.6, 2.0, -0.4), 0.08, 5.0));
    camera(&mut p, 0, 3, 50.0, 4.0, 3.0, vec3(0.0, 1.0, 4.2), vec3(0.0, 0.95, -1.2));
    p.develop.film = 8;
    take("05_vox_humana", p, Some((0.93, 0.8)));

    let mut p = room("rooms/philips_pavilion", 0.0);
    p.shot.light.background = 0.05;
    for (i, key) in ["woman_suit", "man_vest", "woman_boots", "man_hood", "old_man", "man_denim"].into_iter().enumerate() {
        let i = i as f32;
        let side = if i as u32 % 2 == 0 { 90.0 } else { -90.0 };
        let walk = BodyMotion { phase: i * 0.37, ..BodyMotion::preset("Walk") };
        add(&mut p, person(key, vec3(-9.0 + i * 3.4, 0.0, -9.0 - (i * 2.7) % 5.0), side, walk));
    }
    add(&mut p, person("man_suit", vec3(-2.6, 0.0, -6.0), 180.0, standing()));
    camera(&mut p, 9, 13, 90.0, 16.0, 1.4, vec3(0.0, 1.5, 4.8), vec3(0.0, 6.3, -40.0));
    p.shot.camera.focus = 14.0;
    p.develop.film = 4;
    p.develop.filter = 3;
    take("06_brussels_1958", p, Some((0.95, 0.88)));

    let mut p = room("rooms/red_room", -1.5);
    add(&mut p, person("woman_dress", vec3(0.45, 0.0, 0.6), 0.0, BodyMotion::preset("Dance")));
    add(&mut p, lamp(vec3(-1.5, 2.6, 2.6), 0.1, 4.5));
    camera(&mut p, 0, 1, 28.0, 5.6, 0.6, vec3(-0.6, 1.1, 4.0), vec3(0.0, 1.35, -3.0));
    p.shot.camera.focus = 3.8;
    p.develop.film = 1;
    take("07_the_red_room", p, Some((0.95, 0.85)));

    let mut p = room("rooms/rotunda", -7.5);
    add(&mut p, person("dancer", vec3(0.0, 0.0, -1.2), 0.0, BodyMotion { spin: 190.0, arm_raise: 78.0, ..BodyMotion::preset("Whirl") }));
    let whirling = p.shot.objects.last().unwrap().id;
    for joint in [18, 19] {
        let mut light = Object::new(1, "Light in hand", Source::Light { radius: 0.018 });
        light.attach = Some(Attach { object: whirling, joint });
        light.throw = Some(7.0);
        light.emission = 5.0;
        add(&mut p, light);
    }
    camera(&mut p, 0, 2, 35.0, 5.6, 4.0, vec3(0.0, 2.5, 2.6), vec3(0.0, 1.05, -1.2));
    p.develop.film = 5;
    take("08_ring_of_light", p, Some((0.95, 0.85)));

    let mut p = room("rooms/cloister", -7.0);
    add(&mut p, lamp(vec3(0.0, 1.0, -5.0), 0.12, 7.0));
    add(&mut p, person("woman_boots", vec3(-1.35, 0.0, -4.7), 100.0, BodyMotion { lean: 8.0, ..standing() }));
    camera(&mut p, 4, 11, 75.0, 11.0, 2.5, vec3(0.3, 1.5, 0.6), vec3(-0.2, 1.25, -5.0));
    p.develop.film = 3;
    p.develop.tone = 2;
    take("09_light_in_the_well", p, Some((0.95, 0.8)));

    let mut p = room("rooms/crypt", -9.0);
    add(&mut p, person("man_hood", vec3(-0.75, 0.0, -0.6), 50.0, standing()));
    let table = add(&mut p, scan("round_table", vec3(0.35, 0.0, 0.0), 0.0)).clone();
    let candles = scan("candelabra", vec3(0.35, top(&table), 0.0), 20.0);
    add(&mut p, candles);
    camera(&mut p, 0, 2, 35.0, 2.8, 2.0, vec3(0.9, 1.35, 3.4), vec3(-0.2, 1.4, -0.4));
    p.develop.film = 1;
    take("10_candles_in_the_crypt", p, Some((0.96, 0.8)));

    let mut p = room("rooms/rotunda", -8.0);
    let mut bulb = Object::new(1, "Pendulum", Source::Light { radius: 0.03 });
    bulb.placement.position = vec3(0.0, 0.9, -1.4);
    bulb.path.kind = PathKind::Lissajous;
    bulb.path.size = vec3(1.6, 0.28, 0.9);
    bulb.path.rate = 0.37;
    bulb.throw = Some(7.5);
    add(&mut p, bulb);
    add(&mut p, person("old_man", vec3(-0.9, 0.0, -2.6), 15.0, standing()));
    camera(&mut p, 0, 1, 28.0, 8.0, 9.0, vec3(0.3, 1.5, 3.6), vec3(0.0, 1.5, -2.0));
    p.develop.film = 5;
    take("11_the_pendulum", p, Some((0.95, 0.8)));

    let mut p = dark(-8.0);
    p.shot.objects.remove(0);
    let mut stars = prop(Prop::Stars, Vec3::ZERO, 0.0);
    stars.path.rate = 0.0011;
    stars.emission = 8.5;
    add(&mut p, stars);
    add(&mut p, shape(Shape::Floor { width: 14.0, depth: 14.0, tile: 0.8 }, vec3(0.0, 0.0, -3.0), 45.0));
    let mut tree = scan("island_tree", vec3(0.7, 0.0, -4.2), 30.0);
    tree.placement.scale = 1.4;
    add(&mut p, tree);
    add(&mut p, scan("hand_lantern", vec3(-0.25, 0.0, -1.7), 0.0)).throw = Some(8.0);
    add(&mut p, lamp(vec3(-0.1, 1.5, -0.6), 0.08, 6.0));
    add(&mut p, person("man_denim", vec3(-1.15, 0.0, -2.1), 60.0, standing()));
    camera(&mut p, 0, 0, 21.0, 4.0, 40.0, vec3(-0.9, 0.7, 2.4), vec3(0.1, 2.2, -4.0));
    p.shot.camera.portrait = true;
    p.shot.camera.focus = 5.0;
    p.develop.film = 5;
    take("12_star_trails", p, Some((0.96, 0.8)));

    let mut p = dark(-7.0);
    add(&mut p, prop(Prop::StreetLamp, vec3(0.85, 0.0, -0.5), 0.0)).throw = Some(7.0);
    let mut man = person("man_suit", vec3(-0.35, 0.0, -1.1), 30.0, standing());
    man.mesh = false;
    man.flows = vec![Flow { onset: 0.35, strength: 0.5, ..Flow::preset("Turn to smoke") }];
    add(&mut p, man);
    camera(&mut p, 0, 3, 50.0, 2.8, 2.0, vec3(-0.6, 1.1, 4.4), vec3(0.15, 1.45, -1.0));
    p.shot.camera.portrait = true;
    p.develop.film = 2;
    take("13_gone_by_midnight", p, Some((0.96, 0.8)));

    let mut p = dark(-1.0);
    let mut horse = scan("horse_statue", vec3(0.0, 0.0, -0.6), 35.0);
    horse.placement.scale = 6.0;
    add(&mut p, horse);
    for i in 0..26 {
        let i = i as f32;
        let at = vec3((i * 0.618).fract() * 6.4 - 3.2, 0.2 + (i * 0.755).fract() * 2.8, -3.4 - (i * 0.57).fract());
        let mut far = Object::new(1, "Far light", Source::Light { radius: 0.013 });
        far.placement.position = at;
        far.emission = 5.0;
        far.throw = None;
        if p.shot.objects.len() < 22 {
            add(&mut p, far);
        }
    }
    add(&mut p, lamp(vec3(-1.6, 2.2, 0.8), 0.1, 6.0));
    camera(&mut p, 0, 5, 58.0, 2.0, 0.25, vec3(0.3, 0.7, 2.9), vec3(0.0, 0.95, -0.4));
    p.develop.film = 0;
    take("14_rearing_horse", p, Some((0.96, 0.85)));

    let mut p = dark(-3.0);
    let mut bust = prop(Prop::Bust, vec3(0.0, 0.0, 0.0), -20.0);
    bust.mesh = true;
    add(&mut p, bust);
    add(&mut p, lamp(vec3(-1.5, 2.1, 0.9), 0.15, 5.5));
    let mut fir = scan("fir", vec3(1.0, 0.0, -2.0), 0.0);
    fir.placement.scale = 1.5;
    add(&mut p, fir);
    camera(&mut p, 9, 15, 210.0, 3.6, 0.5, vec3(0.35, 1.45, 3.0), vec3(0.0, 1.32, 0.0));
    p.shot.camera.portrait = true;
    p.develop.film = 7;
    p.develop.tone = 3;
    take("15_portrait_of_a_marble", p, Some((0.96, 0.85)));

    let mut p = dark(-5.0);
    let mut chess = scan("chess_set", Vec3::ZERO, 25.0);
    chess.placement.scale = 4.0;
    add(&mut p, chess);
    let mut candle = scan("candlestick", vec3(-0.75, 0.0, -1.25), 0.0);
    candle.placement.scale = 2.0;
    candle.throw = Some(5.0);
    add(&mut p, candle);
    add(&mut p, lamp(vec3(1.8, 1.5, 1.6), 0.1, 4.5));
    camera(&mut p, 0, 3, 50.0, 2.0, 1.0, vec3(0.35, 0.62, 2.3), vec3(-0.05, 0.2, 0.35));
    p.develop.film = 4;
    take("16_endgame", p, Some((0.97, 0.85)));

    let mut p = dark(-5.0);
    p.shot.objects.remove(0);
    let mut stars = prop(Prop::Stars, Vec3::ZERO, 0.0);
    stars.path.rate = 0.0004;
    stars.emission = 7.5;
    add(&mut p, stars);
    let mut ship = scan("ship", vec3(0.2, 0.0, -6.0), -35.0);
    ship.placement.scale = 0.3;
    ship.path.kind = PathKind::Pendulum;
    ship.path.size = vec3(0.008, 0.0, 0.0);
    ship.path.rate = 0.1;
    ship.gain = 1.5;
    add(&mut p, ship);
    let mut sea = shape(Shape::Curtain { width: 40.0, height: 24.0, folds: 46 }, vec3(0.0, 0.25, -2.0), 0.0);
    sea.placement.rotation.x = -90.0;
    sea.placement.position.z = 6.0;
    sea.path.kind = PathKind::Line;
    sea.path.size = vec3(0.06, 0.0, 0.0);
    sea.gain = -2.0;
    add(&mut p, sea);
    add(&mut p, lamp(vec3(-6.0, 6.0, 0.0), 0.5, 5.0));
    camera(&mut p, 0, 2, 35.0, 4.0, 8.0, vec3(0.0, 1.5, 5.0), vec3(0.0, 2.9, -6.0));
    p.develop.film = 5;
    p.develop.tone = 4;
    take("17_night_passage", p, Some((0.96, 0.75)));

    let mut p = dark(-2.5);
    let mut head = scan("lion_head", vec3(0.0, 0.7, 0.0), 25.0);
    head.placement.scale = 3.0;
    head.mesh = false;
    head.flows = vec![Flow { onset: 0.45, strength: 0.9, ..Flow::preset("Shatter") }];
    add(&mut p, head);
    add(&mut p, lamp(vec3(-1.8, 2.2, 1.2), 0.06, 5.5));
    camera(&mut p, 4, 12, 105.0, 5.6, 1.0, vec3(0.0, 1.2, 3.9), vec3(0.0, 1.15, 0.0));
    p.develop.film = 6;
    take("18_shatter", p, Some((0.96, 0.85)));

    let mut p = dark(0.0);
    for (i, key) in ["man_vest", "woman_skirt", "man_denim", "woman_jacket", "pilot", "woman_boots", "cook"].into_iter().enumerate() {
        let i = i as f32;
        let walk = BodyMotion { phase: i * 0.41, ..BodyMotion::preset("Walk") };
        let (side, row) = if i as u32 % 2 == 0 { (90.0, 0.4) } else { (-90.0, -0.7) };
        add(&mut p, person(key, vec3(-3.4 + i * 1.1, 0.0, row), side, walk));
    }
    add(&mut p, person("old_man", vec3(0.75, 0.0, -0.2), 0.0, standing()));
    camera(&mut p, 7, 13, 90.0, 16.0, 0.9, vec3(0.0, 1.35, 4.0), vec3(0.0, 1.05, 0.0));
    p.develop.film = 0;
    take("19_rush_hour", p, Some((0.95, 0.8)));

    let mut p = dark(-5.0);
    add(&mut p, shape(Shape::SpiralStairs { steps: 26, radius: 1.1, rise: 0.18, turn: 26.0 }, vec3(0.0, 0.0, -1.2), 60.0));
    add(&mut p, person("woman_suit", vec3(-1.15, 0.0, -0.3), 160.0, standing()));
    add(&mut p, lamp(vec3(2.0, 3.6, 0.6), 0.1, 8.0));
    add(&mut p, lamp(vec3(-2.6, 0.5, -2.8), 0.1, 7.0));
    camera(&mut p, 0, 1, 28.0, 5.6, 0.5, vec3(-0.5, 0.45, 3.4), vec3(-0.1, 2.0, -1.0));
    p.shot.camera.portrait = true;
    p.develop.film = 4;
    take("20_spiral", p, Some((0.95, 0.85)));

    let mut p = dark(-7.5);
    let mut chair = scan("barber_chair", vec3(0.0, 0.0, -0.4), 20.0);
    chair.path.kind = PathKind::Spin;
    chair.path.rate = 0.13;
    add(&mut p, chair);
    add(&mut p, person("man_vest", vec3(-1.15, 0.0, -0.7), 45.0, standing()));
    let mut hanging = scan("hanging_lamp", vec3(0.0, 2.0, -0.3), 0.0);
    hanging.throw = Some(8.0);
    add(&mut p, hanging);
    camera(&mut p, 0, 2, 35.0, 4.0, 1.0, vec3(0.5, 1.2, 3.3), vec3(-0.15, 1.15, -0.4));
    p.develop.film = 1;
    take("21_the_barber", p, Some((0.96, 0.85)));

    let mut p = dark(0.0);
    add(&mut p, person("dancer", vec3(-2.6, 0.0, -0.4), 90.0, BodyMotion::preset("Run")));
    camera(&mut p, 0, 2, 35.0, 8.0, 0.8, vec3(0.2, 0.9, 3.6), vec3(-0.1, 1.0, -0.4));
    p.shot.light.flash.on = true;
    p.shot.light.flash.first = 1.0;
    p.shot.light.flash.guide_number = 30.0;
    p.develop.film = 1;
    take("22_second_curtain", p, None);

    let mut p = room("rooms/cathedral", -1.0);
    camera(&mut p, 0, 8, 35.0, 11.0, 2.0, vec3(0.0, 1.6, 5.0), vec3(0.0, 6.0, -12.0));
    p.shot.moves = CameraMove { zoom: 1.6, ..CameraMove::preset("Zoom burst") };
    p.shot.camera.portrait = true;
    p.develop.film = 1;
    take("23_ascension", p, Some((0.85, 0.8)));

    let mut p = dark(-6.5);
    add(&mut p, shape(Shape::Arcade { arches: 5, width: 1.6, height: 3.2, thickness: 0.35 }, vec3(0.0, 0.0, -2.0), 0.0));
    add(&mut p, scan("wheelchair", vec3(0.5, 0.0, -0.4), 35.0));
    add(&mut p, lamp(vec3(3.2, 2.4, 1.6), 0.1, 3.0));
    add(&mut p, lamp(vec3(-1.2, 1.7, -5.2), 0.05, 10.0));
    camera(&mut p, 0, 1, 28.0, 8.0, 1.0, vec3(0.2, 1.3, 4.2), vec3(0.1, 1.1, -2.0));
    p.shot.camera.focus = 4.7;
    p.develop.film = 9;
    p.develop.push = -1.0;
    take("24_visiting_hours", p, Some((0.95, 0.8)));

    let mut p = dark(-5.0);
    let table = add(&mut p, scan("round_table", Vec3::ZERO, 0.0)).clone();
    let y = top(&table);
    let mut old = scan("camera", vec3(0.13, y, 0.12), -25.0);
    old.placement.scale = 2.4;
    old.gain = 1.8;
    add(&mut p, old);
    let mut clock = scan("mantel_clock", vec3(-0.17, y, -0.1), 15.0);
    clock.placement.scale = 1.9;
    add(&mut p, clock);
    add(&mut p, scan("oil_lamp", vec3(0.3, y, -0.2), 0.0));
    let mut duck = scan("duck", vec3(-0.1, y, 0.36), 40.0);
    duck.placement.scale = 0.5;
    add(&mut p, duck);
    add(&mut p, lamp(vec3(-1.0, 1.9, 1.5), 0.12, 5.0));
    camera(&mut p, 9, 14, 150.0, 5.6, 1.0, vec3(0.1, y + 0.45, 1.75), vec3(0.03, y + 0.17, 0.05));
    p.develop.film = 4;
    p.develop.tone = 1;
    take("25_things_kept", p, Some((0.97, 0.85)));

    let mut p = dark(-3.0);
    add(&mut p, scan("high_chair", vec3(0.0, 0.0, -1.0), 0.0));
    add(&mut p, shape(Shape::Curtain { width: 5.0, height: 3.6, folds: 22 }, vec3(0.0, 0.0, -2.0), 0.0));
    let mut ghost = person("woman_dress", vec3(0.0, 0.0, -0.45), 0.0, BodyMotion::preset("Swaying"));
    ghost.mesh = false;
    ghost.flows = vec![Flow::preset("Dissolve upwards")];
    add(&mut p, ghost);
    add(&mut p, lamp(vec3(-1.6, 2.6, 1.0), 0.1, 6.0));
    camera(&mut p, 9, 16, 250.0, 5.6, 3.0, vec3(0.0, 1.35, 5.4), vec3(0.0, 1.25, -0.5));
    p.shot.camera.portrait = true;
    p.develop.film = 7;
    p.develop.tone = 3;
    take("26_spirit_photograph", p, Some((0.95, 0.85)));

    let mut p = dark(-7.0);
    add(&mut p, scan("payphone", vec3(0.62, 0.95, -0.8), -25.0));
    add(&mut p, shape(Shape::Block { width: 0.42, height: 0.95, depth: 0.42 }, vec3(0.62, 0.0, -0.8), -25.0));
    add(&mut p, prop(Prop::StreetLamp, vec3(1.75, 0.0, -2.6), 0.0)).throw = Some(6.0);
    add(&mut p, lamp(vec3(1.4, 2.3, 1.0), 0.1, 4.0));
    add(&mut p, person("woman_jacket", vec3(-0.15, 0.0, -0.8), 40.0, BodyMotion { arms_down: 0.95, head_shake: 24.0, head_rate: 0.7, ..BodyMotion::default() }));
    camera(&mut p, 0, 4, 50.0, 1.4, 1.5, vec3(-0.8, 1.3, 3.8), vec3(0.45, 1.3, -0.8));
    p.develop.film = 2;
    take("27_no_answer", p, Some((0.96, 0.8)));

    let mut p = dark(0.0);
    add(&mut p, person("dancer", vec3(0.0, 0.0, 0.0), 0.0, BodyMotion { spin: 260.0, arm_raise: 60.0, ..BodyMotion::preset("Whirl") }));
    camera(&mut p, 0, 6, 85.0, 8.0, 0.02, vec3(0.0, 1.05, 5.6), vec3(0.0, 1.0, 0.0));
    p.shot.camera.portrait = true;
    p.shot.camera.breaks.enabled = true;
    p.shot.camera.breaks.slit_scan = 3.0;
    p.develop.film = 4;
    take("28_slit_scan", p, Some((0.95, 0.85)));

    let mut p = dark(-9.0);
    let mut ring = shape(Shape::NeonRing { radius: 1.0, thickness: 0.014 }, vec3(0.0, 0.55, -1.0), 0.0);
    ring.throw = Some(7.0);
    add(&mut p, ring);
    add(&mut p, person("woman_dress", vec3(0.0, 0.0, -0.4), 0.0, BodyMotion { arms_down: 1.0, arm_raise: 100.0, restless: 1.5, ..BodyMotion::default() }));
    add(&mut p, lamp(vec3(-1.8, 1.9, 1.8), 0.1, 7.0));
    camera(&mut p, 4, 12, 105.0, 4.0, 1.5, vec3(0.0, 1.0, 5.2), vec3(0.0, 1.2, -0.6));
    p.develop.film = 8;
    take("29_halo", p, Some((0.95, 0.8)));

    let mut p = room("rooms/stair_tower", -7.0);
    let mut lantern = scan("hand_lantern", Vec3::ZERO, 0.0);
    lantern.throw = Some(9.0);
    lantern.placement.position = vec3(0.0, -0.3, 0.0);
    let raised = BodyMotion { arms_down: 1.0, arm_raise: 32.0, restless: 0.6, ..BodyMotion::default() };
    lantern.attach = Some(Attach { object: add(&mut p, person("firefighter", vec3(0.0, 0.0, -0.9), 20.0, raised)).id, joint: 18 });
    add(&mut p, lantern);
    camera(&mut p, 0, 0, 21.0, 4.0, 1.5, vec3(0.0, 0.8, 2.6), vec3(0.0, 1.9, -1.6));
    p.develop.film = 1;
    take("30_who_is_there", p, Some((0.95, 0.8)));

    // Colour film, with water, smoke and things that fall.
    let mut p = dark(-1.5);
    let mut river = flowing("River of colours", vec3(0.4, 0.05, -6.5));
    if let Source::Fluid(f) = &mut river.source {
        (f.area.x, f.count, f.life) = (1.5, 80_000, 12.0);
    }
    add(&mut p, river);
    add(&mut p, person("woman_dress", vec3(0.35, 0.0, -1.6), 15.0, standing()));
    add(&mut p, lamp(vec3(-3.0, 3.2, 1.5), 0.3, 8.0));
    camera(&mut p, 0, 2, 35.0, 8.0, 2.0, vec3(0.0, 1.9, 3.2), vec3(0.1, 0.7, -2.0));
    p.shot.camera.portrait = true;
    p.shot.moment = 14.0;
    p.develop.film = 12;
    take("31_river_of_colours", p, Some((0.85, 0.72)));

    let mut p = dark(-4.5);
    let mut dancer = person("dancer", vec3(0.0, 0.0, 0.0), 0.0, BodyMotion { spin: 150.0, ..BodyMotion::preset("Whirl") });
    dancer.id = p.next_id();
    let host = dancer.id;
    p.shot.objects.push(dancer);
    for joint in [18, 19] {
        let mut smoke = flowing("Coloured smoke", Vec3::ZERO);
        smoke.placement.rotation = Vec3::ZERO;
        smoke.attach = Some(Attach { object: host, joint });
        if let Source::Fluid(f) = &mut smoke.source {
            (f.speed, f.life, f.count, f.weight, f.density, f.turbulence, f.growth) = (0.02, 3.5, 50_000, 0.03, 0.06, 0.16, 2.5);
            f.colors = if joint == 18 { vec![vec3(0.9, 0.05, 0.3), vec3(0.95, 0.3, 0.02)] } else { vec![vec3(0.02, 0.2, 0.75), vec3(0.02, 0.5, 0.5)] };
        }
        add(&mut p, smoke);
    }
    add(&mut p, lamp(vec3(-2.6, 2.6, 2.0), 0.25, 9.0));
    add(&mut p, lamp(vec3(2.8, 2.0, -1.8), 0.25, 9.0));
    camera(&mut p, 0, 3, 50.0, 5.6, 0.125, vec3(0.0, 1.2, 5.0), vec3(0.0, 1.25, 0.0));
    p.shot.camera.portrait = true;
    p.shot.moment = 7.05;
    p.develop.film = 10;
    take("32_smoke_dance", p, Some((0.85, 0.72)));

    let mut p = room("rooms/crypt", -3.5);
    add(&mut p, flowing("Fire", vec3(0.0, 0.05, 0.0))).throw = Some(9.0);
    let mut sparks = flowing("Sparks", vec3(0.0, 0.5, 0.0));
    if let Source::Fluid(f) = &mut sparks.source {
        (f.count, f.speed, f.weight, f.turbulence, f.life) = (90, 2.0, -0.05, 1.2, 1.8);
    }
    add(&mut p, sparks);
    add(&mut p, person("man_hood", vec3(-1.1, 0.0, -0.4), 75.0, standing()));
    camera(&mut p, 0, 2, 35.0, 2.8, 0.5, vec3(0.4, 1.3, 3.9), vec3(-0.3, 1.0, 0.0));
    p.shot.moment = 5.0;
    p.develop.film = 13;
    take("33_fire_in_the_crypt", p, Some((0.9, 0.7)));

    let mut p = dark(-3.5);
    let mut bust = prop(Prop::Bust, vec3(0.0, 0.0, 0.0), 0.0);
    bust.physics = Some(Physics { pieces: 160, burst: 3.0, starts: 0.2, ..Physics::preset("Explode", 1.6).0 });
    add(&mut p, bust);
    add(&mut p, lamp(vec3(-2.2, 2.4, 1.6), 0.2, 9.0));
    let mut red = lamp(vec3(2.4, 1.4, -1.2), 0.2, 9.0);
    red.tint = vec3(1.0, 0.25, 0.1);
    add(&mut p, red);
    camera(&mut p, 0, 3, 50.0, 4.0, 1.0 / 60.0, vec3(0.0, 1.15, 3.7), vec3(0.0, 1.15, 0.0));
    p.shot.moment = 0.36;
    p.develop.film = 11;
    take("34_the_end_of_an_emperor", p, Some((0.85, 0.6)));

    let mut p = dark(-1.0);
    add(&mut p, shape(Shape::Dominoes { count: 48, height: 0.34, gap: 0.14, turn: 310.0 }, vec3(0.0, 0.0, -1.0), 0.0));
    camera(&mut p, 0, 2, 35.0, 11.0, 2.5, vec3(0.0, 2.5, 3.1), vec3(0.0, 0.0, -0.6));
    p.shot.moment = 1.2;
    p.develop.film = 11;
    take("35_dominoes", p, Some((0.85, 0.7)));

    let mut p = dark(-1.5);
    let mut fall = flowing("Waterfall", vec3(0.0, 4.6, -2.4));
    if let Source::Fluid(f) = &mut fall.source {
        (f.area.x, f.count) = (2.2, 110_000);
        f.colors = vec![vec3(0.02, 0.32, 0.45), vec3(0.45, 0.7, 0.75), vec3(0.03, 0.12, 0.5)];
    }
    add(&mut p, fall);
    add(&mut p, person("woman_skirt", vec3(-0.2, 0.0, -1.0), 180.0, standing()));
    add(&mut p, flowing("Ground fog", vec3(0.0, 0.1, -1.5)));
    add(&mut p, lamp(vec3(-3.0, 3.5, 0.0), 0.4, 9.0));
    camera(&mut p, 0, 2, 35.0, 11.0, 1.0, vec3(0.0, 1.2, 4.2), vec3(0.0, 1.7, -2.0));
    p.shot.camera.portrait = true;
    p.shot.moment = 9.0;
    p.develop.film = 10;
    take("36_before_the_falls", p, Some((0.85, 0.75)));

    let mut p = dark(-5.5);
    add(&mut p, prop(Prop::StreetLamp, vec3(-0.9, 0.0, -1.0), 0.0));
    let glow = p.shot.objects.last_mut().unwrap();
    (glow.throw, glow.tint) = (Some(10.0), vec3(1.0, 0.6, 0.28));
    add(&mut p, person("man_suit", vec3(0.3, 0.0, -0.7), -25.0, standing()));
    add(&mut p, flowing("Rain", vec3(0.0, 6.0, -1.0)));
    let mut blue = lamp(vec3(3.0, 3.0, -4.0), 0.3, 9.0);
    blue.tint = vec3(0.25, 0.45, 1.0);
    add(&mut p, blue);
    p.shot.world.wind = vec3(1.5, 0.0, 0.0);
    camera(&mut p, 0, 2, 35.0, 2.8, 1.0 / 30.0, vec3(0.2, 1.3, 4.4), vec3(-0.1, 1.6, -1.0));
    p.shot.camera.portrait = true;
    p.shot.moment = 4.0;
    p.develop.film = 13;
    take("37_rain_under_the_lamp", p, Some((0.9, 0.6)));

    let mut p = dark(-1.0);
    add(&mut p, shape(Shape::Balls { count: 150, radius: 0.09, height: 1.2 }, vec3(0.0, 0.0, -1.0), 0.0));
    add(&mut p, person("woman_jacket", vec3(0.0, 0.0, -2.6), 0.0, standing()));
    camera(&mut p, 0, 2, 35.0, 8.0, 1.0 / 15.0, vec3(0.0, 1.1, 3.8), vec3(0.0, 1.05, -1.0));
    p.shot.moment = 1.0;
    p.develop.film = 12;
    take("38_everything_bounces", p, Some((0.85, 0.7)));

    let mut p = dark(-1.8);
    let mut paint = flowing("Pouring paint", vec3(0.0, 2.6, 0.0));
    if let Source::Fluid(f) = &mut paint.source {
        f.area = vec3(0.035, 0.0, 0.035);
        (f.count, f.speed, f.bounce, f.spread) = (22_000, 0.6, 0.12, 2.0);
    }
    add(&mut p, paint);
    add(&mut p, prop(Prop::Bust, Vec3::ZERO, 20.0));
    add(&mut p, lamp(vec3(-2.0, 2.4, 2.0), 0.3, 8.5));
    camera(&mut p, 0, 6, 85.0, 5.6, 0.125, vec3(0.0, 1.35, 4.2), vec3(0.0, 1.2, 0.0));
    p.shot.camera.portrait = true;
    p.shot.moment = 5.0;
    p.develop.film = 12;
    take("39_painted_marble", p, Some((0.85, 0.7)));

    let mut p = dark(-2.0);
    add(&mut p, shape(Shape::Bricks { across: 11, rows: 13, size: 0.24 }, vec3(0.0, 0.0, -1.0), 0.0));
    let mut ball = prop(Prop::Ball, vec3(0.75, 0.95, -2.3), 0.0);
    ball.physics = Some(Physics { velocity: vec3(-1.0, 1.0, 9.0), density: 6000.0, ..Physics::default() });
    add(&mut p, ball);
    add(&mut p, lamp(vec3(-2.6, 2.6, 2.0), 0.3, 9.0));
    camera(&mut p, 0, 2, 35.0, 5.6, 1.0 / 30.0, vec3(-0.6, 1.0, 4.2), vec3(0.1, 0.9, -1.0));
    p.shot.moment = 0.28;
    p.develop.film = 11;
    take("40_through_the_wall", p, Some((0.85, 0.65)));

    all.extend(crate::experiments::photos());
    all
}

fn number(name: &str, usual: u32) -> u32 {
    std::env::var(name).ok().map_or(usual, |v| v.parse().expect(name))
}

fn take(share: usize) {
    let (size, instants) = (number("PHOTO_SIZE", 1600), number("PHOTO_INSTANTS", 768));
    let only = std::env::var("ONLY").unwrap_or_default();
    let folder = std::path::Path::new(if size == 1600 { "docs/photos" } else { "target/photos" });
    std::fs::create_dir_all(folder).unwrap();
    let mut engine = engine().expect("a graphics card");
    let wanted = photos().into_iter().filter(|p| only.is_empty() || only.split(',').any(|o| p.name.starts_with(o)));
    for Photo { name, mut project, tone } in wanted.skip(share).step_by(3) {
        let shot = project.shot.clone();
        engine.sync(&shot);
        assert!(engine.messages.is_empty(), "{name}: {:?}", engine.messages);
        let (w, h) = picture_size(&shot.camera, size);
        let mut film = engine.renderer.film(w, h).unwrap();
        while film.samples < instants {
            engine.expose(&mut film, &shot, View::Exposure, 32, instants);
        }
        let mut print = |project: &Project| {
            let settings = project.develop.uniform(&project.shot.camera, project.shot.light.scene_ev, w, h, film.samples as f32);
            engine.renderer.print(&film, &settings).unwrap()
        };
        if let Some((share, wanted)) = tone {
            let (mut low, mut high) = (-14.0f32, 22.0f32);
            for _ in 0..9 {
                project.shot.light.scene_ev = (low + high) * 0.5;
                let mut tones: Vec<f32> = print(&project).iter().step_by(17).map(|p| p[1]).collect();
                tones.sort_by(f32::total_cmp);
                let tone = tones[(tones.len() as f32 * share) as usize].clamp(0.0, 1.0).powf(1.0 / 2.2);
                *(if tone < wanted { &mut low } else { &mut high }) = project.shot.light.scene_ev;
            }
        }
        let bytes = print(&project).iter().flatten().map(|v| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8).collect();
        let picture = image::RgbImage::from_raw(w, h, bytes).unwrap();
        let mut file = std::fs::File::create(folder.join(format!("{name}.jpg"))).unwrap();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 84).encode_image(&picture).unwrap();
        std::fs::write(folder.join(format!("{name}.json")), serde_json::to_string(&project).unwrap()).unwrap();
        println!("{name}: scene {:.1} EV", project.shot.light.scene_ev);
    }
}

#[test]
#[ignore = "takes pictures to look at"]
fn photos_0() {
    take(0);
}

#[test]
#[ignore = "takes pictures to look at"]
fn photos_1() {
    take(1);
}

#[test]
#[ignore = "takes pictures to look at"]
fn photos_2() {
    take(2);
}
