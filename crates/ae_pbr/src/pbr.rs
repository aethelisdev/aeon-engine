// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! PBR opaque, cutout, transparent, and wireframe WGPU render pipeline builders.

use crate::vertex::{Instance, PBR_DEPTH_FORMAT, vertex_buffer_layout};
use std::borrow::Cow;

const PBR_SHADER_SOURCE: &str = concat!(
    include_str!("shaders/pbr_bindings.wgsl"),
    "\n",
    include_str!("shaders/pbr_bsdf.wgsl"),
    "\n",
    include_str!("shaders/shader.wgsl"),
);

fn create_pbr_shader_module(device: &wgpu::Device) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("3D PBR Modular Shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(PBR_SHADER_SOURCE)),
    })
}

/// Holds all 3D PBR pipeline variants (CCW, CW mirrored, double-sided, cutout, transparent, wireframe).
pub(crate) struct PbrPipelines {
    pub render_pipeline: wgpu::RenderPipeline,
    pub render_pipeline_indirect: wgpu::RenderPipeline,
    pub render_pipeline_cw: wgpu::RenderPipeline,
    pub render_pipeline_double_sided: wgpu::RenderPipeline,
    pub cutout_pipeline: wgpu::RenderPipeline,
    pub cutout_pipeline_cw: wgpu::RenderPipeline,
    pub cutout_pipeline_double_sided: wgpu::RenderPipeline,
    pub transparent_pipeline: wgpu::RenderPipeline,
    pub wireframe_pipeline: Option<wgpu::RenderPipeline>,
}

/// Bind group layouts and render target state required to compile [`PbrPipelines`].
pub(crate) struct PbrPipelineParams<'a> {
    pub camera_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub light_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub shadow_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub material_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub scene_format: wgpu::TextureFormat,
    pub msaa_samples: u32,
}

struct PbrVariantSpec<'a> {
    label: &'a str,
    vertex_entry: &'a str,
    indirect_vertex: bool,
    fragment_entry: &'a str,
    blend: wgpu::BlendState,
    front_face: wgpu::FrontFace,
    cull_mode: Option<wgpu::Face>,
    polygon_mode: wgpu::PolygonMode,
    depth_write_enabled: bool,
    depth_bias: wgpu::DepthBiasState,
}

/// Returns the pipeline descriptor configuration used for viewport wireframe rendering.
fn wireframe_pipeline_spec() -> PbrVariantSpec<'static> {
    PbrVariantSpec {
        label: "Wireframe Pipeline",
        vertex_entry: "vs_main",
        indirect_vertex: false,
        fragment_entry: "fs_wireframe",
        blend: wgpu::BlendState::REPLACE,
        front_face: wgpu::FrontFace::Ccw,
        cull_mode: None,
        polygon_mode: wgpu::PolygonMode::Line,
        depth_write_enabled: false,
        depth_bias: wgpu::DepthBiasState::default(),
    }
}

fn build_pbr_variant(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    scene_format: wgpu::TextureFormat,
    msaa_samples: u32,
    spec: PbrVariantSpec<'_>,
) -> wgpu::RenderPipeline {
    let direct_buffers = [
        Some(vertex_buffer_layout()),
        Some(Instance::desc()),
        Some(crate::vertex::InstanceMaterialIndex::desc()),
    ];
    let indirect_buffers = [Some(vertex_buffer_layout())];
    let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] = if spec.indirect_vertex {
        &indirect_buffers
    } else {
        &direct_buffers
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(spec.label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(spec.vertex_entry),
            buffers,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(spec.fragment_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: scene_format,
                blend: Some(spec.blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: spec.front_face,
            cull_mode: spec.cull_mode,
            polygon_mode: spec.polygon_mode,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: PBR_DEPTH_FORMAT,
            depth_write_enabled: Some(spec.depth_write_enabled),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: spec.depth_bias,
        }),
        multisample: wgpu::MultisampleState {
            count: msaa_samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// Compiles all 6 PBR rendering pipeline variants from `shaders/shader.wgsl`.
pub(crate) fn create_pbr_pipelines(
    device: &wgpu::Device,
    params: &PbrPipelineParams<'_>,
) -> PbrPipelines {
    let shader = create_pbr_shader_module(device);
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("PBR Pipeline Layout"),
        bind_group_layouts: &[
            Some(params.camera_bind_group_layout),
            Some(params.light_bind_group_layout),
            Some(params.shadow_bind_group_layout),
            Some(params.material_bind_group_layout),
        ],
        immediate_size: 0,
    });

    let build = |spec: PbrVariantSpec<'_>| {
        build_pbr_variant(
            device,
            &layout,
            &shader,
            params.scene_format,
            params.msaa_samples,
            spec,
        )
    };

    PbrPipelines {
        render_pipeline: build(PbrVariantSpec {
            label: "PBR Pipeline (CCW)",
            vertex_entry: "vs_main",
            indirect_vertex: false,
            fragment_entry: "fs_main",
            blend: wgpu::BlendState::REPLACE,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
            polygon_mode: wgpu::PolygonMode::Fill,
            depth_write_enabled: true,
            depth_bias: wgpu::DepthBiasState::default(),
        }),
        render_pipeline_indirect: build(PbrVariantSpec {
            label: "PBR Indirect Pipeline (CCW)",
            vertex_entry: "vs_main_indirect",
            indirect_vertex: true,
            fragment_entry: "fs_main",
            blend: wgpu::BlendState::REPLACE,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
            polygon_mode: wgpu::PolygonMode::Fill,
            depth_write_enabled: true,
            depth_bias: wgpu::DepthBiasState::default(),
        }),
        render_pipeline_cw: build(PbrVariantSpec {
            label: "PBR Pipeline (CW Mirrored)",
            vertex_entry: "vs_main",
            indirect_vertex: false,
            fragment_entry: "fs_main",
            blend: wgpu::BlendState::REPLACE,
            front_face: wgpu::FrontFace::Cw,
            cull_mode: Some(wgpu::Face::Back),
            polygon_mode: wgpu::PolygonMode::Fill,
            depth_write_enabled: true,
            depth_bias: wgpu::DepthBiasState::default(),
        }),
        render_pipeline_double_sided: build(PbrVariantSpec {
            label: "PBR Pipeline (Double-Sided)",
            vertex_entry: "vs_main",
            indirect_vertex: false,
            fragment_entry: "fs_main",
            blend: wgpu::BlendState::REPLACE,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            polygon_mode: wgpu::PolygonMode::Fill,
            depth_write_enabled: true,
            depth_bias: wgpu::DepthBiasState::default(),
        }),
        cutout_pipeline: build(PbrVariantSpec {
            label: "PBR Cutout Pipeline (CCW)",
            vertex_entry: "vs_main",
            indirect_vertex: false,
            fragment_entry: "fs_cutout",
            blend: wgpu::BlendState::REPLACE,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
            polygon_mode: wgpu::PolygonMode::Fill,
            depth_write_enabled: true,
            depth_bias: wgpu::DepthBiasState::default(),
        }),
        cutout_pipeline_cw: build(PbrVariantSpec {
            label: "PBR Cutout Pipeline (CW Mirrored)",
            vertex_entry: "vs_main",
            indirect_vertex: false,
            fragment_entry: "fs_cutout",
            blend: wgpu::BlendState::REPLACE,
            front_face: wgpu::FrontFace::Cw,
            cull_mode: Some(wgpu::Face::Back),
            polygon_mode: wgpu::PolygonMode::Fill,
            depth_write_enabled: true,
            depth_bias: wgpu::DepthBiasState::default(),
        }),
        cutout_pipeline_double_sided: build(PbrVariantSpec {
            label: "PBR Cutout Pipeline (Double-Sided)",
            vertex_entry: "vs_main",
            indirect_vertex: false,
            fragment_entry: "fs_cutout",
            blend: wgpu::BlendState::REPLACE,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            polygon_mode: wgpu::PolygonMode::Fill,
            depth_write_enabled: true,
            depth_bias: wgpu::DepthBiasState::default(),
        }),
        transparent_pipeline: build(PbrVariantSpec {
            label: "PBR Transparent Pipeline",
            vertex_entry: "vs_main",
            indirect_vertex: false,
            fragment_entry: "fs_transparent",
            blend: wgpu::BlendState::ALPHA_BLENDING,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            polygon_mode: wgpu::PolygonMode::Fill,
            depth_write_enabled: false,
            depth_bias: wgpu::DepthBiasState::default(),
        }),
        wireframe_pipeline: device
            .features()
            .contains(wgpu::Features::POLYGON_MODE_LINE)
            .then(|| build(wireframe_pipeline_spec())),
    }
}

/// 1x-MSAA HDR `Rgba16Float` pipelines used for offline/dirty cubemap capture on local reflection probes.
///
/// Covers single-sided mirrored (`CCW`/`CW`), double-sided (`cull_mode: None`), and alpha-cutout
/// (`fs_cutout`) variants so reflection probes match main forward opaque/mask visibility.
pub struct ProbeCapturePipelines {
    /// Fullscreen procedural sky capture pipeline targeting 1x `Rgba16Float` cubemap faces.
    pub sky_1x: wgpu::RenderPipeline,
    /// Opaque PBR capture pipeline (`FrontFace::Ccw`) for inverted-parity probe captures.
    pub pbr_1x_ccw: wgpu::RenderPipeline,
    /// Opaque PBR capture pipeline (`FrontFace::Cw`) for standard-winding meshes inside cubemap faces.
    pub pbr_1x_cw: wgpu::RenderPipeline,
    /// Opaque PBR capture pipeline (`cull_mode: None`) for double-sided meshes inside cubemap faces.
    pub pbr_1x_double_sided: wgpu::RenderPipeline,
    /// Alpha-tested cutout PBR capture pipeline (`FrontFace::Ccw`) for inverted-parity faces.
    pub cutout_1x_ccw: wgpu::RenderPipeline,
    /// Alpha-tested cutout PBR capture pipeline (`FrontFace::Cw`) for standard-winding cutout faces.
    pub cutout_1x_cw: wgpu::RenderPipeline,
    /// Alpha-tested cutout PBR capture pipeline (`cull_mode: None`) for double-sided cutout meshes.
    pub cutout_1x_double_sided: wgpu::RenderPipeline,
}

impl ProbeCapturePipelines {
    /// Compiles single-sampled HDR cubemap capture pipelines compatible with `CubemapTarget`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        camera_bgl: &wgpu::BindGroupLayout,
        light_bgl: &wgpu::BindGroupLayout,
        shadow_bgl: &wgpu::BindGroupLayout,
        material_bgl: &wgpu::BindGroupLayout,
        sky_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let format = wgpu::TextureFormat::Rgba16Float;
        let sky_1x = crate::sky::create_sky_pipeline(device, camera_bgl, sky_bgl, format, 1);

        let shader = create_pbr_shader_module(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Probe Capture PBR Pipeline Layout"),
            bind_group_layouts: &[
                Some(camera_bgl),
                Some(light_bgl),
                Some(shadow_bgl),
                Some(material_bgl),
            ],
            immediate_size: 0,
        });
        let make_pbr = |label: &'static str,
                        fragment_entry: &'static str,
                        front_face: wgpu::FrontFace,
                        cull_mode: Option<wgpu::Face>| {
            build_pbr_variant(
                device,
                &layout,
                &shader,
                format,
                1,
                PbrVariantSpec {
                    label,
                    vertex_entry: "vs_main",
                    indirect_vertex: false,
                    fragment_entry,
                    blend: wgpu::BlendState::REPLACE,
                    front_face,
                    cull_mode,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    depth_write_enabled: true,
                    depth_bias: wgpu::DepthBiasState::default(),
                },
            )
        };
        Self {
            sky_1x,
            pbr_1x_ccw: make_pbr(
                "Probe PBR CCW 1x",
                "fs_main",
                wgpu::FrontFace::Ccw,
                Some(wgpu::Face::Back),
            ),
            pbr_1x_cw: make_pbr(
                "Probe PBR CW 1x",
                "fs_main",
                wgpu::FrontFace::Cw,
                Some(wgpu::Face::Back),
            ),
            pbr_1x_double_sided: make_pbr(
                "Probe PBR Double-Sided 1x",
                "fs_main",
                wgpu::FrontFace::Cw,
                None,
            ),
            cutout_1x_ccw: make_pbr(
                "Probe Cutout CCW 1x",
                "fs_cutout",
                wgpu::FrontFace::Ccw,
                Some(wgpu::Face::Back),
            ),
            cutout_1x_cw: make_pbr(
                "Probe Cutout CW 1x",
                "fs_cutout",
                wgpu::FrontFace::Cw,
                Some(wgpu::Face::Back),
            ),
            cutout_1x_double_sided: make_pbr(
                "Probe Cutout Double-Sided 1x",
                "fs_cutout",
                wgpu::FrontFace::Cw,
                None,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PBR_SHADER_SOURCE, wireframe_pipeline_spec};
    use crate::config::{PbrFeatureFlags, PbrQualityTier};

    #[test]
    fn test_wireframe_pipeline_uses_unshaded_fragment_and_non_occluding_depth() {
        let spec = wireframe_pipeline_spec();
        assert_eq!(spec.polygon_mode, wgpu::PolygonMode::Line);
        assert_eq!(spec.cull_mode, None);
        assert_eq!(
            spec.fragment_entry, "fs_wireframe",
            "Wireframe pipeline must use dedicated unshaded fs_wireframe rather than solid PBR fs_main"
        );
        assert!(
            !spec.depth_write_enabled,
            "Unshaded wireframe lines must not depth-occlude back edges"
        );

        let shader_src = include_str!("shaders/shader.wgsl");
        assert!(
            shader_src.contains("fn fs_wireframe("),
            "PBR shader must define @fragment fn fs_wireframe"
        );
    }

    #[test]
    fn test_modular_pbr_wgsl_sources_entries_line_limits_and_flag_parity() {
        for (name, src) in [
            (
                "pbr_bindings.wgsl",
                include_str!("shaders/pbr_bindings.wgsl"),
            ),
            ("pbr_bsdf.wgsl", include_str!("shaders/pbr_bsdf.wgsl")),
            ("shader.wgsl", include_str!("shaders/shader.wgsl")),
            ("prepass.wgsl", include_str!("shaders/prepass.wgsl")),
        ] {
            assert!(
                src.starts_with("// SPDX-License-Identifier: MPL-2.0"),
                "{name} must start with SPDX header"
            );
            assert!(
                src.lines().count() <= 800,
                "{name} must obey 800-line modularity bound"
            );
        }

        let prepass_src = include_str!("shaders/prepass.wgsl");
        let shadow_src = include_str!("shaders/shadow_indirect.wgsl");
        assert!(PBR_SHADER_SOURCE.contains("var<storage, read> material_palette:"));
        assert!(PBR_SHADER_SOURCE.contains("@location(12) material_idx: u32"));
        assert!(prepass_src.contains("var<storage, read> material_palette:"));
        assert!(prepass_src.contains("@location(12) material_idx: u32"));
        assert!(prepass_src.contains("fn vs_prepass_indirect("));
        assert!(shadow_src.contains("fn vs_shadow_indirect("));

        for entry in [
            "fn vs_main(",
            "fn vs_main_indirect(",
            "fn fs_main(",
            "fn fs_cutout(",
            "fn fs_transparent(",
            "fn fs_wireframe(",
        ] {
            assert!(
                PBR_SHADER_SOURCE.contains(entry),
                "Composite PBR shader source missing {entry}"
            );
        }

        assert!(PBR_SHADER_SOURCE.contains(&format!(
            "const FEATURE_IBL: u32 = {}u;",
            PbrFeatureFlags::IBL.bits()
        )));
        assert!(PBR_SHADER_SOURCE.contains(&format!(
            "const FEATURE_MULTI_SCATTERING: u32 = {}u;",
            PbrFeatureFlags::MULTI_SCATTERING.bits()
        )));
        assert!(PBR_SHADER_SOURCE.contains(&format!(
            "const FEATURE_SPECULAR_AA: u32 = {}u;",
            PbrFeatureFlags::SPECULAR_AA.bits()
        )));
        assert!(PBR_SHADER_SOURCE.contains(&format!(
            "const FEATURE_ADVANCED_LOBES: u32 = {}u;",
            PbrFeatureFlags::ADVANCED_LOBES.bits()
        )));
        assert!(PBR_SHADER_SOURCE.contains(&format!(
            "const TIER_STYLIZED: u32 = {}u;",
            PbrQualityTier::Stylized as u32
        )));

        let bindings_src = include_str!("shaders/pbr_bindings.wgsl");
        let shader_src = include_str!("shaders/shader.wgsl");
        assert!(
            bindings_src.contains("handedness_sign: f32")
                && prepass_src.contains("handedness_sign: f32"),
            "Both Forward and Prepass VertexOutput must forward vertex handedness parity"
        );
        assert!(
            shader_src.contains("in.handedness_sign >= 0.0")
                && prepass_src.contains("in.handedness_sign >= 0.0"),
            "Both Forward and Prepass fragment double-sided flips must account for mirrored winding parity"
        );
    }
}
