//! Copying, deleting, undoing, placing and the keyboard.

use crate::{
    app::App,
    hands::{foot, outline},
    optics::Pose,
    project::{Object, Project, Source},
};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use glam::Vec3;

const MOST_STEPS: usize = 200;

/// Earlier states of the project. Looking around is not a step of its own.
pub struct History {
    settled: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
}

fn same(a: &Project, b: &Project) -> bool {
    let (x, y) = (&a.shot, &b.shot);
    if x.objects != y.objects || x.moves != y.moves || x.light != y.light || x.moment != y.moment || x.world != y.world {
        return false;
    }
    let mut camera = x.camera.clone();
    camera.pose = y.camera.pose;
    camera == y.camera && a.develop == b.develop && a.picture_size == b.picture_size && a.picture_samples == b.picture_samples
}

impl History {
    pub fn new(now: &Project) -> Self {
        Self { settled: now.clone(), undo: vec![], redo: vec![] }
    }

    pub fn would_change(&self, now: &Project) -> bool {
        !same(&self.settled, now)
    }

    /// Remember the project as it is, if it has changed.
    pub fn settle(&mut self, now: &Project) {
        if same(&self.settled, now) {
            return;
        }
        self.undo.push(std::mem::replace(&mut self.settled, now.clone()));
        if self.undo.len() > MOST_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Go one step back or forward. False when there is none.
    pub fn step(&mut self, now: &mut Project, back: bool) -> bool {
        self.settle(now);
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some(mut project) = from.pop() else { return false };
        project.shot.camera.pose = now.shot.camera.pose;
        to.push(std::mem::replace(now, project));
        self.settled = now.clone();
        true
    }

    pub fn can(&self, back: bool) -> bool {
        if back { !self.undo.is_empty() } else { !self.redo.is_empty() }
    }
}

/// "Lamp" becomes "Lamp 2", and "Lamp 2" becomes the first number that is free.
fn next_name(name: &str, taken: &[Object]) -> String {
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
    let stem = if stem.is_empty() { name } else { stem };
    (2..).map(|n| format!("{stem} {n}")).find(|new| taken.iter().all(|o| o.name != *new)).unwrap()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Duplicate,
    Copy,
    Cut,
    Paste,
    Delete,
    LookAt,
    Focus,
    SetDown,
    Hide,
    Lock,
}

impl App {
    pub fn object(&self, id: u64) -> Option<&Object> {
        self.project.shot.objects.iter().find(|o| o.id == id)
    }

    pub fn object_mut(&mut self, id: u64) -> Option<&mut Object> {
        self.project.shot.objects.iter_mut().find(|o| o.id == id)
    }

    /// The menu of an object. Also where nothing was clicked, for pasting.
    pub fn object_menu(&mut self, ui: &mut egui::Ui, id: Option<u64>) {
        let mut chosen = None;
        let mut entry = |ui: &mut egui::Ui, enabled: bool, name: &str, keys: &str, action: Action| {
            if ui.add_enabled(enabled, egui::Button::new(name).shortcut_text(keys)).clicked() {
                chosen = Some(action);
                ui.close_menu();
            }
        };
        ui.set_min_width(210.0);
        let object = id.and_then(|id| self.object(id));
        if let Some(o) = object {
            ui.label(egui::RichText::new(&o.name).strong());
            ui.separator();
            entry(ui, true, "Duplicate", "Ctrl+D", Action::Duplicate);
            entry(ui, true, "Copy", "Ctrl+C", Action::Copy);
            entry(ui, true, "Cut", "Ctrl+X", Action::Cut);
        }
        entry(ui, self.copied.is_some(), "Paste", "Ctrl+V", Action::Paste);
        if let Some(o) = object {
            entry(ui, true, "Delete", "Del", Action::Delete);
            ui.separator();
            entry(ui, true, "Look at it", "F", Action::LookAt);
            entry(ui, true, "Focus on it", "", Action::Focus);
            entry(ui, !o.locked, "Set down on the ground", "G", Action::SetDown);
            ui.separator();
            entry(ui, true, if o.visible { "Hide" } else { "Show" }, "H", Action::Hide);
            entry(ui, true, if o.locked { "Unlock" } else { "Lock in place" }, "L", Action::Lock);
        }
        if let Some(action) = chosen {
            self.act(ui.ctx(), action, id);
        }
    }

    pub fn act(&mut self, ctx: &egui::Context, action: Action, id: Option<u64>) {
        if action == Action::Paste {
            if let Some(o) = self.copied.clone() {
                self.paste(o);
            }
            return;
        }
        let Some(id) = id.filter(|id| self.object(*id).is_some()) else {
            self.status = "Select something first: click it in the picture or in the list.".into();
            return;
        };
        let name = self.object(id).map(|o| o.name.clone()).unwrap_or_default();
        let t = self.overlay_time();
        let around = outline(&self.engine, &self.project.shot, id, t);
        match action {
            Action::Paste => {}
            Action::Duplicate => {
                let step = self.step_aside(id);
                self.copy_of(id, step);
            }
            Action::Copy | Action::Cut => {
                self.copied = self.object(id).cloned();
                // As text, so that it can go to another window of the program.
                if let Some(text) = self.copied.as_ref().and_then(|o| serde_json::to_string(o).ok()) {
                    ctx.copy_text(text);
                }
                if action == Action::Cut {
                    self.delete(id);
                }
                self.status = format!("{} {name}. Ctrl+V pastes it.", if action == Action::Cut { "Cut" } else { "Copied" });
            }
            Action::Delete => {
                self.delete(id);
                self.status = format!("Deleted {name}. Ctrl+Z brings it back.");
            }
            Action::LookAt => {
                if let Some((lo, hi, model)) = around {
                    let middle = model.transform_point3((lo + hi) * 0.5);
                    let radius = (model.transform_vector3(hi - lo).length() * 0.5).max(0.15);
                    let c = &mut self.project.shot.camera;
                    let narrow = c.gate().min_element() * 0.5 / c.focal;
                    let away = (radius / narrow * 1.15).max(radius + 0.3);
                    let [_, _, forward] = c.pose.axes();
                    c.pose = Pose { position: middle - forward * away, ..c.pose };
                    c.focus = away;
                }
            }
            Action::Focus => {
                if let Some((lo, hi, model)) = around {
                    let middle = model.transform_point3((lo + hi) * 0.5);
                    let c = &mut self.project.shot.camera;
                    let away = (middle - c.pose.position).dot(c.pose.axes()[2]);
                    if away > 0.05 {
                        c.focus = away;
                        self.status = format!("Focused on {name}, {away:.2} m away");
                    } else {
                        self.status = format!("{name} is behind the camera.");
                    }
                }
            }
            Action::SetDown => {
                if let (Some(a), Some(o)) = (around, self.object_mut(id)) {
                    if !o.locked {
                        o.placement.position.y -= foot(a).y;
                    }
                }
            }
            Action::Hide => {
                if let Some(o) = self.object_mut(id) {
                    o.visible = !o.visible;
                }
            }
            Action::Lock => {
                if let Some(o) = self.object_mut(id) {
                    o.locked = !o.locked;
                }
            }
        }
    }

    fn delete(&mut self, id: u64) {
        self.project.shot.objects.retain(|o| o.id != id);
        if self.selected == Some(id) {
            self.selected = None;
            self.rigging = false;
        }
    }

    /// Far enough to the right to stand next to itself.
    fn step_aside(&self, id: u64) -> Vec3 {
        let right = self.project.shot.camera.pose.axes()[0];
        let right = Vec3::new(right.x, 0.0, right.z).normalize_or(Vec3::X);
        let width = outline(&self.engine, &self.project.shot, id, self.overlay_time()).map_or(0.5, |(lo, hi, model)| {
            let v = model.transform_vector3(hi - lo).abs();
            v.dot(right.abs())
        });
        right * (width * 1.08).clamp(0.15, 8.0)
    }

    /// Adds a copy of an object and selects it.
    pub(crate) fn copy_of(&mut self, id: u64, shift: Vec3) -> Option<u64> {
        let mut o = self.object(id)?.clone();
        o.placement.position += shift;
        Some(self.insert(o))
    }

    fn insert(&mut self, mut o: Object) -> u64 {
        o.id = self.project.next_id();
        o.name = next_name(&o.name, &self.project.shot.objects);
        o.locked = false;
        self.selected = Some(o.id);
        self.rigging = false;
        self.status = format!("Added {}", o.name);
        let id = o.id;
        self.project.shot.objects.push(o);
        id
    }

    fn paste(&mut self, o: Object) {
        if o.attach.is_some_and(|a| self.object(a.object).is_none()) {
            self.status = "Its holder is not in this scene.".into();
        }
        let id = self.insert(o);
        self.fresh = Some(id);
    }

    /// Moves something that was just added into the picture, and away from its
    /// twin. Waits until it is loaded.
    pub(crate) fn place_fresh(&mut self) {
        let Some(id) = self.fresh else { return };
        let Some(o) = self.object(id).cloned() else {
            self.fresh = None;
            return;
        };
        if o.is_scenery() || o.attach.is_some() {
            self.fresh = None;
            return;
        }
        let from_file = matches!(o.source, Source::File { .. });
        if self.engine.bounds(id).is_none() {
            if self.engine.loading == 0 {
                self.fresh = None;
            }
            return;
        }
        self.fresh = None;
        if from_file {
            let (lo, hi) = self.engine.bounds(id).unwrap();
            let size = (hi - lo).max_element() * o.placement.scale;
            // Files come in any unit.
            if !(0.05..=100.0).contains(&size) {
                let o = self.object_mut(id).unwrap();
                o.placement.scale *= 1.7 / size.max(1e-9);
                o.placement.position = -Vec3::new((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5) * o.placement.scale;
            }
        }
        let t = self.overlay_time();
        let Some(around) = outline(&self.engine, &self.project.shot, id, t) else { return };
        let (lo, hi, model) = around;
        let middle = model.transform_point3((lo + hi) * 0.5);
        let c = crate::engine::Engine::picture_matrix(&self.project.shot, t) * middle.extend(1.0);
        if c.w < 0.2 || c.x.abs() > c.w || c.y.abs() > c.w * 1.6 {
            let camera = &self.project.shot.camera;
            let [_, _, forward] = camera.pose.axes();
            let ahead = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::NEG_Z);
            let to = camera.pose.position + ahead * (camera.focus.clamp(1.5, 6.0) + (hi - lo).length() * model.x_axis.truncate().length() * 0.3);
            let shift = Vec3::new(to.x - middle.x, 0.0, to.z - middle.z);
            self.object_mut(id).unwrap().placement.position += shift;
        }
        let step = self.step_aside(id);
        for _ in 0..30 {
            let here = self.object(id).unwrap().placement.position;
            if !self.project.shot.objects.iter().any(|o| o.id != id && !o.is_scenery() && (o.placement.position - here).length() < 0.05) {
                break;
            }
            self.object_mut(id).unwrap().placement.position += step;
        }
    }

    pub fn undo(&mut self, back: bool) {
        self.let_go(false);
        if self.history.step(&mut self.project, back) {
            self.status = if back { "Undone." } else { "Done again." }.into();
            if self.selected.is_some_and(|id| self.object(id).is_none()) {
                self.selected = None;
                self.rigging = false;
            }
        } else {
            self.status = if back { "Nothing to undo." } else { "Nothing to do again." }.into();
        }
    }

    pub(crate) fn keys(&mut self, ctx: &egui::Context) {
        let hit = |modifiers, key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)));
        let (ctrl, both) = (Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT);
        if hit(both, Key::S) {
            self.save_project(true);
        }
        if hit(ctrl, Key::S) {
            self.save_project(false);
        }
        if hit(ctrl, Key::O) {
            self.open_project();
        }
        if hit(Modifiers::NONE, Key::F1) {
            self.help = !self.help;
        }
        // Text fields have their own copy, paste and undo.
        if ctx.wants_keyboard_input() {
            return;
        }
        if hit(both, Key::Z) || hit(ctrl, Key::Y) {
            self.undo(false);
        }
        if hit(ctrl, Key::Z) {
            self.undo(true);
        }
        if hit(ctrl, Key::N) {
            self.new_project();
        }
        for (modifiers, key, action) in [
            (ctrl, Key::D, Action::Duplicate),
            (Modifiers::NONE, Key::Delete, Action::Delete),
            (Modifiers::NONE, Key::Backspace, Action::Delete),
            (Modifiers::NONE, Key::F, Action::LookAt),
            (Modifiers::NONE, Key::G, Action::SetDown),
            (Modifiers::NONE, Key::H, Action::Hide),
            (Modifiers::NONE, Key::L, Action::Lock),
        ] {
            if hit(modifiers, key) {
                self.act(ctx, action, self.selected);
            }
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            match event {
                egui::Event::Copy => self.act(ctx, Action::Copy, self.selected),
                egui::Event::Cut => self.act(ctx, Action::Cut, self.selected),
                egui::Event::Paste(text) => match serde_json::from_str::<Object>(&text) {
                    Ok(o) => {
                        self.copied = Some(o.clone());
                        self.paste(o);
                    }
                    Err(_) => self.status = "The clipboard holds nothing from this program.".into(),
                },
                _ => {}
            }
        }
        if self.grab.is_none() && hit(Modifiers::NONE, Key::Escape) {
            if self.rigging { self.rigging = false } else { self.selected = None }
        }
        self.nudge(ctx);
    }

    /// Arrow keys: 1 cm, with Shift 10 cm.
    fn nudge(&mut self, ctx: &egui::Context) {
        let (d, fast) = ctx.input(|i| {
            let count = |k| i.num_presses(k) as f32;
            let d = Vec3::new(count(Key::ArrowRight) - count(Key::ArrowLeft), count(Key::PageUp) - count(Key::PageDown), count(Key::ArrowUp) - count(Key::ArrowDown));
            (if i.modifiers.command || i.modifiers.alt { Vec3::ZERO } else { d }, i.modifiers.shift)
        });
        if d == Vec3::ZERO {
            return;
        }
        let [right, _, forward] = self.project.shot.camera.pose.axes();
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalize_or(Vec3::ZERO);
        let step = (flat(right) * d.x + Vec3::Y * d.y + flat(forward) * d.z) * if fast { 0.1 } else { 0.01 };
        if let Some(o) = self.selected.and_then(|id| self.object_mut(id)).filter(|o| !o.locked) {
            o.placement.position += step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_can_be_undone_and_done_again() {
        let mut p = Project::default();
        let mut h = History::new(&p);
        let first = p.clone();
        p.shot.objects[1].placement.position.x = 1.0;
        h.settle(&p);
        // Looking around is no step, and undoing does not turn the camera.
        p.shot.camera.pose.yaw = 0.7;
        h.settle(&p);
        p.shot.objects.remove(1);
        assert!(h.step(&mut p, true));
        assert_eq!(p.shot.objects[1].placement.position.x, 1.0);
        assert!(h.step(&mut p, true));
        assert_eq!(p.shot.objects, first.shot.objects);
        assert_eq!(p.shot.camera.pose.yaw, 0.7);
        assert!(!h.step(&mut p, true));
        assert!(h.step(&mut p, false) && h.step(&mut p, false));
        assert_eq!(p.shot.objects.len(), 1);
        assert!(!h.can(false));
    }

    #[test]
    fn copies_get_names_of_their_own() {
        let mut p = Project::default();
        assert_eq!(next_name("Dancer", &p.shot.objects), "Dancer 2");
        p.shot.objects[0].name = "Dancer 2".into();
        assert_eq!(next_name("Dancer 2", &p.shot.objects), "Dancer 3");
        assert_eq!(next_name("1958", &p.shot.objects), "1958 2");
    }
}
