//! The control panels.

use crate::{
    app::App,
    edit::Action,
    engine::View,
    film::{FILMS, FILTERS, TONES},
    motion::{
        body::{self, BodyMotion},
        camera::{self, CameraMove, Timing},
        flow::{self, Flow, FlowKind},
        fluid::{self, Fluid, Look},
        path::{self, PathKind},
        physics::{self, Physics},
        track::ClipUse,
    },
    optics::{Shutter, BODIES, LENSES},
    project::{figure, Attach, Object, Source},
    render::{MAX_LAMPS, MAX_OBJECTS},
    splat::{model, props, rig, scans, shapes::{self, Dial}},
};
use eframe::egui::{self, CollapsingHeader, ComboBox, DragValue, RichText, ScrollArea, Slider, Ui};
use glam::Vec3;
use std::ops::RangeInclusive;

const HELP: &[(&str, &[(&str, &str)])] = &[
    ("Objects", &[
        ("Click", "Select. A click on nothing selects nothing"),
        ("Ctrl+click", "Select one more, or one less. In the list, Shift+click selects a row of them"),
        ("Ctrl+drag beside them", "Draw a box around several"),
        ("Ctrl+A", "Select everything"),
        ("Drag", "Move. What stands on the ground slides over it"),
        ("Shift+drag", "Lift it off the ground"),
        ("Alt+drag", "Pull out a copy"),
        ("Ctrl while dragging", "In steps of 10 cm or 15 degrees"),
        ("Arrows, ring, square", "Move along one direction, turn, change size"),
        ("Right-click", "Everything you can do with them"),
        ("Arrow keys, PgUp, PgDn", "Move by 1 cm, with Shift by 10 cm"),
        ("Ctrl+C, X, V, D", "Copy, cut, paste, duplicate"),
        ("Del, H, L, G", "Delete, hide, lock, set down on the ground"),
        ("Ctrl+Z, Ctrl+Y", "Undo, redo"),
    ]),
    ("Camera", &[
        ("Right-drag", "Look around. Left-drag on the background does the same"),
        ("Middle-drag", "Slide sideways, up and down"),
        ("Wheel", "Forwards and back"),
        ("W A S D, Q E", "Walk, down and up. Shift is faster"),
        ("Double-click", "Focus there"),
        ("F", "Look at the selected object"),
    ]),
    ("Taking a picture", &[
        ("Exposure", "Shows the whole time the shutter is open. What moves is blurred"),
        ("Moment", "Freezes one instant, which is easier for arranging things"),
        ("Take picture", "Saves the picture in full size"),
        ("Drop a file", "Adds a 3D model or splat, or opens a project"),
    ]),
];

/// Something that can be added by name.
#[derive(Clone, Copy)]
enum Thing {
    Dancer,
    Mannequin,
    Light,
    Stage,
    Scan(&'static scans::Scan),
    Person(&'static scans::Person),
    Fluid(&'static str),
    Shape(shapes::Shape),
    Prop(props::Prop),
}

impl Thing {
    fn make(self, id: u64) -> Object {
        let person = |name: &str, dress: bool| {
            let mut o = Object::new(id, name, Source::Mannequin { dress });
            o.figure = Some(figure(crate::splat::procedural::mannequin_rest(), BodyMotion::preset("Breathing")));
            o
        };
        match self {
            Thing::Dancer => person("Dancer", true),
            Thing::Mannequin => person("Mannequin", false),
            Thing::Light => {
                let mut o = Object::new(id, "Light", Source::Light { radius: 0.02 });
                o.placement.position = Vec3::new(0.0, 1.2, 0.8);
                o.path.kind = PathKind::Lissajous;
                o
            }
            Thing::Stage => Object::new(id, "Stage", Source::Stage),
            Thing::Scan(s) => Object::from_scan(id, s),
            Thing::Person(p) => Object::from_person(id, p),
            Thing::Fluid(name) => Object::from_fluid(id, name),
            Thing::Shape(shape) => Object::from_shape(id, shape),
            Thing::Prop(prop) => Object::from_shelf(id, prop),
        }
    }
}

/// Everything built in: its name, where it is in the menu, and what it is.
fn shelf() -> Vec<(&'static str, &'static str, Thing)> {
    let mut all = vec![("Dancer", "People", Thing::Dancer), ("Mannequin", "People", Thing::Mannequin), ("Light", "Lamps", Thing::Light), ("Stage", "Sets and sky", Thing::Stage)];
    all.extend(scans::PEOPLE.iter().map(|p| (p.name, "People", Thing::Person(p))));
    all.extend(scans::SCANS.iter().map(|s| (s.name, s.group, Thing::Scan(s))));
    for (group, names) in fluid::PRESETS {
        all.extend(names.iter().map(|n| (*n, *group, Thing::Fluid(n))));
    }
    for (group, list) in [("Loose parts", shapes::LOOSE), ("Shapes", shapes::SHAPES), ("Church", shapes::CHURCH)] {
        all.extend(list.iter().map(|s| (s.name(), group, Thing::Shape(*s))));
    }
    for (group, list) in [("Plain things", props::THINGS), ("Lamps", props::LAMPS), ("Sets and sky", props::SETS)] {
        all.extend(list.iter().map(|p| (p.name(), group, Thing::Prop(*p))));
    }
    all
}

fn slide(ui: &mut Ui, label: &str, value: &mut f32, range: RangeInclusive<f32>) {
    explained(ui.add(Slider::new(value, range).text(label)), label);
}

/// Photographers' words, and others that do not speak for themselves.
const WORDS: &[(&str, &str)] = &[
    ("aperture f/", "Low numbers let in more light and blur what is in front of and behind the focus"),
    ("focus, m", "Distance that is sharp. Double-click something in the picture to focus on it"),
    ("focal length, mm", "Low numbers see wide, high numbers bring things closer"),
    ("ND filter, stops", "Grey glass before the lens. Each stop halves the light, which allows longer exposures"),
    ("scene brightness, EV", "Makes the whole picture brighter or darker. Each step doubles the light"),
    ("background light", "How bright empty space is"),
    ("pan", "The camera turns sideways during the exposure, in degrees"),
    ("tilt", "The camera turns up or down, in degrees"),
    ("roll", "The camera turns around its own axis, in degrees"),
    ("orbit focus point", "The camera circles around the point in focus, in degrees"),
    ("zoom", "2 ends twice as close as it began"),
    ("time held still", "Share of the exposure without movement. It leaves a sharp picture inside the blur"),
    ("push, stops", "Develops longer: brighter, with more contrast and grain"),
    ("grain", "How strong the grain of the film is"),
    ("halation", "The red or white glow around bright lights, from light bouncing in the film"),
    ("mist", "A soft veil over everything, as from a fogged lens"),
    ("paper grade", "Contrast of the print: 0 is soft, 5 is hard"),
    ("burn the edges", "Darkens the corners of the print"),
    ("lens flaws", "1 is the real lens, 0 a perfect one"),
    ("glow, stops", "How bright the glowing parts are. Each step doubles it"),
    ("strength, stops", "How much light falls on other things. Each step doubles it"),
    ("brightness, stops", "Each step doubles the brightness of this object"),
    ("highlight power", "Lets the brightest parts shine, so that they leave trails"),
    ("phase", "Where in its cycle it starts"),
    ("restless", "Small movements that never repeat"),
    ("hair and cloth lag, s", "How long loose parts trail behind"),
    ("guide number, m", "Power of the flash"),
    ("breaks at, m/s (0 at once)", "Speed of the blow that breaks it"),
    ("turbulence, m/s", "How wildly it swirls"),
];

fn explained(response: egui::Response, label: &str) {
    if let Some((_, text)) = WORDS.iter().find(|w| w.0 == label) {
        response.on_hover_text(*text);
    }
}

/// Things that come as splats and as triangles are added as `mesh` says.
fn mesh_button(ui: &mut Ui, mesh: &mut bool) {
    ui.horizontal(|ui| {
        ui.label("Add things as");
        ui.selectable_value(mesh, false, "splats").on_hover_text("Soft edges, and wind and explosions can scatter them");
        ui.selectable_value(mesh, true, "3D models").on_hover_text("Triangles with pictures on them: crisp edges and fine detail");
    });
    ui.separator();
}

fn scan_buttons(ui: &mut Ui, group: &str, id: u64, added: &mut Option<Object>) {
    for scan in scans::SCANS.iter().filter(|s| s.group == group) {
        if ui.button(scan.name).clicked() {
            *added = Some(Object::from_scan(id, scan));
            ui.close_menu();
        }
    }
}

fn slide_log(ui: &mut Ui, label: &str, value: &mut f32, range: RangeInclusive<f32>) {
    explained(ui.add(Slider::new(value, range).logarithmic(true).text(label)), label);
}

fn vector(ui: &mut Ui, label: &str, v: &mut Vec3, speed: f32) {
    ui.horizontal(|ui| {
        for (axis, name) in ["x ", "y ", "z "].into_iter().enumerate() {
            ui.add(DragValue::new(&mut v[axis]).speed(speed).prefix(name).max_decimals(3));
        }
        ui.label(label);
    });
}

fn choose(ui: &mut Ui, id: &str, label: &str, index: &mut usize, names: impl Iterator<Item = &'static str>) {
    let names: Vec<&str> = names.collect();
    ComboBox::from_id_salt(id).width(210.0).selected_text(names.get(*index).copied().unwrap_or("?")).show_ui(ui, |ui| {
        for (i, name) in names.iter().enumerate() {
            ui.selectable_value(index, i, *name);
        }
    });
    if !label.is_empty() {
        ui.label(label);
    }
}

fn choose_kind<T: Copy + PartialEq>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str)]) {
    let current = options.iter().find(|o| o.0 == *value).map_or("?", |o| o.1);
    ComboBox::from_id_salt(id).width(210.0).selected_text(current).show_ui(ui, |ui| {
        for (option, name) in options {
            ui.selectable_value(value, *option, *name);
        }
    });
}

fn color(ui: &mut Ui, label: &str, value: &mut Vec3) {
    ui.horizontal(|ui| {
        let mut rgb = value.to_array();
        if ui.color_edit_button_rgb(&mut rgb).changed() {
            *value = Vec3::from_array(rgb);
        }
        ui.label(label);
    });
}

/// A menu that returns what was picked, for presets.
fn pick(ui: &mut Ui, title: &str, names: &[&'static str]) -> Option<&'static str> {
    let mut picked = None;
    ui.menu_button(title, |ui| {
        for name in names {
            if ui.button(*name).clicked() {
                picked = Some(*name);
                ui.close_menu();
            }
        }
    });
    picked
}

fn seconds(s: f32) -> String {
    if s < 0.3 { format!("1/{:.0} s", 1.0 / s) } else if s < 60.0 { format!("{s:.1} s") } else { format!("{:.0} min {:.0} s", (s / 60.0).floor(), s % 60.0) }
}

fn section(ui: &mut Ui, title: &str, open: bool, body: impl FnOnce(&mut Ui)) {
    CollapsingHeader::new(RichText::new(title).strong()).default_open(open).show(ui, body);
}

impl App {
    pub fn panels(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("shutter").show(ctx, |ui| {
            ui.add_space(6.0);
            self.shutter_bar(ui);
            ui.add_space(6.0);
        });
        let editable = self.progress().is_none();
        egui::TopBottomPanel::bottom("hint").show(ctx, |ui| ui.label(RichText::new(self.hint()).color(egui::Color32::from_gray(170))));
        egui::SidePanel::left("scene").default_width(330.0).show(ctx, |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| ui.add_enabled_ui(editable, |ui| self.scene_panel(ui)));
        });
        egui::SidePanel::right("camera").default_width(350.0).show(ctx, |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| ui.add_enabled_ui(editable, |ui| self.camera_panel(ui)));
        });
    }

    /// What the mouse can do right now.
    fn hint(&self) -> &'static str {
        if self.progress().is_some() {
            "Taking the picture. You can carry on when it is done."
        } else if self.grab.is_some() {
            "Shift: lift or slide   ·   Ctrl: in steps   ·   Esc: put it back"
        } else if self.rigging {
            "Drag the joints onto the body   ·   Esc: done"
        } else if self.band.is_some() {
            "Let go to select what is inside   ·   Esc: leave it"
        } else if self.selected.is_some() {
            "Drag: move   ·   Shift+drag: lift   ·   Alt+drag: copy   ·   Arrows: one direction   ·   Ring: turn   ·   Square: size   ·   Ctrl+click: select more   ·   Right-click: menu"
        } else {
            "Click: select   ·   Drag: move an object, or look around   ·   Ctrl+drag: box around several   ·   Wheel, WASD: walk   ·   Double-click: focus   ·   F1: help"
        }
    }

    fn shutter_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(p) = self.progress() {
                ui.add(egui::ProgressBar::new(p).desired_width(300.0).text(format!("Exposing {:.0}%", p * 100.0)));
                if ui.button("Cancel").clicked() {
                    self.cancel();
                }
            } else if ui.button(RichText::new("  Take picture  ").strong().size(16.0)).clicked() {
                self.take_picture();
            }
            ui.separator();
            let mut frozen = matches!(self.view, View::Moment(_));
            if ui.selectable_label(!frozen, "Exposure").on_hover_text("The whole exposure, building up").clicked() {
                self.view = View::Exposure;
                self.playing = false;
            }
            if ui.selectable_label(frozen, "Moment").on_hover_text("One frozen instant, for composing").clicked() && !frozen {
                self.view = View::Moment(0.0);
                frozen = true;
            }
            if frozen {
                if ui.button(if self.playing { "Stop" } else { "Play" }).clicked() {
                    self.playing = !self.playing;
                }
                if let View::Moment(k) = &mut self.view {
                    let window = self.project.shot.camera.window();
                    ui.add(Slider::new(k, 0.0..=1.0).show_value(false));
                    ui.label(seconds((*k * window).max(1e-4)));
                }
            }
            ui.separator();
            ui.label(format!("{} instants", self.samples()));
            if self.engine.loading > 0 {
                ui.spinner();
                ui.label("Loading");
            }
            ui.separator();
            ui.label(&self.status);
        });
    }

    fn scene_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.menu_button("Project", |ui| {
                let entry = |ui: &mut Ui, name: &str, keys: &str| {
                    let hit = ui.add(egui::Button::new(name).shortcut_text(keys)).clicked();
                    if hit {
                        ui.close_menu();
                    }
                    hit
                };
                if entry(ui, "New", "Ctrl+N") {
                    self.new_project();
                }
                if entry(ui, "Open…", "Ctrl+O") {
                    self.open_project();
                }
                if entry(ui, "Save", "Ctrl+S") {
                    self.save_project(false);
                }
                if entry(ui, "Save as…", "Ctrl+Shift+S") {
                    self.save_project(true);
                }
            });
            if ui.add_enabled(self.history.can(true), egui::Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
                self.undo(true);
            }
            if ui.add_enabled(self.history.can(false), egui::Button::new("Redo")).on_hover_text("Ctrl+Y").clicked() {
                self.undo(false);
            }
            if ui.button("Help").on_hover_text("F1").clicked() {
                self.help = !self.help;
            }
        });
        ui.separator();
        self.object_list(ui);
        let Some(index) = self.project.shot.objects.iter().position(|o| Some(o.id) == self.selected) else {
            self.rigging = false;
            ui.label(RichText::new("Click something in the picture, or in the list above, to change it."));
            return;
        };
        ui.separator();
        self.object_panel(ui, index);
    }

    fn object_list(&mut self, ui: &mut Ui) {
        let id = self.project.next_id();
        let mut added = None;
        let mut church = false;
        let mut file = None;
        let mut mesh = self.add_meshes;
        ui.menu_button("Add", |ui| {
            mesh_button(ui, &mut mesh);
            let search = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Type to find something").desired_width(220.0));
            if !search.has_focus() && self.search.is_empty() && ui.input(|i| i.pointer.any_released()) {
                search.request_focus();
            }
            if !self.search.trim().is_empty() {
                let words = self.search.to_lowercase();
                let found: Vec<_> = shelf().into_iter().filter(|(name, group, _)| words.split_whitespace().all(|w| name.to_lowercase().contains(w) || group.to_lowercase().contains(w))).collect();
                let enter = search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    ui.set_min_width(260.0);
                    for (i, (name, group, thing)) in found.iter().enumerate() {
                        if ui.add(egui::Button::new(*name).shortcut_text(*group).wrap_mode(egui::TextWrapMode::Extend)).clicked() || enter && i == 0 {
                            added = Some(thing.make(id));
                            ui.close_menu();
                        }
                    }
                    if found.is_empty() {
                        ui.label("Nothing by that name.");
                    }
                });
                return;
            }
            if ui.button("Open a file…").on_hover_text("3D models (glTF, OBJ, STL) and gaussian splats (PLY, SPLAT, SPZ). You can also drop files on the window.").clicked() {
                ui.close_menu();
                let kinds = [&["ply", "splat", "spz"], model::FORMATS].concat();
                file = rfd::FileDialog::new().add_filter("3D models and splats", &kinds).pick_file();
            }
            for (name, hint, thing) in [
                ("Dancer (hair and skirt)", "A figure that moves", Thing::Dancer),
                ("Mannequin", "A plain figure", Thing::Mannequin),
                ("Light", "Moves through the picture and draws a line", Thing::Light),
            ] {
                if ui.button(name).on_hover_text(hint).clicked() {
                    added = Some(thing.make(id));
                    ui.close_menu();
                }
            }
            ui.menu_button("People", |ui| {
                for person in scans::PEOPLE {
                    if ui.button(person.name).clicked() {
                        added = Some(Object::from_person(id, person));
                        ui.close_menu();
                    }
                }
            });
            for (title, names) in fluid::PRESETS {
                ui.menu_button(*title, |ui| {
                    for name in *names {
                        if ui.button(*name).clicked() {
                            added = Some(Object::from_fluid(id, name));
                            ui.close_menu();
                        }
                    }
                });
            }
            for (title, shelf) in [("Loose parts that fall", shapes::LOOSE), ("Shapes, any size", shapes::SHAPES), ("Church", shapes::CHURCH)] {
                ui.menu_button(title, |ui| {
                    if title == "Church" && ui.button("Whole church").on_hover_text("Nave, organ, windows, altar and pews. Hides the stage.").clicked() {
                        church = true;
                        ui.close_menu();
                    }
                    for &shape in shelf {
                        if ui.button(shape.name()).clicked() {
                            added = Some(Object::from_shape(id, shape));
                            ui.close_menu();
                        }
                    }
                });
            }
            for title in ["Rooms", "Sculptures", "Furniture", "Objects", "Nature"] {
                ui.menu_button(title, |ui| scan_buttons(ui, title, id, &mut added));
            }
            for (title, shelf) in [("Plain things", props::THINGS), ("Lamps", props::LAMPS), ("Sets and sky", props::SETS)] {
                ui.menu_button(title, |ui| {
                    if title == "Lamps" {
                        scan_buttons(ui, title, id, &mut added);
                    }
                    for &prop in shelf {
                        if ui.button(prop.name()).clicked() {
                            added = Some(Object::from_shelf(id, prop));
                            ui.close_menu();
                        }
                    }
                });
            }
            if ui.button("Stage").clicked() {
                added = Some(Object::new(id, "Stage", Source::Stage));
                ui.close_menu();
            }
        });
        self.add_meshes = mesh;
        if let Some(path) = file {
            self.add_file(path);
        }
        if added.is_some() || church {
            self.search.clear();
        }
        let room = matches!(&added, Some(Object { source: Source::Scan(key), .. }) if scans::scan(key).is_some_and(|s| s.is_room()));
        if church || room {
            // They bring their own floor.
            for o in &mut self.project.shot.objects {
                if o.source == Source::Stage {
                    o.visible = false;
                }
            }
        }
        if church {
            self.project.shot.objects.extend(crate::project::church(id).into_iter().map(|o| Object { mesh: mesh && o.source.has_both(), ..o }));
        }
        if let Some(mut o) = added {
            o.mesh = mesh && o.source.has_both();
            self.select(Some(o.id));
            self.fresh.push(vec![o.id]);
            self.project.shot.objects.push(o);
        }

        ui.add_space(4.0);
        let (mut menu, mut look, mut clicked, mut chosen) = (None, None, None, self.chosen());
        let modifiers = ui.input(|i| i.modifiers);
        for o in &mut self.project.shot.objects {
            ui.horizontal(|ui| {
                ui.checkbox(&mut o.visible, "").on_hover_text("Show or hide");
                let name = if o.locked { format!("{} (locked)", o.name) } else { o.name.clone() };
                let row = ui.selectable_label(chosen.contains(&o.id), name).on_hover_text("Double-click to look at it, right-click for more. Ctrl or Shift select several");
                if row.clicked() || row.secondary_clicked() && !chosen.contains(&o.id) {
                    clicked = Some(o.id);
                }
                if row.double_clicked() {
                    look = Some(o.id);
                }
                menu = menu.take().or(Some(row).filter(|r| r.context_menu_opened() || r.secondary_clicked()));
            });
        }
        if let Some(id) = clicked {
            let place = |id: u64| self.project.shot.objects.iter().position(|o| o.id == id);
            match (self.selected.and_then(place), place(id)) {
                (Some(a), Some(b)) if modifiers.shift => {
                    let between = &self.project.shot.objects[a.min(b)..=a.max(b)];
                    chosen = between.iter().map(|o| o.id).filter(|i| Some(*i) != self.selected).chain(self.selected).collect();
                    self.select_all(chosen);
                }
                _ if modifiers.command => self.toggle(id),
                _ => self.select(Some(id)),
            }
        }
        if let Some(row) = menu {
            row.context_menu(|ui| self.object_menu(ui));
        }
        if let Some(id) = look {
            self.act(ui.ctx(), Action::LookAt, &[id]);
        }
        let shown = self.project.shot.objects.iter().filter(|o| o.visible).count();
        if shown > MAX_OBJECTS {
            ui.label(RichText::new(format!("{shown} objects are switched on. Only the first {MAX_OBJECTS} are drawn.")).small());
        }
    }

    /// A model or splat from the disk.
    pub(crate) fn add_file(&mut self, path: std::path::PathBuf) {
        let kind = path.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
        if !model::is_model(&path) && !["ply", "splat", "spz"].contains(&kind.as_str()) {
            self.status = format!("Cannot open .{kind} files. 3D models can be glb, gltf, obj or stl; splats ply, splat or spz.");
            return;
        }
        let name = path.file_stem().map_or("Model".into(), |s| s.to_string_lossy().into_owned());
        // .spz files are y up by definition; most other splats come upside down.
        let turn = Vec3::new(if model::is_model(&path) || kind == "spz" { 0.0 } else { 180.0 }, 0.0, 0.0);
        let id = self.project.next_id();
        self.project.shot.objects.push(Object::new(id, name, Source::File { path, turn }));
        self.select(Some(id));
        self.fresh.push(vec![id]);
    }

    pub(crate) fn help_window(&mut self, ctx: &egui::Context) {
        let mut open = self.help;
        egui::Window::new("How it works").open(&mut open).default_width(520.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).collapsible(false).show(ctx, |ui| {
            for (title, rows) in HELP {
                ui.add_space(6.0);
                ui.label(RichText::new(*title).strong());
                egui::Grid::new(title).num_columns(2).spacing([22.0, 4.0]).show(ui, |ui| {
                    for (what, does) in *rows {
                        ui.label(RichText::new(*what).monospace());
                        ui.label(*does);
                        ui.end_row();
                    }
                });
            }
        });
        self.help = open;
    }

    fn object_panel(&mut self, ui: &mut Ui, index: usize) {
        // People this object could hold on to, before borrowing it mutably.
        let hosts: Vec<(u64, String)> = self.project.shot.objects.iter().enumerate().filter(|(i, o)| *i != index && o.figure.is_some()).map(|(_, o)| (o.id, o.name.clone())).collect();
        let lamps_used: usize = self.project.shot.objects.iter().filter(|o| o.visible && o.throw.is_some()).map(|o| o.lamps().len()).sum();
        let id = self.project.shot.objects[index].id;
        let loaded = self.engine.cloud(id).is_some();
        let bounds = matches!(self.project.shot.objects[index].source, Source::File { .. }).then(|| self.engine.cloud(id).map(|c| c.bounds())).flatten();
        let ids = self.chosen();
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            for (name, keys, a) in [("Duplicate", "Ctrl+D", Action::Duplicate), ("Look at", "F: moves the camera to it", Action::LookAt), ("Focus", "Puts the focus of the lens on it", Action::Focus), ("Set down", "G: puts it on the ground", Action::SetDown), ("Delete", "Del", Action::Delete)] {
                if ui.button(name).on_hover_text(keys).clicked() {
                    action = Some(a);
                }
            }
        });
        if action.is_some() {
            return self.act(ui.ctx(), action.unwrap(), &ids);
        }
        if ids.len() > 1 {
            ui.label(RichText::new(self.called(&ids)).strong());
            ui.horizontal(|ui| {
                for (name, action) in [("Hide or show", Action::Hide), ("Lock or unlock", Action::Lock)] {
                    if ui.button(name).clicked() {
                        self.act(ui.ctx(), action, &ids);
                    }
                }
            });
            ui.label(RichText::new("They move, turn and change size together. Select a single one for its settings."));
            return;
        }
        let o = &mut self.project.shot.objects[index];
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut o.name);
        });
        ui.checkbox(&mut o.locked, "Lock in place").on_hover_text("L: the mouse cannot move it");
        if o.source.has_both() {
            ui.horizontal(|ui| {
                ui.label("Shown as");
                ui.selectable_value(&mut o.mesh, false, "splats");
                ui.selectable_value(&mut o.mesh, true, "3D model");
            });
        }

        section(ui, "Placement", true, |ui| {
            vector(ui, "position, m", &mut o.placement.position, 0.01);
            vector(ui, "rotation, degrees", &mut o.placement.rotation, 0.5);
            slide_log(ui, "scale", &mut o.placement.scale, 0.01..=100.0);
            if let Source::File { turn, .. } = &mut o.source {
                // Turns the capture itself, so that a skeleton fits. Reloads the file.
                ui.horizontal(|ui| {
                    ui.label("Stand upright, facing you:");
                    for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
                        if ui.small_button(format!("{name} +90")).clicked() {
                            turn[axis] = (turn[axis] + 90.0) % 360.0;
                        }
                    }
                });
                if let Some((lo, hi)) = bounds {
                    // Files come in any unit, and with their middle anywhere.
                    if ui.button("Fit into the picture").on_hover_text("Makes it 1.7 m large and stands it on the floor").clicked() {
                        o.placement.scale = 1.7 / (hi - lo).max_element().max(1e-6);
                        o.placement.rotation = Vec3::ZERO;
                        o.placement.position = Vec3::new(-(lo.x + hi.x) * 0.5, -lo.y, -(lo.z + hi.z) * 0.5) * o.placement.scale;
                    }
                }
            }
        });

        if let Source::Shape(shape) = &mut o.source {
            section(ui, "Shape", true, |ui| {
                for (label, dial) in shape.dials() {
                    match dial {
                        Dial::Length(v, range) => slide(ui, label, v, range),
                        Dial::Count(v, range) => {
                            ui.add(Slider::new(v, range).text(label));
                        }
                    }
                }
            });
        }

        if let Source::Fluid(fluid) = &mut o.source {
            section(ui, "Water, smoke and fire", true, |ui| fluid_panel(ui, fluid));
        }

        section(ui, "Look", false, |ui| {
            if let Source::Light { radius } = &mut o.source {
                slide_log(ui, "radius, m", radius, 0.002..=0.5);
            } else {
                slide(ui, "brightness, stops", &mut o.gain, -5.0..=5.0);
                slide(ui, "highlight power", &mut o.highlights, 0.0..=40.0);
            }
            if o.glows() {
                slide(ui, "glow, stops", &mut o.emission, -4.0..=14.0);
                color(ui, "colour of the light, for colour film", &mut o.tint);
            }
            slide(ui, "opacity", &mut o.opacity, 0.0..=1.0);
            let triangles = o.mesh || matches!(&o.source, Source::File { path, .. } if model::is_model(path));
            if !triangles {
                slide(ui, "splat size", &mut o.splat_scale, 0.05..=3.0);
            }
        });

        if !o.lamps().is_empty() {
            section(ui, "Light on other things", true, |ui| {
                let mut on = o.throw.is_some();
                if ui.checkbox(&mut on, "Light up other objects").on_hover_text("Turn the opacity down to 0 for a lamp that lights but is not seen itself").changed() {
                    o.throw = on.then_some(5.0);
                }
                if let Some(throw) = &mut o.throw {
                    slide(ui, "strength, stops", throw, 0.0..=14.0);
                    ui.checkbox(&mut o.shadows, "Cast shadows").on_hover_text("A larger lamp makes softer shadows. Turn off for a gentle fill light, or to speed up big captures.");
                    ui.label(RichText::new("To see more of it, turn down the room light under Exposure.").small());
                }
                if lamps_used > MAX_LAMPS {
                    ui.label(RichText::new(format!("The scene has {lamps_used} points of light. Only the first {MAX_LAMPS} light other objects.")).small());
                }
            });
        }

        section(ui, "Path", o.is_light(), |ui| {
            choose_kind(ui, "path", &mut o.path.kind, path::KINDS);
            if o.path.kind != PathKind::Still {
                vector(ui, "size (line: m/s)", &mut o.path.size, 0.01);
                slide(ui, "cycles per second", &mut o.path.rate, -5.0..=5.0);
                slide(ui, "phase", &mut o.path.phase, 0.0..=1.0);
            }
            if !hosts.is_empty() {
                let mut held = o.attach.is_some();
                if ui.checkbox(&mut held, "Held by a figure").changed() {
                    o.attach = held.then(|| Attach { object: hosts[0].0, joint: 18 });
                    if held {
                        o.path.kind = PathKind::Still;
                        o.placement.position = Vec3::ZERO;
                    }
                }
                if let Some(a) = &mut o.attach {
                    let options: Vec<(u64, &str)> = hosts.iter().map(|(i, n)| (*i, n.as_str())).collect();
                    choose_kind(ui, "host", &mut a.object, &options);
                    choose(ui, "joint", "", &mut a.joint, rig::NAMES.into_iter());
                }
            } else if o.attach.is_some() {
                o.attach = None;
            }
        });

        if !o.is_light() {
            match &mut o.figure {
                None => {
                    if loaded && ui.button("Make this a person").on_hover_text("Fits a skeleton to it so it can move. Stand the capture upright first.").clicked() {
                        if let Some(rest) = self.engine.cloud(id).map(rig_guess) {
                            o.placement.scale = 1.7 / rig::height(&rest);
                            if o.placement.position == Vec3::ZERO {
                                // Captures can sit anywhere. Put the feet on the floor, in the middle.
                                let feet = Vec3::new(rest[rig::HIPS].x, rest[20].y.min(rest[21].y), rest[rig::HIPS].z);
                                o.placement.position = -o.placement.turn().transform_point3(feet);
                            }
                            o.figure = Some(figure(rest, BodyMotion::default()));
                            self.rigging = true;
                            self.status = "Drag the joints onto the body. It should face the way its toes point.".into();
                        }
                    }
                }
                Some(f) => {
                    section(ui, "Skeleton", false, |ui| {
                        ui.checkbox(&mut self.rigging, "Show and drag joints");
                        ui.horizontal(|ui| {
                            if ui.button("Fit again").clicked() {
                                if let Some(rest) = self.engine.cloud(id).map(rig_guess) {
                                    f.rest = rest;
                                }
                            }
                            if ui.button("Mirror left to right").clicked() {
                                mirror(&mut f.rest);
                            }
                        });
                    });
                    section(ui, "Body movement", true, |ui| body_panel(ui, f, &mut self.engine));
                    section(ui, "Weight, drag and wind", false, |ui| {
                        let k = &mut f.follow;
                        ui.checkbox(&mut k.springs, "Limbs follow through");
                        if k.springs {
                            slide(ui, "stiffness, Hz", &mut k.stiffness, 0.5..=12.0);
                            slide(ui, "damping", &mut k.damping, 0.05..=1.5);
                        }
                        slide(ui, "hair and cloth lag, s", &mut k.drag, 0.0..=1.0);
                        slide(ui, "wind, m", &mut k.wind, 0.0..=1.0);
                        if k.wind > 0.0 {
                            vector(ui, "direction", &mut k.wind_direction, 0.01);
                            slide(ui, "gusts, Hz", &mut k.gusts, 0.0..=4.0);
                        }
                    });
                }
            }
        }
        if matches!(o.source, Source::Fluid(_)) {
            return;
        }
        if o.figure.is_none() {
            section(ui, "Physics", o.physics.is_some(), |ui| {
                let own_parts = matches!(&o.source, Source::Shape(s) if s.pieces().is_some());
                let mut on = o.physics.is_some();
                if ui.checkbox(&mut on, "Falls and bumps into things").changed() {
                    o.physics = on.then(Physics::default);
                }
                if let Some(name) = pick(ui, "Let it…", physics::PRESETS) {
                    let (lo, hi) = self.engine.cloud(id).map_or((Vec3::ZERO, Vec3::ONE), |c| c.bounds());
                    let scale = o.placement.scale;
                    let (new, lift) = Physics::preset(name, (hi.y - lo.y) * scale);
                    let low = o.placement.position.y + lo.y * scale;
                    if low < lift {
                        o.placement.position.y += lift - low;
                    }
                    o.physics = Some(new);
                }
                if let Some(p) = &mut o.physics {
                    physics_panel(ui, p, own_parts);
                }
                ui.checkbox(&mut o.solid, "In the way of others").on_hover_text("Water, smoke and falling things run into it");
            });
        }
        section(ui, "Splat flows", false, |ui| flow_panel(ui, &mut o.flows));
    }

    fn camera_panel(&mut self, ui: &mut Ui) {
        let error = self.project.develop.exposure_error(&self.project.shot.camera, self.project.shot.light.scene_ev);
        let current_pose = self.project.shot.camera.pose;
        let before = (self.project.shot.camera.clone(), self.project.develop);
        let keep = &mut self.settings.keep_brightness;
        let shot = &mut self.project.shot;
        let c = &mut shot.camera;

        section(ui, "Camera and lens", true, |ui| {
            ui.horizontal(|ui| choose(ui, "body", "body", &mut c.body, BODIES.iter().map(|b| b.name)));
            let before = c.lens;
            ui.horizontal(|ui| choose(ui, "lens", "lens", &mut c.lens, LENSES.iter().map(|l| l.name)));
            if c.lens != before {
                c.focal = c.lens().focal[0];
            }
            ui.checkbox(&mut c.portrait, "Portrait orientation");
            let lens = c.lens();
            let free = c.breaks().free_lens;
            if lens.circle < c.gate().length() * 0.97 {
                ui.label(RichText::new("This lens does not cover the format: expect dark corners.").small());
            }
            if free {
                slide_log(ui, "focal length, mm", &mut c.focal, 4.0..=1200.0);
                slide_log(ui, "aperture f/", &mut c.f_number, 0.2..=512.0);
            } else {
                if lens.focal[0] < lens.focal[1] {
                    slide(ui, "focal length, mm", &mut c.focal, lens.focal[0]..=lens.focal[1]);
                }
                if lens.max_n < lens.min_n {
                    slide_log(ui, "aperture f/", &mut c.f_number, lens.max_n..=lens.min_n);
                }
            }
            slide_log(ui, "focus, m", &mut c.focus, lens.close_focus..=1000.0);
            let (near, far) = c.depth_of_field();
            if !lens.pinhole {
                ui.label(RichText::new(if far.is_finite() { format!("Sharp from {near:.2} to {far:.2} m") } else { format!("Sharp from {near:.2} m") }).small());
            }
        });

        section(ui, "Exposure", true, |ui| {
            let fastest = c.body().fastest;
            ui.add(Slider::new(&mut c.shutter, fastest..=600.0).logarithmic(true).text("shutter").custom_formatter(|v, _| seconds(v as f32)).custom_parser(parse_seconds));
            ui.checkbox(keep, "Keep the picture as bright").on_hover_text("When the shutter, aperture or film change, the scene brightness makes up for it");
            slide(ui, "ND filter, stops", &mut c.nd_stops, 0.0..=20.0);
            slide(ui, "scene brightness, EV", &mut shot.light.scene_ev, -16.0..=20.0);
            ui.add(Slider::new(&mut shot.light.room, -12.0..=3.0).text("room light, stops")).on_hover_text("The light already on everything. Turn it down to let lamps light the scene.");
            let word = if error.abs() < 0.17 { "Correct exposure".to_string() } else { format!("{:.1} stops {}", error.abs(), if error > 0.0 { "over" } else { "under" }) };
            ui.horizontal(|ui| {
                ui.label(RichText::new(word).strong());
                if ui.button("Fix with ND").clicked() {
                    c.nd_stops = (c.nd_stops + error).clamp(0.0, 20.0);
                }
                if ui.button("Fix with light").clicked() {
                    shot.light.scene_ev -= error;
                }
            });
            ui.add(DragValue::new(&mut shot.moment).speed(0.02).prefix("shutter opens at ").suffix(" s")).on_hover_text("Scene time when the exposure starts");
            slide_log(ui, "background light", &mut shot.light.background, 0.0..=2.0);
        });

        section(ui, "Camera movement", shot.moves != CameraMove::default(), |ui| moves_panel(ui, &mut shot.moves, c, current_pose));

        section(ui, "Gravity and wind", false, |ui| {
            let w = &mut shot.world;
            slide(ui, "gravity, m/s²", &mut w.gravity, -5.0..=25.0);
            vector(ui, "wind, m/s", &mut w.wind, 0.02);
            ui.checkbox(&mut w.floor, "Solid ground at height 0");
            ui.label(RichText::new("Wind moves water, smoke, fire, rain and snow. Falling things feel gravity only.").small());
        });

        section(ui, "Flash", false, |ui| {
            let f = &mut shot.light.flash;
            ui.checkbox(&mut f.on, "Fire flash");
            slide(ui, "guide number, m", &mut f.guide_number, 1.0..=120.0);
            ui.add(Slider::new(&mut f.pulses, 1..=24).text("pulses"));
            slide(ui, "first pulse (0 opening, 1 closing)", &mut f.first, 0.0..=1.0);
            if f.pulses > 1 {
                slide(ui, "last pulse", &mut f.last, 0.0..=1.0);
            }
            if let Shutter::FocalPlane { travel_ms, .. } = c.body().shutter {
                if c.shutter < travel_ms * 0.001 {
                    ui.label(RichText::new("Faster than flash sync: only part of the frame will be lit.").small());
                }
            }
        });

        if c.body().movements || c.breaks().free_lens {
            section(ui, "View camera movements", false, |ui| {
                slide(ui, "tilt", &mut c.tilt, -20.0..=20.0);
                slide(ui, "swing", &mut c.swing, -20.0..=20.0);
                slide(ui, "rise, mm", &mut c.shift.y, -80.0..=80.0);
                slide(ui, "shift, mm", &mut c.shift.x, -80.0..=80.0);
            });
        }

        section(ui, "Break the rules", false, |ui| {
            let b = &mut c.breaks;
            ui.checkbox(&mut b.enabled, "Allow the impossible");
            ui.add_enabled_ui(b.enabled, |ui| {
                ui.checkbox(&mut b.lock_exposure, "Shutter and aperture do not change brightness");
                ui.checkbox(&mut b.ignore_reciprocity, "Film never tires");
                ui.checkbox(&mut b.free_lens, "Any focal length, aperture and movement");
                slide(ui, "lens flaws", &mut b.aberration, 0.0..=6.0);
                slide(ui, "depth blur", &mut b.depth_blur, 0.0..=8.0);
                slide(ui, "slit scan, s", &mut b.slit_scan, 0.0..=20.0);
                ui.label(RichText::new("Slit scan: a slit crosses the frame, so each strip records a different time. Use a short shutter.").small());
            });
        });

        section(ui, "Film and print", true, |ui| {
            let d = &mut self.project.develop;
            ui.horizontal(|ui| choose(ui, "film", "film", &mut d.film, FILMS.iter().map(|f| f.name)));
            slide(ui, "push, stops", &mut d.push, -2.0..=4.0);
            let loss = d.reciprocity_loss(shot.camera.shutter);
            ui.label(RichText::new(format!("ISO {:.0}, reciprocity loss {loss:.1} stops", d.exposure_index())).small());
            ui.horizontal(|ui| choose(ui, "filter", "lens filter", &mut d.filter, FILTERS.iter().map(|f| f.0)));
            ui.checkbox(&mut d.filter_compensate, "Compensate for the filter");
            slide(ui, "grain", &mut d.grain, 0.0..=4.0);
            slide(ui, "grain size", &mut d.grain_size, 0.3..=5.0);
            slide(ui, "halation", &mut d.halation, 0.0..=6.0);
            slide(ui, "mist", &mut d.glow, 0.0..=0.5);
            slide(ui, "paper grade", &mut d.grade, 0.0..=5.0);
            slide(ui, "print lighter, stops", &mut d.print, -3.0..=3.0);
            slide(ui, "burn the edges", &mut d.edge_burn, 0.0..=2.0);
            ui.horizontal(|ui| choose(ui, "tone", "toning", &mut d.tone, TONES.iter().map(|t| t.0)));
            if ui.button("Different grain").clicked() {
                d.seed = d.seed % 9999 + 1;
            }
        });

        section(ui, "Picture and speed", false, |ui| {
            ui.add(Slider::new(&mut self.project.picture_size, 800..=7000).text("long side, pixels"));
            ui.add(Slider::new(&mut self.project.picture_samples, 64..=4096).logarithmic(true).text("instants per picture"));
            ui.separator();
            ui.add(Slider::new(&mut self.settings.speed, 1..=256).logarithmic(true).text("most instants per refresh")).on_hover_text("The program adds as many as the graphics card manages. Lower this to leave the graphics card free for other work");
            ui.add(Slider::new(&mut self.settings.live_samples, 32..=2048).logarithmic(true).text("live instants"));
            ui.add(Slider::new(&mut self.settings.live_size, 400..=2400).text("live long side, pixels"));
            ui.checkbox(&mut self.settings.paused, "Pause the live view");
            ui.checkbox(&mut self.settings.thirds, "Show thirds");
            ui.checkbox(&mut self.settings.handles, "Show handles on the selected object");
        });

        if self.settings.keep_brightness {
            let (camera, develop) = (&self.project.shot.camera, &self.project.develop);
            let (mut old, mut film) = (camera.clone(), *develop);
            (old.body, old.lens, old.focal, old.shutter, old.f_number) = (before.0.body, before.0.lens, before.0.focal, before.0.shutter, before.0.f_number);
            (film.film, film.push) = (before.1.film, before.1.push);
            let change = develop.exposure_error(camera, 0.0) - film.exposure_error(&old, 0.0);
            if change.is_finite() {
                self.project.shot.light.scene_ev = (self.project.shot.light.scene_ev - change).clamp(-16.0, 20.0);
            }
        }
    }
}

fn rig_guess(cloud: &crate::splat::Cloud) -> rig::Rest {
    rig::fit(cloud, 20.0)
}

/// Copy the left limbs over to the right, about the hips.
fn mirror(rest: &mut rig::Rest) {
    let x = rest[rig::HIPS].x;
    for (left, right) in [(5, 8), (6, 9), (7, 10), (18, 19), (11, 14), (12, 15), (13, 16), (20, 21)] {
        rest[right] = Vec3::new(2.0 * x - rest[left].x, rest[left].y, rest[left].z);
    }
}

/// Accepts "2", "1/60", "2 s" and "3 min".
fn parse_seconds(text: &str) -> Option<f64> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(minutes) = text.strip_suffix("min").or(text.strip_suffix('m')) {
        return minutes.trim().parse::<f64>().ok().map(|m| m * 60.0);
    }
    let text = text.trim_end_matches('s').trim();
    match text.split_once('/') {
        Some((a, b)) => {
            let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
            (b > 0.0).then_some(a / b)
        }
        None => text.parse().ok(),
    }
}

fn body_panel(ui: &mut Ui, f: &mut crate::motion::track::Figure, engine: &mut crate::engine::Engine) {
    ui.horizontal(|ui| {
        if let Some(name) = pick(ui, "Movement preset", body::PRESETS) {
            f.motion = BodyMotion::preset(name);
            f.clip = None;
        }
        if ui.button("Motion capture…").clicked() {
            if let Some(file) = rfd::FileDialog::new().add_filter("Motion", &["bvh", "glb", "gltf"]).pick_file() {
                if engine.clip(&file).is_some() {
                    f.clip = Some(ClipUse { file, ..Default::default() });
                }
            }
        }
    });
    if let Some(c) = &mut f.clip {
        ui.label(c.file.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()));
        if let Some(clip) = engine.clip(&c.file) {
            slide(ui, "start, s", &mut c.offset, 0.0..=clip.duration);
        }
        slide(ui, "speed", &mut c.speed, 0.0..=4.0);
        ui.checkbox(&mut c.looped, "Loop");
        ui.checkbox(&mut c.travel, "Travel through space");
        if ui.button("Back to procedural").clicked() {
            f.clip = None;
        }
        return;
    }
    let m = &mut f.motion;
    ui.checkbox(&mut m.walk, "Walk");
    if m.walk {
        slide(ui, "speed, m/s", &mut m.speed, 0.0..=7.0);
        slide(ui, "steps per second", &mut m.cadence, 0.3..=5.0);
        slide(ui, "foot lift, m", &mut m.step_height, 0.0..=0.6);
        slide(ui, "bounce", &mut m.bounce, 0.0..=0.15);
        slide(ui, "curve, deg/s", &mut m.path_turn, -180.0..=180.0);
        slide(ui, "phase", &mut m.phase, 0.0..=1.0);
    }
    slide(ui, "spin, deg/s", &mut m.spin, -1080.0..=1080.0);
    slide(ui, "lean", &mut m.lean, -30.0..=60.0);
    slide(ui, "crouch", &mut m.crouch, 0.0..=1.0);
    ui.collapsing("Torso and head", |ui| {
        slide(ui, "sway", &mut m.sway, 0.0..=40.0);
        slide(ui, "sway rate, Hz", &mut m.sway_rate, 0.0..=4.0);
        slide(ui, "twist", &mut m.twist, 0.0..=60.0);
        slide(ui, "head shake", &mut m.head_shake, 0.0..=90.0);
        slide(ui, "head nod", &mut m.head_nod, 0.0..=60.0);
        slide(ui, "head rate, Hz", &mut m.head_rate, 0.0..=6.0);
    });
    ui.collapsing("Arms", |ui| {
        slide(ui, "captured pose to hanging", &mut m.arms_down, 0.0..=1.0);
        slide(ui, "swing", &mut m.arm_swing, 0.0..=90.0);
        slide(ui, "raise", &mut m.arm_raise, -20.0..=170.0);
        slide(ui, "wave", &mut m.arm_wave, 0.0..=120.0);
        slide(ui, "wave rate, Hz", &mut m.arm_rate, 0.0..=5.0);
        slide(ui, "elbow", &mut m.elbow, 0.0..=140.0);
    });
    slide(ui, "restless", &mut m.restless, 0.0..=45.0);
    slide(ui, "restless rate, Hz", &mut m.restless_rate, 0.0..=4.0);
}

fn fluid_panel(ui: &mut Ui, f: &mut Fluid) {
    let all: Vec<&'static str> = fluid::PRESETS.iter().flat_map(|p| p.1.iter().copied()).collect();
    if let Some(name) = pick(ui, "Change into…", &all) {
        *f = Fluid::preset(name);
    }
    choose_kind(ui, "fluid look", &mut f.look, fluid::LOOKS);
    if f.look != Look::Fire {
        let mut remove = None;
        let several = f.colors.len() > 1;
        for (i, c) in f.colors.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                color(ui, "colour", c);
                if several && ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            f.colors.remove(i);
        }
        if f.colors.len() < 8 && ui.button("Add colour").clicked() {
            f.colors.push(Vec3::new(0.02, 0.35, 0.6));
        }
    }
    ui.add(Slider::new(&mut f.count, 200..=120_000).logarithmic(true).text("particles"));
    slide_log(ui, "size, m", &mut f.size, 0.001..=0.4);
    slide_log(ui, "thickness", &mut f.density, 0.005..=1.0);
    vector(ui, "opening, m", &mut f.area, 0.005);
    f.area = f.area.max(Vec3::ZERO);
    slide(ui, "speed, m/s", &mut f.speed, 0.0..=15.0);
    slide(ui, "spread, degrees", &mut f.spread, 0.0..=180.0);
    slide_log(ui, "lasts, s", &mut f.life, 0.2..=30.0);
    slide(ui, "weight (below 0 rises)", &mut f.weight, -1.0..=1.5);
    slide(ui, "turbulence, m/s", &mut f.turbulence, 0.0..=3.0);
    let mut later = f.starts.is_some();
    if ui.checkbox(&mut later, "Turn it on during the picture").changed() {
        f.starts = later.then_some(0.0);
    }
    if let Some(starts) = &mut f.starts {
        slide(ui, "turned on at, s", starts, 0.0..=60.0);
    }
    ui.collapsing("More", |ui| {
        slide(ui, "grows", &mut f.growth, -0.9..=12.0);
        slide(ui, "puffs", &mut f.puffs, 0.0..=1.0);
        slide(ui, "air drag, 1/s", &mut f.drag, 0.0..=6.0);
        slide(ui, "small eddies", &mut f.detail, 0.2..=12.0);
        slide(ui, "eddies change", &mut f.evolution, 0.0..=5.0);
        slide(ui, "swirl", &mut f.swirl, -12.0..=12.0);
        slide(ui, "bounce", &mut f.bounce, 0.0..=0.95);
        slide(ui, "friction", &mut f.friction, 0.0..=20.0);
        slide(ui, "fades after a touch, 1/s", &mut f.fade, 0.0..=15.0);
        slide(ui, "drawn out, s", &mut f.stretch, 0.0..=0.1);
        slide(ui, "waves, m", &mut f.waves, 0.0..=0.3);
    });
}

fn physics_panel(ui: &mut Ui, p: &mut Physics, own_parts: bool) {
    slide(ui, "let go at, s", &mut p.starts, 0.0..=60.0);
    vector(ui, "speed, m/s", &mut p.velocity, 0.05);
    vector(ui, "spin, degrees/s", &mut p.spin, 2.0);
    slide_log(ui, "density, kg/m³", &mut p.density, 20.0..=12000.0);
    slide(ui, "bounce", &mut p.bounce, 0.0..=0.95);
    slide(ui, "friction", &mut p.friction, 0.0..=1.5);
    if !own_parts {
        ui.add(Slider::new(&mut p.pieces, 1..=crate::splat::pieces::MOST as u32).logarithmic(true).text("breaks into pieces"));
        if p.pieces > 1 {
            slide(ui, "breaks at, m/s (0 at once)", &mut p.strength, 0.0..=15.0);
            slide(ui, "pieces fly apart, m/s", &mut p.burst, 0.0..=15.0);
        }
    }
}

fn flow_panel(ui: &mut Ui, flows: &mut Vec<Flow>) {
    if flows.len() < flow::MAX_FLOWS {
        if let Some(name) = pick(ui, "Add flow", flow::PRESETS) {
            flows.push(Flow::preset(name));
        }
    }
    let kinds: Vec<(FlowKind, &str)> = flow::KINDS.iter().map(|k| (k.0, k.1)).collect();
    let mut remove = None;
    for (i, f) in flows.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.separator();
            ui.horizontal(|ui| {
                choose_kind(ui, "flow", &mut f.kind, &kinds);
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
            let labels = flow::KINDS.iter().find(|k| k.0 == f.kind).map_or(("Strength", "Extra"), |k| (k.2, k.3));
            slide(ui, labels.0, &mut f.strength, -5.0..=5.0);
            slide(ui, labels.1, &mut f.extra, -10.0..=10.0);
            slide(ui, "detail", &mut f.scale, 0.1..=20.0);
            slide(ui, "starts at", &mut f.onset, 0.0..=1.0);
            slide(ui, "unevenness", &mut f.spread, 0.0..=1.0);
            slide(ui, "fade, 1/s", &mut f.fade, 0.0..=10.0);
            slide(ui, "loose parts only", &mut f.loose_only, 0.0..=1.0);
            ui.checkbox(&mut f.reform, "Return to shape by the end");
            slide(ui, "reach, m (0 everywhere)", &mut f.radius, 0.0..=10.0);
            vector(ui, "centre", &mut f.center, 0.01);
            vector(ui, "axis", &mut f.axis, 0.01);
        });
    }
    if let Some(i) = remove {
        flows.remove(i);
    }
}

fn moves_panel(ui: &mut Ui, m: &mut CameraMove, c: &mut crate::optics::Camera, pose: crate::optics::Pose) {
    if let Some(name) = pick(ui, "Movement preset", camera::PRESETS) {
        *m = CameraMove::preset(name);
    }
    choose_kind(ui, "timing", &mut m.timing, camera::TIMINGS);
    match m.timing {
        Timing::HoldThenMove | Timing::MoveThenHold => slide(ui, "time held still", &mut m.hold, 0.0..=0.95),
        Timing::Oscillate => slide(ui, "cycles", &mut m.cycles, 0.25..=30.0),
        _ => {}
    }
    slide(ui, "pan", &mut m.pan, -180.0..=180.0);
    slide(ui, "tilt", &mut m.tilt, -90.0..=90.0);
    slide(ui, "roll", &mut m.roll, -360.0..=360.0);
    slide(ui, "orbit focus point", &mut m.orbit, -360.0..=360.0);
    vector(ui, "travel, m", &mut m.travel, 0.01);
    slide_log(ui, "zoom", &mut m.zoom, 0.2..=5.0);
    let lens = c.lens();
    if m.zoom != 1.0 && lens.focal[0] == lens.focal[1] && !c.breaks().free_lens {
        ui.label(RichText::new("This is a prime lens. Use a zoom, or break the rules.").small());
    }
    let mut pull = m.focus_to.is_some();
    if ui.checkbox(&mut pull, "Pull focus").changed() {
        m.focus_to = pull.then_some(c.focus * 2.0);
    }
    if let Some(to) = &mut m.focus_to {
        slide_log(ui, "to, m", to, 0.1..=100.0);
    }
    ui.horizontal(|ui| {
        if m.end_pose.is_none() {
            if ui.button("End here").on_hover_text("Fly to where the exposure should end, press this, then fly to where it should start").clicked() {
                m.end_pose = Some(pose);
            }
        } else {
            if ui.button("Forget end position").clicked() {
                m.end_pose = None;
            }
            if ui.button("Go there").clicked() {
                if let Some(end) = m.end_pose {
                    c.pose = end;
                }
            }
        }
    });
    slide(ui, "hand shake, degrees", &mut m.shake_angle, 0.0..=10.0);
    slide(ui, "hand shake, m", &mut m.shake_shift, 0.0..=0.2);
    slide(ui, "shake rate, Hz", &mut m.shake_rate, 0.1..=12.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutter_speeds_can_be_typed() {
        assert_eq!(parse_seconds("1/50"), Some(0.02));
        assert_eq!(parse_seconds("2.5 s"), Some(2.5));
        assert_eq!(parse_seconds("3 min"), Some(180.0));
        assert_eq!(parse_seconds("abc"), None);
    }
}
