//! The running program: live view, navigation, taking the picture.

use crate::{
    edit::History,
    engine::{picture_size, Engine, View},
    hands::Grab,
    project::{Project, Shot},
    render::{Film, Renderer},
    splat::rig,
};
use anyhow::{Context, Result};
use eframe::{egui, egui_wgpu};
use egui::{pos2, vec2, Color32, Key, PointerButton, Pos2, Rect, Sense, Stroke};
use glam::Vec3;
use std::{path::PathBuf, sync::mpsc};

pub struct Settings {
    /// Most instants added per screen refresh. Lower leaves more GPU for other work.
    pub speed: u32,
    /// Instants at which the live view stops working.
    pub live_samples: u32,
    /// Long side of the live view.
    pub live_size: u32,
    pub thirds: bool,
    /// Show the handles of the selected object.
    pub handles: bool,
    /// Keep the picture as bright when shutter, aperture or film change.
    pub keep_brightness: bool,
    pub paused: bool,
}

/// How many instants the graphics card manages between two screen refreshes.
struct Pace(f32);

impl Pace {
    /// `behind` counts the submissions that are not finished yet. Returns how
    /// many instants to add now.
    fn next(&mut self, behind: u32, most: u32) -> u32 {
        match behind {
            0 => self.0 *= 1.5,
            1 => {}
            _ => self.0 *= 0.6,
        }
        self.0 = self.0.clamp(1.0, most.max(1) as f32);
        // Far behind, the window would no longer answer.
        if behind > 3 { 0 } else { self.0 as u32 }
    }
}

struct Taking {
    film: Film,
    shot: Shot,
    total: u32,
    path: PathBuf,
}

pub struct App {
    pub project: Project,
    pub engine: Engine,
    pub settings: Settings,
    pub view: View,
    pub playing: bool,
    pub selected: Option<u64>,
    /// More objects that are selected with it.
    pub also: Vec<u64>,
    /// Editing the skeleton of the selected figure.
    pub rigging: bool,
    /// Add built-in things as triangles.
    pub add_meshes: bool,
    pub status: String,
    gpu: egui_wgpu::RenderState,
    film: Option<Film>,
    texture: Option<egui::TextureId>,
    exposed: Option<(Shot, View, Option<u64>)>,
    developed: Option<(crate::film::Develop, u32)>,
    taking: Option<Taking>,
    pace: Pace,
    pub(crate) grab: Option<Grab>,
    pub history: History,
    pub(crate) copied: Vec<crate::project::Object>,
    /// Corner where a box to select with was begun.
    pub(crate) band: Option<Pos2>,
    /// Just added together, and not put in their place yet.
    pub(crate) fresh: Vec<Vec<u64>>,
    /// The project as it is on the disk, and where.
    clean: Project,
    pub file: Option<PathBuf>,
    title: String,
    pub help: bool,
    /// What was typed to find something to add.
    pub search: String,
    /// The window was asked to close while there were changes.
    leaving: bool,
    /// Where the picture is on the screen.
    pub(crate) frame: Rect,
    saved: (mpsc::Sender<String>, mpsc::Receiver<String>),
    dragged_joint: Option<usize>,
    /// Skeleton while a joint is being dragged. Splats are bound on release.
    draft_rest: Option<rig::Rest>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self> {
        let gpu = cc.wgpu_render_state.clone().context("no graphics card with Vulkan or DirectX 12 was found")?;
        Ok(Self::with(gpu, &cc.egui_ctx))
    }

    pub(crate) fn with(gpu: egui_wgpu::RenderState, ctx: &egui::Context) -> Self {
        ctx.set_visuals(egui::Visuals::dark());
        ctx.style_mut(|s| s.spacing.slider_width = 140.0);
        let engine = Engine::new(Renderer::new(gpu.device.clone(), gpu.queue.clone()));
        let project = Project::default();
        Self {
            history: History::new(&project),
            clean: project.clone(),
            project,
            grab: None,
            copied: vec![],
            band: None,
            fresh: vec![],
            file: None,
            title: String::new(),
            help: false,
            search: String::new(),
            leaving: false,
            frame: Rect::NOTHING,
            engine,
            settings: Settings { speed: 256, live_samples: 256, live_size: 1100, thirds: false, handles: true, keep_brightness: true, paused: false },
            view: View::Exposure,
            playing: false,
            selected: None,
            also: vec![],
            rigging: false,
            add_meshes: false,
            status: "Click something in the picture to select it, or press F1 for help.".into(),
            gpu,
            film: None,
            texture: None,
            exposed: None,
            developed: None,
            taking: None,
            pace: Pace(8.0),
            saved: mpsc::channel(),
            dragged_joint: None,
            draft_rest: None,
        }
    }

    pub fn progress(&self) -> Option<f32> {
        self.taking.as_ref().map(|t| t.film.samples as f32 / t.total as f32)
    }

    pub fn cancel(&mut self) {
        self.taking = None;
        self.status = "Cancelled.".into();
    }

    pub fn take_picture(&mut self) {
        if self.taking.is_some() {
            return;
        }
        let Some(path) = rfd::FileDialog::new().add_filter("PNG, 16 bit", &["png"]).set_file_name("exposure.png").save_file() else { return };
        self.rigging = false;
        self.engine.rest_pose_of = None;
        self.project.shot.camera.constrain();
        self.engine.sync(&self.project.shot);
        let (w, h) = picture_size(&self.project.shot.camera, self.project.picture_size);
        match self.engine.renderer.film(w, h) {
            Ok(film) => {
                // A multiple of four keeps flash and ambient light in balance.
                let total = self.project.picture_samples.max(4).next_multiple_of(4);
                self.taking = Some(Taking { film, shot: self.project.shot.clone(), total, path });
            }
            Err(e) => self.status = format!("{e:#}"),
        }
    }

    fn continue_picture(&mut self, ctx: &egui::Context) {
        let Some(t) = &mut self.taking else { return };
        ctx.request_repaint();
        let count = self.pace.next(self.engine.renderer.behind(), self.settings.speed);
        self.engine.expose(&mut t.film, &t.shot, View::Exposure, count, t.total);
        if t.film.samples < t.total {
            return;
        }
        let t = self.taking.take().unwrap();
        let settings = self.project.develop.uniform(&t.shot.camera, t.shot.light.scene_ev, t.film.width, t.film.height, t.film.samples as f32);
        let pixels = match self.engine.renderer.print(&t.film, &settings) {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("{e:#}");
                return;
            }
        };
        self.status = "Saving…".into();
        let (sender, ctx) = (self.saved.0.clone(), ctx.clone());
        let (w, h, path) = (t.film.width, t.film.height, t.path);
        std::thread::spawn(move || {
            let message = match save_png(&path, w, h, &pixels) {
                Ok(()) => format!("Saved {}", path.display()),
                Err(e) => format!("Could not save {}: {e:#}", path.display()),
            };
            let _ = sender.send(message);
            ctx.request_repaint();
        });
    }

    /// To the file it came from, unless `elsewhere`.
    pub fn save_project(&mut self, elsewhere: bool) {
        let ask = || {
            let name = self.file.as_ref().and_then(|f| f.file_name()).map_or("project.json".into(), |n| n.to_string_lossy().into_owned());
            rfd::FileDialog::new().add_filter("Project", &["json"]).set_file_name(name).save_file()
        };
        let Some(path) = self.file.clone().filter(|_| !elsewhere).or_else(ask) else { return };
        self.write_project(path);
    }

    pub(crate) fn write_project(&mut self, path: PathBuf) {
        let result = serde_json::to_string_pretty(&self.project).map_err(anyhow::Error::from).and_then(|s| Ok(std::fs::write(&path, s)?));
        self.status = match result {
            Ok(()) => {
                self.clean = self.project.clone();
                let message = format!("Saved {}", path.display());
                self.file = Some(path);
                message
            }
            Err(e) => format!("Could not save: {e:#}"),
        };
    }

    pub fn new_project(&mut self) {
        self.replace(Project::default(), None);
        self.status = "New project. Ctrl+Z goes back to the last one.".into();
    }

    fn replace(&mut self, project: Project, file: Option<PathBuf>) {
        self.history.settle(&self.project);
        self.clean = project.clone();
        self.project = project;
        self.file = file;
        self.select(None);
        self.grab = None;
        self.fresh.clear();
    }

    /// Is there anything that is not on the disk? Looking around in a new
    /// project does not count.
    pub fn changed(&self) -> bool {
        self.project != self.clean && (self.file.is_some() || History::new(&self.clean).would_change(&self.project))
    }

    pub fn open_project(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Project", &["json"]).pick_file() else { return };
        self.read_project(path);
    }

    pub(crate) fn read_project(&mut self, path: PathBuf) {
        let result = std::fs::read_to_string(&path).map_err(anyhow::Error::from).and_then(|s| Ok(serde_json::from_str::<Project>(&s)?));
        match result {
            Ok(p) => {
                self.status = format!("Opened {}", path.display());
                self.replace(p, Some(path));
            }
            Err(e) => self.status = format!("Could not open {}: {e:#}", path.display()),
        }
    }

    fn update_live(&mut self, ctx: &egui::Context) {
        if self.settings.paused || self.taking.is_some() {
            return;
        }
        if self.playing {
            if let View::Moment(k) = &mut self.view {
                let dt = ctx.input(|i| i.stable_dt).min(0.1);
                *k = (*k + dt / self.project.shot.camera.window().max(0.05)).fract();
            }
            ctx.request_repaint();
        }
        self.engine.rest_pose_of = if self.rigging { self.selected } else { None };
        let changed = self.engine.sync(&self.project.shot);
        if let Some(message) = self.engine.messages.drain(..).last() {
            self.status = message;
        }

        let (w, h) = picture_size(&self.project.shot.camera, self.settings.live_size);
        if self.film.as_ref().is_none_or(|f| f.width != w.max(16) || f.height != h.max(16)) {
            match self.engine.renderer.film(w, h) {
                Ok(film) => {
                    let mut renderer = self.gpu.renderer.write();
                    match self.texture {
                        Some(id) => renderer.update_egui_texture_from_wgpu_texture(&self.gpu.device, &film.view, wgpu::FilterMode::Linear, id),
                        None => self.texture = Some(renderer.register_native_texture(&self.gpu.device, &film.view, wgpu::FilterMode::Linear)),
                    }
                    drop(renderer);
                    self.film = Some(film);
                    self.exposed = None;
                }
                Err(e) => {
                    self.status = format!("{e:#}");
                    return;
                }
            }
        }
        let Some(film) = &mut self.film else { return };
        let shot = &self.project.shot;
        let current = self.exposed.as_ref().is_some_and(|(s, v, r)| s == shot && *v == self.view && *r == self.engine.rest_pose_of);
        if changed || !current {
            film.samples = 0;
            self.exposed = Some((shot.clone(), self.view, self.engine.rest_pose_of));
            self.developed = None;
        }
        let total = self.settings.live_samples.max(4).next_multiple_of(4);
        if film.samples < total {
            // The first look after a change needs one of the flash too.
            let count = self.pace.next(self.engine.renderer.behind(), self.settings.speed);
            let count = if film.samples == 0 { count.max(4) } else { count };
            self.engine.expose(film, shot, self.view, count, total);
            ctx.request_repaint();
        }
        let develop = self.project.develop;
        if self.developed != Some((develop, film.samples)) {
            let settings = develop.uniform(&shot.camera, shot.light.scene_ev, film.width, film.height, film.samples as f32);
            self.engine.renderer.develop(film, &settings);
            self.developed = Some((develop, film.samples));
        }
        if self.engine.loading > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    pub fn samples(&self) -> u32 {
        self.film.as_ref().map_or(0, |f| f.samples)
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(area, Sense::click_and_drag());
        let gate = self.project.shot.camera.gate();
        let scale = ((area.width() - 24.0) / gate.x).min((area.height() - 24.0) / gate.y).max(0.01);
        let frame = Rect::from_center_size(area.center(), vec2(gate.x, gate.y) * scale);
        self.frame = frame;
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, Color32::from_gray(14));
        if let Some(id) = self.texture {
            painter.image(id, frame, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if self.settings.thirds {
            let line = Stroke::new(1.0_f32, Color32::from_white_alpha(50));
            for k in [1.0 / 3.0, 2.0 / 3.0] {
                painter.vline(frame.left() + frame.width() * k, frame.y_range(), line);
                painter.hline(frame.x_range(), frame.top() + frame.height() * k, line);
            }
        }
        if self.taking.is_some() {
            return;
        }

        let on_joint = self.rigging && self.edit_joints(ui, &response, frame, &painter);
        let busy = self.handle_objects(ui, &response, frame, &painter) || on_joint;
        self.navigate(ui, &response, frame.height(), !busy);
        response.context_menu(|ui| self.object_menu(ui));
    }

    /// `left`: is the left button free to look around with?
    fn navigate(&mut self, ui: &egui::Ui, response: &egui::Response, frame_height: f32, left: bool) {
        let camera = &mut self.project.shot.camera;
        // One screen of dragging turns the camera by one field of view.
        let radians = camera.gate().y / camera.focal / frame_height.max(1.0);
        if response.dragged_by(PointerButton::Secondary) || left && response.dragged_by(PointerButton::Primary) {
            let d = response.drag_delta();
            camera.pose.yaw += d.x * radians;
            camera.pose.pitch = (camera.pose.pitch - d.y * radians).clamp(-1.55, 1.55);
        }
        let [right, up, forward] = camera.pose.axes();
        if response.dragged_by(PointerButton::Middle) {
            let d = response.drag_delta() * radians * camera.focus.min(50.0);
            camera.pose.position += up * d.y - right * d.x;
        }
        if !response.hovered() && !response.dragged() {
            return;
        }
        let typing = ui.ctx().wants_keyboard_input();
        let (step, wheel) = ui.input(|i| {
            let key = |k| i.key_down(k) as u32 as f32;
            let pace = if i.modifiers.shift { 4.0 } else { 1.2 };
            let speed = pace * i.stable_dt.min(0.1);
            let step = right * (key(Key::D) - key(Key::A)) + forward * (key(Key::W) - key(Key::S)) + Vec3::Y * (key(Key::E) - key(Key::Q));
            // Leave Ctrl+S and friends alone.
            (if typing || i.modifiers.command { Vec3::ZERO } else { step * speed }, i.smooth_scroll_delta.y)
        });
        if step != Vec3::ZERO {
            camera.pose.position += step;
            ui.ctx().request_repaint();
        }
        if wheel != 0.0 {
            camera.pose.position += forward * wheel * 0.004;
        }
    }

    /// Show the skeleton and let its joints be dragged. True while the pointer
    /// is busy with a joint.
    fn edit_joints(&mut self, ui: &egui::Ui, response: &egui::Response, frame: Rect, painter: &egui::Painter) -> bool {
        let t = self.overlay_time();
        let shot = &self.project.shot;
        let Some(index) = shot.objects.iter().position(|o| Some(o.id) == self.selected && o.figure.is_some()) else { return false };
        let object = &shot.objects[index];
        let matrix = Engine::picture_matrix(shot, t);
        let model = self.engine.model(shot, object, t);
        let rest = self.draft_rest.unwrap_or(object.figure.as_ref().unwrap().rest);
        let project = |p: Vec3| -> Option<(Pos2, f32)> {
            let c = matrix * model.transform_point3(p).extend(1.0);
            (c.w > 0.05).then(|| (pos2(frame.center().x + c.x / c.w * frame.width() * 0.5, frame.center().y - c.y / c.w * frame.height() * 0.5), c.w))
        };
        let points = rest.map(project);
        for joint in 1..rig::JOINTS {
            if let (Some((a, _)), Some((b, _))) = (points[rig::PARENT[joint]], points[joint]) {
                painter.line_segment([a, b], Stroke::new(1.5_f32, Color32::from_rgb(230, 170, 60)));
            }
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let near = |p: Pos2| {
            (0..rig::JOINTS)
                .filter_map(|j| points[j].map(|(q, _)| (j, q.distance(p))))
                .filter(|&(_, d)| d < 12.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(j, _)| j)
        };
        let nearest = pointer.and_then(near);
        if response.drag_started_by(PointerButton::Primary) {
            // Where the button went down; by now the pointer has moved on.
            self.dragged_joint = ui.input(|i| i.pointer.press_origin()).and_then(near);
        }
        let lit = self.dragged_joint.or(nearest);
        for (j, point) in points.iter().enumerate() {
            if let Some((p, _)) = point {
                let hot = lit == Some(j);
                painter.circle_filled(*p, if hot { 6.0 } else { 4.0 }, if hot { Color32::WHITE } else { Color32::from_rgb(230, 170, 60) });
                if hot {
                    painter.text(*p + vec2(10.0, -8.0), egui::Align2::LEFT_BOTTOM, rig::NAMES[j], egui::FontId::proportional(13.0), Color32::WHITE);
                }
            }
        }
        if let Some(j) = self.dragged_joint {
            if response.dragged_by(PointerButton::Primary) {
                if let Some((_, depth)) = points[j] {
                    let camera = &shot.camera;
                    let state = shot.moves.at(camera, t, camera.window());
                    let per_pixel = depth * camera.gate().x / camera.image_distance(state.focal, state.focus) / frame.width();
                    let [right, up, _] = state.pose.axes();
                    let d = response.drag_delta();
                    let local = model.inverse().transform_vector3((right * d.x - up * d.y) * per_pixel);
                    let mut moved = rest;
                    moved[j] += local;
                    self.draft_rest = Some(moved);
                }
            }
            if response.drag_stopped() {
                self.dragged_joint = None;
                if let Some(rest) = self.draft_rest.take() {
                    if let Some(figure) = &mut self.project.shot.objects[index].figure {
                        figure.rest = rest;
                    }
                }
            }
            return true;
        }
        nearest.is_some()
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.refresh(ctx);
    }
}

impl App {
    pub(crate) fn refresh(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.saved.1.try_recv() {
            self.status = message;
        }
        if self.taking.is_none() {
            self.keys(ctx);
            self.dropped_files(ctx);
        }
        self.panels(ctx);
        self.help_window(ctx);
        self.closing(ctx);
        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| self.viewport(ui));
        self.project.shot.camera.constrain();
        self.continue_picture(ctx);
        self.update_live(ctx);
        self.place_fresh();
        // A step to undo ends when nothing is held and nothing is being typed.
        let busy = !self.fresh.is_empty() || self.band.is_some() || self.grab.is_some() || ctx.wants_keyboard_input() || ctx.input(|i| i.pointer.any_down() || !i.keys_down.is_empty());
        if !busy {
            self.history.settle(&self.project);
        }
        self.name_window(ctx);
    }

    fn dropped_files(&mut self, ctx: &egui::Context) {
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        for path in files.into_iter().filter_map(|f| f.path) {
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
                self.read_project(path);
            } else {
                self.add_file(path);
            }
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let area = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            painter.rect_filled(area, 0.0, Color32::from_black_alpha(170));
            painter.text(area.center(), egui::Align2::CENTER_CENTER, "Drop a 3D model, a splat or a project", egui::FontId::proportional(26.0), Color32::WHITE);
        }
    }

    /// Asks before changes are lost.
    fn closing(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.leaving && self.changed() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leaving = true;
        }
        if !self.leaving {
            return;
        }
        egui::Window::new("Save your changes?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label("This project has changes that are not saved.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    self.save_project(false);
                    if self.changed() {
                        self.leaving = false;
                    } else {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                if ui.button("Close without saving").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.button("Keep working").clicked() {
                    self.leaving = false;
                }
            });
        });
    }

    fn name_window(&mut self, ctx: &egui::Context) {
        let name = self.file.as_ref().and_then(|f| f.file_stem()).map_or("Untitled".into(), |n| n.to_string_lossy().into_owned());
        let title = format!("{name}{} - Reiteration", if self.changed() { " (changed)" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

fn save_png(path: &std::path::Path, width: u32, height: u32, pixels: &[[f32; 3]]) -> Result<()> {
    let encode = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        let s = if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (s * 65535.0 + 0.5) as u16
    };
    let data: Vec<u16> = pixels.iter().flat_map(|p| p.map(encode)).collect();
    let picture = image::ImageBuffer::<image::Rgb<u16>, _>::from_raw(width, height, data).context("wrong picture size")?;
    picture.save(path)?;
    Ok(())
}
