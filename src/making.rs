//! Frames for videos of how the photographs in docs/photos are taken.
//! `cargo test --release making -- --ignored` writes them to target/making,
//! and tools/montage.py cuts them into videos.
//!
//! Every photograph gives two series of frames over the time of its exposure:
//! the set with its camera and lamps, and the film while it fills with light.
//! ONLY takes a few photographs, by number. FRAMES sets how many of each.

use crate::{
    engine::{picture_size, tests::engine, Engine, View},
    film::Develop,
    motion::camera::CameraMove,
    optics::{Breaks, Camera, Pose},
    project::{Object, Project, Shot, Source},
    render::Film,
    splat::{scans, shapes::Shape},
};
use glam::{vec3, Mat3, Quat, Vec3};
use std::path::Path;

/// Where the second camera stands and looks, for sets where it cannot stand
/// behind the first one.
fn place(number: &str) -> Option<(Vec3, Vec3)> {
    Some(match number {
        "42" => (vec3(1.2, 2.3, 3.7), vec3(-0.1, 0.9, 0.0)),
        "46" => (vec3(-2.4, 3.3, 3.4), vec3(0.5, 0.4, -0.1)),
        _ => return None,
    })
}

fn degrees(turn: Quat) -> Vec3 {
    let (y, x, z) = turn.to_euler(glam::EulerRot::YXZ);
    vec3(x, y, z) * (180.0 / std::f32::consts::PI)
}

/// The camera on its tripod at this moment.
fn tripod(set: &mut Shot, shot: &Shot, first: usize, t: f32) {
    let state = shot.moves.at(&shot.camera, t, shot.camera.window());
    let [right, up, forward] = state.pose.axes();
    // The model looks along its +Z.
    let turn = Quat::from_mat3(&Mat3::from_cols(-right, up, forward));
    let body = &mut set.objects[first];
    let (lo, hi) = scans::scan("camera").unwrap().cloud().bounds();
    let scale = 0.26 / (hi - lo).max_element();
    let middle = (lo + hi) * 0.5 * scale;
    (body.placement.scale, body.placement.rotation) = (scale, degrees(turn));
    // Behind its own lens, or it would be in the way of nothing but itself.
    body.placement.position = state.pose.position - forward * 0.12 - turn * middle;
    let head = state.pose.position - forward * 0.12 - up * 0.1;
    let along = Quat::from_rotation_y(-state.pose.yaw);
    for (i, leg) in set.objects[first + 1..first + 4].iter_mut().enumerate() {
        let foot = vec3(head.x, 0.0, head.z) + along * (Quat::from_rotation_y(i as f32 * 2.094) * Vec3::Z) * (0.22 * head.y + 0.1);
        let span = head - foot;
        leg.placement.position = foot;
        leg.placement.rotation = degrees(Quat::from_rotation_arc(Vec3::Y, span.normalize()));
        leg.source = Source::Shape(Shape::Block { width: 0.022, height: (span.length() * 200.0).round() / 200.0, depth: 0.022 });
    }
}

/// The same scene with its camera and lamps to be seen. Also the number of the
/// first object that was added.
fn set_of(shot: &Shot) -> (Shot, usize) {
    let mut set = shot.clone();
    let mut next = set.objects.iter().map(|o| o.id).max().unwrap() + 1;
    for lamp in set.objects.iter_mut().filter(|o| o.is_light()) {
        lamp.opacity = 1.0;
        // Smaller, and just as strong.
        if let (Source::Light { radius }, Some(throw)) = (&mut lamp.source, &mut lamp.throw) {
            if *radius > 0.1 {
                *throw += 2.0 * (*radius / 0.08).log2();
                *radius = 0.08;
            }
        }
    }
    let lit = set.objects.iter().any(|o| o.throw.is_some() && o.opacity > 0.5 && o.is_light() && matches!(o.source, Source::Light { radius } if radius > 0.05));
    let first = set.objects.len();
    let mut add = |mut o: Object| {
        // Water and falling things must not notice it.
        (o.id, o.mesh, o.solid) = (next, true, false);
        next += 1;
        set.objects.push(o);
    };
    add(Object::from_scan(1, scans::scan("camera").unwrap()));
    for _ in 0..3 {
        add(Object::from_shape(1, Shape::Block { width: 0.022, height: 1.0, depth: 0.022 }));
    }
    let bare = |o: &Object| matches!(o.source, Source::Stage | Source::Shape(Shape::Floor { .. })) || matches!(&o.source, Source::Scan(key) if key.starts_with("rooms/"));
    if !shot.objects.iter().any(bare) {
        let mut floor = Object::from_shape(1, Shape::Floor { width: 14.0, depth: 14.0, tile: 7.0 });
        floor.gain = -1.0;
        add(floor);
    }
    set.objects[first..first + 4].iter_mut().skip(1).for_each(|leg| leg.gain = -2.0);
    set.light.flash.on = false;
    // Enough light to work by.
    set.light.room = set.light.room.max(if lit { -3.0 } else if set.objects.iter().any(|o| o.glows()) { -1.5 } else { 0.0 });
    set.moves = CameraMove::default();
    set.camera = Camera { body: 4, lens: 11, focal: 42.0, f_number: 16.0, shutter: shot.camera.window(), ..Camera::default() };
    set.camera.breaks = Breaks { enabled: true, free_lens: true, depth_blur: 0.0, aberration: 0.0, ..Breaks::default() };
    (set, first)
}

fn save(engine: &Engine, film: &Film, project: &Project, samples: u32, file: &Path) {
    let settings = project.develop.uniform(&project.shot.camera, project.shot.light.scene_ev, film.width, film.height, samples as f32);
    let print = engine.renderer.print(film, &settings).unwrap();
    let bytes = print.iter().flatten().map(|v| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8).collect();
    let mut out = std::fs::File::create(file).unwrap();
    let picture = image::RgbImage::from_raw(film.width, film.height, bytes).unwrap();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 93).encode_image(&picture).unwrap();
}

fn film_making(share: usize) {
    let number = |name: &str, usual: u32| std::env::var(name).ok().map_or(usual, |v| v.parse().expect(name));
    let frames = number("FRAMES", 105);
    let only = std::env::var("ONLY").unwrap_or_default();
    let mut names: Vec<String> = std::fs::read_dir("docs/photos").unwrap().filter_map(|e| e.unwrap().file_name().to_str()?.strip_suffix(".json").map(str::to_owned)).collect();
    names.sort();
    names.retain(|n| only.is_empty() || only.split(',').any(|o| n.starts_with(o)));
    let mut engine = engine().expect("a graphics card");
    for name in names.iter().skip(share).step_by(3) {
        let project: Project = serde_json::from_str(&std::fs::read_to_string(format!("docs/photos/{name}.json")).unwrap()).unwrap();
        let shot = &project.shot;
        let folder = Path::new("target/making").join(name);
        std::fs::create_dir_all(&folder).unwrap();

        let (mut set, first) = set_of(shot);
        assert!(set.objects.len() <= crate::render::MAX_OBJECTS, "{name}: too many objects");
        let (pose, reach) = (shot.camera.pose, shot.camera.focus.clamp(1.5, 5.0));
        let [right, _, forward] = pose.axes();
        let flat = forward.with_y(0.0).normalize();
        let (eye, target) = place(&name[..2]).unwrap_or((pose.position - flat * 1.9 + right * 1.9 + Vec3::Y * 0.8, pose.position + flat * reach * 0.55 - Vec3::Y * 0.15));

        let (w, h) = picture_size(&shot.camera, if shot.camera.portrait { 1440 } else { 1080 });
        let mut film = engine.renderer.film(w, h).unwrap();
        let mut view = engine.renderer.film(1080, 1080).unwrap();
        let each = 1536u32.div_ceil(frames).next_multiple_of(4);
        let mut stage = Project { shot: set.clone(), develop: Develop { film: 10, grain: 0.3, ..Develop::default() }, ..project.clone() };
        // One series after the other: what stands still is posed only at the
        // start of an exposure, so two of them must not take turns.
        engine.sync(shot);
        for frame in 0..frames {
            engine.expose(&mut film, shot, View::InOrder, each, each * frames);
            save(&engine, &film, &project, each * frames, &folder.join(format!("film_{frame:03}.jpg")));
        }
        let mut look = |engine: &mut Engine, view: &mut Film, frame: u32, stage: &mut Project| {
            let k = (frame as f32 + 0.5) / frames as f32;
            tripod(&mut set, shot, first, k * shot.camera.window());
            let round = Quat::from_rotation_y((k - 0.5) * 0.3);
            set.camera.pose = Pose::look_at(target + round * (eye - target), target);
            set.light.scene_ev = stage.shot.light.scene_ev;
            engine.sync(&set);
            assert!(engine.messages.is_empty(), "{name}: {:?}", engine.messages);
            view.samples = 0;
            engine.expose(view, &set, View::Moment(k), 24, 24);
            stage.shot = set.clone();
        };
        // Metered once, on the floor, or the picture would flicker.
        look(&mut engine, &mut view, frames / 2, &mut stage);
        let wanted = if shot.light.background > 0.1 { 0.62 } else { 0.47 };
        let (mut low, mut high) = (-14.0f32, 24.0f32);
        for _ in 0..10 {
            stage.shot.light.scene_ev = (low + high) * 0.5;
            let settings = stage.develop.uniform(&stage.shot.camera, stage.shot.light.scene_ev, 1080, 1080, 24.0);
            let print = engine.renderer.print(&view, &settings).unwrap();
            let mut tones: Vec<f32> = print[1080 * 600..].iter().step_by(17).map(|p| (p[0] + p[1] + p[2]) / 3.0).collect();
            tones.sort_by(f32::total_cmp);
            let tone = tones[tones.len() * 6 / 10].clamp(0.0, 1.0).powf(1.0 / 2.2);
            *(if tone < wanted { &mut low } else { &mut high }) = stage.shot.light.scene_ev;
        }
        for frame in 0..frames {
            look(&mut engine, &mut view, frame, &mut stage);
            save(&engine, &view, &stage, 24, &folder.join(format!("set_{frame:03}.jpg")));
        }
        println!("{name}");
    }
}

#[test]
#[ignore = "takes frames for a video"]
fn making_0() {
    film_making(0);
}

#[test]
#[ignore = "takes frames for a video"]
fn making_1() {
    film_making(1);
}

#[test]
#[ignore = "takes frames for a video"]
fn making_2() {
    film_making(2);
}
