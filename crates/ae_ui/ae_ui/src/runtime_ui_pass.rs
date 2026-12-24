// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared production runtime host connecting ECS [`UiCanvas`] trees (`UiLayoutSolver` +
//! `build_resolved_draw_stream`) directly to [`UnifiedUiRenderer::prepare_and_render`],
//! `AccessKit` incremental updates, Live Regions/TTS, and Switch-Access scanning across
//! standalone `ae_runtime` and editor Play viewport (`ae_editor_app`).

use crate::accesskit_bridge::{AccessKitSyncSpec, UiAccessKitBridge};
use crate::live_debugger::UiDebuggerState;
use crate::runtime_ui_debug::{
    EditModeDiagEnv, collect_sorted_canvases, emit_stream_with_profile, resolve_canvas_dir,
    run_edit_mode_diagnostics_pass, sanitize_dpi_scale, solve_canvas_with_profile,
    swap_debugger_state, sync_budget_warning_strings,
};
use crate::runtime_ui_input::RuntimeUiInputState;
use crate::unified_renderer::{
    CosmicTextMeasurer, PassSplitError, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderReport,
    UiRenderTargetSpec, UnifiedUiRenderer,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{AssetGuid, UiCanvas, UiParticleEmitter};
use ae_ui_core::{
    CpuAlphaHitMaskRegistry, SafeAreaInsets, SolvedCanvasLayout, UiAccessibilitySettings,
    UiDirtyTracker, UiDyslexiaFontProfile, UiFrameStats, UiHdrConfig, UiLayoutSolveContext,
    UiLayoutSolver, UiLiveRegionPoliteness, UiLiveRegionQueue, UiParticlePool, UiPlayerViewport,
    UiQualityFallbackTable, UiQualityTier, UiSplitScreenLayout, UiSwitchScanMode, UiSwitchScanner,
    UiTtsBackend, UiWidgetCostPhase, UiWidgetRegistry,
};
use ae_ui_flow::{UiAdvancedHitOutcome, UiInputDeviceId, UiLayerStack, UiPlayerInputRouter};
use ae_ui_reactive::{
    BindingDiagnostic, UiDrawStreamContext, UiStyleEngine, build_resolved_draw_stream,
};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Instant;

/// Returns the shared process-wide [`UiWidgetRegistry`] populated with all built-in widgets.
pub fn default_ui_widget_registry() -> &'static UiWidgetRegistry {
    static REGISTRY: OnceLock<UiWidgetRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut reg = UiWidgetRegistry::new();
        ae_ui_widgets::register_atomic_widgets(&mut reg);
        reg
    })
}

/// Maps basic render quality flags into a deterministic [`UiQualityTier`].
#[must_use]
pub const fn ui_quality_tier_from_render_flags(
    msaa_samples: u32,
    shadow_enabled: bool,
    bloom_enabled: bool,
) -> UiQualityTier {
    if msaa_samples >= 4 && shadow_enabled {
        UiQualityTier::Ultra
    } else if shadow_enabled && bloom_enabled {
        UiQualityTier::High
    } else if shadow_enabled {
        UiQualityTier::Medium
    } else {
        UiQualityTier::Low
    }
}

/// Returns a [`UiHdrConfig`] matching the swapchain or viewport texture format.
#[must_use]
pub const fn ui_hdr_for_format(format: wgpu::TextureFormat) -> UiHdrConfig {
    match format {
        wgpu::TextureFormat::Rgba16Float => UiHdrConfig {
            color_space: ae_ui_core::UiColorSpace::HdrScrgb,
            ..UiHdrConfig::SDR_IDENTITY
        },
        _ => UiHdrConfig::SDR_IDENTITY,
    }
}

/// Returns `true` when `world` contains at least one [`UiCanvas`] root entity owned by the
/// unified GPU UI pipeline (preventing duplicate rendering via legacy `iris_builder`).
#[must_use]
pub fn world_has_ui_canvas(world: &World) -> bool {
    world.query::<&UiCanvas>().iter().next().is_some()
}

/// Target attachment and coordinate scaling descriptor for [`UnifiedRuntimeUiPass::render_world`].
pub struct RuntimeUiRenderTarget<'a> {
    /// Destination color view receiving UI overlay output (`LoadOp::Load` preserves scene pixels).
    pub color_view: &'a wgpu::TextureView,
    /// Optional underlying `COPY_SRC` texture enabling `BackdropBlur` capture passes.
    pub color_texture: Option<&'a wgpu::Texture>,
    /// Texture format matching `color_view`.
    pub color_format: wgpu::TextureFormat,
    /// Optional single-sample `Depth32Float` attachment enabling `WorldSpace` depth testing.
    pub depth_view: Option<&'a wgpu::TextureView>,
    /// Physical framebuffer size `[width, height]` in pixels.
    pub target_size: [u32; 2],
    /// Active viewport logical extent `[width, height]` inside `target_size`.
    pub logical_size: [f32; 2],
    /// DPI scale factor mapping logical UI units to physical pixels.
    pub scale_factor: f32,
    /// Active fidelity tier governing blur, shadows, and effect fallbacks.
    pub quality_tier: UiQualityTier,
    /// Color-space and paper-white HDR output configuration.
    pub hdr: UiHdrConfig,
}

/// Persistent host uniting layout solving, UI particle stepping, draw-stream building,
/// [`UnifiedUiRenderer`], incremental `AccessKit` projection, Live Regions/TTS, and
/// Switch-Access focus scanning.
pub struct UnifiedRuntimeUiPass {
    renderer: UnifiedUiRenderer,
    layout_solver: UiLayoutSolver,
    text_measurer: CosmicTextMeasurer,
    quality_table: UiQualityFallbackTable,
    widget_registry: UiWidgetRegistry,
    accesskit_bridge: UiAccessKitBridge,
    live_regions: UiLiveRegionQueue,
    live_region_nodes: BTreeMap<Entity, UiLiveRegionPoliteness>,
    switch_scanner: UiSwitchScanner,
    switch_access_enabled: bool,
    accessibility: UiAccessibilitySettings,
    dyslexia_profile: UiDyslexiaFontProfile,
    focused_entity: Option<Entity>,
    last_a11y_update: Option<accesskit::TreeUpdate>,
    input_state: RuntimeUiInputState,
    snapshot: UiFrameSnapshot,
    canvas_order: Vec<(i32, u64, Entity, UiCanvas)>,
    particle_pools: BTreeMap<Entity, UiParticlePool>,
    last_step_instant: Option<Instant>,
    last_report: Option<UiRenderReport>,
    dirty_tracker: UiDirtyTracker,
    debugger: UiDebuggerState,
    debugger_capture_enabled: bool,
    frame_stats: UiFrameStats,
    text_animators: BTreeMap<Entity, ae_ui_reactive::UiTextAnimator>,
    text_anim_elapsed_sec: f32,
}

impl UnifiedRuntimeUiPass {
    /// Allocates persistent GPU pipelines, glyph atlases, and reusable layout/a11y state.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let mut widget_registry = UiWidgetRegistry::new();
        ae_ui_widgets::register_atomic_widgets(&mut widget_registry);
        Self {
            renderer: UnifiedUiRenderer::new(device, queue),
            layout_solver: UiLayoutSolver::new(),
            text_measurer: CosmicTextMeasurer::new(),
            quality_table: UiQualityFallbackTable::default(),
            widget_registry,
            accesskit_bridge: UiAccessKitBridge::new(),
            live_regions: UiLiveRegionQueue::new(),
            live_region_nodes: BTreeMap::new(),
            switch_scanner: UiSwitchScanner::new(UiSwitchScanMode::default()),
            switch_access_enabled: false,
            accessibility: UiAccessibilitySettings::DEFAULT,
            dyslexia_profile: UiDyslexiaFontProfile::default(),
            focused_entity: None,
            last_a11y_update: None,
            input_state: RuntimeUiInputState::new(),
            snapshot: UiFrameSnapshot::new(),
            canvas_order: Vec::new(),
            particle_pools: BTreeMap::new(),
            last_step_instant: None,
            last_report: None,
            dirty_tracker: UiDirtyTracker::new(),
            debugger: UiDebuggerState::new(),
            debugger_capture_enabled: false,
            frame_stats: UiFrameStats::default(),
            text_animators: BTreeMap::new(),
            text_anim_elapsed_sec: 0.0,
        }
    }

    /// Synchronizes live per-entity [`ae_ui_reactive::UiTextAnimator`] stacks and clock from
    /// `UiRuntimeState::motion_fx` so `build_resolved_draw_stream` evaluates `Typewriter`/`Wave`/`Shake`.
    pub fn sync_text_animators(
        &mut self,
        animators: &BTreeMap<Entity, ae_ui_reactive::UiTextAnimator>,
        elapsed_sec: f32,
    ) {
        self.text_anim_elapsed_sec = if elapsed_sec.is_finite() {
            elapsed_sec.max(0.0)
        } else {
            0.0
        };
        if self.text_animators != *animators {
            self.text_animators = animators.clone();
        }
    }

    /// Borrows the per-frame [`UiFrameStats`] telemetry updated during [`Self::render_world_with_dt`].
    #[must_use]
    pub const fn frame_stats(&self) -> &UiFrameStats {
        &self.frame_stats
    }

    /// Synchronizes the authoritative runtime [`UiLayerStack`] into hit-testing and modal
    /// focus-trap gating so `UiRuntimeState::layers` and `RuntimeUiInputState` stay unified.
    pub fn sync_layer_stack(&mut self, stack: &UiLayerStack) {
        self.input_state.sync_layer_stack(stack);
    }

    /// Projects ECS [`ae_plugin_api::UiWorldAnchor`] components through `view_proj_col_major`
    /// onto `viewport_rect`, updating element positions and behind-camera visibility.
    ///
    /// Returns the number of anchored entities updated.
    pub fn sync_world_anchors(
        world: &mut World,
        view_proj_col_major: [f32; 16],
        viewport_rect: ae_plugin_api::UiRect,
    ) -> usize {
        crate::runtime_ui_anchors::sync_world_anchors(world, view_proj_col_major, viewport_rect)
    }

    /// Returns the currently focused runtime UI entity, if any.
    #[must_use]
    pub const fn focused_entity(&self) -> Option<Entity> {
        self.focused_entity
    }

    /// Borrows the registered [`UiWidgetRegistry`] populated with all built-in widgets.
    #[must_use]
    pub const fn widget_registry(&self) -> &UiWidgetRegistry {
        &self.widget_registry
    }

    /// Enables or disables per-frame debugger telemetry capture (dirty, CPU phases, hit probes).
    pub fn set_debugger_capture_enabled(&mut self, enabled: bool) {
        self.debugger_capture_enabled = enabled;
        self.debugger.enabled = enabled;
    }

    /// Borrows the live runtime [`UiDebuggerState`] snapshot.
    #[must_use]
    pub const fn debugger(&self) -> &UiDebuggerState {
        &self.debugger
    }

    /// Streams stylesheet cascade provenance and reactive binding diagnostics from the host's
    /// authoritative [`UiStyleEngine`] and [`UiBindingEngine`](ae_ui_reactive::UiBindingEngine).
    pub fn sync_runtime_diagnostics(
        &mut self,
        world: &World,
        style_engine: &UiStyleEngine,
        binding_diagnostics: &[BindingDiagnostic],
    ) {
        if !self.debugger_capture_enabled {
            return;
        }
        let mut all_entities = Vec::new();
        for &(_, _, canvas_ent, _) in &self.canvas_order {
            if let Some(layout) = self.input_state.layout_for(canvas_ent) {
                all_entities.extend_from_slice(layout.ordered_entities());
            }
        }
        let _ = world;
        self.debugger
            .record_style_traces(style_engine, &all_entities);
        self.debugger
            .set_binding_diagnostics(binding_diagnostics.to_vec());
    }

    /// Swaps captured telemetry into an editor panel's [`UiDebuggerState`] without cloning
    /// trace maps or buffers, preserving panel-owned user toggle flags (`enabled`,
    /// `show_hit_test_overlay`).
    pub fn sync_debugger_into(&mut self, dst: &mut UiDebuggerState) {
        swap_debugger_state(&mut self.debugger, dst, self.frame_stats);
    }

    /// Runs CPU-only layout, draw-stream, dirty-reason, and per-widget profiling for Edit mode
    /// when no Play-mode GPU target pass runs.
    pub fn capture_edit_mode_diagnostics(
        &mut self,
        world: &World,
        logical_size: [f32; 2],
        scale_factor: f32,
        style_engine: &UiStyleEngine,
        binding_diagnostics: &[BindingDiagnostic],
    ) {
        if !self.debugger_capture_enabled {
            return;
        }
        run_edit_mode_diagnostics_pass(
            EditModeDiagEnv {
                layout_solver: &mut self.layout_solver,
                text_measurer: &self.text_measurer,
                input_state: &mut self.input_state,
                canvas_order: &mut self.canvas_order,
                dirty_tracker: &self.dirty_tracker,
                debugger: &mut self.debugger,
                frame_stats: &mut self.frame_stats,
                warnings: self.renderer.last_budget_warnings(),
            },
            world,
            logical_size,
            scale_factor,
            style_engine,
            binding_diagnostics,
        );
    }

    /// Mutably borrows the runtime dirty-invalidation tracker used by live debugger snapshots.
    pub fn dirty_tracker_mut(&mut self) -> &mut UiDirtyTracker {
        &mut self.dirty_tracker
    }

    /// Borrows the underlying [`UnifiedUiRenderer`] for texture registration or diagnostics.
    #[must_use]
    pub fn renderer_mut(&mut self) -> &mut UnifiedUiRenderer {
        &mut self.renderer
    }

    /// Borrows the underlying [`UnifiedUiRenderer`] for read-only profiler/budget inspection.
    #[must_use]
    pub const fn renderer(&self) -> &UnifiedUiRenderer {
        &self.renderer
    }

    /// Returns the most recent [`UiRenderReport`] emitted by a non-empty frame submission.
    #[must_use]
    pub const fn last_report(&self) -> Option<&UiRenderReport> {
        self.last_report.as_ref()
    }

    /// Takes the latest incremental `AccessKit` [`TreeUpdate`] emitted by [`Self::render_world`].
    pub fn take_last_a11y_update(&mut self) -> Option<accesskit::TreeUpdate> {
        self.last_a11y_update.take()
    }

    /// Mutably borrows the Live Region announcement queue.
    pub fn live_regions_mut(&mut self) -> &mut UiLiveRegionQueue {
        &mut self.live_regions
    }

    /// Registers or removes an entity's Live Region politeness override for `AccessKit`.
    pub fn set_entity_live_region(
        &mut self,
        entity: Entity,
        politeness: Option<UiLiveRegionPoliteness>,
    ) {
        if let Some(level) = politeness {
            self.live_region_nodes.insert(entity, level);
        } else {
            self.live_region_nodes.remove(&entity);
        }
    }

    /// Flushes queued Live Region announcements to the host-injected [`UiTtsBackend`].
    pub fn flush_live_regions_to_tts(&mut self, backend: &mut dyn UiTtsBackend) -> usize {
        self.live_regions.flush_to_tts(backend)
    }

    /// Enables or disables Switch-Access target scanning over rendered UI entities.
    pub fn set_switch_access_enabled(&mut self, enabled: bool) {
        self.switch_access_enabled = enabled;
    }

    /// Mutably borrows the Switch-Access scanner for manual stepping or mode changes.
    pub fn switch_scanner_mut(&mut self) -> &mut UiSwitchScanner {
        &mut self.switch_scanner
    }

    /// Sets the active focused UI entity reflected in `AccessKit` tree updates.
    pub fn set_focused_entity(&mut self, entity: Option<Entity>) {
        self.focused_entity = entity;
    }

    /// Applies global accessibility settings onto both `AccessKit` sync and GPU rendering.
    pub fn set_accessibility(&mut self, settings: UiAccessibilitySettings) {
        self.accessibility = settings.sanitized();
        self.renderer.set_accessibility(self.accessibility);
    }

    /// Updates the dyslexia-friendly font profile applied to layout measurement and `cosmic-text` shaping.
    pub fn set_dyslexia_profile(&mut self, profile: UiDyslexiaFontProfile) {
        self.dyslexia_profile = profile.sanitized();
        self.text_measurer
            .set_dyslexia_profile(self.dyslexia_profile);
        self.renderer.set_dyslexia_profile(self.dyslexia_profile);
    }

    /// Reports active screen-preloaded UI asset bytes toward `screen_preload_vram_budget_bytes`.
    pub fn set_preload_vram_bytes(&mut self, bytes: u64) {
        self.renderer.set_preload_vram_bytes(bytes);
    }

    /// Triggers async GPU timestamp readback immediately after `queue.submit`.
    pub fn notify_submitted(&mut self) {
        self.renderer.notify_submitted();
    }

    /// Clears any active pressed entity without firing a click (used on cancelled touch sequences).
    pub fn cancel_active_press(&mut self) {
        self.input_state.cancel_active_press();
    }

    /// Records sanitized stylus/pen pressure telemetry onto the runtime UI input state.
    pub fn record_stylus(&mut self, state: ae_ui_core::StylusInputState) {
        self.input_state.record_stylus(state);
    }

    /// Returns the latest custom cursor descriptor requested by the active runtime UI.
    #[must_use]
    pub const fn active_cursor(&self) -> &ae_ui_core::UiCustomCursorSpec {
        self.input_state.active_cursor()
    }

    /// Sets the active custom UI cursor descriptor for platform window forwarding.
    pub fn set_custom_cursor(&mut self, spec: ae_ui_core::UiCustomCursorSpec) {
        self.input_state.set_custom_cursor(spec);
    }

    /// Mutably borrows the conflict-checked [`ae_ui_core::UiShortcutManager`].
    pub fn shortcuts_mut(&mut self) -> &mut ae_ui_core::UiShortcutManager {
        self.input_state.shortcuts_mut()
    }

    /// Dispatches a keyboard chord through the runtime [`ae_ui_core::UiShortcutManager`].
    #[must_use]
    pub fn dispatch_shortcut_chord(
        &self,
        active_context: u32,
        modifiers: ae_ui_core::UiShortcutModifiers,
        key_code: u32,
    ) -> Option<u32> {
        self.input_state
            .dispatch_shortcut_chord(active_context, modifiers, key_code)
    }

    /// Returns the currently configured [`UiDyslexiaFontProfile`].
    #[must_use]
    pub const fn dyslexia_profile(&self) -> UiDyslexiaFontProfile {
        self.dyslexia_profile
    }

    /// Configures split-screen partitioning for per-player `UiCanvas` viewports and pointer routing.
    pub fn set_split_layout(&mut self, layout: UiSplitScreenLayout) {
        self.input_state.set_split_layout(layout);
    }

    /// Sets outer display [`SafeAreaInsets`] clipped along outer split-screen viewport seams.
    pub fn set_safe_area(&mut self, safe_area: SafeAreaInsets) {
        self.input_state.set_safe_area(safe_area);
    }

    /// Returns the most recently computed per-player [`UiPlayerViewport`] slice.
    #[must_use]
    pub fn last_viewports(&self) -> &[UiPlayerViewport] {
        self.input_state.last_viewports()
    }

    /// Mutably borrows the split-screen device ownership router ([`UiPlayerInputRouter`]).
    pub fn player_router_mut(&mut self) -> &mut UiPlayerInputRouter {
        self.input_state.player_router_mut()
    }

    /// Mutably borrows the modal/menu blocking [`UiLayerStack`].
    pub fn layer_stack_mut(&mut self) -> &mut UiLayerStack {
        self.input_state.layer_stack_mut()
    }

    /// Mutably borrows the CPU 1-bit [`CpuAlphaHitMaskRegistry`] loaded from VFS `.hitmask` blobs.
    pub fn alpha_masks_mut(&mut self) -> &mut CpuAlphaHitMaskRegistry {
        self.input_state.alpha_masks_mut()
    }

    /// Associates a runtime `UiImage::sprite_id` with its texture [`AssetGuid`] for alpha hit-testing.
    pub fn register_sprite_asset_guid(&mut self, sprite_id: u64, asset_guid: AssetGuid) {
        self.input_state
            .register_sprite_asset_guid(sprite_id, asset_guid);
    }

    /// Returns `true` and records `(sprite_id, revision)` when the GPU bind group for `sprite_id`
    /// must be created or refreshed (preventing redundant per-frame `BindGroup` allocation).
    pub fn mark_texture_revision_if_changed(&mut self, sprite_id: u64, revision: u64) -> bool {
        self.input_state
            .mark_texture_revision_if_changed(sprite_id, revision)
    }

    /// Dispatches a full-screen logical pointer coordinate from `device` through split-screen
    /// ownership routing and [`ae_ui_flow::hit_test_advanced`] against retained frame layouts.
    pub fn hit_test_pointer(
        &mut self,
        world: &World,
        device: UiInputDeviceId,
        screen_pos: [f32; 2],
    ) -> Option<(Entity, UiAdvancedHitOutcome)> {
        self.input_state
            .hit_test_pointer(world, &self.canvas_order, device, screen_pos)
    }

    /// Dispatches a full-screen logical pointer event through split-screen routing,
    /// [`ae_ui_flow::hit_test_advanced`], and DOM `Capture -> Target -> Bubble` propagation.
    pub fn dispatch_pointer_event(
        &mut self,
        world: &World,
        device: UiInputDeviceId,
        screen_pos: [f32; 2],
        kind: ae_ui_flow::UiEventKind,
    ) -> Option<(Entity, ae_ui_flow::UiEventTrace)> {
        let t0 = Instant::now();
        let res = self.input_state.dispatch_pointer_event(
            world,
            &self.canvas_order,
            device,
            screen_pos,
            kind,
        );
        let dispatch_elapsed = t0.elapsed();
        if self.debugger_capture_enabled {
            if let Some(&(_, _, canvas_ent, _)) = self.canvas_order.last()
                && let Some(layout) = self.input_state.layout_for(canvas_ent)
            {
                let _ = self.debugger.pick_at(world, layout, screen_pos);
            }
            if let Some((ent, trace)) = &res {
                self.debugger.push_event_trace(trace.clone());
                self.debugger.cpu_profiler.record_phase_duration(
                    *ent,
                    UiWidgetCostPhase::EventDispatch,
                    dispatch_elapsed,
                );
            }
        }
        if matches!(kind, ae_ui_flow::UiEventKind::PointerDown { .. }) {
            let player = ae_ui_flow::LocalPlayerId(0);
            self.focused_entity = self
                .input_state
                .focus_manager()
                .focused_entity(player)
                .or_else(|| res.as_ref().map(|(ent, _)| *ent));
        }
        res
    }

    /// Returns the winning entity from the most recent [`Self::hit_test_pointer`] call.
    #[must_use]
    pub const fn last_hit_entity(&self) -> Option<Entity> {
        self.input_state.last_hit_entity()
    }

    /// Drains queued DOM interaction events `(entity, kind, player_index)` produced during
    /// active-play pointer/touch dispatching.
    pub fn drain_pending_events(&mut self) -> Vec<(Entity, ae_ui_flow::UiEventKind, u8)> {
        self.input_state.drain_pending_events()
    }

    /// Solves all [`UiCanvas`] entities in `world`, steps active [`UiParticleEmitter`] pools,
    /// updates `AccessKit` and Switch-Access state, and submits GPU draw commands.
    pub fn render_world(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        world: &World,
        target: RuntimeUiRenderTarget<'_>,
    ) -> Result<Option<UiRenderReport>, PassSplitError> {
        let now = Instant::now();
        let dt_secs = self
            .last_step_instant
            .map_or(1.0 / 60.0, |prev| now.duration_since(prev).as_secs_f32())
            .clamp(0.0, 0.1);
        self.last_step_instant = Some(now);
        self.render_world_with_dt(device, queue, encoder, world, target, dt_secs)
    }

    /// Deterministic variant of [`Self::render_world`] accepting an explicit timestep `dt_secs`
    /// for stepping active [`UiParticleEmitter`] pools and Switch-Access auto-scan timers.
    pub fn render_world_with_dt(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        world: &World,
        target: RuntimeUiRenderTarget<'_>,
        dt_secs: f32,
    ) -> Result<Option<UiRenderReport>, PassSplitError> {
        if target.target_size[0] == 0
            || target.target_size[1] == 0
            || !target.logical_size[0].is_finite()
            || !target.logical_size[1].is_finite()
            || target.logical_size[0] <= 0.0
            || target.logical_size[1] <= 0.0
        {
            return Ok(None);
        }

        collect_sorted_canvases(world, &mut self.canvas_order);
        if self.canvas_order.is_empty() {
            return Ok(None);
        }

        let dpi_scale = sanitize_dpi_scale(target.scale_factor);
        let quality_profile = self.quality_table.profile_for(target.quality_tier);
        self.input_state.update_viewports(target.logical_size);

        self.snapshot.clear();
        self.last_a11y_update = None;
        self.frame_stats.reset_frame();
        if self.debugger_capture_enabled {
            self.debugger.cpu_profiler.reset_frame();
        }
        for idx in 0..self.canvas_order.len() {
            let (_, _, entity, canvas) = self.canvas_order[idx];
            let (viewport_rect, vp_safe_area, projection) = self
                .input_state
                .resolve_canvas_projection(canvas.player_index, target.logical_size);
            let solve_ctx = UiLayoutSolveContext {
                viewport_rect,
                safe_area: vp_safe_area,
                dpi_scale,
                default_direction: resolve_canvas_dir(canvas.direction),
                text_measurer: &self.text_measurer,
            };
            let layout = if self.debugger_capture_enabled {
                solve_canvas_with_profile(
                    &mut self.layout_solver,
                    world,
                    entity,
                    &solve_ctx,
                    &mut self.debugger,
                )
            } else {
                self.layout_solver.solve_canvas(world, entity, &solve_ctx)
            };
            self.step_canvas_particles(
                world,
                &layout,
                dt_secs,
                quality_profile.ui_particles_max_count,
            );
            if idx == 0 {
                self.sync_accessibility_and_switch(world, &layout, target.logical_size, dt_secs);
            }
            let pool_refs: BTreeMap<Entity, &UiParticlePool> = self
                .particle_pools
                .iter()
                .map(|(&ent, pool)| (ent, pool))
                .collect();
            let anim_refs: BTreeMap<Entity, (&ae_ui_reactive::UiTextAnimator, f32)> = self
                .text_animators
                .iter()
                .map(|(&ent, anim)| (ent, (anim, self.text_anim_elapsed_sec)))
                .collect();
            let mut stream_ctx = UiDrawStreamContext::new(&self.text_measurer);
            stream_ctx.max_particles_budget = quality_profile.ui_particles_max_count;
            stream_ctx.reduce_motion = self.accessibility.reduce_motion;
            if !anim_refs.is_empty() {
                stream_ctx.text_animators = Some(&anim_refs);
            }
            if !pool_refs.is_empty() {
                stream_ctx.particle_pools = Some(&pool_refs);
            }
            let stream = if self.debugger_capture_enabled {
                emit_stream_with_profile(
                    world,
                    &layout,
                    &stream_ctx,
                    &self.dirty_tracker,
                    &mut self.debugger,
                )
            } else {
                build_resolved_draw_stream(world, &layout, &stream_ctx)
            };
            self.frame_stats
                .record_layout_pass(layout.ordered_entities().len(), 1);
            self.frame_stats.record_primitives(
                stream.quad_count as u32,
                stream.triangle_count as u32,
                stream.text_run_count as u32,
            );
            self.input_state.store_layout(entity, layout);
            if stream.items.is_empty() {
                continue;
            }
            self.snapshot
                .push_canvas(UiFrameCanvasPacket { stream, projection });
        }
        self.input_state.retain_layouts(&self.canvas_order);
        self.particle_pools
            .retain(|ent, _| world.contains(*ent) && world.has::<UiParticleEmitter>(*ent));
        self.live_region_nodes.retain(|ent, _| world.contains(*ent));

        if self.snapshot.canvases().is_empty() {
            return Ok(None);
        }

        let report = self.renderer.prepare_and_render(
            device,
            queue,
            encoder,
            &self.snapshot,
            UiRenderTargetSpec {
                color_view: target.color_view,
                color_texture: target.color_texture,
                color_format: target.color_format,
                depth_view: target.depth_view,
                target_size: target.target_size,
                scale_factor: dpi_scale,
                clear_color: None,
                quality_tier: target.quality_tier,
                hdr: target.hdr.sanitized(),
            },
        )?;
        if self.debugger_capture_enabled {
            sync_budget_warning_strings(
                self.renderer.last_budget_warnings(),
                &mut self.debugger.budget_warnings,
            );
        }
        self.last_report = Some(report);
        Ok(Some(report))
    }

    fn sync_accessibility_and_switch(
        &mut self,
        world: &World,
        layout: &SolvedCanvasLayout,
        logical_size: [f32; 2],
        dt_secs: f32,
    ) {
        if self.switch_access_enabled {
            let visible_ids: Vec<u64> = layout
                .ordered_entities()
                .iter()
                .copied()
                .filter(|&ent| layout.get(ent).is_some_and(|n| n.visible))
                .map(|ent| ent.to_bits().get())
                .collect();
            self.switch_scanner.set_targets(visible_ids);
            if let Some(next_bits) = self.switch_scanner.advance_time(dt_secs) {
                self.focused_entity = layout
                    .ordered_entities()
                    .iter()
                    .copied()
                    .find(|ent| ent.to_bits().get() == next_bits);
            }
        }
        if self.accessibility.screen_reader_enabled {
            let update = self.accesskit_bridge.build_tree_update(AccessKitSyncSpec {
                world,
                layout,
                registry: &self.widget_registry,
                focused_entity: self.focused_entity,
                settings: &self.accessibility,
                root_label: "Aeon Runtime UI",
                root_bounds: [
                    0.0,
                    0.0,
                    f64::from(logical_size[0]),
                    f64::from(logical_size[1]),
                ],
                live_regions: Some(&self.live_region_nodes),
            });
            self.last_a11y_update = Some(update);
        }
    }

    fn step_canvas_particles(
        &mut self,
        world: &World,
        layout: &SolvedCanvasLayout,
        dt_secs: f32,
        budget_limit: u32,
    ) {
        if budget_limit == 0 {
            return;
        }
        for &entity in layout.ordered_entities() {
            let Ok(emitter) = world.get_copied::<UiParticleEmitter>(entity) else {
                continue;
            };
            let Some(node) = layout.get(entity) else {
                continue;
            };
            let origin = [
                (node.rect.min_x + node.rect.max_x) * 0.5,
                (node.rect.min_y + node.rect.max_y) * 0.5,
            ];
            let pool = self.particle_pools.entry(entity).or_default();
            let _ = pool.step(dt_secs, &emitter, origin, budget_limit);
        }
    }
}
