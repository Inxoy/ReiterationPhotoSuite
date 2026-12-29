//! The mouse in the picture: selecting, moving, turning and sizing objects.

use crate::{
    app::App,
    engine::{Engine, View},
    project::{Placement, Source},
    splat::rig,
};
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Pos2, Rect, Stroke, Vec2};
use glam::{Mat4, Quat, Vec3};

const AXES: [(Vec3, Color32, &str); 3] = [
    (Vec3::X, Color32::from_rgb(235, 85, 80), "x"),
    (Vec3::Y, Color32::from_rgb(110, 200, 90), "y"),
    (Vec3::Z, Color32::from_rgb(90, 145, 245), "z"),
];
const LIT: Color32 = Color32::from_rgb(255, 205, 90);
/// Closer than this, in points, the pointer is on a handle.
const REACH: f32 = 9.0;

/// Which part of an object is held.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grip {
    Body,
    Axis(usize),
    Turn,
    Size,
}

/// An object being dragged. Everything is measured from where the drag began,
/// so nothing drifts.
pub struct Grab {
    grip: Grip,
    from: Pos2,
    /// Of the one that lands on whole steps, and stays under the pointer.
    placement: Placement,
    /// Everything that goes along, itself included, as it was. Last, where its
    /// own position is counted from: a hand that holds it, or a path.
    all: Vec<(u64, Placement, Vec3)>,
    /// Middle of the underside, in the world.
    base: Vec3,
    /// How far away the held spot is.
    depth: f32,
}

/// The camera as the overlay sees it: through the middle of the lens.
pub struct Eye {
    matrix: Mat4,
    back: Mat4,
    frame: Rect,
    position: Vec3,
    axes: [Vec3; 3],
    /// Metres per point on the screen, for things one metre away.
    per_point: f32,
}

impl Eye {
    pub fn new(shot: &crate::project::Shot, t: f32, frame: Rect) -> Self {
        let camera = &shot.camera;
        let state = shot.moves.at(camera, t, camera.window());
        let matrix = Engine::picture_matrix(shot, t);
        Self {
            matrix,
            back: matrix.inverse(),
            frame,
            position: state.pose.position,
            axes: state.pose.axes(),
            per_point: camera.gate().x / camera.image_distance(state.focal, state.focus) / frame.width().max(1.0),
        }
    }

    /// Place on the screen and distance, unless it is behind the camera.
    pub fn screen(&self, p: Vec3) -> Option<(Pos2, f32)> {
        let c = self.matrix * p.extend(1.0);
        let middle = self.frame.center();
        (c.w > 0.05).then(|| (pos2(middle.x + c.x / c.w * self.frame.width() * 0.5, middle.y - c.y / c.w * self.frame.height() * 0.5), c.w))
    }

    fn ray(&self, p: Pos2) -> Vec3 {
        let d = (p - self.frame.center()) / self.frame.size() * 2.0;
        (self.back.project_point3(Vec3::new(d.x, -d.y, 0.01)) - self.position).normalize_or(self.axes[2])
    }

    /// Along the picture: sideways and up.
    fn beside(&self, d: Vec2, depth: f32) -> Vec3 {
        let [right, up, forward] = self.axes;
        let k = depth * self.per_point;
        // Straight up in the world, unless seen from high above.
        let level = (1.0 - forward.y * forward.y).sqrt();
        let up = if level > 0.5 { Vec3::Y / level } else { up };
        right * d.x * k - up * d.y * k
    }

    /// Over the ground: `base` stays under the pointer.
    fn over_ground(&self, base: Vec3, d: Vec2, depth: f32) -> Vec3 {
        let drop = base.y - self.position.y;
        if let Some((start, _)) = self.screen(base) {
            if self.ray(start).y * drop.signum() > 0.05 {
                let ray = self.ray(start + d);
                let flat = Vec3::new(ray.x, 0.0, ray.z);
                // Towards the horizon the ground runs off to infinity.
                let far = (3.0 * Vec3::new(base.x - self.position.x, 0.0, base.z - self.position.z).length()).max(12.0);
                let towards = ray.y * drop.signum();
                let distance = if towards > 1e-4 { (drop.abs() / towards * flat.length()).min(far) } else { far };
                let to = self.position + flat.normalize_or(Vec3::ZERO) * distance;
                return Vec3::new(to.x - base.x, 0.0, to.z - base.z);
            }
        }
        // At eye height: up on the screen is away.
        let [right, up, forward] = self.axes;
        let away = Vec3::new(forward.x, 0.0, forward.z).try_normalize().unwrap_or(Vec3::new(up.x, 0.0, up.z).normalize_or(Vec3::NEG_Z));
        (Vec3::new(right.x, 0.0, right.z) * d.x - away * d.y * 3.0) * depth * self.per_point
    }
}

impl Grab {
    /// Where the object goes when the pointer is at `to`.
    fn placement(&self, eye: &Eye, to: Pos2, shift: bool, steps: bool) -> Placement {
        let mut p = self.placement;
        let d = to - self.from;
        match self.grip {
            Grip::Body => {
                // Things on the ground slide over it. Others follow the pointer.
                let ground = self.base.y.abs() < 0.3;
                p.position += if ground != shift { eye.over_ground(self.base, d, self.depth) } else { eye.beside(d, self.depth) };
            }
            Grip::Axis(axis) => {
                let step = self.depth * eye.per_point * 40.0;
                if let (Some((a, _)), Some((b, _))) = (eye.screen(self.base), eye.screen(self.base + AXES[axis].0 * step)) {
                    let along = (b - a) / step;
                    p.position[axis] += d.dot(along) / along.length_sq().max(1e-6);
                }
            }
            Grip::Turn => {
                p.rotation.y += d.x * 0.5;
                if steps {
                    p.rotation.y = (p.rotation.y / 15.0).round() * 15.0;
                }
                p.rotation.y = (p.rotation.y + 180.0).rem_euclid(360.0) - 180.0;
            }
            Grip::Size => {
                if let Some((middle, _)) = eye.screen(self.base) {
                    let ratio = (to - middle).length() / (self.from - middle).length().max(4.0);
                    p.scale = (p.scale * ratio).clamp(0.001, 1000.0);
                    if steps {
                        p.scale = ((p.scale * 10.0).round() / 10.0).max(0.1);
                    }
                }
            }
        }
        if steps && !matches!(self.grip, Grip::Turn | Grip::Size) {
            for axis in 0..3 {
                if (p.position[axis] - self.placement.position[axis]).abs() > 1e-4 {
                    p.position[axis] = (p.position[axis] * 10.0).round() / 10.0;
                }
            }
        }
        p
    }

    /// The same change for everything that goes along.
    fn placements(&self, lead: Placement) -> Vec<(u64, Placement)> {
        let (was, shift) = (self.placement, lead.position - self.placement.position);
        let (angle, ratio) = (lead.rotation.y - was.rotation.y, lead.scale / was.scale);
        let turn = Quat::from_rotation_y(angle.to_radians());
        let place = |&(id, mut p, from): &(u64, Placement, Vec3)| {
            match self.grip {
                Grip::Body | Grip::Axis(_) => p.position += shift,
                Grip::Turn | Grip::Size => {
                    // About the foot of the group, wherever a file has its origin.
                    let foot = self.base - from;
                    p.position = foot + turn * (p.position - foot) * ratio;
                    p.rotation.y = (p.rotation.y + angle + 180.0).rem_euclid(360.0) - 180.0;
                    p.scale *= ratio;
                }
            }
            (id, p)
        };
        self.all.iter().map(place).collect()
    }
}

/// Smallest and largest corner of an object around `t`, in its own space, and
/// that space in the world.
pub fn outline(engine: &Engine, shot: &crate::project::Shot, id: u64, t: f32) -> Option<(Vec3, Vec3, Mat4)> {
    let o = shot.objects.iter().find(|o| o.id == id)?;
    // Falling things are placed where they are let go.
    let model = if o.falls() { Mat4::from_translation(o.placement.position) * o.placement.turn() } else { engine.model(shot, o, t) };
    let (lo, hi) = match &o.source {
        Source::Light { radius } => (Vec3::splat(-radius), Vec3::splat(*radius)),
        Source::Fluid(f) => (-f.area, f.area),
        _ => match (engine.track(id), &o.figure) {
            (Some(track), Some(_)) => {
                let joints: Vec<Vec3> = (0..rig::JOINTS).map(|j| track.joint(j, t)).collect();
                let edge = Vec3::splat(rig::height(&o.figure.as_ref()?.rest) * 0.05);
                (joints.iter().copied().fold(Vec3::INFINITY, Vec3::min) - edge, joints.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max) + edge * 2.0)
            }
            _ => engine.bounds(id)?,
        },
    };
    Some((lo, hi, model))
}

pub fn foot(outline: (Vec3, Vec3, Mat4)) -> Vec3 {
    let (lo, hi, model) = outline;
    let corners = corners(lo, hi).map(|c| model.transform_point3(c));
    let low = corners.iter().copied().fold(Vec3::INFINITY, Vec3::min);
    let high = corners.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max);
    Vec3::new((low.x + high.x) * 0.5, low.y, (low.z + high.z) * 0.5)
}

fn corners(lo: Vec3, hi: Vec3) -> [Vec3; 8] {
    std::array::from_fn(|i| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))
}

fn to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let (ab, ap) = (b - a, p - a);
    (ap - ab * (ap.dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0)).length()
}

/// The handles around the selected object, as they lie on the screen.
struct Handles {
    middle: Pos2,
    arrows: [Option<Pos2>; 3],
    ring: Vec<Pos2>,
    size: Pos2,
    edges: Vec<[Pos2; 2]>,
    depth: f32,
}

impl Handles {
    fn new(eye: &Eye, outline: (Vec3, Vec3, Mat4)) -> Option<Self> {
        let (lo, hi, model) = outline;
        let base = foot(outline);
        let (middle, depth) = eye.screen(base)?;
        let unit = depth * eye.per_point;
        let arrows = AXES.map(|(axis, ..)| eye.screen(base + axis * unit * 78.0).map(|p| p.0).filter(|p| (*p - middle).length() > 16.0));
        let ring = (0..=48).filter_map(|k| {
            let a = k as f32 / 48.0 * std::f32::consts::TAU;
            eye.screen(base + Vec3::new(a.cos(), 0.0, a.sin()) * unit * 52.0).map(|p| p.0)
        });
        let points = corners(lo, hi).map(|c| eye.screen(model.transform_point3(c)).map(|p| p.0));
        let mut edges = Vec::new();
        for i in 0..8usize {
            for bit in [1, 2, 4] {
                if let (0, Some(a), Some(b)) = (i & bit, points[i], points[i | bit]) {
                    edges.push([a, b]);
                }
            }
        }
        // At the upper right of the box, but always within reach.
        let inside = eye.frame.shrink(14.0);
        let seen = points.iter().flatten().fold(Rect::from_min_max(middle, middle + vec2(36.0, 0.0)), |r, p| r.union(Rect::from_min_max(*p, *p)));
        let size = inside.clamp(seen.right_top() + vec2(8.0, -8.0));
        Some(Self { middle, arrows, ring: ring.collect(), size, edges, depth })
    }

    fn at(&self, p: Pos2) -> Option<Grip> {
        if (p - self.size).length() < REACH + 2.0 {
            return Some(Grip::Size);
        }
        let near = |a: &usize| self.arrows[*a].map_or(f32::INFINITY, |tip| to_segment(p, self.middle + (tip - self.middle) * 0.25, tip));
        let axis = (0..3).min_by(|a, b| near(a).total_cmp(&near(b)))?;
        if near(&axis) < REACH {
            return Some(Grip::Axis(axis));
        }
        self.ring.windows(2).any(|w| to_segment(p, w[0], w[1]) < REACH * 0.8).then_some(Grip::Turn)
    }

    fn draw_box(&self, painter: &egui::Painter) {
        for e in &self.edges {
            painter.line_segment(*e, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 205, 90, 90)));
        }
    }

    fn draw(&self, painter: &egui::Painter, hot: Option<Grip>) {
        self.draw_box(painter);
        let color = |grip, usual| if hot == Some(grip) { LIT } else { usual };
        let width = |grip| if hot == Some(grip) { 4.0_f32 } else { 2.0 };
        for w in self.ring.windows(2) {
            painter.line_segment([w[0], w[1]], Stroke::new(width(Grip::Turn), color(Grip::Turn, Color32::from_gray(215))));
        }
        for (axis, tip) in self.arrows.iter().enumerate() {
            let Some(tip) = tip else { continue };
            let color = color(Grip::Axis(axis), AXES[axis].1);
            let along = (*tip - self.middle).normalized();
            painter.line_segment([self.middle, *tip], Stroke::new(width(Grip::Axis(axis)), color));
            painter.add(egui::Shape::convex_polygon(vec![*tip + along * 9.0, *tip + along.rot90() * 5.0, *tip - along.rot90() * 5.0], color, Stroke::NONE));
        }
        painter.circle_filled(self.middle, 3.5, Color32::WHITE);
        let square = Rect::from_center_size(self.size, Vec2::splat(if hot == Some(Grip::Size) { 13.0 } else { 10.0 }));
        painter.rect(square, 2.0, color(Grip::Size, Color32::WHITE), Stroke::new(1.0_f32, Color32::BLACK));
    }
}

impl App {
    /// Lights and springs of water are small or thin, so they have a mark to click.
    fn marks(&self, eye: &Eye, t: f32) -> Vec<(u64, Pos2, String)> {
        let shot = &self.project.shot;
        let marked = shot.objects.iter().filter(|o| o.visible && matches!(o.source, Source::Light { .. } | Source::Fluid(_)));
        marked
            .filter_map(|o| {
                let (p, _) = eye.screen(self.engine.model(shot, o, t).w_axis.truncate())?;
                eye.frame.contains(p).then(|| (o.id, p, o.name.clone()))
            })
            .collect()
    }

    /// What is under the pointer, and how far away. Without an object it is
    /// scenery, which stays where it is.
    pub(crate) fn pick(&mut self, eye: &Eye, p: Pos2, t: f32) -> (Option<u64>, Option<f32>) {
        let frame = eye.frame;
        if !frame.contains(p) {
            return (None, None);
        }
        let hit = self.engine.pick(&self.project.shot, self.view, (p.x - frame.left()) / frame.width(), (p.y - frame.top()) / frame.height());
        let marks = self.marks(eye, t);
        let mark = marks.iter().filter(|m| (m.1 - p).length() < 13.0).min_by(|a, b| (a.1 - p).length().total_cmp(&(b.1 - p).length()));
        match (mark, hit) {
            (Some(m), _) => (Some(m.0), hit.map(|h| h.1)),
            (None, Some((id, d))) => (id, Some(d)),
            (None, None) => (None, None),
        }
    }

    /// Outline of an object, or a box around several.
    pub(crate) fn around(&self, ids: &[u64], t: f32) -> Option<(Vec3, Vec3, Mat4)> {
        let shot = &self.project.shot;
        if let [id] = ids {
            return outline(&self.engine, shot, *id, t);
        }
        let points: Vec<Vec3> = ids.iter().filter_map(|id| outline(&self.engine, shot, *id, t)).flat_map(|(lo, hi, model)| corners(lo, hi).map(|c| model.transform_point3(c))).collect();
        let lo = points.iter().copied().reduce(Vec3::min)?;
        Some((lo, points.iter().copied().fold(lo, Vec3::max), Mat4::IDENTITY))
    }

    /// Selects what has its middle in the box, along with what already is.
    fn select_in(&mut self, eye: &Eye, area: Rect, t: f32) {
        let inside = |id: u64| {
            let Some((lo, hi, model)) = outline(&self.engine, &self.project.shot, id, t) else { return false };
            eye.screen(model.transform_point3((lo + hi) * 0.5)).is_some_and(|p| area.contains(p.0))
        };
        let found: Vec<u64> = self.project.shot.objects.iter().filter(|o| o.visible && !o.is_scenery() && inside(o.id)).map(|o| o.id).collect();
        let mut all = self.chosen();
        all.reverse();
        all.extend(found);
        self.select_all(all);
        self.status = format!("Selected {}", self.called(&self.chosen()));
    }

    /// Selecting and dragging. True while the pointer is busy with an object.
    pub(crate) fn handle_objects(&mut self, ui: &egui::Ui, response: &egui::Response, frame: Rect, painter: &egui::Painter) -> bool {
        let t = self.overlay_time();
        let eye = Eye::new(&self.project.shot, t, frame);
        let (pointer, origin, modifiers) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.press_origin(), i.modifiers));

        let chosen = if self.rigging { vec![] } else { self.chosen() };
        let moving: Vec<u64> = self.movable(&chosen).into_iter().filter(|id| self.object(*id).is_some_and(|o| o.visible)).collect();
        let handles = self.around(&moving, t).and_then(|a| Handles::new(&eye, a));

        if response.drag_started_by(egui::PointerButton::Primary) {
            // Where the button went down; by now the pointer has moved on.
            if let Some(p) = origin {
                self.take_hold(&eye, handles.as_ref(), p, t, modifiers);
            }
        }
        if self.grab.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.let_go(true);
        }
        if let (Some(grab), Some(to)) = (&self.grab, pointer) {
            if response.dragged_by(egui::PointerButton::Primary) {
                let placement = grab.placement(&eye, to, modifiers.shift, modifiers.command);
                self.status = match grab.grip {
                    Grip::Body | Grip::Axis(_) => format!("At {:.2}, {:.2}, {:.2} m", placement.position.x, placement.position.y, placement.position.z),
                    Grip::Turn => format!("Turned to {:.0}°", placement.rotation.y),
                    Grip::Size => format!("Scale {:.2}", placement.scale),
                };
                for (id, placement) in grab.placements(placement) {
                    if let Some(o) = self.object_mut(id) {
                        o.placement = placement;
                    }
                }
            }
        }

        // The outline may have moved just now.
        let moving = if self.grab.is_some() { self.movable(&self.chosen()) } else { moving };
        let handles = self.around(&moving, t).and_then(|a| Handles::new(&eye, a));
        if let (Some(from), Some(to)) = (self.band, pointer) {
            let area = Rect::from_two_pos(from, to);
            painter.rect(area, 0.0, Color32::from_rgba_unmultiplied(255, 205, 90, 8), Stroke::new(1.0_f32, LIT));
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.band = None;
            } else if !response.dragged_by(egui::PointerButton::Primary) {
                self.band = None;
                self.select_in(&eye, area, t);
            }
            return true;
        }
        let held = self.grab.as_ref().map(|g| g.grip);
        let hovered = pointer.filter(|_| response.hovered() && held.is_none()).and_then(|p| handles.as_ref()?.at(p));
        if self.settings.handles {
            if response.hovered() || held.is_some() {
                for (id, p, name) in self.marks(&eye, t) {
                    let hot = pointer.is_some_and(|q| (q - p).length() < 13.0);
                    let color = if hot || self.is_chosen(id) { LIT } else { Color32::from_white_alpha(130) };
                    painter.circle_stroke(p, 8.0, Stroke::new(1.5_f32, color));
                    painter.circle_filled(p, 2.0, color);
                    if hot {
                        painter.text(p + vec2(13.0, 0.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), Color32::WHITE);
                    }
                }
            }
            if chosen.len() > 1 {
                for h in chosen.iter().filter_map(|id| Handles::new(&eye, outline(&self.engine, &self.project.shot, *id, t)?)) {
                    h.draw_box(painter);
                }
            }
            if let Some(h) = &handles {
                h.draw(painter, held.or(hovered));
            }
        }
        match held.or(hovered) {
            Some(Grip::Size) => ui.ctx().set_cursor_icon(CursorIcon::ResizeNeSw),
            Some(Grip::Turn) => ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal),
            Some(_) => ui.ctx().set_cursor_icon(if held.is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab }),
            None => {}
        }
        if self.grab.is_some() {
            if !response.dragged_by(egui::PointerButton::Primary) {
                self.let_go(false);
            }
            return true;
        }

        if self.rigging {
            return false;
        }
        if response.double_clicked() {
            if let Some(p) = response.interact_pointer_pos() {
                match self.pick(&eye, p, t).1 {
                    Some(d) => {
                        self.project.shot.camera.focus = d;
                        self.status = format!("Focused at {d:.2} m");
                    }
                    None => self.status = "Nothing to focus on there.".into(),
                }
            }
        } else if (response.clicked() && hovered.is_none()) || response.secondary_clicked() {
            if let Some(p) = response.interact_pointer_pos() {
                let hit = self.pick(&eye, p, t).0;
                match hit {
                    // A menu for all of them.
                    Some(id) if response.secondary_clicked() && self.is_chosen(id) => {}
                    Some(id) if modifiers.command => self.toggle(id),
                    None if modifiers.command => {}
                    _ => self.select(hit),
                }
                let chosen = self.chosen();
                if !chosen.is_empty() {
                    self.status = format!("Selected {}", self.called(&chosen));
                }
            }
        }
        false
    }

    fn take_hold(&mut self, eye: &Eye, handles: Option<&Handles>, p: Pos2, t: f32, modifiers: egui::Modifiers) {
        if self.rigging || !eye.frame.contains(p) {
            return;
        }
        let (id, grip, depth) = match (handles.and_then(|h| Some((h, h.at(p)?))), self.selected) {
            (Some((h, grip)), Some(id)) if self.settings.handles => (id, grip, h.depth),
            _ => {
                let (Some(id), depth) = self.pick(eye, p, t) else {
                    if modifiers.command {
                        self.band = Some(p);
                    }
                    return;
                };
                (id, Grip::Body, depth.unwrap_or(3.0))
            }
        };
        if !self.is_chosen(id) {
            self.select(Some(id));
        }
        if grip == Grip::Body && self.object(id).is_none_or(|o| o.locked) {
            self.status = "This is locked in place. Unlock it with a right-click.".into();
            return;
        }
        let moving = self.movable(&self.chosen());
        // Something held by another in the group cannot lead.
        let Some(mut lead) = Some(id).filter(|id| moving.contains(id)).or(moving.first().copied()) else { return };
        // The held spot belongs to one of them, the handles to all.
        let Some(around) = self.around(if grip == Grip::Body { std::slice::from_ref(&lead) } else { &moving }, t) else { return };
        let base = foot(around);
        let part = |id: &u64| {
            let o = self.object(*id)?;
            // Where the engine has it, less its own position.
            let from = if o.falls() { Vec3::ZERO } else { self.engine.model(&self.project.shot, o, t).w_axis.truncate() - o.placement.position };
            Some((*id, o.placement, from))
        };
        let mut all: Vec<_> = moving.iter().filter_map(part).collect();
        if modifiers.alt {
            let originals = self.chosen();
            let copies = self.copies_of(&originals, Vec3::ZERO);
            let twin = |id: u64| originals.iter().position(|i| *i == id).map_or(id, |k| copies[k]);
            lead = twin(lead);
            all.iter_mut().for_each(|a| a.0 = twin(a.0));
        }
        let Some(o) = self.object(lead) else { return };
        let depth = if matches!(o.source, Source::Light { .. } | Source::Fluid(_)) { eye.screen(base).map_or(depth, |s| s.1) } else { depth };
        self.grab = Some(Grab { grip, from: p, placement: o.placement, all, base, depth });
    }

    /// `back` puts the object where it was.
    pub(crate) fn let_go(&mut self, back: bool) {
        let Some(grab) = self.grab.take() else { return };
        if back {
            for (id, placement, _) in grab.all {
                if let Some(o) = self.object_mut(id) {
                    o.placement = placement;
                }
            }
            self.status = "Put back.".into();
        }
    }

    /// Seconds into the exposure that the overlay should show.
    pub(crate) fn overlay_time(&self) -> f32 {
        match self.view {
            View::Moment(k) => k * self.project.shot.camera.window(),
            View::Exposure | View::InOrder => 0.0,
        }
    }
}

/// Runs the whole window without a screen: real panels, made-up mouse and keys.
#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{edit::Action, project::{Object, Project}, splat::props::Prop};
    use eframe::egui_wgpu;
    use egui::{Event, Key, Modifiers, PointerButton};
    use std::sync::Arc;

    pub struct Desk {
        pub app: App,
        ctx: egui::Context,
        gpu: egui_wgpu::RenderState,
        time: f64,
        size: Vec2,
        modifiers: Modifiers,
        last: Option<egui::FullOutput>,
    }

    impl Desk {
        pub fn new() -> Option<Self> {
            let instance = wgpu::Instance::default();
            let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))?;
            let wanted = wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() };
            let (device, queue) = pollster::block_on(adapter.request_device(&wanted, None)).ok()?;
            let target_format = wgpu::TextureFormat::Rgba8Unorm;
            let renderer = egui_wgpu::Renderer::new(&device, target_format, None, 1, false);
            let gpu = egui_wgpu::RenderState {
                adapter: Arc::new(adapter),
                available_adapters: Arc::from(vec![]),
                device: Arc::new(device),
                queue: Arc::new(queue),
                target_format,
                renderer: Arc::new(egui::mutex::RwLock::new(renderer)),
            };
            let ctx = egui::Context::default();
            let app = App::with(gpu.clone(), &ctx);
            let mut desk = Self { app, ctx, gpu, time: 0.0, size: vec2(1500.0, 940.0), modifiers: Modifiers::NONE, last: None };
            desk.app.settings.live_samples = 32;
            for _ in 0..4 {
                desk.frame(vec![]);
            }
            Some(desk)
        }

        pub fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                modifiers: self.modifiers,
                events,
                ..Default::default()
            };
            let ctx = self.ctx.clone();
            let output = ctx.run(input, |ctx| self.app.refresh(ctx));
            for (id, delta) in &output.textures_delta.set {
                self.gpu.renderer.write().update_texture(&self.gpu.device, &self.gpu.queue, *id, delta);
            }
            self.last = Some(output);
        }

        fn button(&self, pos: Pos2, button: PointerButton, pressed: bool) -> Event {
            Event::PointerButton { pos, button, pressed, modifiers: self.modifiers }
        }

        pub fn click(&mut self, p: Pos2, button: PointerButton) {
            // Far enough from the last one not to be a double click.
            self.time += 1.0;
            self.frame(vec![Event::PointerMoved(p)]);
            self.frame(vec![self.button(p, button, true)]);
            self.frame(vec![self.button(p, button, false)]);
            self.frame(vec![]);
        }

        pub fn press(&mut self, a: Pos2, b: Pos2) {
            self.time += 1.0;
            self.frame(vec![Event::PointerMoved(a)]);
            self.frame(vec![self.button(a, PointerButton::Primary, true)]);
            for k in 1..=8 {
                self.frame(vec![Event::PointerMoved(a + (b - a) * (k as f32 / 8.0))]);
            }
        }

        pub fn drag(&mut self, a: Pos2, b: Pos2) {
            self.press(a, b);
            self.frame(vec![self.button(b, PointerButton::Primary, false)]);
            self.frame(vec![]);
        }

        pub fn key(&mut self, key: Key, modifiers: Modifiers) {
            let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
            self.modifiers = modifiers;
            self.frame(vec![event(true)]);
            self.frame(vec![event(false)]);
            self.modifiers = Modifiers::NONE;
            self.frame(vec![]);
        }

        pub fn on_screen(&self, p: Vec3) -> Pos2 {
            Eye::new(&self.app.project.shot, self.app.overlay_time(), self.app.frame).screen(p).unwrap().0
        }

        /// A picture of the whole window.
        pub fn save(&mut self, name: &str) {
            for _ in 0..12 {
                self.frame(vec![]);
            }
            let output = self.last.take().unwrap();
            let (w, h) = (self.size.x as u32, self.size.y as u32);
            let (device, queue) = (&self.gpu.device, &self.gpu.queue);
            let shapes = self.ctx.tessellate(output.shapes, 1.0);
            let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [w, h], pixels_per_point: 1.0 };
            let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
            let target = device.create_texture(&wgpu::TextureDescriptor {
                label: None, size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: self.gpu.target_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[],
            });
            let view = target.create_view(&Default::default());
            let mut encoder = device.create_command_encoder(&Default::default());
            let mut renderer = self.gpu.renderer.write();
            let mut before = renderer.update_buffers(device, queue, &mut encoder, &shapes, &screen);
            {
                let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None,
                });
                renderer.render(&mut pass.forget_lifetime(), &shapes, &screen);
            }
            let stride = (w * 4).next_multiple_of(256);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (stride * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
            encoder.copy_texture_to_buffer(target.as_image_copy(), wgpu::ImageCopyBuffer { buffer: &buffer, layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: None } }, size);
            before.push(encoder.finish());
            queue.submit(before);
            buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
            device.poll(wgpu::Maintain::Wait);
            let bytes = buffer.slice(..).get_mapped_range();
            let picture = image::RgbImage::from_fn(w, h, |x, y| {
                let i = (y * stride + x * 4) as usize;
                image::Rgb([bytes[i], bytes[i + 1], bytes[i + 2]])
            });
            std::fs::create_dir_all("target/window").unwrap();
            picture.save(format!("target/window/{name}.png")).unwrap();
        }
    }

    /// A stage with a bust to the left and a plinth to the right.
    fn desk() -> Option<Desk> {
        let mut desk = Desk::new()?;
        let mut p = Project::default();
        p.shot.objects.truncate(1);
        for (id, prop, x) in [(5, Prop::Bust, -0.8), (6, Prop::Plinth, 0.8)] {
            let mut o = Object::from_shelf(id, prop);
            o.placement.position = Vec3::new(x, 0.0, 0.0);
            p.shot.objects.push(o);
        }
        desk.app.project = p;
        for _ in 0..4 {
            desk.frame(vec![]);
        }
        Some(desk)
    }

    fn middle(desk: &Desk, id: u64) -> Pos2 {
        let (lo, hi, model) = outline(&desk.app.engine, &desk.app.project.shot, id, 0.0).unwrap();
        desk.on_screen(model.transform_point3((lo + hi) * 0.5))
    }

    fn place(desk: &Desk, id: u64) -> Vec3 {
        desk.app.object(id).unwrap().placement.position
    }

    #[test]
    fn a_click_selects_what_is_there() {
        let Some(mut desk) = desk() else { return };
        for id in [5, 6] {
            let p = middle(&desk, id);
            desk.click(p, PointerButton::Primary);
            assert_eq!(desk.app.selected, Some(id));
        }
        let floor = desk.on_screen(Vec3::new(0.0, 0.0, 1.5));
        desk.click(floor, PointerButton::Primary);
        assert_eq!(desk.app.selected, None, "the stage is scenery");
        // Hidden things are not in the way.
        let p = middle(&desk, 5);
        desk.app.object_mut(5).unwrap().visible = false;
        desk.click(p, PointerButton::Primary);
        assert_eq!(desk.app.selected, None);
    }

    #[test]
    fn dragging_moves_over_the_ground_and_can_be_undone() {
        let Some(mut desk) = desk() else { return };
        let (from, before) = (middle(&desk, 6), place(&desk, 6));
        // The foot follows the pointer exactly.
        let (a, b) = (desk.on_screen(before), desk.on_screen(Vec3::new(1.3, 0.0, -1.0)));
        desk.drag(from, from + (b - a));
        let after = place(&desk, 6);
        assert!((after - Vec3::new(1.3, 0.0, -1.0)).length() < 0.06, "{after}");
        let camera = desk.app.project.shot.camera.pose;
        assert_eq!(camera, Project::default().shot.camera.pose, "the camera stays");
        desk.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(place(&desk, 6), before, "one step takes back the whole drag");
        desk.key(Key::Y, Modifiers::COMMAND);
        assert_eq!(place(&desk, 6), after);
        // Shift lifts it.
        desk.key(Key::Z, Modifiers::COMMAND);
        desk.modifiers = Modifiers::SHIFT;
        desk.drag(from, from - vec2(0.0, 60.0));
        desk.modifiers = Modifiers::NONE;
        let lifted = place(&desk, 6);
        assert!(lifted.y > 0.1 && lifted.z == before.z, "{lifted}");
        // Locked things stay, and so does the ground: that turns the camera.
        desk.app.object_mut(5).unwrap().locked = true;
        let (p, was) = (middle(&desk, 5), place(&desk, 5));
        desk.drag(p, p + vec2(80.0, 0.0));
        assert_eq!(place(&desk, 5), was);
        desk.app.project.shot.camera.pose = camera;
        let floor = desk.on_screen(Vec3::new(0.0, 0.0, 1.5));
        desk.drag(floor, floor + vec2(60.0, 0.0));
        assert_ne!(desk.app.project.shot.camera.pose.yaw, camera.yaw);
    }

    #[test]
    fn the_handles_move_turn_and_size() {
        let Some(mut desk) = desk() else { return };
        let p = middle(&desk, 6);
        desk.click(p, PointerButton::Primary);
        let handles = |desk: &Desk| {
            let eye = Eye::new(&desk.app.project.shot, 0.0, desk.app.frame);
            Handles::new(&eye, outline(&desk.app.engine, &desk.app.project.shot, 6, 0.0).unwrap()).unwrap()
        };
        let before = place(&desk, 6);
        let h = handles(&desk);
        let tip = h.arrows[0].unwrap();
        desk.drag(tip, tip + vec2(50.0, 20.0));
        let after = place(&desk, 6);
        assert!(after.x > before.x + 0.1 && after.y == before.y && after.z == before.z, "{after}");
        let h = handles(&desk);
        assert_eq!(h.at(h.size), Some(Grip::Size));
        desk.drag(h.size, h.size + (h.size - h.middle) * 0.3);
        let scale = desk.app.object(6).unwrap().placement.scale;
        let was = Object::from_shelf(6, Prop::Plinth).placement.scale;
        assert!((scale / was - 1.3).abs() < 0.05, "{scale}");
        let ring = handles(&desk).ring.into_iter().find(|p| handles(&desk).at(*p) == Some(Grip::Turn)).unwrap();
        desk.drag(ring, ring + vec2(60.0, 0.0));
        assert!((desk.app.object(6).unwrap().placement.rotation.y - 30.0).abs() < 1.0);
    }

    #[test]
    fn copies_stand_beside_the_original() {
        let Some(mut desk) = desk() else { return };
        let p = middle(&desk, 6);
        desk.click(p, PointerButton::Primary);
        desk.key(Key::D, Modifiers::COMMAND);
        assert_eq!(desk.app.project.shot.objects.len(), 4);
        let copy = desk.app.selected.unwrap();
        assert!(copy != 6 && place(&desk, copy).x > place(&desk, 6).x + 0.2);
        // Copy and paste, as the window system reports them.
        desk.frame(vec![Event::Copy]);
        let text = serde_json::to_string(&[desk.app.object(copy).unwrap()]).unwrap();
        desk.frame(vec![Event::Paste(text)]);
        desk.frame(vec![]);
        let pasted = desk.app.selected.unwrap();
        assert!((place(&desk, pasted) - place(&desk, copy)).length() > 0.1, "not inside each other");
        desk.key(Key::Delete, Modifiers::NONE);
        assert!(desk.app.object(pasted).is_none());
        desk.key(Key::Z, Modifiers::COMMAND);
        assert!(desk.app.object(pasted).is_some());
        // Alt pulls out a copy and leaves the original.
        let (p, was, count) = (middle(&desk, 5), place(&desk, 5), desk.app.project.shot.objects.len());
        desk.modifiers = Modifiers::ALT;
        desk.drag(p, p + vec2(-40.0, 30.0));
        desk.modifiers = Modifiers::NONE;
        assert_eq!((place(&desk, 5), desk.app.project.shot.objects.len()), (was, count + 1));
    }

    #[test]
    fn several_are_selected_and_move_together() {
        let Some(mut desk) = desk() else { return };
        let (a, b) = (middle(&desk, 5), middle(&desk, 6));
        desk.click(a, PointerButton::Primary);
        desk.modifiers = Modifiers::COMMAND;
        desk.click(b, PointerButton::Primary);
        desk.modifiers = Modifiers::NONE;
        assert_eq!(desk.app.chosen(), [6, 5]);
        let (was5, was6) = (place(&desk, 5), place(&desk, 6));
        desk.drag(b, b + vec2(40.0, -20.0));
        let (d5, d6) = (place(&desk, 5) - was5, place(&desk, 6) - was6);
        assert!(d6.length() > 0.1 && (d5 - d6).length() < 1e-5, "{d5} {d6}");
        desk.key(Key::Z, Modifiers::COMMAND);
        assert_eq!((place(&desk, 5), place(&desk, 6)), (was5, was6), "one step for both");

        // Turned about their middle, and sized, the distance between them follows.
        let handles = |desk: &Desk| {
            let eye = Eye::new(&desk.app.project.shot, 0.0, desk.app.frame);
            Handles::new(&eye, desk.app.around(&[5, 6], 0.0).unwrap()).unwrap()
        };
        let ring = handles(&desk).ring.into_iter().find(|p| handles(&desk).at(*p) == Some(Grip::Turn)).unwrap();
        desk.drag(ring, ring + vec2(180.0, 0.0));
        let between = place(&desk, 6) - place(&desk, 5);
        assert!(between.x.abs() < 0.05 && (between.length() - 1.6).abs() < 0.01, "{between}");
        for id in [5, 6] {
            let turned = desk.app.object(id).unwrap().placement.rotation.y;
            let before = if id == 5 { Object::from_shelf(5, Prop::Bust) } else { Object::from_shelf(6, Prop::Plinth) }.placement.rotation.y;
            assert!((turned - before - 90.0).abs() < 1.0, "{turned}");
        }
        desk.key(Key::Z, Modifiers::COMMAND);
        let h = handles(&desk);
        desk.drag(h.size, h.size + (h.size - h.middle) * 0.25);
        assert!(((place(&desk, 6) - place(&desk, 5)).length() - 2.0).abs() < 0.05);
        desk.key(Key::Z, Modifiers::COMMAND);

        // Copies keep their distance, and all go with one key.
        desk.key(Key::D, Modifiers::COMMAND);
        let copies = desk.app.chosen();
        assert_eq!((copies.len(), desk.app.project.shot.objects.len()), (2, 5));
        assert!(((place(&desk, copies[0]) - place(&desk, copies[1])).length() - 1.6).abs() < 1e-4);
        desk.key(Key::Delete, Modifiers::NONE);
        assert_eq!(desk.app.project.shot.objects.len(), 3);
        // A click on one of them selects only that one. Ctrl takes away.
        desk.key(Key::A, Modifiers::COMMAND);
        assert_eq!(desk.app.chosen().len(), 2);
        desk.click(a, PointerButton::Primary);
        assert_eq!(desk.app.chosen(), [5]);
        desk.modifiers = Modifiers::COMMAND;
        desk.click(a, PointerButton::Primary);
        desk.modifiers = Modifiers::NONE;
        assert!(desk.app.chosen().is_empty());
    }

    #[test]
    fn a_box_selects_what_is_inside() {
        let Some(mut desk) = desk() else { return };
        let (a, b, camera) = (middle(&desk, 5), middle(&desk, 6), desk.app.project.shot.camera.pose);
        desk.modifiers = Modifiers::COMMAND;
        desk.drag(pos2(a.x - 90.0, a.y - 190.0), pos2(a.x + 90.0, a.y + 120.0));
        assert_eq!(desk.app.chosen(), [5]);
        desk.drag(pos2(a.x - 90.0, a.y - 190.0), pos2(b.x + 90.0, b.y + 160.0));
        desk.modifiers = Modifiers::NONE;
        assert_eq!(desk.app.chosen().len(), 2);
        assert_eq!(desk.app.project.shot.camera.pose, camera);
        // Locked things stay when the others go.
        desk.app.object_mut(5).unwrap().locked = true;
        let was = place(&desk, 5);
        desk.drag(b, b + vec2(40.0, 0.0));
        assert!(place(&desk, 5) == was && place(&desk, 6).x > 0.85);
    }

    #[test]
    fn what_is_held_goes_along_with_its_holder() {
        let Some(mut desk) = Desk::new() else { return };
        let mut lamp = Object::new(8, "Lamp", Source::Light { radius: 0.03 });
        lamp.attach = Some(crate::project::Attach { object: 2, joint: 18 });
        desk.app.project.shot.objects.push(lamp);
        desk.app.select_all([8, 2]);
        desk.frame(vec![]);
        desk.key(Key::ArrowRight, Modifiers::SHIFT);
        assert!((place(&desk, 2).x - 0.1).abs() < 1e-5 && place(&desk, 8) == Vec3::ZERO);
        desk.key(Key::D, Modifiers::COMMAND);
        let copies = desk.app.chosen();
        let (lamp, dancer) = (desk.app.object(copies[1]).unwrap(), copies[0]);
        assert_eq!((lamp.attach.unwrap().object, lamp.placement.position), (dancer, Vec3::ZERO));
    }

    #[test]
    fn a_double_click_focuses_and_f_looks() {
        let Some(mut desk) = desk() else { return };
        let p = middle(&desk, 5);
        desk.click(p, PointerButton::Primary);
        for pressed in [true, false, true, false] {
            let e = desk.button(p, PointerButton::Primary, pressed);
            desk.frame(vec![e]);
        }
        desk.frame(vec![]);
        let focus = desk.app.project.shot.camera.focus;
        assert!((focus - 5.0).abs() < 0.6 && focus != 5.0, "{focus}");
        desk.app.project.shot.camera.pose.yaw = 2.0;
        desk.app.act(&desk.ctx.clone(), Action::LookAt, &[5]);
        desk.frame(vec![]);
        assert!((middle(&desk, 5) - desk.app.frame.center()).length() < 30.0);
    }

    #[test]
    fn new_things_come_into_the_picture() {
        let Some(mut desk) = desk() else { return };
        desk.app.project.shot.camera.pose = crate::optics::Pose::look_at(Vec3::new(20.0, 1.5, 3.0), Vec3::new(30.0, 1.0, 3.0));
        desk.frame(vec![]);
        let o = desk.app.object(5).unwrap().clone();
        desk.frame(vec![Event::Paste(serde_json::to_string(&[&o]).unwrap())]);
        desk.frame(vec![]);
        let id = desk.app.selected.unwrap();
        assert!(desk.app.frame.contains(middle(&desk, id)));
        assert_eq!(place(&desk, id).y, o.placement.position.y);
    }

    #[test]
    fn the_picture_stays_as_bright() {
        let Some(mut desk) = desk() else { return };
        let error = |desk: &Desk| desk.app.project.develop.exposure_error(&desk.app.project.shot.camera, desk.app.project.shot.light.scene_ev);
        // Drag the slider of the shutter, wherever it is.
        let slider = desk.size.x - 300.0;
        for y in (60..500).step_by(4) {
            let p = pos2(slider, y as f32);
            // Focusing changes the exposure a little, as on a real camera.
            let (was, before) = (desk.app.project.shot.camera.shutter, error(&desk));
            desk.drag(p, p + vec2(60.0, 0.0));
            if desk.app.project.shot.camera.shutter != was {
                assert!((error(&desk) - before).abs() < 0.01, "{before} became {}", error(&desk));
                return;
            }
        }
        panic!("no shutter found");
    }

    #[test]
    #[ignore = "makes pictures of the window to look at"]
    fn window_pictures() {
        let mut desk = desk().expect("a graphics card");
        desk.save("1_nothing_selected");
        let p = middle(&desk, 6);
        desk.click(p, PointerButton::Primary);
        desk.save("2_selected");
        let start = std::time::Instant::now();
        for _ in 0..20 {
            desk.app.pick(&Eye::new(&desk.app.project.shot, 0.0, desk.app.frame), p, 0.0);
        }
        println!("a click takes {:.1} ms", start.elapsed().as_secs_f32() * 50.0);
        desk.click(p, PointerButton::Secondary);
        desk.save("3_menu");
        desk.click(pos2(400.0, 900.0), PointerButton::Primary);
        desk.app.help = true;
        desk.save("4_help");
        desk.app.help = false;
        desk.app.select_all([5, 6]);
        desk.save("7_several");
        desk.app.select(None);
        desk.modifiers = Modifiers::COMMAND;
        let a = middle(&desk, 5);
        desk.press(pos2(a.x - 90.0, a.y - 190.0), pos2(a.x + 420.0, a.y + 130.0));
        desk.save("8_box");
        desk.modifiers = Modifiers::NONE;
        let e = desk.button(a, PointerButton::Primary, false);
        desk.frame(vec![e]);
        desk.app.project = Project::default();
        desk.app.project.shot.objects.push(Object::new(8, "Lamp", Source::Light { radius: 0.03 }));
        desk.app.object_mut(8).unwrap().placement.position = Vec3::new(1.0, 1.7, 0.0);
        desk.frame(vec![]);
        let p = middle(&desk, 2);
        desk.click(p, PointerButton::Primary);
        desk.save("5_dancer");
        for y in 30..90 {
            let p = pos2(26.0, y as f32);
            desk.click(p, PointerButton::Primary);
            desk.frame(vec![Event::Text("lamp".into())]);
            desk.frame(vec![]);
            if desk.app.search == "lamp" {
                break;
            }
        }
        desk.save("6_search");
    }
}
