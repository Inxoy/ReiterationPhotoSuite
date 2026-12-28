use super::{DEPTH_FORMAT, INSTANT_FORMAT, PRINT_FORMAT, VIEW_FORMAT};
use wgpu::ShaderStages as Stage;

pub struct Pipelines {
    pub pose_layout: wgpu::BindGroupLayout,
    pub camera_layout: wgpu::BindGroupLayout,
    pub shadow_layout: wgpu::BindGroupLayout,
    pub draw_layout: wgpu::BindGroupLayout,
    pub sum_layout: wgpu::BindGroupLayout,
    pub scatter_layout: wgpu::BindGroupLayout,
    pub develop_layout: wgpu::BindGroupLayout,
    pub pose: wgpu::ComputePipeline,
    pub splat: wgpu::RenderPipeline,
    pub shadow: wgpu::RenderPipeline,
    pub sum: wgpu::ComputePipeline,
    pub shrink: wgpu::ComputePipeline,
    pub blur: wgpu::ComputePipeline,
    pub develop_view: wgpu::RenderPipeline,
    pub develop_print: wgpu::RenderPipeline,
    pub sampler: wgpu::Sampler,
}

fn uniform(moving: bool) -> wgpu::BindingType {
    wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: moving, min_binding_size: None }
}

fn storage(read_only: bool) -> wgpu::BindingType {
    wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None }
}

const TEXTURE: wgpu::BindingType = wgpu::BindingType::Texture {
    sample_type: wgpu::TextureSampleType::Float { filterable: true },
    view_dimension: wgpu::TextureViewDimension::D2,
    multisampled: false,
};
const DEPTH: wgpu::BindingType = wgpu::BindingType::Texture {
    sample_type: wgpu::TextureSampleType::Depth,
    view_dimension: wgpu::TextureViewDimension::D2,
    multisampled: false,
};
const SAMPLER: wgpu::BindingType = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);

impl Pipelines {
    pub fn new(device: &wgpu::Device) -> Self {
        let layout = |label: &str, visibility: Stage, types: &[wgpu::BindingType]| {
            let entries: Vec<_> = types
                .iter()
                .enumerate()
                .map(|(i, &ty)| wgpu::BindGroupLayoutEntry { binding: i as u32, visibility, ty, count: None })
                .collect();
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries })
        };
        let pose_layout = layout("pose", Stage::COMPUTE, &[uniform(true), storage(true), storage(false), storage(true)]);
        let camera_layout = layout("camera", Stage::VERTEX_FRAGMENT, &[uniform(true), DEPTH]);
        let shadow_layout = layout("shadow", Stage::VERTEX_FRAGMENT, &[uniform(true)]);
        let draw_layout = layout("draw", Stage::VERTEX_FRAGMENT, &[uniform(true), storage(true), storage(true)]);
        let sum_layout = layout("accumulate", Stage::COMPUTE, &[uniform(true), storage(false), TEXTURE, SAMPLER]);
        let scatter_layout = layout(
            "scatter",
            Stage::COMPUTE,
            &[
                uniform(false),
                wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: INSTANT_FORMAT,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                storage(true),
                TEXTURE,
                SAMPLER,
            ],
        );
        let develop_layout = layout("develop", Stage::FRAGMENT, &[uniform(false), storage(true), TEXTURE, TEXTURE, SAMPLER]);

        let shader = |label: &str, source: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(source.into()) })
        };
        const COMMON: &str = include_str!("../shaders/common.wgsl");
        const CAMERA: &str = include_str!("../shaders/camera.wgsl");
        let deform = shader("deform", format!("{COMMON}{}", include_str!("../shaders/deform.wgsl")));
        let splat_shader = shader("splat", format!("{COMMON}{CAMERA}{}", include_str!("../shaders/splat.wgsl")));
        let shadow_shader = shader("shadow", format!("{COMMON}{CAMERA}{}", include_str!("../shaders/shadow.wgsl")));
        let accumulate = shader("accumulate", include_str!("../shaders/accumulate.wgsl").to_string());
        let scatter = shader("scatter", include_str!("../shaders/scatter.wgsl").to_string());
        let develop = shader("develop", include_str!("../shaders/develop.wgsl").to_string());

        let pipeline_layout = |groups: &[&wgpu::BindGroupLayout]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: groups, push_constant_ranges: &[] })
        };
        let compute = |groups: &[&wgpu::BindGroupLayout], module: &wgpu::ShaderModule, entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout(groups)),
                module,
                entry_point: entry,
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let draw = |groups: &[&wgpu::BindGroupLayout], module: &wgpu::ShaderModule, format: Option<wgpu::TextureFormat>, topology, depth: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pipeline_layout(groups)),
                vertex: wgpu::VertexState { module, entry_point: "vertex", compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState { topology, ..Default::default() },
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Greater,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: "fragment",
                    compilation_options: Default::default(),
                    targets: format.map(|format| Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })).as_slice(),
                }),
                multiview: None,
                cache: None,
            })
        };
        let (strip, list) = (wgpu::PrimitiveTopology::TriangleStrip, wgpu::PrimitiveTopology::TriangleList);
        Self {
            pose: compute(&[&pose_layout], &deform, "main"),
            splat: draw(&[&camera_layout, &draw_layout], &splat_shader, Some(INSTANT_FORMAT), strip, true),
            shadow: draw(&[&shadow_layout, &draw_layout], &shadow_shader, None, strip, true),
            sum: compute(&[&sum_layout], &accumulate, "main"),
            shrink: compute(&[&scatter_layout], &scatter, "shrink"),
            blur: compute(&[&scatter_layout], &scatter, "blur"),
            develop_view: draw(&[&develop_layout], &develop, Some(VIEW_FORMAT), list, false),
            develop_print: draw(&[&develop_layout], &develop, Some(PRINT_FORMAT), list, false),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("linear clamp"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            pose_layout,
            camera_layout,
            shadow_layout,
            draw_layout,
            sum_layout,
            scatter_layout,
            develop_layout,
        }
    }
}
