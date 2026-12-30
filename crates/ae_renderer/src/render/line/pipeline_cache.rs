// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cached WGPU render pipeline bank for built-in and `custom_shader` [`ae_plugin_api::LineRenderer`]
//! variants across `Color` (single/MSAA depth, Unlit/Lit, all 5 blend modes) and `ShadowDepth`.

use super::bindings::{LineBindGroupLayouts, LineSamplers};
use super::shader_source::{
    LINE_PREPASS_SHADER_SOURCE, LINE_SHADOW_SHADER_SOURCE, build_line_shader_source,
    line_color_entry_points, validate_custom_line_shader,
};
use super::uniforms::{
    LineDepthMode, LinePassKind, LinePipelineKey, LineRenderModeKey, line_blend_state,
    line_depth_stencil_state, line_lighting_vertex_layout, line_uv1_vertex_layout,
    line_vertex_layout,
};
use crate::asset::{AssetHandle, AssetStorage, ShaderAsset};
use ae_plugin_api::LineLightingMode;
use std::borrow::Cow;
use std::collections::HashMap;

/// External bind-group layouts borrowed from [`ae_pbr::SceneUniforms`] and [`ae_pbr::ShadowSystem`]
/// to construct compatible [`LinePipelineCache`] pipeline layouts.
pub struct LinePipelineLayouts<'a> {
    /// `@group(0)` camera and global PBR configuration layout.
    pub camera_bgl: &'a wgpu::BindGroupLayout,
    /// `@group(1)` light, IBL, GTAO, SSR, and reflection probe layout.
    pub light_bgl: &'a wgpu::BindGroupLayout,
    /// `@group(2)` cascaded shadow map sampling layout.
    pub shadow_bgl: &'a wgpu::BindGroupLayout,
    /// `@group(0)` directional cascade matrix layout for `ShadowDepth` passes.
    pub light_space_vs_bgl: &'a wgpu::BindGroupLayout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PipelineCacheKey {
    base: LinePipelineKey,
    custom_shader: Option<(AssetHandle, u64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CustomShaderValidationKey {
    handle: AssetHandle,
    source_hash: u64,
    lighting_mode: LineLightingMode,
    depth_mode: LineDepthMode,
}

/// Computes a deterministic 64-bit FNV-1a hash of custom WGSL source to detect hot-reloads.
fn hash_shader_source(source: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in source.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Persistent GPU cache compiling and retaining all [`LinePipelineKey`] render pipelines.
pub struct LinePipelineCache {
    /// Reusable `@group(3)` color (no-depth, 1x, MSAA) and `@group(1)` cutout shadow layouts.
    pub layouts: LineBindGroupLayouts,
    /// Dual wrap samplers (`ClampUV` and `RepeatUClampV`).
    pub samplers: LineSamplers,
    color_layout_no_depth: wgpu::PipelineLayout,
    color_layout_single: wgpu::PipelineLayout,
    color_layout_msaa: wgpu::PipelineLayout,
    shadow_opaque_layout: wgpu::PipelineLayout,
    shadow_cutout_layout: wgpu::PipelineLayout,
    prepass_opaque_layout: wgpu::PipelineLayout,
    prepass_cutout_layout: wgpu::PipelineLayout,
    builtin_no_depth_shader: wgpu::ShaderModule,
    builtin_single_shader: wgpu::ShaderModule,
    builtin_msaa_shader: wgpu::ShaderModule,
    builtin_shadow_shader: wgpu::ShaderModule,
    builtin_prepass_shader: wgpu::ShaderModule,
    prepass_pipelines: [Option<wgpu::RenderPipeline>; 8],
    pipelines: HashMap<PipelineCacheKey, wgpu::RenderPipeline>,
    /// Memoizes both accepted (`true`) and rejected (`false`) custom shaders to avoid re-running
    /// `naga` parsing/validation on subsequent frames.
    custom_shader_states: HashMap<CustomShaderValidationKey, bool>,
}

impl LinePipelineCache {
    /// Initializes bind-group layouts, dual samplers, pipeline layouts, and built-in shaders.
    #[must_use]
    pub fn new(device: &wgpu::Device, external: LinePipelineLayouts<'_>) -> Self {
        let layouts = LineBindGroupLayouts::new(device);
        let samplers = LineSamplers::new(device);

        let make_color_layout = |label: &str, depth_mode: LineDepthMode| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[
                    Some(external.camera_bgl),
                    Some(external.light_bgl),
                    Some(external.shadow_bgl),
                    Some(layouts.draw_layout(depth_mode)),
                ],
                immediate_size: 0,
            })
        };

        let color_layout_no_depth = make_color_layout(
            "Line Color Pipeline Layout (No Depth)",
            LineDepthMode::Disabled,
        );
        let color_layout_single = make_color_layout(
            "Line Color Pipeline Layout (1x)",
            LineDepthMode::SingleSample,
        );
        let color_layout_msaa = make_color_layout(
            "Line Color Pipeline Layout (MSAA)",
            LineDepthMode::Multisampled,
        );
        let shadow_opaque_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Line Shadow Opaque Pipeline Layout"),
            bind_group_layouts: &[
                Some(external.light_space_vs_bgl),
                Some(&layouts.shadow_uniform_bgl),
            ],
            immediate_size: 0,
        });
        let shadow_cutout_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Line Shadow Cutout Pipeline Layout"),
            bind_group_layouts: &[
                Some(external.light_space_vs_bgl),
                Some(&layouts.shadow_cutout_bgl),
            ],
            immediate_size: 0,
        });
        let prepass_opaque_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Line Prepass Opaque Pipeline Layout"),
                bind_group_layouts: &[Some(external.camera_bgl), Some(&layouts.shadow_uniform_bgl)],
                immediate_size: 0,
            });
        let prepass_cutout_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Line Prepass Cutout Pipeline Layout"),
                bind_group_layouts: &[Some(external.camera_bgl), Some(&layouts.shadow_cutout_bgl)],
                immediate_size: 0,
            });

        let builtin_no_depth_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Line Ribbon Shader (No Depth)"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(build_line_shader_source(
                LineDepthMode::Disabled,
            ))),
        });
        let builtin_single_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Line Ribbon Shader (Single Depth)"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(build_line_shader_source(
                LineDepthMode::SingleSample,
            ))),
        });
        let builtin_msaa_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Line Ribbon Shader (MSAA Depth)"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(build_line_shader_source(
                LineDepthMode::Multisampled,
            ))),
        });
        let builtin_shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Line Shadow Depth Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(LINE_SHADOW_SHADER_SOURCE)),
        });
        let builtin_prepass_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Line Z-Prepass Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(LINE_PREPASS_SHADER_SOURCE)),
        });

        Self {
            layouts,
            samplers,
            color_layout_no_depth,
            color_layout_single,
            color_layout_msaa,
            shadow_opaque_layout,
            shadow_cutout_layout,
            prepass_opaque_layout,
            prepass_cutout_layout,
            builtin_no_depth_shader,
            builtin_single_shader,
            builtin_msaa_shader,
            builtin_shadow_shader,
            builtin_prepass_shader,
            prepass_pipelines: [const { None }; 8],
            pipelines: HashMap::new(),
            custom_shader_states: HashMap::new(),
        }
    }

    /// Resolves and returns the compiled pipeline for `key` alongside its validated custom shader
    /// cache key (if a `custom_shader` asset passed validation).
    ///
    /// Invalid or missing custom shaders log an error once per `(handle, source_hash, lighting)`
    /// and fall back cleanly to the built-in ribbon shader.
    pub fn ensure_pipeline(
        &mut self,
        device: &wgpu::Device,
        key: LinePipelineKey,
        custom_shader: Option<AssetHandle>,
        shaders: &AssetStorage<ShaderAsset>,
    ) -> Option<(AssetHandle, u64)> {
        let custom_key = self.resolve_valid_custom_key(key, custom_shader, shaders);
        let cache_key = PipelineCacheKey {
            base: key,
            custom_shader: custom_key,
        };
        if !self.pipelines.contains_key(&cache_key) {
            let pipeline = self.compile_pipeline(device, key, custom_key, shaders);
            self.pipelines.insert(cache_key, pipeline);
        }
        custom_key
    }

    /// Resolves and returns the compiled pipeline for `key`, optionally binding a validated
    /// `custom_shader` residing in `shaders`.
    ///
    /// Invalid or missing custom shaders log an error once per `(handle, source_hash, lighting)`
    /// and fall back cleanly to the built-in ribbon shader.
    pub fn get_or_create(
        &mut self,
        device: &wgpu::Device,
        key: LinePipelineKey,
        custom_shader: Option<AssetHandle>,
        shaders: &AssetStorage<ShaderAsset>,
    ) -> &wgpu::RenderPipeline {
        let custom_key = self.ensure_pipeline(device, key, custom_shader, shaders);
        let cache_key = PipelineCacheKey {
            base: key,
            custom_shader: custom_key,
        };
        // Key was guaranteed inserted by `ensure_pipeline` immediately above.
        &self.pipelines[&cache_key]
    }

    /// Looks up a previously compiled pipeline matching `key` and optional validated
    /// `custom_key` returned by [`Self::ensure_pipeline`] without mutating or allocating.
    #[inline]
    #[must_use]
    pub fn get_for_draw(
        &self,
        key: LinePipelineKey,
        custom_key: Option<(AssetHandle, u64)>,
    ) -> Option<&wgpu::RenderPipeline> {
        self.pipelines.get(&PipelineCacheKey {
            base: key,
            custom_shader: custom_key,
        })
    }

    /// Looks up a previously compiled built-in pipeline without mutating or allocating.
    #[inline]
    #[must_use]
    pub fn get_builtin(&self, key: LinePipelineKey) -> Option<&wgpu::RenderPipeline> {
        self.get_for_draw(key, None)
    }

    /// Returns the total number of compiled pipeline variants currently resident in GPU cache.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.pipelines.len()
    }

    /// Returns `true` when no pipelines have been compiled yet.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pipelines.is_empty()
    }

    /// Evicts cached pipelines and validation memoization entries referencing `handle`
    /// (called on shader unload or hot-reload).
    pub fn evict_custom_shader(&mut self, handle: AssetHandle) {
        self.pipelines
            .retain(|k, _| k.custom_shader.is_none_or(|(h, _)| h != handle));
        self.custom_shader_states.retain(|k, _| k.handle != handle);
    }

    /// Prunes any cached custom-shader pipelines and validation entries whose [`AssetHandle`]
    /// is no longer resident in `shaders` (covers GC sweeps and direct removals automatically).
    pub fn prune_missing_custom_shaders(&mut self, shaders: &AssetStorage<ShaderAsset>) {
        if self.custom_shader_states.is_empty() {
            return;
        }
        self.pipelines.retain(|k, _| {
            k.custom_shader
                .is_none_or(|(h, _)| shaders.get(h).is_some())
        });
        self.custom_shader_states
            .retain(|k, _| shaders.get(k.handle).is_some());
    }

    /// Ensures the `1x` Depth + Normal/Roughness Z-Prepass pipeline matching
    /// `(is_cutout, is_lit, depth_test)` is compiled and cached.
    pub fn ensure_prepass_pipeline(
        &mut self,
        device: &wgpu::Device,
        is_cutout: bool,
        is_lit: bool,
        depth_test: bool,
    ) {
        let slot =
            (usize::from(is_cutout) << 2) | (usize::from(is_lit) << 1) | usize::from(depth_test);
        if self.prepass_pipelines[slot].is_some() {
            return;
        }
        let layout = if is_cutout {
            &self.prepass_cutout_layout
        } else {
            &self.prepass_opaque_layout
        };
        let vs_entry = match (is_cutout, is_lit) {
            (false, false) => "vs_line_prepass_unlit",
            (false, true) => "vs_line_prepass_lit",
            (true, false) => "vs_line_prepass_cutout_unlit",
            (true, true) => "vs_line_prepass_cutout_lit",
        };
        let fs_entry = match (is_cutout, is_lit) {
            (false, false) => "fs_line_prepass_opaque_unlit",
            (false, true) => "fs_line_prepass_opaque_lit",
            (true, false) => "fs_line_prepass_cutout_unlit",
            (true, true) => "fs_line_prepass_cutout_lit",
        };
        let unlit_buffers = [Some(line_vertex_layout())];
        let lit_buffers = [
            Some(line_vertex_layout()),
            Some(line_lighting_vertex_layout()),
        ];
        let cutout_unlit_buffers = [Some(line_vertex_layout()), Some(line_uv1_vertex_layout())];
        let cutout_lit_buffers = [
            Some(line_vertex_layout()),
            Some(line_lighting_vertex_layout()),
            Some(line_uv1_vertex_layout()),
        ];
        let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] = match (is_cutout, is_lit) {
            (false, false) => &unlit_buffers,
            (false, true) => &lit_buffers,
            (true, false) => &cutout_unlit_buffers,
            (true, true) => &cutout_lit_buffers,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Line Z-Prepass Pipeline"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &self.builtin_prepass_shader,
                entry_point: Some(vs_entry),
                buffers,
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.builtin_prepass_shader,
                entry_point: Some(fs_entry),
                targets: &[Some(wgpu::ColorTargetState {
                    format: ae_pbr::PREPASS_NORMAL_FORMAT,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: ae_pbr::PBR_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(if depth_test {
                    wgpu::CompareFunction::LessEqual
                } else {
                    wgpu::CompareFunction::Always
                }),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: 1,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });
        self.prepass_pipelines[slot] = Some(pipeline);
    }

    /// Looks up a previously compiled Z-Prepass pipeline matching `(is_cutout, is_lit, depth_test)`.
    #[inline]
    #[must_use]
    pub fn get_prepass_pipeline(
        &self,
        is_cutout: bool,
        is_lit: bool,
        depth_test: bool,
    ) -> Option<&wgpu::RenderPipeline> {
        let slot =
            (usize::from(is_cutout) << 2) | (usize::from(is_lit) << 1) | usize::from(depth_test);
        self.prepass_pipelines[slot].as_ref()
    }

    /// Returns the number of memoized custom shader validation records currently cached.
    #[cfg(test)]
    #[inline]
    #[must_use]
    pub fn custom_validation_cache_len(&self) -> usize {
        self.custom_shader_states.len()
    }

    fn resolve_valid_custom_key(
        &mut self,
        key: LinePipelineKey,
        custom_shader: Option<AssetHandle>,
        shaders: &AssetStorage<ShaderAsset>,
    ) -> Option<(AssetHandle, u64)> {
        if key.pass_kind != LinePassKind::Color {
            return None;
        }
        let handle = custom_shader?;
        let asset = shaders.get(handle)?;
        let src_hash = hash_shader_source(&asset.source_code);
        let state_key = CustomShaderValidationKey {
            handle,
            source_hash: src_hash,
            lighting_mode: key.lighting_mode,
            depth_mode: key.depth_mode,
        };
        if let Some(&is_valid) = self.custom_shader_states.get(&state_key) {
            return is_valid.then_some((handle, src_hash));
        }
        match validate_custom_line_shader(&asset.source_code, key.lighting_mode, key.depth_mode) {
            Ok(()) => {
                self.custom_shader_states.insert(state_key, true);
                Some((handle, src_hash))
            }
            Err(err) => {
                log::error!(
                    "[LineRenderer] Custom shader '{}' rejected, falling back to built-in: {}",
                    asset.name,
                    err
                );
                self.custom_shader_states.insert(state_key, false);
                None
            }
        }
    }

    fn compile_pipeline(
        &self,
        device: &wgpu::Device,
        key: LinePipelineKey,
        custom_key: Option<(AssetHandle, u64)>,
        shaders: &AssetStorage<ShaderAsset>,
    ) -> wgpu::RenderPipeline {
        match key.pass_kind {
            LinePassKind::ShadowDepth => self.compile_shadow_pipeline(device, key),
            LinePassKind::Color => {
                let shader = custom_key
                    .and_then(|(h, _)| shaders.get(h).map(|s| &s.module))
                    .unwrap_or(match key.depth_mode {
                        LineDepthMode::Disabled => &self.builtin_no_depth_shader,
                        LineDepthMode::SingleSample => &self.builtin_single_shader,
                        LineDepthMode::Multisampled => &self.builtin_msaa_shader,
                    });
                self.compile_color_pipeline(device, key, shader, custom_key.is_some())
            }
        }
    }

    fn compile_color_pipeline(
        &self,
        device: &wgpu::Device,
        key: LinePipelineKey,
        shader: &wgpu::ShaderModule,
        is_custom: bool,
    ) -> wgpu::RenderPipeline {
        let layout = match key.depth_mode {
            LineDepthMode::Disabled => &self.color_layout_no_depth,
            LineDepthMode::SingleSample => &self.color_layout_single,
            LineDepthMode::Multisampled => &self.color_layout_msaa,
        };
        let (vs_entry, fs_entry) = line_color_entry_points(key.lighting_mode);
        let unlit_buffers = [Some(line_vertex_layout()), Some(line_uv1_vertex_layout())];
        let lit_buffers = [
            Some(line_vertex_layout()),
            Some(line_lighting_vertex_layout()),
            Some(line_uv1_vertex_layout()),
        ];
        let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] = match key.lighting_mode {
            LineLightingMode::Unlit => &unlit_buffers,
            LineLightingMode::Lit => &lit_buffers,
        };
        let cull_mode = if key.two_sided {
            None
        } else {
            Some(wgpu::Face::Back)
        };
        let label = if is_custom {
            "Line Custom Color Pipeline"
        } else {
            "Line Built-in Color Pipeline"
        };

        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(vs_entry),
                buffers,
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fs_entry),
                targets: &[Some(wgpu::ColorTargetState {
                    format: key.scene_format,
                    blend: line_blend_state(key.render_mode),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode,
                ..Default::default()
            },
            depth_stencil: Some(line_depth_stencil_state(key)),
            multisample: wgpu::MultisampleState {
                count: key.msaa_samples.max(1),
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }

    fn compile_shadow_pipeline(
        &self,
        device: &wgpu::Device,
        key: LinePipelineKey,
    ) -> wgpu::RenderPipeline {
        let is_cutout = matches!(key.render_mode, LineRenderModeKey::Cutout);
        let cull_mode = if key.two_sided {
            None
        } else {
            Some(wgpu::Face::Back)
        };
        let (layout, vs_entry, fragment, label) = if is_cutout {
            (
                &self.shadow_cutout_layout,
                "vs_line_shadow_cutout",
                Some(wgpu::FragmentState {
                    module: &self.builtin_shadow_shader,
                    entry_point: Some("fs_line_shadow_cutout"),
                    targets: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                "Line Shadow Cutout Pipeline",
            )
        } else {
            (
                &self.shadow_opaque_layout,
                "vs_line_shadow",
                None,
                "Line Shadow Opaque Pipeline",
            )
        };

        let shadow_opaque_buffers = [Some(line_vertex_layout())];
        let shadow_cutout_buffers = [Some(line_vertex_layout()), Some(line_uv1_vertex_layout())];
        let shadow_buffers: &[Option<wgpu::VertexBufferLayout<'_>>] = if is_cutout {
            &shadow_cutout_buffers
        } else {
            &shadow_opaque_buffers
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &self.builtin_shadow_shader,
                entry_point: Some(vs_entry),
                buffers: shadow_buffers,
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode,
                ..Default::default()
            },
            depth_stencil: Some(line_depth_stencil_state(key)),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// Deterministic helper verifying two shader hashes differ whenever source bytes change.
#[cfg(test)]
pub(crate) fn test_hash_shader_source(source: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hash_shader_source(source).hash(&mut hasher);
    hasher.finish()
}
