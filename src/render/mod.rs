//! The GPU side: posing splats, drawing instants, adding them up, developing.

mod pipelines;

use anyhow::{ensure, Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use half::f16;
use pipelines::Pipelines;
use std::sync::Arc;

/// Most instants handed to the GPU in one submission.
pub const MAX_BATCH: usize = 32;
pub const MAX_OBJECTS: usize = 24;
/// Most lamps that can light a scene.
pub const MAX_LAMPS: usize = 16;
const SLOT: u64 = 256;
const CAMERA_SLOT: u64 = 1024;
/// 4 x 4 lamps of 3 x 2 sides of 256 texels, as in camera.wgsl.
const SHADOW_SIZE: [u32; 2] = [3072, 2048];
const OBJECT_SLOT: u64 = 512;
const INSTANT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const VIEW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const PRINT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
const WORKGROUP: u32 = 256;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct BaseSplat {
    pub position: [f32; 3],
    pub alpha: f32,
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub loose: f32,
    pub rg: u32,
    pub b: u32,
    pub bones: u32,
    pub weights: u32,
}

const POSED_SIZE: u64 = 48;

/// Top three rows of an affine matrix.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct BoneMatrix([[f32; 4]; 3]);

impl From<Mat4> for BoneMatrix {
    fn from(m: Mat4) -> Self {
        let rows = m.transpose();
        Self([rows.x_axis.to_array(), rows.y_axis.to_array(), rows.z_axis.to_array()])
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct FlowUniform {
    pub a: [f32; 4],
    pub center: [f32; 4],
    pub axis: [f32; 4],
    pub b: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct ObjectUniform {
    pub model0: [[f32; 4]; 4],
    pub model1: [[f32; 4]; 4],
    pub time: [f32; 4],
    pub bones: [f32; 4],
    pub fx: [f32; 4],
    pub wind: [f32; 4],
    pub look: [f32; 4],
    pub counts: [u32; 4],
    pub flows: [FlowUniform; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct CameraUniform {
    pub m0: [[f32; 4]; 4],
    pub m1: [[f32; 4]; 4],
    pub viewport: [f32; 4],
    pub eye: [f32; 4],
    pub lamps0: [[f32; 4]; MAX_LAMPS],
    pub lamps1: [[f32; 4]; MAX_LAMPS],
    /// Nearest distance that casts a shadow; does it cast any?
    pub lamp_info: [[f32; 4]; MAX_LAMPS],
    pub turn: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct LensUniform {
    pub size: [f32; 4],
    pub gate: [f32; 4],
    pub pupil: [f32; 4],
    pub seidel: [f32; 4],
    pub shape: [f32; 4],
    pub shutter: [f32; 4],
    pub misc: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct DevelopUniform {
    pub spectral: [f32; 4],
    pub film: [f32; 4],
    pub paper: [f32; 4],
    pub grain: [f32; 4],
    pub scatter: [f32; 4],
    pub size: [f32; 4],
    pub shadow_tone: [f32; 4],
    pub light_tone: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ScatterUniform {
    a: [f32; 4],
    b: [f32; 4],
}

const _: () = {
    assert!(std::mem::size_of::<BaseSplat>() == 64);
    assert!(std::mem::size_of::<ObjectUniform>() == 480);
    assert!(std::mem::size_of::<CameraUniform>() == 944);
    assert!(std::mem::size_of::<LensUniform>() as u64 <= SLOT);
};

/// Splats of one object, in video memory.
pub struct GpuObject {
    count: u32,
    base: wgpu::Buffer,
    posed: wgpu::Buffer,
    pose_group: wgpu::BindGroup,
    draw_group: wgpu::BindGroup,
}

pub struct DrawObject<'a> {
    pub gpu: &'a GpuObject,
    /// Does it need posing again for every instant?
    pub moves: bool,
}

/// One instant of the exposure, ready to draw.
pub struct Instant {
    pub camera: CameraUniform,
    pub lens: LensUniform,
    pub objects: Vec<ObjectUniform>,
    pub background: [f64; 3],
}

/// A sheet of film: the running sum of instants, and everything sized to it.
pub struct Film {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    draw_width: u32,
    draw_height: u32,
    instant: wgpu::Texture,
    instant_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    sum_group: wgpu::BindGroup,
    small: [u32; 2],
    /// shrink, then two blurs for halation and two for veil
    scatter_groups: [wgpu::BindGroup; 5],
    develop_group: wgpu::BindGroup,
    pub view: wgpu::TextureView,
}

pub struct Renderer {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    pipes: Pipelines,
    cameras: wgpu::Buffer,
    lenses: wgpu::Buffer,
    objects: wgpu::Buffer,
    scatter: wgpu::Buffer,
    develop: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    shadow_group: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    empty_track: wgpu::Buffer,
}

fn slot(buffer: &wgpu::Buffer, size: usize) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset: 0, size: std::num::NonZeroU64::new(size as u64) })
}

impl Renderer {
    pub fn new(device: Arc<wgpu::Device>, queue: Arc<wgpu::Queue>) -> Self {
        let pipes = Pipelines::new(&device);
        let uniform = |label: &str, size: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let cameras = uniform("cameras", CAMERA_SLOT * MAX_BATCH as u64);
        let lenses = uniform("lenses", SLOT * MAX_BATCH as u64);
        let objects = uniform("objects", OBJECT_SLOT * (MAX_BATCH * MAX_OBJECTS) as u64);
        let scatter = uniform("scatter", SLOT * 5);
        let develop = uniform("develop", SLOT);
        let shadow_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("shadows"),
                size: wgpu::Extent3d { width: SHADOW_SIZE[0], height: SHADOW_SIZE[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &pipes.camera_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: slot(&cameras, std::mem::size_of::<CameraUniform>()) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shadow_view) },
            ],
        });
        let shadow_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow"),
            layout: &pipes.shadow_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: slot(&cameras, std::mem::size_of::<CameraUniform>()) }],
        });
        let empty_track = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("no bones"),
            size: std::mem::size_of::<BoneMatrix>() as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        Self { device, queue, pipes, cameras, lenses, objects, scatter, develop, camera_group, shadow_group, shadow_view, empty_track }
    }

    fn storage(&self, label: &str, bytes: &[u8]) -> wgpu::Buffer {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, bytes);
        buffer
    }

    fn check_storage(&self, what: &str, size: u64) -> Result<()> {
        let limits = self.device.limits();
        let most = limits.max_buffer_size.min(limits.max_storage_buffer_binding_size as u64);
        ensure!(size <= most, "{what} needs {} MB, this graphics card allows {} MB per buffer", size >> 20, most >> 20);
        Ok(())
    }

    pub fn upload(&self, splats: &[BaseSplat]) -> Result<GpuObject> {
        ensure!(!splats.is_empty(), "nothing to upload");
        ensure!(splats.len() <= (65_535 * WORKGROUP) as usize, "too many splats in one object");
        self.check_storage("this splat", std::mem::size_of_val(splats) as u64)?;
        let base = self.storage("splats", bytemuck::cast_slice(splats));
        let posed = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("posed splats"),
            size: POSED_SIZE * splats.len() as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let pose_group = self.pose_group(&base, &posed, &self.empty_track);
        let draw_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("draw object"),
            layout: &self.pipes.draw_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: slot(&self.objects, std::mem::size_of::<ObjectUniform>()) },
                wgpu::BindGroupEntry { binding: 1, resource: posed.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: base.as_entire_binding() },
            ],
        });
        Ok(GpuObject { count: splats.len() as u32, base, posed, pose_group, draw_group })
    }

    fn pose_group(&self, base: &wgpu::Buffer, posed: &wgpu::Buffer, track: &wgpu::Buffer) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pose object"),
            layout: &self.pipes.pose_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: slot(&self.objects, std::mem::size_of::<ObjectUniform>()) },
                wgpu::BindGroupEntry { binding: 1, resource: base.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: posed.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: track.as_entire_binding() },
            ],
        })
    }

    /// Give a figure its baked movement.
    pub fn set_track(&self, object: &mut GpuObject, matrices: &[BoneMatrix]) {
        let track = self.storage("bone track", bytemuck::cast_slice(matrices));
        object.pose_group = self.pose_group(&object.base, &object.posed, &track);
    }

    pub fn film(&self, width: u32, height: u32) -> Result<Film> {
        let (width, height) = (width.max(16), height.max(16));
        let widen = |v: u32| (v as f32 * crate::optics::OVERSCAN).ceil() as u32;
        let (draw_width, draw_height) = (widen(width), widen(height));
        let most = self.device.limits().max_texture_dimension_2d;
        ensure!(draw_width <= most && draw_height <= most, "a {width} x {height} picture is too large for this graphics card");
        let sum_size = width as u64 * height as u64 * 16;
        self.check_storage("this picture", sum_size)?;

        let texture = |label: &str, w: u32, h: u32, format, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        use wgpu::TextureUsages as Use;
        let instant = texture("instant", draw_width, draw_height, INSTANT_FORMAT, Use::RENDER_ATTACHMENT | Use::TEXTURE_BINDING | Use::COPY_SRC);
        let instant_view = view(&instant);
        let depth_view = view(&texture("depth", draw_width, draw_height, DEPTH_FORMAT, Use::RENDER_ATTACHMENT));
        let sum = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("film"),
            size: sum_size,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let sampler = wgpu::BindingResource::Sampler(&self.pipes.sampler);
        let sum_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("accumulate"),
            layout: &self.pipes.sum_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: slot(&self.lenses, std::mem::size_of::<LensUniform>()) },
                wgpu::BindGroupEntry { binding: 1, resource: sum.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&instant_view) },
                wgpu::BindGroupEntry { binding: 3, resource: sampler.clone() },
            ],
        });

        let small = [width.div_ceil(4), height.div_ceil(4)];
        let soft = |label| view(&texture(label, small[0], small[1], INSTANT_FORMAT, Use::STORAGE_BINDING | Use::TEXTURE_BINDING));
        let (shrunk, across, halation, veil) = (soft("shrunk"), soft("blur"), soft("halation"), soft("veil"));
        let scatter_group = |index: u64, source: &wgpu::TextureView, output: &wgpu::TextureView| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scatter"),
                layout: &self.pipes.scatter_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.scatter,
                            offset: SLOT * index,
                            size: std::num::NonZeroU64::new(std::mem::size_of::<ScatterUniform>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(output) },
                    wgpu::BindGroupEntry { binding: 2, resource: sum.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(source) },
                    wgpu::BindGroupEntry { binding: 4, resource: sampler.clone() },
                ],
            })
        };
        let scatter_groups = [
            // The first pass reads the film; its texture slot just needs filling.
            scatter_group(0, &veil, &shrunk),
            scatter_group(1, &shrunk, &across),
            scatter_group(2, &across, &halation),
            scatter_group(3, &shrunk, &across),
            scatter_group(4, &across, &veil),
        ];
        let develop_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("develop"),
            layout: &self.pipes.develop_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: slot(&self.develop, std::mem::size_of::<DevelopUniform>()) },
                wgpu::BindGroupEntry { binding: 1, resource: sum.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&halation) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&veil) },
                wgpu::BindGroupEntry { binding: 4, resource: sampler.clone() },
            ],
        });
        let print = view(&texture("print", width, height, VIEW_FORMAT, Use::RENDER_ATTACHMENT | Use::TEXTURE_BINDING));
        Ok(Film {
            width, height, samples: 0, draw_width, draw_height, instant, instant_view, depth_view, sum_group, small,
            scatter_groups, develop_group, view: print,
        })
    }

    /// Size the scene is actually drawn at, including the overscan.
    pub fn draw_size(film: &Film) -> (u32, u32) {
        (film.draw_width, film.draw_height)
    }

    /// Add instants to the film. Start a new exposure by setting `samples` to 0.
    pub fn expose(&self, film: &mut Film, draws: &[DrawObject], instants: &[Instant]) {
        assert!(instants.len() <= MAX_BATCH && draws.len() <= MAX_OBJECTS);
        for (i, instant) in instants.iter().enumerate() {
            let at = i as u64 * SLOT;
            self.queue.write_buffer(&self.cameras, i as u64 * CAMERA_SLOT, bytemuck::bytes_of(&instant.camera));
            let mut lens = instant.lens;
            lens.misc[3] = if film.samples as usize + i == 0 { 1.0 } else { 0.0 };
            self.queue.write_buffer(&self.lenses, at, bytemuck::bytes_of(&lens));
            for (k, object) in instant.objects.iter().enumerate() {
                self.queue.write_buffer(&self.objects, object_offset(i, k) as u64, bytemuck::bytes_of(object));
            }
        }

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("expose") });
        for (i, instant) in instants.iter().enumerate() {
            let first = film.samples as usize + i == 0;
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("pose"), timestamp_writes: None });
                pass.set_pipeline(&self.pipes.pose);
                for (k, draw) in draws.iter().enumerate() {
                    if draw.moves || first {
                        pass.set_bind_group(0, &draw.gpu.pose_group, &[object_offset(i, k)]);
                        pass.dispatch_workgroups(draw.gpu.count.div_ceil(WORKGROUP), 1, 1);
                    }
                }
            }
            let casting: Vec<u32> = (0..MAX_LAMPS as u32).filter(|&l| instant.camera.lamp_info[l as usize][1] > 0.5).collect();
            if !casting.is_empty() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shadows"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.shadow_view,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&self.pipes.shadow);
                pass.set_bind_group(0, &self.shadow_group, &[(i as u64 * CAMERA_SLOT) as u32]);
                for (k, draw) in draws.iter().enumerate() {
                    pass.set_bind_group(1, &draw.gpu.draw_group, &[object_offset(i, k)]);
                    for &lamp in &casting {
                        // The shader finds the lamp in the vertex number.
                        pass.draw(lamp * 4..lamp * 4 + 4, 0..draw.gpu.count);
                    }
                }
            }
            {
                let [r, g, b] = instant.background;
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("instant"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &film.instant_view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 0.0 }), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &film.depth_view,
                        // Reversed depth: far away is zero.
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&self.pipes.splat);
                pass.set_bind_group(0, &self.camera_group, &[(i as u64 * CAMERA_SLOT) as u32]);
                for (k, draw) in draws.iter().enumerate() {
                    pass.set_bind_group(1, &draw.gpu.draw_group, &[object_offset(i, k)]);
                    pass.draw(0..4, 0..draw.gpu.count);
                }
            }
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("accumulate"), timestamp_writes: None });
                pass.set_pipeline(&self.pipes.sum);
                pass.set_bind_group(0, &film.sum_group, &[(i as u64 * SLOT) as u32]);
                pass.dispatch_workgroups(film.width.div_ceil(8), film.height.div_ceil(8), 1);
            }
        }
        self.queue.submit([encoder.finish()]);
        film.samples += instants.len() as u32;
    }

    fn develop_into(&self, encoder: &mut wgpu::CommandEncoder, film: &Film, settings: &DevelopUniform, view: &wgpu::TextureView, pipeline: &wgpu::RenderPipeline) {
        self.queue.write_buffer(&self.develop, 0, bytemuck::bytes_of(settings));
        let pixel_mm = settings.grain[2];
        let texel_mm = pixel_mm * 4.0;
        let frame_mm = pixel_mm * film.width.max(film.height) as f32;
        // Halation is a property of the film base; veil belongs to the lens and scales with the frame.
        let halation = 0.16 / texel_mm;
        let veil = 0.045 * frame_mm / texel_mm;
        let a = [film.width as f32, film.height as f32, film.small[0] as f32, film.small[1] as f32];
        let shrink = 1.0 / settings.scatter[2];
        let passes = [[0.0, 0.0], [halation, 0.0], [0.0, halation], [veil, 0.0], [0.0, veil]];
        for (i, [x, y]) in passes.into_iter().enumerate() {
            let u = ScatterUniform { a, b: [x, y, shrink, 0.0] };
            self.queue.write_buffer(&self.scatter, SLOT * i as u64, bytemuck::bytes_of(&u));
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("scatter"), timestamp_writes: None });
            for (i, group) in film.scatter_groups.iter().enumerate() {
                pass.set_pipeline(if i == 0 { &self.pipes.shrink } else { &self.pipes.blur });
                pass.set_bind_group(0, group, &[]);
                pass.dispatch_workgroups(film.small[0].div_ceil(8), film.small[1].div_ceil(8), 1);
            }
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("develop"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &film.develop_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Refresh the on-screen print.
    pub fn develop(&self, film: &Film, settings: &DevelopUniform) {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("develop") });
        self.develop_into(&mut encoder, film, settings, &film.view, &self.pipes.develop_view);
        self.queue.submit([encoder.finish()]);
    }

    /// Develop at full precision and bring it back: linear RGB, row by row.
    pub fn print(&self, film: &Film, settings: &DevelopUniform) -> Result<Vec<[f32; 3]>> {
        let size = wgpu::Extent3d { width: film.width, height: film.height, depth_or_array_layers: 1 };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fine print"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: PRINT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("print") });
        self.develop_into(&mut encoder, film, settings, &view, &self.pipes.develop_print);
        let row = film.width as usize * 16;
        let (bytes, stride) = self.read(encoder, &texture, wgpu::Origin3d::ZERO, size, row)?;
        let mut out = Vec::with_capacity((film.width * film.height) as usize);
        for line in bytes.chunks(stride) {
            out.extend(line[..row].chunks_exact(16).map(|p| {
                let f = |i: usize| f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap());
                [f(0), f(1), f(2)]
            }));
        }
        Ok(out)
    }

    /// Distance to whatever is at a point of the picture (0..1 from top left).
    pub fn distance_at(&self, film: &Film, u: f32, v: f32) -> Option<f32> {
        const PATCH: u32 = 16;
        let inside = |x: f32| (x - 0.5) / crate::optics::OVERSCAN + 0.5;
        let corner = |x: f32, size: u32| ((inside(x).clamp(0.0, 1.0) * size as f32) as u32).saturating_sub(PATCH / 2).min(size - PATCH);
        let origin = wgpu::Origin3d { x: corner(u, film.draw_width), y: corner(v, film.draw_height), z: 0 };
        let size = wgpu::Extent3d { width: PATCH, height: PATCH, depth_or_array_layers: 1 };
        let encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("focus") });
        let row = PATCH as usize * 8;
        let (bytes, stride) = self.read(encoder, &film.instant, origin, size, row).ok()?;
        let mut distances: Vec<f32> = bytes
            .chunks(stride)
            .flat_map(|line| line[..row].chunks_exact(8).map(|p| f16::from_le_bytes([p[6], p[7]]).to_f32()).collect::<Vec<_>>())
            .filter(|&d| d > 0.0)
            .collect();
        if distances.len() < 8 {
            return None;
        }
        distances.sort_unstable_by(f32::total_cmp);
        Some(distances[distances.len() / 2])
    }

    fn read(&self, mut encoder: wgpu::CommandEncoder, texture: &wgpu::Texture, origin: wgpu::Origin3d, size: wgpu::Extent3d, row: usize) -> Result<(Vec<u8>, usize)> {
        let stride = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let bytes = stride as u64 * size.height as u64;
        ensure!(bytes <= self.device.limits().max_buffer_size, "the picture is too large to read back");
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture { texture, mip_level: 0, origin, aspect: wgpu::TextureAspect::All },
            wgpu::ImageCopyBuffer {
                buffer: &buffer,
                layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(stride as u32), rows_per_image: None },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        let (send, receive) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = send.send(r);
        });
        self.device.poll(wgpu::Maintain::Wait);
        receive.recv().context("the graphics card went away")??;
        let data = slice.get_mapped_range().to_vec();
        Ok((data, stride))
    }
}

fn object_offset(instant: usize, object: usize) -> u32 {
    ((instant * MAX_OBJECTS + object) as u64 * OBJECT_SLOT) as u32
}
