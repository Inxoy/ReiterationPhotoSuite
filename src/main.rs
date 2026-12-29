#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod edit;
mod engine;
#[cfg(test)]
mod experiments;
mod film;
mod hands;
#[cfg(test)]
mod making;
mod motion;
mod nature;
mod optics;
#[cfg(test)]
mod photos;
mod project;
mod render;
#[cfg(test)]
mod speed;
mod splat;
mod ui;

use std::sync::Arc;

fn main() -> eframe::Result {
    env_logger::init();
    let mut options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: eframe::egui::ViewportBuilder::default().with_title("Reiteration").with_inner_size([1500.0, 940.0]),
        ..Default::default()
    };
    options.wgpu_options.supported_backends = wgpu::Backends::PRIMARY;
    // Large captures and large pictures need more than the default limits.
    options.wgpu_options.device_descriptor = Arc::new(|adapter: &wgpu::Adapter| wgpu::DeviceDescriptor {
        label: Some("reiteration"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        memory_hints: wgpu::MemoryHints::Performance,
    });
    eframe::run_native("Reiteration", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)?))))
}
