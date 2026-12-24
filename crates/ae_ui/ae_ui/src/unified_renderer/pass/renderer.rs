// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Main GPU execution host for the unified per-canvas, pass-splitting UI renderer.
use ae_plugin_api::ExternalTextureId;
use ae_ui_core::{
    UiAccessibilitySettings, UiHdrConfig, UiQualityFallbackTable, UiQualityProfile, UiQualityTier,
};

use crate::unified_renderer::backdrop_blur::UiBackdropBlurHost;
use crate::unified_renderer::frame_snapshot::UiFrameSnapshot;
use crate::unified_renderer::glyph_cache::{
    UiGlyphAtlasCache, UiGlyphCacheConfig, UiGlyphCacheStats,
};
use crate::unified_renderer::gpu_helpers::{
    UniformTableTarget, upload_dynamic_slice, upload_uniform_table,
};
use crate::unified_renderer::gpu_profiler::{
    UiBudgetWarning, UiFrameBudgetTracker, UiGpuTimestampProfiler,
};
use crate::unified_renderer::layer_composite::{LayerCompositeHost, LayerCompositePrepareSpec};
use crate::unified_renderer::paint_effects::{PaintEffectsHost, PaintPrepareSpec};
use crate::unified_renderer::pass_plan::{
    PassSplitError, PassSplitValidator, UiPassPlan, UiPlanStep, UiRenderReport,
};
use crate::unified_renderer::pass_splitter::{PassPlanConfig, UiPlanScratch, build_pass_plan};
use crate::unified_renderer::pipeline::{
    StencilSurface, UiPassUniforms, UiPipelineVariant, UiShaderPipelines, align_up,
    create_gpu_buffer, create_stencil_surface, create_uniform_bind_group,
};
use crate::unified_renderer::retained_layer::{RetainedEvalSpec, RetainedLayerCache};
use crate::unified_renderer::shader_effect::ShaderEffectHost;
use crate::unified_renderer::slice_encoder::{
    BackdropCaptureArgs, SliceEncodeContext, SliceExecTarget, StepEncodeEnv, clear_target_only,
    encode_backdrop_capture_helper, encode_paint_batch_on_env, encode_shader_effect_on_env,
    encode_single_slice, resolve_step_target,
};
use crate::unified_renderer::texture_registry::{UiTextureFrameSnapshot, UiTextureRegistry};
const INITIAL_VERTEX_BYTES: u64 = 64 * 1024;
const INITIAL_INDEX_BYTES: u64 = 16 * 1024;
const INITIAL_UNIFORM_BYTES: u64 = 4096;

/// Target framebuffer attachments and projection scaling parameters for a UI render submission.
pub struct UiRenderTargetSpec<'a> {
    /// Color attachment view receiving UI output (screen target or offscreen golden buffer).
    pub color_view: &'a wgpu::TextureView,
    /// Optional underlying color texture (`COPY_SRC`) required when active blur panels snapshot the backdrop.
    pub color_texture: Option<&'a wgpu::Texture>,
    /// Texture format of `color_view`.
    pub color_format: wgpu::TextureFormat,
    /// Optional `Depth32Float` buffer enabling `WorldSpace` depth culling when present.
    pub depth_view: Option<&'a wgpu::TextureView>,
    /// Physical framebuffer extent `[width, height]` in pixels.
    pub target_size: [u32; 2],
    /// DPI scale factor mapping logical UI units to physical pixels.
    pub scale_factor: f32,
    /// Optional clear color for slice `0` (`None` preserves underlying 3D/2D scene pixels).
    pub clear_color: Option<wgpu::Color>,
    /// Runtime fidelity tier governing backdrop blur, shadows, and effect fallbacks.
    pub quality_tier: UiQualityTier,
    /// HDR paper-white nits and wide-gamut linear blending configuration.
    pub hdr: UiHdrConfig,
}

/// Persistent GPU resources and CPU plan scratch buffers driving unified in-game UI rendering.
pub struct UnifiedUiRenderer {
    pipelines: UiShaderPipelines,
    textures: UiTextureRegistry,
    bindless_pool: Option<crate::unified_renderer::bindless::UiBindlessTexturePool>,
    bindless_uniforms: Vec<UiPassUniforms>,
    bindless_batch_uniform_indices: Vec<u32>,
    pub(crate) glyph_cache: UiGlyphAtlasCache,
    backdrop_blur: UiBackdropBlurHost,
    layer_composite: LayerCompositeHost,
    retained_cache: RetainedLayerCache,
    paint_effects: PaintEffectsHost,
    shader_effect: ShaderEffectHost,
    quality_table: UiQualityFallbackTable,
    accessibility: UiAccessibilitySettings,
    budget_tracker: UiFrameBudgetTracker,
    preload_vram_bytes: u64,
    scratch: UiPlanScratch,
    plan: UiPassPlan,
    layer_cleared: Vec<bool>,
    skip_steps: Vec<bool>,
    stencil_surface: Option<StencilSurface>,
    stencil_extent: [u32; 2],
    vertex_buffer: wgpu::Buffer,
    vertex_capacity_bytes: u64,
    index_buffer: wgpu::Buffer,
    index_capacity_bytes: u64,
    uniform_buffer: wgpu::Buffer,
    uniform_capacity_bytes: u64,
    uniform_stride: u32,
    uniform_staging: Vec<u8>,
    uniform_bind_group: wgpu::BindGroup,
}

macro_rules! make_encode_env {
    ($self:ident, $target:ident, $main_cleared:ident) => {
        StepEncodeEnv {
            color_format: $target.color_format,
            target_size: $self.plan.target_size,
            main_view: $target.color_view,
            main_clear: $target.clear_color,
            depth_view: $target.depth_view,
            stencil_view: $self.stencil_surface.as_ref().map(|s| &s.view),
            layer_composite: &$self.layer_composite,
            retained_cache: &$self.retained_cache,
            textures: &$self.textures,
            paint_effects: &$self.paint_effects,
            shader_effect: &$self.shader_effect,
            layer_cleared: &mut $self.layer_cleared,
            main_cleared: $main_cleared,
        }
    };
}

impl UnifiedUiRenderer {
    /// Allocates shader pipelines, deterministic dual glyph atlases, texture slots, and buffers.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self::with_glyph_config(device, queue, UiGlyphCacheConfig::default())
    }

    /// Allocates unified renderer state with explicit glyph atlas and layout cache bounds.
    #[must_use]
    pub fn with_glyph_config(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        glyph_config: UiGlyphCacheConfig,
    ) -> Self {
        let mut pipelines = UiShaderPipelines::new(device);
        let bindless_pool =
            crate::unified_renderer::bindless::UiBindlessTexturePool::try_new(device);
        if let Some(pool) = bindless_pool.as_ref() {
            pipelines.enable_bindless(device, pool.layout());
        }
        let glyph_cache = UiGlyphAtlasCache::with_config(device, queue, glyph_config);
        let mut textures =
            UiTextureRegistry::new(device, queue, pipelines.texture_bind_group_layout().clone());
        textures.set_glyph_atlas_view(
            device,
            glyph_cache.texture_view(),
            glyph_cache.atlas_extent(),
        );
        textures.set_msdf_atlas_view(
            device,
            glyph_cache.msdf_texture_view(),
            glyph_cache.msdf_atlas_extent(),
        );

        let align = device.limits().min_uniform_buffer_offset_alignment.max(64);
        let uniform_size = std::mem::size_of::<UiPassUniforms>() as u32;
        let uniform_stride = align_up(uniform_size, align);

        let vertex_buffer = create_gpu_buffer(
            device,
            "ae_ui_unified_vertices",
            INITIAL_VERTEX_BYTES,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let index_buffer = create_gpu_buffer(
            device,
            "ae_ui_unified_indices",
            INITIAL_INDEX_BYTES,
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        );
        let uniform_buffer = create_gpu_buffer(
            device,
            "ae_ui_unified_uniforms",
            INITIAL_UNIFORM_BYTES,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let uniform_bind_group = create_uniform_bind_group(
            device,
            pipelines.uniform_bind_group_layout(),
            &uniform_buffer,
        );

        let backdrop_blur = UiBackdropBlurHost::new(device, pipelines.texture_bind_group_layout());
        let layer_composite =
            LayerCompositeHost::new(device, pipelines.texture_bind_group_layout());
        let retained_cache =
            RetainedLayerCache::new(device, pipelines.texture_bind_group_layout().clone());
        let paint_effects = PaintEffectsHost::new(device, pipelines.texture_bind_group_layout());
        let shader_effect = ShaderEffectHost::new(device, pipelines.texture_bind_group_layout());
        let budget_tracker = UiFrameBudgetTracker::new(device, queue);

        Self {
            pipelines,
            textures,
            bindless_pool,
            bindless_uniforms: Vec::new(),
            bindless_batch_uniform_indices: Vec::new(),
            glyph_cache,
            backdrop_blur,
            layer_composite,
            retained_cache,
            paint_effects,
            shader_effect,
            quality_table: UiQualityFallbackTable::default(),
            accessibility: UiAccessibilitySettings::DEFAULT,
            budget_tracker,
            preload_vram_bytes: 0,
            scratch: UiPlanScratch::default(),
            plan: UiPassPlan::default(),
            layer_cleared: Vec::with_capacity(8),
            skip_steps: Vec::with_capacity(16),
            stencil_surface: None,
            stencil_extent: [0, 0],
            vertex_buffer,
            vertex_capacity_bytes: INITIAL_VERTEX_BYTES,
            index_buffer,
            index_capacity_bytes: INITIAL_INDEX_BYTES,
            uniform_buffer,
            uniform_capacity_bytes: INITIAL_UNIFORM_BYTES,
            uniform_stride,
            uniform_staging: Vec::with_capacity(INITIAL_UNIFORM_BYTES as usize),
            uniform_bind_group,
        }
    }

    /// Registers or replaces an RGBA8 texture uploaded directly from raw pixels.
    ///
    /// Returns the assigned dense slot index (`>= 2`), or `None` if pixel length mismatches.
    pub fn register_rgba8_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        external_id: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Option<u32> {
        self.textures
            .register_rgba8_pixels(device, queue, external_id, width, height, rgba)
    }

    /// Returns whether this device activated the `TEXTURE_BINDING_ARRAY` bindless texture pool.
    #[must_use]
    pub const fn is_bindless_active(&self) -> bool {
        self.bindless_pool.is_some()
    }

    /// Borrows the underlying [`UiTextureRegistry`] for extent and atlas-region inspection.
    #[must_use]
    pub const fn textures(&self) -> &UiTextureRegistry {
        &self.textures
    }

    /// Registers or replaces an existing external GPU texture view under `external_id`.
    pub fn register_texture_view(
        &mut self,
        device: &wgpu::Device,
        external_id: u64,
        view: &wgpu::TextureView,
        extent: [u32; 2],
    ) -> u32 {
        self.textures
            .register_texture_view(device, external_id, view, extent)
    }

    /// Type-safe wrapper binding an external `3D` preview or video frame texture.
    pub fn register_external_surface(
        &mut self,
        device: &wgpu::Device,
        id: ExternalTextureId,
        view: &wgpu::TextureView,
        extent: [u32; 2],
    ) -> u32 {
        self.textures
            .register_external_surface(device, id, view, extent)
    }

    /// Registers static UI sprite atlas region UVs mapped to `atlas_sprite_id`.
    pub fn register_atlas_manifest(
        &mut self,
        atlas_sprite_id: u64,
        manifest: &ae_ui_core::UiAtlasManifest,
    ) -> usize {
        self.textures
            .register_atlas_manifest(atlas_sprite_id, manifest)
    }

    /// Binds a packed static atlas sprite alias so `UiImage::sprite_id` resolves directly onto
    /// `atlas_sprite_id` with its atlas region UVs.
    pub fn register_atlas_sprite_alias(
        &mut self,
        region_sprite_id: u64,
        atlas_sprite_id: u64,
        region: ae_ui_core::UiAtlasRegion,
    ) {
        self.textures
            .register_atlas_sprite_alias(region_sprite_id, atlas_sprite_id, region);
    }

    /// Looks up a previously registered static UI atlas sub-region by ID.
    #[must_use]
    pub fn resolve_atlas_region(
        &self,
        region_id: &str,
    ) -> Option<(u64, &ae_ui_core::UiAtlasRegion)> {
        self.textures.resolve_atlas_region(region_id)
    }

    /// Configures OpenType features, writing mode, fallback families, and inline widgets on the glyph cache.
    pub fn configure_typography(
        &mut self,
        features: ae_ui_core::UiOpenTypeFeatureSet,
        writing_mode: ae_ui_core::UiWritingMode,
        fallback_families: Vec<String>,
        inline_widgets: Vec<ae_ui_core::InlineWidgetSpan>,
    ) {
        self.glyph_cache.set_opentype_features(features);
        self.glyph_cache.set_writing_mode(writing_mode);
        self.glyph_cache.set_fallback_families(fallback_families);
        self.glyph_cache.set_inline_widgets(inline_widgets);
    }

    /// Unregisters an external render-target handle and recycles its dense GPU slot.
    pub fn unregister_external_surface(
        &mut self,
        device: &wgpu::Device,
        id: ExternalTextureId,
    ) -> bool {
        self.textures.unregister_external_surface(device, id)
    }

    /// Updates accessibility settings (`color_blind_mode`, `text_scale`, `high_contrast`, `reduce_motion`).
    pub fn set_accessibility(&mut self, settings: UiAccessibilitySettings) {
        self.accessibility = settings.sanitized();
    }

    /// Updates OpenType feature overrides (`liga`, `tnum`, `smcp`, etc.) on the glyph cache.
    pub fn set_opentype_features(&mut self, features: ae_ui_core::UiOpenTypeFeatureSet) {
        self.glyph_cache.set_opentype_features(features);
    }

    /// Updates the default variable-font weight axis (`100..=900`) on the glyph cache.
    pub fn set_default_weight(&mut self, weight: u16) {
        self.glyph_cache.set_default_weight(weight);
    }

    /// Updates the readability [`ae_ui_core::UiDyslexiaFontProfile`] on the text shaper cache.
    pub fn set_dyslexia_profile(&mut self, profile: ae_ui_core::UiDyslexiaFontProfile) {
        self.glyph_cache.set_dyslexia_profile(profile);
    }

    /// Starts async GPU timestamp staging readback immediately after `queue.submit`.
    pub fn notify_submitted(&mut self) {
        self.budget_tracker.profiler.begin_async_readback();
    }

    /// Returns active sanitized accessibility settings.
    #[must_use]
    pub const fn accessibility(&self) -> UiAccessibilitySettings {
        self.accessibility
    }

    /// Returns the number of cached offscreen `UiRetainedLayer` surfaces currently retained.
    #[must_use]
    pub fn retained_cache_count(&self) -> usize {
        self.retained_cache.cached_count()
    }

    /// Loads additional TrueType/OpenType font bytes into the embedded text shaper.
    pub fn load_font_bytes(&mut self, bytes: Vec<u8>) {
        self.glyph_cache.load_font_bytes(bytes);
    }

    /// Loads font bytes and binds the detected typeface family name to `font_id`.
    pub fn load_font_bytes_with_id(&mut self, font_id: u64, bytes: Vec<u8>) -> Option<String> {
        self.glyph_cache.load_font_bytes_with_id(font_id, bytes)
    }

    /// Captures an immutable snapshot of all registered texture slots for pass planning.
    #[must_use]
    pub fn texture_snapshot(&self) -> UiTextureFrameSnapshot {
        self.textures.snapshot()
    }

    /// Returns the most recently compiled and validated [`UiPassPlan`].
    #[must_use]
    pub const fn last_plan(&self) -> &UiPassPlan {
        &self.plan
    }

    /// Returns telemetry for bitmap/MSDF dynamic atlases and the shaped text layout cache.
    #[must_use]
    pub fn glyph_cache_stats(&self) -> UiGlyphCacheStats {
        self.glyph_cache.stats()
    }

    /// Overrides the four-tier fallback matrix used during UI quality evaluation.
    pub fn set_quality_fallback_table(&mut self, table: UiQualityFallbackTable) {
        self.quality_table = table;
    }

    /// Resolves active capability profile for `tier` from the configured fallback matrix.
    #[must_use]
    pub const fn quality_profile_for(&self, tier: UiQualityTier) -> UiQualityProfile {
        self.quality_table.profile_for(tier)
    }

    /// Compiles `snapshot`, validates pass splits and scissors, uploads GPU data, and records passes.
    pub fn prepare_and_render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        snapshot: &UiFrameSnapshot,
        target: UiRenderTargetSpec<'_>,
    ) -> Result<UiRenderReport, PassSplitError> {
        self.glyph_cache.begin_frame();
        self.pipelines
            .ensure_pipeline(device, target.color_format, false);
        if target.depth_view.is_some() {
            self.pipelines
                .ensure_pipeline(device, target.color_format, true);
        }

        let quality_profile = self.quality_table.profile_for(target.quality_tier);
        let tex_snapshot = self.textures.snapshot();
        build_pass_plan(
            snapshot,
            &tex_snapshot,
            Some(&mut self.glyph_cache),
            &mut self.scratch,
            PassPlanConfig {
                target_size: target.target_size,
                scale_factor: target.scale_factor,
                clear_first_pass: target.clear_color.is_some(),
                quality_profile,
                hdr: target.hdr.sanitized(),
                accessibility: self.accessibility,
            },
            &mut self.plan,
        );
        self.glyph_cache.flush_atlas_if_dirty(queue);
        self.prepare_sub_hosts(device, queue, &target, quality_profile);
        self.retained_cache.evaluate_and_prepare(
            device,
            RetainedEvalSpec {
                color_format: target.color_format,
                target_size: self.plan.target_size,
                plans: &self.plan.retained_layers,
                total_steps: self.plan.steps.len(),
            },
            &mut self.skip_steps,
            &mut self.plan.report,
        );
        PassSplitValidator::validate(&self.plan)?;
        self.upload_buffers(device, queue);
        self.layer_cleared.clear();
        self.layer_cleared
            .resize(self.plan.isolated_layer_count, false);
        let _ = device.poll(wgpu::PollType::Poll);
        self.budget_tracker.profiler.reset_frame();
        let ts_slot = self
            .budget_tracker
            .profiler
            .begin_pass(encoder, "ae_ui_frame");
        self.encode_render_passes(encoder, &target, quality_profile);
        if let Some(slot) = ts_slot {
            self.budget_tracker.profiler.end_pass(encoder, slot);
        }
        self.budget_tracker.profiler.resolve(encoder);
        let stats = self.glyph_cache.stats();
        let total_evictions = stats
            .bitmap_atlas
            .eviction_count
            .saturating_add(stats.msdf_atlas.eviction_count);
        let vram = crate::unified_renderer::gpu_profiler::estimate_renderer_vram_bytes(
            self.vertex_capacity_bytes,
            self.index_capacity_bytes,
            self.uniform_capacity_bytes,
            self.glyph_cache.atlas_extent(),
            self.glyph_cache.msdf_atlas_extent(),
        )
        .saturating_add(self.textures.estimated_vram_bytes())
        .saturating_add(self.preload_vram_bytes);
        self.budget_tracker.evaluate_frame(
            target.quality_tier,
            self.plan.report.batch_count as u32,
            total_evictions,
            vram,
        );
        Ok(self.plan.report)
    }

    /// Borrows the optional `wgpu::QuerySet` GPU timestamp profiler.
    #[must_use]
    pub const fn gpu_profiler(&self) -> &UiGpuTimestampProfiler {
        &self.budget_tracker.profiler
    }

    /// Returns budget warnings emitted during the most recent frame submission.
    #[must_use]
    pub fn last_budget_warnings(&self) -> &[UiBudgetWarning] {
        &self.budget_tracker.warnings
    }

    /// Records estimated VRAM bytes for active screen-preloaded UI assets not yet uploaded into
    /// [`UiTextureRegistry`], included in `screen_preload_vram_budget_bytes` enforcement.
    pub fn set_preload_vram_bytes(&mut self, bytes: u64) {
        self.preload_vram_bytes = bytes;
    }

    /// Returns estimated live GPU VRAM footprint in bytes for buffers, glyph atlases, owned
    /// registered UI textures, and reported screen preload assets.
    #[must_use]
    pub const fn last_vram_bytes(&self) -> u64 {
        self.budget_tracker.last_vram_bytes
    }

    fn prepare_sub_hosts(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &UiRenderTargetSpec<'_>,
        quality_profile: UiQualityProfile,
    ) {
        let any_stencil = self.plan.slices.iter().any(|s| s.uses_stencil)
            || self
                .plan
                .composite_jobs
                .iter()
                .any(|j| j.dst_stencil_ref.is_some())
            || self
                .plan
                .paint_draws
                .iter()
                .any(|d| d.dst_stencil_ref.is_some())
            || self
                .plan
                .shader_effect_jobs
                .iter()
                .any(|j| j.dst_stencil_ref.is_some());
        if any_stencil {
            self.ensure_stencil_pipelines_and_surface(device, target.color_format);
        }
        let (gamut_rows, hdr_params) = crate::unified_renderer::mask_stack::pack_hdr_uniforms(
            target.hdr.sanitized(),
            self.accessibility,
        );
        self.layer_composite.prepare(
            device,
            queue,
            LayerCompositePrepareSpec {
                color_format: target.color_format,
                target_size: self.plan.target_size,
                scale_factor: self.plan.scale_factor,
                layer_count: self.plan.isolated_layer_count,
                jobs: &self.plan.composite_jobs,
                gamut_rows,
                hdr_params,
            },
        );
        self.paint_effects.prepare(
            device,
            queue,
            PaintPrepareSpec {
                color_format: target.color_format,
                vertices: &self.plan.paint_vertices,
                indices: &self.plan.paint_indices,
                uniforms: &self.plan.paint_uniforms,
                draws: &self.plan.paint_draws,
            },
        );
        self.shader_effect.prepare(
            device,
            queue,
            crate::unified_renderer::shader_effect::ShaderEffectPrepareSpec {
                color_format: target.color_format,
                target_size: self.plan.target_size,
                scale_factor: self.plan.scale_factor,
                jobs: &self.plan.shader_effect_jobs,
                gamut_rows,
                hdr_params,
            },
        );
        self.plan.report.backdrop_kawase_passes =
            if target.color_texture.is_some() || self.plan.isolated_layer_count > 0 {
                self.backdrop_blur.prepare_captures(
                    device,
                    queue,
                    target.color_format,
                    target.target_size,
                    &self.plan.backdrop_captures,
                    quality_profile.backdrop_downsample_iterations,
                )
            } else {
                0
            };
    }

    fn ensure_stencil_pipelines_and_surface(
        &mut self,
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
    ) {
        self.pipelines
            .ensure_variant(device, color_format, UiPipelineVariant::OverlayStencilDraw);
        self.pipelines.ensure_variant(
            device,
            color_format,
            UiPipelineVariant::OverlayStencilDrawUnmasked,
        );
        self.pipelines
            .ensure_variant(device, color_format, UiPipelineVariant::OverlayStencilPush);
        self.pipelines
            .ensure_variant(device, color_format, UiPipelineVariant::OverlayStencilPop);

        let extent = self.plan.target_size;
        if self.stencil_surface.is_none() || self.stencil_extent != extent {
            self.stencil_surface = Some(create_stencil_surface(device, extent));
            self.stencil_extent = extent;
        }
    }

    fn upload_buffers(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        upload_dynamic_slice(
            device,
            queue,
            &mut self.vertex_buffer,
            &mut self.vertex_capacity_bytes,
            &self.plan.vertices,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            "ae_ui_unified_vertices",
        );
        upload_dynamic_slice(
            device,
            queue,
            &mut self.index_buffer,
            &mut self.index_capacity_bytes,
            &self.plan.indices,
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            "ae_ui_unified_indices",
        );
        let uniforms_to_upload = if let Some(pool) = self.bindless_pool.as_mut() {
            pool.sync_from_registry(device, &self.textures);
            crate::unified_renderer::bindless::expand_bindless_uniforms(
                &self.plan.batches,
                &self.plan.uniforms,
                &mut self.bindless_uniforms,
                &mut self.bindless_batch_uniform_indices,
            );
            &self.bindless_uniforms
        } else {
            self.bindless_batch_uniform_indices.clear();
            &self.plan.uniforms
        };
        upload_uniform_table(
            UniformTableTarget {
                device,
                queue,
                layout: self.pipelines.uniform_bind_group_layout(),
                buffer: &mut self.uniform_buffer,
                capacity_bytes: &mut self.uniform_capacity_bytes,
                bind_group: &mut self.uniform_bind_group,
                staging: &mut self.uniform_staging,
                stride: self.uniform_stride,
                buf_label: "ae_ui_unified_uniforms",
                bg_label: "ae_ui_pass_uniform_bg",
            },
            uniforms_to_upload,
        );
    }

    fn encode_render_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &UiRenderTargetSpec<'_>,
        quality_profile: UiQualityProfile,
    ) {
        if self.plan.steps.is_empty() {
            if let Some(clear) = target.clear_color {
                clear_target_only(
                    encoder,
                    target.color_view,
                    clear,
                    "ae_ui_unified_empty_clear",
                );
            }
            return;
        }
        let mut main_cleared = false;
        let mut stencil_cleared = false;
        for step_idx in 0..self.plan.steps.len() {
            if self.skip_steps.get(step_idx).copied().unwrap_or(false) {
                continue;
            }
            match self.plan.steps[step_idx] {
                UiPlanStep::DrawSlice(slice_idx) => self.encode_slice_step(
                    encoder,
                    target,
                    quality_profile,
                    slice_idx,
                    &mut main_cleared,
                    &mut stencil_cleared,
                ),
                UiPlanStep::CompositeLayer(job_idx) => self.encode_composite_step(
                    encoder,
                    target,
                    quality_profile,
                    job_idx,
                    &mut main_cleared,
                ),
                UiPlanStep::PaintBatch { start, end } => {
                    let (mut env, draws, _) = self.make_step_env(target, &mut main_cleared);
                    encode_paint_batch_on_env(encoder, &draws[start..end], &mut env);
                }
                UiPlanStep::ShaderEffect(job_idx) => {
                    let (mut env, _, jobs) = self.make_step_env(target, &mut main_cleared);
                    encode_shader_effect_on_env(encoder, job_idx, &jobs[job_idx], &mut env);
                }
            }
        }
    }

    fn encode_slice_step(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &UiRenderTargetSpec<'_>,
        quality_profile: UiQualityProfile,
        slice_idx: usize,
        main_cleared: &mut bool,
        stencil_cleared: &mut bool,
    ) {
        let slice = self.plan.slices[slice_idx].clone();
        if let Some(cap_id) = slice.trigger_backdrop_capture
            && quality_profile.backdrop_blur_enabled
        {
            let args = BackdropCaptureArgs {
                color_texture: target.color_texture,
                color_format: target.color_format,
                layer_id: slice.target_layer_id,
                cap_id,
                downsample_iters: quality_profile.backdrop_downsample_iterations,
            };
            encode_backdrop_capture_helper(
                encoder,
                &self.backdrop_blur,
                &self.layer_composite,
                args,
            );
        }
        let Some((dst_view, dst_clear)) = resolve_step_target(
            slice.target_layer_id,
            &self.layer_composite,
            &self.retained_cache,
            &mut self.layer_cleared,
            target.color_view,
            target.clear_color,
            main_cleared,
        ) else {
            return;
        };
        let color_load = dst_clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear);
        let clear_stencil = if slice.uses_stencil && !*stencil_cleared {
            *stencil_cleared = true;
            true
        } else {
            false
        };
        let slice_ctx = SliceEncodeContext {
            pipelines: &self.pipelines,
            textures: &self.textures,
            backdrop_blur: &self.backdrop_blur,
            stencil_surface: self.stencil_surface.as_ref(),
            vertex_buffer: &self.vertex_buffer,
            index_buffer: &self.index_buffer,
            uniform_bind_group: &self.uniform_bind_group,
            uniform_stride: self.uniform_stride,
            bindless_bg: self.bindless_pool.as_ref().and_then(|p| p.bind_group()),
            bindless_uniform_indices: &self.bindless_batch_uniform_indices,
            plan: &self.plan,
        };
        encode_single_slice(
            encoder,
            &slice_ctx,
            SliceExecTarget {
                dst_view,
                color_load,
                color_format: target.color_format,
                depth_view: target.depth_view,
                clear_stencil,
                full_extent: self.plan.target_size,
            },
            &slice,
        );
    }

    fn encode_composite_step(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &UiRenderTargetSpec<'_>,
        quality_profile: UiQualityProfile,
        job_idx: usize,
        main_cleared: &mut bool,
    ) {
        let job = self.plan.composite_jobs[job_idx];
        let mut env = make_encode_env!(self, target, main_cleared);
        crate::unified_renderer::slice_encoder::encode_composite_step_on_env(
            encoder,
            &self.backdrop_blur,
            target.color_texture,
            quality_profile.backdrop_downsample_iterations,
            job_idx,
            &job,
            &mut env,
        );
    }

    fn make_step_env<'a>(
        &'a mut self,
        target: &'a UiRenderTargetSpec<'a>,
        main_cleared: &'a mut bool,
    ) -> (
        StepEncodeEnv<'a>,
        &'a [crate::unified_renderer::paint_effects::UiPaintDraw],
        &'a [crate::unified_renderer::shader_effect::UiShaderEffectJob],
    ) {
        (
            make_encode_env!(self, target, main_cleared),
            &self.plan.paint_draws,
            &self.plan.shader_effect_jobs,
        )
    }
}
