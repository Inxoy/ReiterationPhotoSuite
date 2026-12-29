//! Where the time goes. `cargo test --release speed -- --ignored --nocapture`
//! prints milliseconds for a few photographs from docs/photos at the size of
//! the live view: work on the processor, and on the graphics card per instant.

use crate::{engine::{picture_size, tests::engine, View}, project::Project};
use std::time::Instant;

#[test]
#[ignore = "measures"]
fn speed() {
    let mut engine = engine().expect("a graphics card");
    let only = std::env::var("ONLY").unwrap_or("22,03,16,19,31,32,36,38,40,42,46,53,55".into());
    let mut names: Vec<String> = std::fs::read_dir("docs/photos").unwrap().filter_map(|e| e.unwrap().file_name().to_str()?.strip_suffix(".json").map(str::to_owned)).collect();
    names.sort();
    names.insert(0, "start".into());
    names.retain(|n| n == "start" || only.split(',').any(|o| n.starts_with(o)));
    println!("{:<30}{:>7}{:>9}{:>9}{:>9}{:>9}{:>9}{:>9}{:>9}{:>9}", "", "objects", "load", "idle", "nudge", "submit", "instant", "no shad.", "no lamps", "half size");
    for name in names {
        let mut project = if name == "start" { Project::default() } else { serde_json::from_str(&std::fs::read_to_string(format!("docs/photos/{name}.json")).unwrap()).unwrap() };
        let ms = |t: Instant| t.elapsed().as_secs_f32() * 1000.0;
        let t = Instant::now();
        engine.sync(&project.shot);
        let load = ms(t);
        let t = Instant::now();
        for _ in 0..20 {
            engine.sync(&project.shot);
        }
        let idle = ms(t) / 20.0;
        // What dragging an object costs before anything is drawn.
        let t = Instant::now();
        for _ in 0..5 {
            project.shot.objects.last_mut().unwrap().placement.position.x += 0.001;
            engine.sync(&project.shot);
        }
        let nudge = ms(t) / 5.0;
        let mut submit = 0.0;
        let mut gpu = |project: &Project, long: u32| {
            let (w, h) = picture_size(&project.shot.camera, long);
            let mut film = engine.renderer.film(w, h).unwrap();
            engine.expose(&mut film, &project.shot, View::Exposure, 8, 256);
            engine.renderer.finish();
            let t = Instant::now();
            for _ in 0..12 {
                engine.expose(&mut film, &project.shot, View::Exposure, 4, 256);
            }
            submit = ms(t) / 48.0;
            engine.renderer.finish();
            ms(t) / 48.0
        };
        let half = gpu(&project, 550);
        let whole = gpu(&project, 1100);
        let submitted = submit;
        let lamps: Vec<_> = project.shot.objects.iter().map(|o| (o.shadows, o.throw)).collect();
        project.shot.objects.iter_mut().for_each(|o| o.shadows = false);
        let flat = { let mut g = |p: &Project| { let (w, h) = picture_size(&p.shot.camera, 1100); let mut film = engine.renderer.film(w, h).unwrap(); engine.expose(&mut film, &p.shot, View::Exposure, 8, 256); engine.renderer.finish(); let t = Instant::now(); engine.expose(&mut film, &p.shot, View::Exposure, 48, 256); engine.renderer.finish(); ms(t) / 48.0 }; let a = g(&project); project.shot.objects.iter_mut().for_each(|o| o.throw = None); (a, g(&project)) };
        drop(lamps);
        println!("{name:<30}{:>7}{load:>9.1}{idle:>9.2}{nudge:>9.1}{submitted:>9.2}{whole:>9.2}{:>9.2}{:>9.2}{half:>9.2}", project.shot.objects.len(), flat.0, flat.1);
    }
}
