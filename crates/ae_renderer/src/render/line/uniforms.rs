// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU uniform payload, vertex buffer layouts, and pipeline state key descriptors for
//! [`ae_plugin_api::LineRenderer`] color and `ShadowDepth` rendering passes.

use ae_line::{LineLightingVertex, LineUv1Vertex, LineVertex};
use ae_pbr::PBR_DEPTH_FORMAT;
use ae_plugin_api::{LineLightingMode, LineRenderMode, LineRenderer};

/// Sanitized per-draw uniform payload (`224` bytes, `16`-byte aligned) bound at
/// `@group(3) @binding(0)` (color passes) and `@group(1) @binding(0)` (opaque & cutout shadows).
///
/// Carrying `uv_scroll`, `texture_scale`, `uv1_transform`, `elapsed_time`, `probe_params`,
/// `model_matrix`, and `normal_matrix` on the GPU keeps static ribbons with scrolling UV textures
/// **and** moving `LineSpace::Local` entities at `0.00 ms` CPU tessellation and `0 B` vertex/index
/// upload.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineDrawUniform {
    /// `[texture_scale_u, texture_scale_v, uv_scroll_u, uv_scroll_v]`.
    pub uv_transform: [f32; 4],
    /// `[uv1_scale_u, uv1_scale_v, uv1_scroll_u, uv1_scroll_v]`.
    pub uv1_transform: [f32; 4],
    /// `[elapsed_time, edge_softness_px, depth_fade_distance, emissive_intensity]`.
    pub render_params: [f32; 4],
    /// `[alpha_cutoff, is_premultiplied (0|1), tex_is_premul (0|1), receive_shadows (0|1)]`.
    pub mode_flags: [f32; 4],
    /// `[is_opaque_or_cutout (0|1), is_cutout (0|1), has_pbr_material (0|1), prepass_roughness]`.
    pub pass_flags: [f32; 4],
    /// `[probe_enabled (0|1), probe_intensity_override (-1 = global, >=0 = explicit), 0, 0]`.
    pub probe_params: [f32; 4],
    /// Column-major object-to-world matrix (`IDENTITY` for world-space tessellated buffers).
    pub model_matrix: [[f32; 4]; 4],
    /// Inverse-transpose upper 3×3 matrix padded to 4×4 for lit normal transformation.
    pub normal_matrix: [[f32; 4]; 4],
}

const _: () = assert!(core::mem::size_of::<LineDrawUniform>() == 224);

const IDENTITY_COLS: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

impl Default for LineDrawUniform {
    fn default() -> Self {
        Self {
            uv_transform: [1.0, 1.0, 0.0, 0.0],
            uv1_transform: [1.0, 1.0, 0.0, 0.0],
            render_params: [0.0, 1.0, 0.0, 1.0],
            mode_flags: [0.5, 0.0, 0.0, 0.0],
            pass_flags: [0.0, 0.0, 0.0, 0.0],
            probe_params: [1.0, -1.0, 0.0, 0.0],
            model_matrix: IDENTITY_COLS,
            normal_matrix: IDENTITY_COLS,
        }
    }
}

impl LineDrawUniform {
    /// Applies a GPU-side `model_matrix` and derives its sanitized inverse-transpose
    /// `normal_matrix` (falling back to identity for singular or non-finite matrices).
    #[must_use]
    pub fn with_transform(mut self, model_matrix: glam::Mat4) -> Self {
        if model_matrix == glam::Mat4::IDENTITY || !model_matrix.is_finite() {
            self.model_matrix = IDENTITY_COLS;
            self.normal_matrix = IDENTITY_COLS;
            return self;
        }
        let m3 = glam::Mat3::from_mat4(model_matrix);
        let det = m3.determinant();
        let n_cols = if det.is_finite() && det.abs() > 1e-10 {
            let inv_t = m3.inverse().transpose();
            [
                inv_t.x_axis.extend(0.0).to_array(),
                inv_t.y_axis.extend(0.0).to_array(),
                inv_t.z_axis.extend(0.0).to_array(),
                [0.0, 0.0, 0.0, 1.0],
            ]
        } else {
            IDENTITY_COLS
        };
        self.model_matrix = model_matrix.to_cols_array_2d();
        self.normal_matrix = n_cols;
        self
    }
    /// Sets the scalar roughness carried in `pass_flags.w` for Z-Prepass G-buffer parity.
    #[inline]
    #[must_use]
    pub fn with_prepass_roughness(mut self, roughness: f32) -> Self {
        self.pass_flags[3] = finite_or(roughness, 0.55).clamp(0.04, 1.0);
        self
    }

    /// Sets the resolved [`ae_plugin_api::LineReflectionProbeMode`] override (`-1.0` = global
    /// scene probe, `>= 0.0` = selected `Single(guid)` probe intensity). Ignored when `Off`.
    #[inline]
    #[must_use]
    pub fn with_probe_override(mut self, intensity_override: f32) -> Self {
        if self.probe_params[0] > 0.5 {
            self.probe_params[1] = if intensity_override.is_finite() && intensity_override >= 0.0 {
                intensity_override
            } else {
                -1.0
            };
        }
        self
    }

    /// Constructs a sanitized GPU uniform from `line`, frame `elapsed_time`, and whether an
    /// active ECS `PbrMaterial` is bound for lit shading.
    #[must_use]
    pub fn from_component(line: &LineRenderer, elapsed_time: f32, has_pbr_material: bool) -> Self {
        let time = finite_or(elapsed_time, 0.0);
        let scale_u = finite_or(line.texture_scale[0], 1.0);
        let scale_v = finite_or(line.texture_scale[1], 1.0);
        let scroll_u = finite_or(line.uv_scroll[0], 0.0);
        let scroll_v = finite_or(line.uv_scroll[1], 0.0);
        let uv1_scale_u = finite_or(line.uv1.texture_scale[0], 1.0);
        let uv1_scale_v = finite_or(line.uv1.texture_scale[1], 1.0);
        let uv1_scroll_u = finite_or(line.uv1.uv_scroll[0], 0.0);
        let uv1_scroll_v = finite_or(line.uv1.uv_scroll[1], 0.0);
        let softness = finite_or(line.edge_softness_px, 1.0).max(0.0);
        let emissive = finite_or(line.emissive_intensity, 1.0).max(0.0);
        let cutout = line.render_mode.cutout_threshold();
        let is_opaque_or_cutout = line.render_mode.writes_depth();
        // Opaque and Cutout write depth and never sample scene depth.
        let fade_dist = if is_opaque_or_cutout {
            0.0
        } else {
            finite_or(line.depth_fade_distance, 0.0).max(0.0)
        };

        let probe_enabled = !matches!(
            line.reflection_probe_mode,
            ae_plugin_api::LineReflectionProbeMode::Off
        );

        Self {
            uv_transform: [scale_u, scale_v, scroll_u, scroll_v],
            uv1_transform: [uv1_scale_u, uv1_scale_v, uv1_scroll_u, uv1_scroll_v],
            render_params: [time, softness, fade_dist, emissive],
            mode_flags: [
                cutout.unwrap_or(0.5),
                f32::from(u8::from(line.render_mode.is_premultiplied_mode())),
                f32::from(u8::from(line.texture_is_premultiplied)),
                f32::from(u8::from(line.receive_shadows)),
            ],
            pass_flags: [
                f32::from(u8::from(is_opaque_or_cutout)),
                f32::from(u8::from(cutout.is_some())),
                f32::from(u8::from(has_pbr_material)),
                0.0,
            ],
            probe_params: [f32::from(u8::from(probe_enabled)), -1.0, 0.0, 0.0],
            model_matrix: IDENTITY_COLS,
            normal_matrix: IDENTITY_COLS,
        }
    }
}

/// Active rendering pass category distinguishing color shading from shadow-map depth passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinePassKind {
    /// Main forward color pass (opaque/cutout or read-only-depth transparent).
    Color,
    /// Directional shadow cascade depth pass (`targets: &[]`).
    ShadowDepth,
}

/// Scene depth texture binding variant matching pass depth-write semantics and MSAA count.
///
/// Avoids depth copies on textures without `COPY_SRC` and prevents `DEPTH_STENCIL_ATTACHMENT`
/// + `TEXTURE_BINDING` conflicts on writable-depth `Opaque`/`Cutout` draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineDepthMode {
    /// No scene depth binding (`Opaque`, `Cutout`, and `ShadowDepth` passes).
    Disabled,
    /// Single-sample `texture_depth_2d` (`msaa_samples == 1` or resolved `1x` prepass depth).
    SingleSample,
    /// Multisampled `texture_depth_multisampled_2d` (`msaa_samples > 1` without `1x` resolve).
    Multisampled,
}

impl LineDepthMode {
    /// Selects the depth binding variant matching `msaa_samples` and prepass availability.
    #[inline]
    #[must_use]
    pub const fn from_msaa(msaa_samples: u32, has_resolved_1x_depth: bool) -> Self {
        if msaa_samples <= 1 || has_resolved_1x_depth {
            Self::SingleSample
        } else {
            Self::Multisampled
        }
    }
}

/// Hashable render-mode discriminant stripped of floating-point cutout threshold payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineRenderModeKey {
    /// Solid depth-writing mode with blending disabled.
    Opaque,
    /// Alpha-tested depth-writing mode discarding below `LineDrawUniform::mode_flags[0]`.
    Cutout,
    /// Premultiplied hardware blend (`One, OneMinusSrcAlpha`) fading emissive with vertex alpha.
    Alpha,
    /// Premultiplied hardware blend preserving pure additive glow when vertex alpha is `0`.
    Premultiplied,
    /// Additive hardware blend (`One, One`) fading emissive with vertex alpha.
    Additive,
}

impl LineRenderModeKey {
    /// Maps a component [`LineRenderMode`] onto its hashable pipeline discriminant.
    #[inline]
    #[must_use]
    pub const fn from_mode(mode: LineRenderMode) -> Self {
        match mode {
            LineRenderMode::Opaque => Self::Opaque,
            LineRenderMode::Cutout { .. } => Self::Cutout,
            LineRenderMode::Alpha => Self::Alpha,
            LineRenderMode::Premultiplied => Self::Premultiplied,
            LineRenderMode::Additive => Self::Additive,
        }
    }

    /// Returns `true` when this mode writes depth during the main opaque/cutout forward pass.
    #[inline]
    #[must_use]
    pub const fn writes_depth(self) -> bool {
        matches!(self, Self::Opaque | Self::Cutout)
    }

    /// Returns `true` when this mode executes in the sorted read-only-depth transparent pass.
    #[inline]
    #[must_use]
    pub const fn is_transparent(self) -> bool {
        !self.writes_depth()
    }
}

/// U/V sampler wrap policy preventing edge bleeding in `Stretch` mode while enabling `Tile` scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineSamplerMode {
    /// `ClampToEdge` on both U and V axes (used for `Stretch` with zero U scroll).
    ClampUV,
    /// `Repeat` on U and `ClampToEdge` on V (used for `Tile`, `DistributePerSegment`, or U scroll).
    RepeatUClampV,
}

impl LineSamplerMode {
    /// Chooses the sampler wrap mode honoring [`LineRenderer::requires_repeat_u_sampler`].
    #[inline]
    #[must_use]
    pub fn from_component(line: &LineRenderer) -> Self {
        if line.requires_repeat_u_sampler() {
            Self::RepeatUClampV
        } else {
            Self::ClampUV
        }
    }
}

/// Canonical cache key identifying a compiled [`wgpu::RenderPipeline`] variant for ribbons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LinePipelineKey {
    /// Color shading pass versus directional `ShadowDepth` pass.
    pub pass_kind: LinePassKind,
    /// Blend / depth-write classification.
    pub render_mode: LineRenderModeKey,
    /// `Unlit` (32 B stream 0 only) versus `Lit` (stream 0 + 16 B stream 1).
    pub lighting_mode: LineLightingMode,
    /// Single-sample or multisampled scene depth binding (`Color` pass only).
    pub depth_mode: LineDepthMode,
    /// Disables backface culling when `true` (used by `ShadowMode::TwoSided` and double-sided lines).
    pub two_sided: bool,
    /// Enables depth comparison against scene depth (`Color` pass only).
    pub depth_test: bool,
    /// MSAA sample count (`1` for `ShadowDepth`).
    pub msaa_samples: u32,
    /// Color attachment format (`PBR_DEPTH_FORMAT` normalized placeholder for `ShadowDepth`).
    pub scene_format: wgpu::TextureFormat,
    /// Quantized shadow bias (`1e-4` units, `0` for `Color` pass) preventing pipeline explosion.
    pub shadow_bias_steps: u32,
}

impl LinePipelineKey {
    /// Builds a normalized color-pass pipeline key from `line` and target configuration.
    #[must_use]
    pub const fn for_color(
        line: &LineRenderer,
        scene_format: wgpu::TextureFormat,
        msaa_samples: u32,
        has_resolved_1x_depth: bool,
    ) -> Self {
        let mode = LineRenderModeKey::from_mode(line.render_mode);
        let samples = if msaa_samples == 0 { 1 } else { msaa_samples };
        let depth_mode = if mode.writes_depth() {
            LineDepthMode::Disabled
        } else {
            LineDepthMode::from_msaa(samples, has_resolved_1x_depth)
        };
        Self {
            pass_kind: LinePassKind::Color,
            render_mode: mode,
            lighting_mode: line.lighting_mode,
            depth_mode,
            // Flat ribbons in color passes render two-sided so opposing views stay visible
            // and `fs_lit` flips shading normals via `@builtin(front_facing)`.
            two_sided: true,
            depth_test: line.depth_test,
            msaa_samples: samples,
            scene_format,
            shadow_bias_steps: 0,
        }
    }

    /// Builds a normalized `ShadowDepth` pipeline key when `line.shadow_mode` casts shadows.
    ///
    /// Non-`Cutout` modes normalize to [`LineRenderModeKey::Opaque`] and `shadow_bias` clamps
    /// to the saturation ceiling (`0.032`) so identical depth-only pipelines never duplicate.
    /// Returns `None` when `line.shadow_mode == LineShadowMode::Off`.
    #[must_use]
    pub fn for_shadow(line: &LineRenderer) -> Option<Self> {
        if !line.shadow_mode.casts_shadows() {
            return None;
        }
        let bias = finite_or(line.shadow_bias, 0.002).clamp(0.0, 0.032);
        let steps = (bias * 10_000.0).round() as u32;
        let mode = match LineRenderModeKey::from_mode(line.render_mode) {
            LineRenderModeKey::Cutout => LineRenderModeKey::Cutout,
            _ => LineRenderModeKey::Opaque,
        };
        Some(Self {
            pass_kind: LinePassKind::ShadowDepth,
            render_mode: mode,
            lighting_mode: LineLightingMode::Unlit,
            depth_mode: LineDepthMode::Disabled,
            two_sided: line.shadow_mode.is_two_sided_shadow(),
            depth_test: true,
            msaa_samples: 1,
            scene_format: PBR_DEPTH_FORMAT,
            shadow_bias_steps: steps,
        })
    }
}

/// Converts a sanitized shadow bias value (in world-bias scalar units) into a hardware
/// [`wgpu::DepthBiasState`] matching the engine's CSM depth range.
#[inline]
#[must_use]
pub fn line_shadow_depth_bias(shadow_bias_steps: u32) -> wgpu::DepthBiasState {
    let bias_f = (shadow_bias_steps as f32) / 10_000.0;
    let constant = (bias_f * 1_000.0).round().clamp(0.0, 32.0) as i32;
    let slope_scale = (bias_f * 1_000.0).clamp(0.0, 8.0);
    wgpu::DepthBiasState {
        constant,
        slope_scale,
        clamp: 0.0,
    }
}

/// Returns the hardware blend state matching `mode`.
///
/// Both `Alpha` and `Premultiplied` output premultiplied RGB from WGSL and therefore share
/// `PREMULTIPLIED_ALPHA_BLENDING` (`One, OneMinusSrcAlpha`) to eliminate dark halos.
#[inline]
#[must_use]
pub const fn line_blend_state(mode: LineRenderModeKey) -> Option<wgpu::BlendState> {
    match mode {
        LineRenderModeKey::Opaque | LineRenderModeKey::Cutout => None,
        LineRenderModeKey::Alpha | LineRenderModeKey::Premultiplied => {
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)
        }
        LineRenderModeKey::Additive => Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        }),
    }
}

/// Returns the depth/stencil state matching `key`.
///
/// Transparent color passes strictly disable depth writes so they execute cleanly inside
/// a `depth_read_only: true` render pass alongside direct scene-depth sampling.
#[inline]
#[must_use]
pub fn line_depth_stencil_state(key: LinePipelineKey) -> wgpu::DepthStencilState {
    match key.pass_kind {
        LinePassKind::ShadowDepth => wgpu::DepthStencilState {
            format: PBR_DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: wgpu::StencilState::default(),
            bias: line_shadow_depth_bias(key.shadow_bias_steps),
        },
        LinePassKind::Color => {
            let writes_depth = key.render_mode.writes_depth();
            let compare = if key.depth_test {
                wgpu::CompareFunction::LessEqual
            } else {
                wgpu::CompareFunction::Always
            };
            wgpu::DepthStencilState {
                format: PBR_DEPTH_FORMAT,
                depth_write_enabled: Some(writes_depth),
                depth_compare: Some(compare),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }
        }
    }
}

const LINE_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 4] = [
    wgpu::VertexAttribute {
        offset: 0,
        shader_location: 0,
        format: wgpu::VertexFormat::Float32x3,
    },
    wgpu::VertexAttribute {
        offset: 12,
        shader_location: 1,
        format: wgpu::VertexFormat::Float16x4,
    },
    wgpu::VertexAttribute {
        offset: 20,
        shader_location: 2,
        format: wgpu::VertexFormat::Float32x2,
    },
    wgpu::VertexAttribute {
        offset: 28,
        shader_location: 3,
        format: wgpu::VertexFormat::Float16x2,
    },
];

const LINE_LIGHTING_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 2] = [
    wgpu::VertexAttribute {
        offset: 0,
        shader_location: 4,
        format: wgpu::VertexFormat::Float16x4,
    },
    wgpu::VertexAttribute {
        offset: 8,
        shader_location: 5,
        format: wgpu::VertexFormat::Float16x4,
    },
];

/// Vertex buffer layout descriptor for stream `0` ([`LineVertex`], `32` bytes).
#[inline]
#[must_use]
pub const fn line_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: core::mem::size_of::<LineVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &LINE_VERTEX_ATTRIBUTES,
    }
}

const LINE_UV1_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 1] = [wgpu::VertexAttribute {
    offset: 0,
    shader_location: 6,
    format: wgpu::VertexFormat::Float32x2,
}];

/// Optional vertex buffer layout descriptor for stream `1` ([`LineLightingVertex`], `16` bytes),
/// bound strictly for [`LineLightingMode::Lit`] pipelines.
#[inline]
#[must_use]
pub const fn line_lighting_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: core::mem::size_of::<LineLightingVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &LINE_LIGHTING_VERTEX_ATTRIBUTES,
    }
}

/// Secondary UV1 vertex buffer layout descriptor (`8` bytes, `@location(6)`).
///
/// Bound at vertex slot `1` for `Unlit` color pipelines and slot `2` for `Lit` color pipelines.
#[inline]
#[must_use]
pub const fn line_uv1_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: core::mem::size_of::<LineUv1Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &LINE_UV1_VERTEX_ATTRIBUTES,
    }
}
