//! The GPU side: posing splats and meshes, drawing instants, adding them up, developing.

mod pipelines;

use crate::splat::{mesh::{Mesh, Model}, Cloud, Skin};
use anyhow::{ensure, Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3, Vec4};
use half::f16;
use pipelines::Pipelines;
use std::{
    cell::Cell,
    ops::Range,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
};

/// Most instants handed to the GPU in one submission.
pub const MAX_BATCH: usize = 32;
pub const MAX_OBJECTS: usize = 64;
/// Most lamps that can light a scene.
pub const MAX_LAMPS: usize = 16;
const SLOT: u64 = 256;
const CAMERA_SLOT: u64 = 1280;
/// 4 x 4 lamps of 3 x 2 sides of 256 texels, as in camera.wgsl.
const SHADOW_SIZE: [u32; 2] = [3072, 2048];
const OBJECT_SLOT: u64 = 512;
const INSTANT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const VIEW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const PRINT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
const WORKGROUP: u32 = 256;
/// Instants that share their shadows while nothing moves. Four, so that the
/// one that belongs to the flash does not break up a group.
pub const SHARE: u32 = 4;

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
    pub lamp_tint: [[f32; 4]; MAX_LAMPS],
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
    assert!(std::mem::size_of::<CameraUniform>() == 1200);
    assert!(std::mem::size_of::<LensUniform>() as u64 <= SLOT);
};

/// Splats of one object, or the corners of its mesh, in video memory.
pub struct GpuObject {
    count: u32,
    base: wgpu::Buffer,
    posed: wgpu::Buffer,
    pose_group: wgpu::BindGroup,
    draw_group: wgpu::BindGroup,
}

/// Neighbouring triangles, and a ball around them in the space of the object.
struct Clump {
    indices: Range<u32>,
    middle: Vec3,
    radius: f32,
}

struct GpuPart {
    indices: Range<u32>,
    clumps: Vec<Clump>,
    pictures: wgpu::BindGroup,
}

struct GpuMesh {
    corners: GpuObject,
    uv: wgpu::Buffer,
    indices: wgpu::Buffer,
    parts: Vec<GpuPart>,
}

pub struct GpuModel {
    splats: Option<GpuObject>,
    mesh: Option<GpuMesh>,
    /// Particles that `fluid.wgsl` puts in place.
    flows: bool,
}

impl GpuModel {
    /// Everything that has to be posed.
    fn posable(&self) -> impl Iterator<Item = &GpuObject> {
        self.splats.iter().chain(self.mesh.as_ref().map(|m| &m.corners))
    }
}

pub struct DrawObject<'a> {
    pub gpu: &'a GpuModel,
    /// Does it need posing again for every instant?
    pub moves: bool,
    /// Does it keep its shape, so that its model matrices tell where all of it is?
    pub rigid: bool,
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
    id: u32,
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
    /// The film and the group of instants that the shadows were drawn for.
    shadows_of: Cell<Option<(u32, u32)>>,
    films: Cell<u32>,
    /// Submissions that the graphics card has not finished.
    busy: Arc<AtomicU32>,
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
        Self { device, queue, pipes, cameras, lenses, objects, scatter, develop, camera_group, shadow_group, shadow_view, empty_track, shadows_of: Cell::new(None), films: Cell::new(0), busy: Arc::default() }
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

    /// `skin` binds a cloud to its skeleton, if there is one.
    pub fn upload(&self, model: &Model, skin: impl Fn(&Cloud) -> Option<Vec<Skin>>) -> Result<GpuModel> {
        let object = |cloud: &Cloud| self.upload_splats(&cloud.pack(skin(cloud).as_deref()));
        let splats = if model.splats.splats.is_empty() { None } else { Some(object(&model.splats)?) };
        let mesh = match &model.mesh {
            Some(mesh) => Some(self.upload_mesh(mesh, object(&mesh.corners)?)?),
            None => None,
        };
        ensure!(splats.is_some() || mesh.is_some(), "nothing to upload");
        Ok(GpuModel { splats, mesh, flows: false })
    }

    fn upload_mesh(&self, mesh: &Mesh, corners: GpuObject) -> Result<GpuMesh> {
        let filled = |label: &str, bytes: &[u8], usage| {
            ensure!(bytes.len() as u64 <= self.device.limits().max_buffer_size, "this model is too large for this graphics card");
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len() as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            self.queue.write_buffer(&buffer, 0, bytes);
            Ok(buffer)
        };
        let uv = filled("places in the picture", bytemuck::cast_slice(&mesh.uv), wgpu::BufferUsages::VERTEX)?;
        let mut order = mesh.indices.clone();
        let clumps: Vec<Vec<Clump>> = mesh.parts.iter().map(|part| clumps(mesh, part.indices.clone(), &mut order)).collect();
        let indices = filled("triangles", bytemuck::cast_slice(&order), wgpu::BufferUsages::INDEX)?;
        let mut parts = Vec::new();
        for (part, clumps) in mesh.parts.iter().zip(clumps) {
            let color = self.picture(part.color.as_ref(), [255; 4], wgpu::TextureFormat::Rgba8UnormSrgb, part.levels)?;
            let relief = self.picture(part.relief.as_ref(), [128, 128, 255, 255], wgpu::TextureFormat::Rgba8Unorm, part.levels)?;
            let pictures = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pictures"),
                layout: &self.pipes.picture_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&relief) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.pipes.repeat) },
                ],
            });
            parts.push(GpuPart { indices: part.indices.clone(), clumps, pictures });
        }
        Ok(GpuMesh { corners, uv, indices, parts })
    }

    /// Uploads a picture with smaller and smaller copies of itself.
    fn picture(&self, picture: Option<&image::RgbaImage>, plain: [u8; 4], format: wgpu::TextureFormat, levels: u32) -> Result<wgpu::TextureView> {
        let plain = image::RgbaImage::from_pixel(1, 1, image::Rgba(plain));
        let picture = picture.unwrap_or(&plain);
        let (width, height) = picture.dimensions();
        ensure!(width.max(height) <= self.device.limits().max_texture_dimension_2d, "a picture on this model is too large for this graphics card");
        let levels = levels.min(width.max(height).ilog2() + 1);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut smaller;
        let mut now = picture;
        for level in 0..levels {
            if level > 0 {
                smaller = halved(now);
                now = &smaller;
            }
            let (width, height) = now.dimensions();
            self.queue.write_texture(
                wgpu::ImageCopyTexture { texture: &texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                now.as_raw(),
                wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
        }
        Ok(texture.create_view(&wgpu::TextureViewDescriptor::default()))
    }

    fn upload_splats(&self, splats: &[BaseSplat]) -> Result<GpuObject> {
        ensure!(!splats.is_empty(), "nothing to upload");
        ensure!(splats.len() <= (65_535 * WORKGROUP) as usize, "too many splats or corners in one object");
        self.check_storage("this object", std::mem::size_of_val(splats) as u64)?;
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
    pub fn set_track(&self, model: &mut GpuModel, matrices: &[BoneMatrix]) {
        let track = self.storage("bone track", bytemuck::cast_slice(matrices));
        for object in model.splats.iter_mut().chain(model.mesh.as_mut().map(|m| &mut m.corners)) {
            object.pose_group = self.pose_group(&object.base, &object.posed, &track);
        }
    }

    /// Where the opening of a fluid is over time, and how far the nearest
    /// surface is around it.
    pub fn set_fluid(&self, model: &mut GpuModel, opening: &[BoneMatrix], distance: &[f32]) {
        model.flows = true;
        let mut table: Vec<u8> = bytemuck::cast_slice(opening).to_vec();
        table.extend_from_slice(bytemuck::cast_slice(distance));
        table.resize(table.len().next_multiple_of(16), 0);
        let table = self.storage("fluid", &table);
        if let Some(object) = &mut model.splats {
            object.pose_group = self.pose_group(&object.base, &object.posed, &table);
        }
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
        self.films.set(self.films.get() + 1);
        Ok(Film {
            id: self.films.get(), width, height, samples: 0, draw_width, draw_height, instant, instant_view, depth_view, sum_group, small,
            scatter_groups, develop_group, view: print,
        })
    }

    /// Size the scene is actually drawn at, including the overscan.
    pub fn draw_size(film: &Film) -> (u32, u32) {
        (film.draw_width, film.draw_height)
    }

    /// Wait until the graphics card has done everything.
    #[cfg(test)]
    pub fn finish(&self) {
        self.device.poll(wgpu::Maintain::Wait);
    }

    /// How many submissions the graphics card is behind.
    pub fn behind(&self) -> u32 {
        self.device.poll(wgpu::Maintain::Poll);
        self.busy.load(Ordering::Relaxed)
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
                for (k, draw) in draws.iter().enumerate() {
                    if draw.moves || first {
                        pass.set_pipeline(if draw.gpu.flows { &self.pipes.fluid } else { &self.pipes.pose });
                        for object in draw.gpu.posable() {
                            pass.set_bind_group(0, &object.pose_group, &[object_offset(i, k)]);
                            pass.dispatch_workgroups(object.count.div_ceil(WORKGROUP), 1, 1);
                        }
                    }
                }
            }
            let casting: Vec<u32> = (0..MAX_LAMPS as u32).filter(|&l| instant.camera.lamp_info[l as usize][1] > 0.5).collect();
            // While nothing moves, a few instants in a row share their shadows.
            let group = Some((film.id, (film.samples + i as u32) / SHARE));
            let still = !draws.iter().any(|d| d.moves);
            let known = still && self.shadows_of.get() == group && !(film.samples as usize + i).is_multiple_of(SHARE as usize);
            if !casting.is_empty() && !known {
                self.shadows_of.set(group);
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
                pass.set_bind_group(0, &self.shadow_group, &[(i as u64 * CAMERA_SLOT) as u32]);
                for (k, draw) in draws.iter().enumerate() {
                    if let Some(mesh) = &draw.gpu.mesh {
                        pass.set_pipeline(&self.pipes.mesh_shadow);
                        mesh.shade(&mut pass, object_offset(i, k), &casting, &instant.camera, &instant.objects[k], draw.rigid);
                    }
                    if let Some(splats) = &draw.gpu.splats {
                        pass.set_pipeline(&self.pipes.shadow);
                        pass.set_bind_group(1, &splats.draw_group, &[object_offset(i, k)]);
                        for &lamp in &casting {
                            // The shader finds the lamp in the vertex number.
                            pass.draw(lamp * 4..lamp * 4 + 4, 0..splats.count);
                        }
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
                pass.set_bind_group(0, &self.camera_group, &[(i as u64 * CAMERA_SLOT) as u32]);
                // Meshes first: they hide many splats and cost little.
                pass.set_pipeline(&self.pipes.mesh);
                for (k, draw) in draws.iter().enumerate() {
                    if let Some(mesh) = &draw.gpu.mesh {
                        mesh.draw(&mut pass, object_offset(i, k));
                    }
                }
                pass.set_pipeline(&self.pipes.splat);
                for (k, draw) in draws.iter().enumerate() {
                    if let Some(splats) = &draw.gpu.splats {
                        pass.set_bind_group(1, &splats.draw_group, &[object_offset(i, k)]);
                        pass.draw(0..4, 0..splats.count);
                    }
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
        self.busy.fetch_add(1, Ordering::Relaxed);
        let busy = self.busy.clone();
        self.queue.on_submitted_work_done(move || {
            busy.fetch_sub(1, Ordering::Relaxed);
        });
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
    #[cfg(test)]
    pub fn distance_at(&self, film: &Film, u: f32, v: f32) -> Option<f32> {
        let distances = self.distances_at(film, u, v);
        (distances.len() >= 8).then(|| distances[distances.len() / 2])
    }

    /// Distances of the last instant in a small square, nearest first. Pixels
    /// that show nothing are left out.
    pub fn distances_at(&self, film: &Film, u: f32, v: f32) -> Vec<f32> {
        const PATCH: u32 = 16;
        let inside = |x: f32| (x - 0.5) / crate::optics::OVERSCAN + 0.5;
        let corner = |x: f32, size: u32| ((inside(x).clamp(0.0, 1.0) * size as f32) as u32).saturating_sub(PATCH / 2).min(size - PATCH);
        let origin = wgpu::Origin3d { x: corner(u, film.draw_width), y: corner(v, film.draw_height), z: 0 };
        let size = wgpu::Extent3d { width: PATCH, height: PATCH, depth_or_array_layers: 1 };
        let encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("focus") });
        let row = PATCH as usize * 8;
        let Ok((bytes, stride)) = self.read(encoder, &film.instant, origin, size, row) else { return vec![] };
        let mut distances: Vec<f32> = bytes
            .chunks(stride)
            .flat_map(|line| line[..row].chunks_exact(8).map(|p| f16::from_le_bytes([p[6], p[7]]).to_f32()).collect::<Vec<_>>())
            .filter(|&d| d > 0.0)
            .collect();
        distances.sort_unstable_by(f32::total_cmp);
        distances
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

impl GpuMesh {
    fn bind(&self, pass: &mut wgpu::RenderPass, offset: u32) {
        pass.set_bind_group(1, &self.corners.draw_group, &[offset]);
        pass.set_vertex_buffer(0, self.uv.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
    }

    fn draw(&self, pass: &mut wgpu::RenderPass, offset: u32) {
        self.bind(pass, offset);
        for part in &self.parts {
            pass.set_bind_group(2, &part.pictures, &[]);
            pass.draw_indexed(part.indices.clone(), 0, 0..1);
        }
    }

    /// Draws the mesh as lamps see it. Each lamp has six sides, and clumps are
    /// drawn only on the sides where they can be seen.
    fn shade(&self, pass: &mut wgpu::RenderPass, offset: u32, lamps: &[u32], camera: &CameraUniform, object: &ObjectUniform, rigid: bool) {
        self.bind(pass, offset);
        let models = [object.model0, object.model1].map(|m| Mat4::from_cols_array_2d(&m));
        let stretch = models.map(|m| m.x_axis.length().max(m.y_axis.length()).max(m.z_axis.length()));
        let turn = Quat::from_array(camera.turn);
        for part in &self.parts {
            pass.set_bind_group(2, &part.pictures, &[]);
            for &lamp in lamps {
                if !rigid {
                    pass.draw_indexed(part.indices.clone(), 0, lamp * 6..lamp * 6 + 6);
                    continue;
                }
                let at = [camera.lamps0, camera.lamps1].map(|l| Vec4::from_array(l[lamp as usize]).truncate());
                // Neighbours that are both seen are drawn as one.
                let mut open: [Option<Range<u32>>; 6] = Default::default();
                for clump in &part.clumps {
                    let [a, b] = [0, 1].map(|k| models[k].transform_point3(clump.middle) - at[k]);
                    let radius = clump.radius * stretch[0].max(stretch[1]) * 1.01 + a.distance(b) * 0.5 + 1e-4;
                    let seen = sides(turn * ((a + b) * 0.5), radius);
                    for (side, run) in open.iter_mut().enumerate() {
                        if seen & 1 << side == 0 {
                            continue;
                        }
                        match run {
                            Some(r) if r.end == clump.indices.start => r.end = clump.indices.end,
                            _ => {
                                if let Some(done) = run.replace(clump.indices.clone()) {
                                    let which = lamp * 6 + side as u32;
                                    pass.draw_indexed(done, 0, which..which + 1);
                                }
                            }
                        }
                    }
                }
                for (side, run) in open.into_iter().enumerate() {
                    if let Some(run) = run {
                        let which = lamp * 6 + side as u32;
                        pass.draw_indexed(run, 0, which..which + 1);
                    }
                }
            }
        }
    }
}

/// The sides of a lamp's cube on which a ball may be seen, as bits, in the
/// order of mesh_shadow.wgsl: +x +y +z -x -y -z.
fn sides(middle: Vec3, radius: f32) -> u32 {
    let reach = radius * std::f32::consts::SQRT_2;
    let mut seen = 0;
    for side in 0..6 {
        let axis = side % 3;
        let ahead = if side < 3 { middle[axis] } else { -middle[axis] };
        let across = middle[(axis + 1) % 3].abs().max(middle[(axis + 2) % 3].abs());
        if ahead > -radius && across - ahead < reach {
            seen |= 1 << side;
        }
    }
    seen
}

/// Sorts the triangles of a part so that neighbours follow each other, and
/// cuts them into clumps.
fn clumps(mesh: &Mesh, range: Range<u32>, order: &mut [u32]) -> Vec<Clump> {
    let at = |i: u32| mesh.corners.splats[i as usize].position;
    let mut triangles: Vec<[u32; 3]> = order[range.start as usize..range.end as usize].chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
    let middle = |t: &[u32; 3]| (at(t[0]) + at(t[1]) + at(t[2])) / 3.0;
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for t in &triangles {
        lo = lo.min(middle(t));
        hi = hi.max(middle(t));
    }
    let fine = 1023.0 / (hi - lo).max_element().max(1e-9);
    triangles.sort_by_cached_key(|t| {
        let cell = ((middle(t) - lo) * fine).as_uvec3();
        (0..10).fold(0u32, |key, bit| key | (cell.x >> bit & 1) << (3 * bit) | (cell.y >> bit & 1) << (3 * bit + 1) | (cell.z >> bit & 1) << (3 * bit + 2))
    });
    // Not too many, since the processor looks at each of them.
    let size = (triangles.len() / 400).max(256);
    let mut out = Vec::new();
    let mut start = range.start;
    for some in triangles.chunks(size) {
        let corners = || some.iter().flatten().map(|&i| at(i));
        let (lo, hi) = corners().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let middle = (lo + hi) * 0.5;
        let radius = corners().fold(0.0f32, |r, p| r.max(p.distance(middle)));
        let end = start + some.len() as u32 * 3;
        order[start as usize..end as usize].copy_from_slice(some.as_flattened());
        out.push(Clump { indices: start..end, middle, radius });
        start = end;
    }
    out
}

/// Half the size, each pixel the mean of four.
fn halved(from: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = from.dimensions();
    let raw = from.as_raw();
    let at = |x: u32, y: u32| ((y.min(h - 1) * w + x.min(w - 1)) * 4) as usize;
    image::RgbaImage::from_fn((w / 2).max(1), (h / 2).max(1), |x, y| {
        let from = [at(2 * x, 2 * y), at(2 * x + 1, 2 * y), at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1)];
        image::Rgba(std::array::from_fn(|k| (from.iter().map(|i| raw[i + k] as u32).sum::<u32>() / 4) as u8))
    })
}

fn object_offset(instant: usize, object: usize) -> u32 {
    ((instant * MAX_OBJECTS + object) as u64 * OBJECT_SLOT) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever lands on a side of the cube must be drawn there.
    #[test]
    fn no_side_of_a_lamp_is_forgotten() {
        let mut rng = crate::splat::procedural::Rng::new(5);
        for i in 0..20_000 {
            let middle = rng.direction() * (0.1 + (i % 50) as f32 * 0.1);
            let radius = 0.02 + (i % 7) as f32 * 0.1;
            let p = middle + rng.direction() * radius * 0.999;
            let a = p.abs();
            let axis = if a.x >= a.y && a.x >= a.z { 0 } else if a.y >= a.z { 1 } else { 2 };
            let side = axis + if p[axis] < 0.0 { 3 } else { 0 };
            assert!(sides(middle, radius) & 1 << side != 0, "{p} from {middle}, {radius}");
        }
    }
}
