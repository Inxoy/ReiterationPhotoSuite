//! Copying, deleting, undoing, placing and the keyboard.

use crate::{
    app::App,
    hands::foot,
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

    /// Everything that is selected, the main one first.
    pub fn chosen(&self) -> Vec<u64> {
        self.selected.into_iter().chain(self.also.iter().copied()).filter(|id| self.object(*id).is_some()).collect()
    }

    pub fn is_chosen(&self, id: u64) -> bool {
        self.selected == Some(id) || self.also.contains(&id)
    }

    /// Only this one, or nothing.
    pub fn select(&mut self, id: Option<u64>) {
        if self.selected != id || !self.also.is_empty() {
            self.rigging = false;
        }
        self.selected = id;
        self.also.clear();
    }

    pub fn select_all(&mut self, ids: impl IntoIterator<Item = u64>) {
        self.select(None);
        for id in ids {
            self.select_too(id);
        }
    }

    fn select_too(&mut self, id: u64) {
        if self.is_chosen(id) {
            return;
        }
        // The last one is the main one: its settings are shown.
        self.also.extend(self.selected.replace(id));
        self.rigging = false;
    }

    /// Adds to what is selected, or takes away from it.
    pub fn toggle(&mut self, id: u64) {
        if !self.is_chosen(id) {
            return self.select_too(id);
        }
        self.also.retain(|i| *i != id);
        if self.selected == Some(id) {
            self.selected = self.also.pop();
        }
        self.rigging = false;
    }

    /// A name for one, a number for several.
    pub fn called(&self, ids: &[u64]) -> String {
        match ids {
            [id] => self.object(*id).map(|o| o.name.clone()).unwrap_or_default(),
            _ => format!("{} objects", ids.len()),
        }
    }

    /// The menu of what is selected. Also where nothing was clicked, for pasting.
    pub fn object_menu(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let mut entry = |ui: &mut egui::Ui, enabled: bool, name: &str, keys: &str, action: Action| {
            if ui.add_enabled(enabled, egui::Button::new(name).shortcut_text(keys)).clicked() {
                chosen = Some(action);
                ui.close_menu();
            }
        };
        ui.set_min_width(210.0);
        let ids = self.chosen();
        let objects: Vec<&Object> = ids.iter().filter_map(|id| self.object(*id)).collect();
        if !ids.is_empty() {
            ui.label(egui::RichText::new(self.called(&ids)).strong());
            ui.separator();
            entry(ui, true, "Duplicate", "Ctrl+D", Action::Duplicate);
            entry(ui, true, "Copy", "Ctrl+C", Action::Copy);
            entry(ui, true, "Cut", "Ctrl+X", Action::Cut);
        }
        entry(ui, !self.copied.is_empty(), "Paste", "Ctrl+V", Action::Paste);
        if !ids.is_empty() {
            entry(ui, true, "Delete", "Del", Action::Delete);
            ui.separator();
            entry(ui, true, if ids.len() > 1 { "Look at them" } else { "Look at it" }, "F", Action::LookAt);
            entry(ui, true, if ids.len() > 1 { "Focus on them" } else { "Focus on it" }, "", Action::Focus);
            entry(ui, objects.iter().any(|o| !o.locked), "Set down on the ground", "G", Action::SetDown);
            ui.separator();
            entry(ui, true, if objects.iter().any(|o| o.visible) { "Hide" } else { "Show" }, "H", Action::Hide);
            entry(ui, true, if objects.iter().all(|o| o.locked) { "Unlock" } else { "Lock in place" }, "L", Action::Lock);
        }
        ui.separator();
        if ui.add(egui::Button::new("Select everything").shortcut_text("Ctrl+A")).clicked() {
            self.select_everything();
            ui.close_menu();
        }
        if let Some(action) = chosen {
            self.act(ui.ctx(), action, &ids);
        }
    }

    /// All that can be seen, but not what it stands in.
    pub fn select_everything(&mut self) {
        let ids: Vec<u64> = self.project.shot.objects.iter().filter(|o| o.visible && !o.is_scenery()).map(|o| o.id).collect();
        self.status = format!("Selected {}", self.called(&ids));
        self.select_all(ids);
    }

    pub fn act(&mut self, ctx: &egui::Context, action: Action, ids: &[u64]) {
        if action == Action::Paste {
            return self.paste(self.copied.clone());
        }
        if ids.is_empty() {
            self.status = "Select something first: click it in the picture or in the list.".into();
            return;
        }
        let name = self.called(ids);
        let around = self.around(ids, self.overlay_time());
        let objects = |app: &Self| -> Vec<Object> { app.project.shot.objects.iter().filter(|o| ids.contains(&o.id)).cloned().collect() };
        match action {
            Action::Paste => {}
            Action::Duplicate => {
                let step = self.step_aside(ids);
                self.copies_of(ids, step);
            }
            Action::Copy | Action::Cut => {
                self.copied = objects(self);
                // As text, so that it can go to another window of the program.
                if let Ok(text) = serde_json::to_string(&self.copied) {
                    ctx.copy_text(text);
                }
                if action == Action::Cut {
                    self.delete(ids);
                }
                self.status = format!("{} {name}. Ctrl+V pastes.", if action == Action::Cut { "Cut" } else { "Copied" });
            }
            Action::Delete => {
                self.delete(ids);
                self.status = format!("Deleted {name}. Ctrl+Z undoes it.");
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
                        self.status = "That is behind the camera.".into();
                    }
                }
            }
            Action::SetDown => {
                for &id in ids {
                    let low = self.around(&[id], self.overlay_time()).map(|a| foot(a).y);
                    if let (Some(low), Some(o)) = (low, self.object_mut(id).filter(|o| !o.locked && o.attach.is_none())) {
                        o.placement.position.y -= low;
                    }
                }
            }
            Action::Hide => {
                let show = objects(self).iter().all(|o| !o.visible);
                self.change(ids, |o| o.visible = show);
            }
            Action::Lock => {
                let lock = objects(self).iter().any(|o| !o.locked);
                self.change(ids, |o| o.locked = lock);
            }
        }
    }

    /// Without what is locked, and what is held by something else in the group:
    /// that goes along by itself.
    pub(crate) fn movable(&self, ids: &[u64]) -> Vec<u64> {
        let free = |o: &Object| !o.locked && !o.attach.is_some_and(|a| ids.contains(&a.object));
        ids.iter().copied().filter(|id| self.object(*id).is_some_and(free)).collect()
    }

    fn change(&mut self, ids: &[u64], mut how: impl FnMut(&mut Object)) {
        self.project.shot.objects.iter_mut().filter(|o| ids.contains(&o.id)).for_each(&mut how);
    }

    fn delete(&mut self, ids: &[u64]) {
        self.project.shot.objects.retain(|o| !ids.contains(&o.id));
        self.forget_missing();
    }

    /// Drops what no longer exists from the selection.
    fn forget_missing(&mut self) {
        let left = self.chosen();
        if self.selected.is_some_and(|id| !left.contains(&id)) {
            self.rigging = false;
        }
        self.selected = left.first().copied();
        self.also = left.into_iter().skip(1).collect();
    }

    /// Far enough to the right to stand next to themselves.
    fn step_aside(&self, ids: &[u64]) -> Vec3 {
        let right = self.project.shot.camera.pose.axes()[0];
        let right = Vec3::new(right.x, 0.0, right.z).normalize_or(Vec3::X);
        let width = self.around(ids, self.overlay_time()).map_or(0.5, |(lo, hi, model)| model.transform_vector3(hi - lo).abs().dot(right.abs()));
        right * (width * 1.08).clamp(0.15, 12.0)
    }

    /// Adds copies of objects and selects them. In the order of `ids`.
    pub(crate) fn copies_of(&mut self, ids: &[u64], shift: Vec3) -> Vec<u64> {
        let originals = ids.iter().filter_map(|id| self.object(*id).cloned()).collect();
        let new = self.insert(originals);
        for &id in &new {
            // What is held goes along with its holder.
            let held = self.object(id).and_then(|o| o.attach).is_some_and(|a| new.contains(&a.object));
            if let Some(o) = self.object_mut(id).filter(|_| !held) {
                o.placement.position += shift;
            }
        }
        new
    }

    fn insert(&mut self, objects: Vec<Object>) -> Vec<u64> {
        let first = self.project.next_id();
        let old: Vec<u64> = objects.iter().map(|o| o.id).collect();
        let new: Vec<u64> = (first..).take(old.len()).collect();
        for (mut o, &id) in objects.into_iter().zip(&new) {
            o.id = id;
            o.name = next_name(&o.name, &self.project.shot.objects);
            o.locked = false;
            // Copied together, a lamp stays in the hand of the copy.
            if let Some(a) = &mut o.attach {
                if let Some(k) = old.iter().position(|i| *i == a.object) {
                    a.object = new[k];
                }
            }
            self.project.shot.objects.push(o);
        }
        self.select_all(new.iter().rev().copied());
        self.status = format!("Added {}", self.called(&new));
        new
    }

    fn paste(&mut self, objects: Vec<Object>) {
        if !objects.is_empty() {
            let new = self.insert(objects);
            self.fresh.push(new);
        }
    }

    /// Moves what was just added into the picture, and away from its twins.
    /// Waits until it is loaded.
    pub(crate) fn place_fresh(&mut self) {
        for group in std::mem::take(&mut self.fresh) {
            let ids: Vec<u64> = group.iter().copied().filter(|id| self.object(*id).is_some_and(|o| !o.is_scenery() && o.attach.is_none())).collect();
            if ids.iter().any(|id| self.engine.bounds(*id).is_none()) {
                if self.engine.loading > 0 {
                    self.fresh.push(group);
                }
                continue;
            }
            self.place(&ids);
        }
    }

    fn place(&mut self, ids: &[u64]) {
        for &id in ids {
            let (Some((lo, hi)), Some(o)) = (self.engine.bounds(id), self.object_mut(id)) else { continue };
            let size = (hi - lo).max_element() * o.placement.scale;
            // Files come in any unit.
            if matches!(o.source, Source::File { .. }) && !(0.05..=100.0).contains(&size) {
                o.placement.scale *= 1.7 / size.max(1e-9);
                o.placement.position = -Vec3::new((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5) * o.placement.scale;
            }
        }
        let t = self.overlay_time();
        let Some((lo, hi, model)) = self.around(ids, t) else { return };
        let middle = model.transform_point3((lo + hi) * 0.5);
        let c = crate::engine::Engine::picture_matrix(&self.project.shot, t) * middle.extend(1.0);
        if c.w < 0.2 || c.x.abs() > c.w || c.y.abs() > c.w * 1.6 {
            let camera = &self.project.shot.camera;
            let [_, _, forward] = camera.pose.axes();
            let ahead = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::NEG_Z);
            let to = camera.pose.position + ahead * (camera.focus.clamp(1.5, 6.0) + model.transform_vector3(hi - lo).length() * 0.3);
            self.change(ids, |o| o.placement.position += Vec3::new(to.x - middle.x, 0.0, to.z - middle.z));
        }
        let step = self.step_aside(ids);
        for _ in 0..30 {
            let (new, old): (Vec<&Object>, Vec<&Object>) = self.project.shot.objects.iter().filter(|o| !o.is_scenery()).partition(|o| ids.contains(&o.id));
            if !new.iter().any(|n| old.iter().any(|o| (o.placement.position - n.placement.position).length() < 0.05)) {
                break;
            }
            self.change(ids, |o| o.placement.position += step);
        }
    }

    pub fn undo(&mut self, back: bool) {
        self.let_go(false);
        if self.history.step(&mut self.project, back) {
            self.status = if back { "Undone." } else { "Done again." }.into();
            self.forget_missing();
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
        if hit(ctrl, Key::A) {
            self.select_everything();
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
                self.act(ctx, action, &self.chosen());
            }
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            match event {
                egui::Event::Copy => self.act(ctx, Action::Copy, &self.chosen()),
                egui::Event::Cut => self.act(ctx, Action::Cut, &self.chosen()),
                egui::Event::Paste(text) => match serde_json::from_str::<Vec<Object>>(&text) {
                    Ok(objects) => {
                        self.copied = objects.clone();
                        self.paste(objects);
                    }
                    Err(_) => self.status = "The clipboard holds nothing from this program.".into(),
                },
                _ => {}
            }
        }
        if self.grab.is_none() && self.band.is_none() && hit(Modifiers::NONE, Key::Escape) {
            if self.rigging { self.rigging = false } else { self.select(None) }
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
        let ids = self.movable(&self.chosen());
        self.change(&ids, |o| o.placement.position += step);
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
