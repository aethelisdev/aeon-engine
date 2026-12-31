// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared production runtime host connecting ECS [`UiCanvas`] trees (`UiLayoutSolver` +
//! `build_resolved_draw_stream`) directly to [`UnifiedUiRenderer::prepare_and_render`],
//! `AccessKit` incremental updates, Live Regions/TTS, and Switch-Access scanning across
//! standalone `ae_runtime` and editor Play viewport (`ae_editor_app`).

use crate::accesskit_bridge::UiAccessKitBridge;
use crate::live_debugger::UiDebuggerState;
use crate::runtime_ui::external_surfaces::ExternalSurfaceHost;
use crate::runtime_ui_debug::{
    AccessibilitySyncEnv, collect_sorted_canvases, finalize_render_stats,
    record_canvas_frame_stats, resolve_canvas_dir, sanitize_dpi_scale, solve_canvas_with_profile,
    step_canvas_particles, sync_accessibility_and_switch, sync_budget_warning_strings,
};
pub use crate::runtime_ui_debug::{
    ui_hdr_for_format, ui_quality_tier_from_render_flags, world_has_ui_canvas,
};
use crate::runtime_ui_input::RuntimeUiInputState;
use crate::runtime_ui_stream_ctx::{
    CanvasStreamEmitEnv, RuntimeDrawStreamScratch, step_and_emit_canvas_stream,
};
use crate::unified_renderer::{
    CosmicTextMeasurer, PassSplitError, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderReport,
    UiRenderTargetSpec, UnifiedUiRenderer,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{AssetGuid, UiCanvas, UiParticleEmitter};
use ae_ui_core::{
    CpuAlphaHitMaskRegistry, SafeAreaInsets, UiAccessibilitySettings, UiDirtyTracker,
    UiDyslexiaFontProfile, UiFrameStats, UiHdrConfig, UiLayoutSolveContext, UiLayoutSolver,
    UiLiveRegionPoliteness, UiLiveRegionQueue, UiParticlePool, UiPlayerViewport,
    UiQualityFallbackTable, UiQualityTier, UiSplitScreenLayout, UiSwitchScanMode, UiSwitchScanner,
    UiTtsBackend, UiWidgetRegistry,
};
use ae_ui_flow::{
    LocalPlayerId, UiAdvancedHitOutcome, UiInputDeviceId, UiLayerStack, UiPlayerInputRouter,
};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

/// Returns the shared process-wide [`Arc<UiWidgetRegistry>`] populated with all built-in widgets.
pub fn default_ui_widget_registry_arc() -> Arc<UiWidgetRegistry> {
    static REGISTRY: OnceLock<Arc<UiWidgetRegistry>> = OnceLock::new();
    Arc::clone(REGISTRY.get_or_init(|| {
        let mut reg = UiWidgetRegistry::new();
        ae_ui_widgets::register_atomic_widgets(&mut reg);
        Arc::new(reg)
    }))
}

/// Returns the shared process-wide [`UiWidgetRegistry`] populated with all built-in widgets.
pub fn default_ui_widget_registry() -> &'static UiWidgetRegistry {
    static REGISTRY: OnceLock<UiWidgetRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut reg = UiWidgetRegistry::new();
        ae_ui_widgets::register_atomic_widgets(&mut reg);
        reg
    })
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
    pub(crate) renderer: UnifiedUiRenderer,
    pub(crate) layout_solver: UiLayoutSolver,
    pub(crate) text_measurer: CosmicTextMeasurer,
    quality_table: UiQualityFallbackTable,
    widget_registry: Arc<UiWidgetRegistry>,
    pub(crate) accesskit_bridge: UiAccessKitBridge,
    live_regions: UiLiveRegionQueue,
    live_region_nodes: BTreeMap<Entity, UiLiveRegionPoliteness>,
    switch_scanner: UiSwitchScanner,
    pub(crate) switch_access_enabled: bool,
    accessibility: UiAccessibilitySettings,
    dyslexia_profile: UiDyslexiaFontProfile,
    focused_entities: BTreeMap<LocalPlayerId, Option<Entity>>,
    last_a11y_update: Option<accesskit::TreeUpdate>,
    pub(crate) input_state: RuntimeUiInputState,
    stream_scratch: RuntimeDrawStreamScratch,
    pub(crate) snapshot: UiFrameSnapshot,
    pub(crate) canvas_order: Vec<(i32, u64, Entity, UiCanvas)>,
    particle_pools: BTreeMap<Entity, UiParticlePool>,
    pub(crate) external_surfaces: ExternalSurfaceHost,
    last_step_instant: Option<Instant>,
    last_report: Option<UiRenderReport>,
    pub(crate) dirty_tracker: UiDirtyTracker,
    pub(crate) debugger: UiDebuggerState,
    pub(crate) debugger_capture_enabled: bool,
    pub(crate) frame_stats: UiFrameStats,
    text_animators: BTreeMap<Entity, ae_ui_reactive::UiTextAnimator>,
    text_anim_elapsed_sec: f32,
}

impl UnifiedRuntimeUiPass {
    /// Allocates persistent GPU pipelines, glyph atlases, and reusable layout/a11y state.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            renderer: UnifiedUiRenderer::new(device, queue),
            layout_solver: UiLayoutSolver::new(),
            text_measurer: CosmicTextMeasurer::new(),
            quality_table: UiQualityFallbackTable::default(),
            widget_registry: default_ui_widget_registry_arc(),
            accesskit_bridge: UiAccessKitBridge::new(),
            live_regions: UiLiveRegionQueue::new(),
            live_region_nodes: BTreeMap::new(),
            switch_scanner: UiSwitchScanner::new(UiSwitchScanMode::default()),
            switch_access_enabled: false,
            accessibility: UiAccessibilitySettings::DEFAULT,
            dyslexia_profile: UiDyslexiaFontProfile::default(),
            focused_entities: BTreeMap::new(),
            last_a11y_update: None,
            input_state: RuntimeUiInputState::new(),
            stream_scratch: RuntimeDrawStreamScratch::new(),
            snapshot: UiFrameSnapshot::new(),
            canvas_order: Vec::new(),
            particle_pools: BTreeMap::new(),
            external_surfaces: ExternalSurfaceHost::new(),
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
        crate::runtime_ui_anchors::sync_world_anchors(
            world,
            view_proj_col_major,
            viewport_rect,
            None,
        )
    }

    /// Same as [`Self::sync_world_anchors`], additionally marking moved/toggled anchors inside
    /// `dirty_tracker` so incremental layout/paint caches invalidate immediately.
    pub fn sync_world_anchors_tracked(
        world: &mut World,
        view_proj_col_major: [f32; 16],
        viewport_rect: ae_plugin_api::UiRect,
        dirty_tracker: Option<&mut ae_ui_core::dirty::UiDirtyTracker>,
    ) -> usize {
        crate::runtime_ui_anchors::sync_world_anchors(
            world,
            view_proj_col_major,
            viewport_rect,
            dirty_tracker,
        )
    }

    /// Returns the currently focused primary runtime UI entity (`LocalPlayerId(0)`), if any.
    #[must_use]
    pub fn focused_entity(&self) -> Option<Entity> {
        self.focused_entity_for_player(LocalPlayerId(0))
    }

    /// Returns the focused UI entity for `player`, if any.
    #[must_use]
    pub fn focused_entity_for_player(&self, player: LocalPlayerId) -> Option<Entity> {
        self.focused_entities.get(&player).copied().flatten()
    }

    /// Updates camera `projection * view` used for `UiCanvasRenderMode::WorldSpace` canvases.
    pub fn set_world_camera_view_proj(&mut self, view_proj: Option<[f32; 16]>) {
        self.input_state.set_world_camera_view_proj(view_proj);
    }

    /// Sets or clears active IME pre-commit composition text rendered inside the focused `UiTextInput`.
    pub fn set_ime_preedit(&mut self, preedit: Option<(Entity, String)>) {
        self.stream_scratch.ime_preedit = preedit;
    }

    /// Borrows the active [`UiWidgetRegistry`] used for reflection, style cascades, and `AccessKit`.
    #[must_use]
    pub fn widget_registry(&self) -> &UiWidgetRegistry {
        &self.widget_registry
    }

    /// Replaces the active [`UiWidgetRegistry`] with a shared application registry (for example
    /// one that adds `#[derive(UiWidget)]` components on top of built-in atomic widgets).
    pub fn set_widget_registry(&mut self, registry: Arc<UiWidgetRegistry>) {
        self.widget_registry = registry;
    }

    /// Drains outside-click dismissed modal layer IDs and all pending `(player, popup_hit)` pairs.
    pub fn drain_dismissed_state(&mut self) -> (Vec<u64>, Vec<(u8, Option<Entity>)>) {
        self.input_state.drain_dismissed_state()
    }

    /// Drains queued hover transition pairs `(entity, entered, player_index)`.
    pub fn drain_hover_transitions(&mut self) -> Vec<(Entity, bool, u8)> {
        self.input_state.drain_hover_transitions()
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

    /// Mutably borrows the runtime dirty-invalidation tracker used by live debugger snapshots.
    pub fn dirty_tracker_mut(&mut self) -> &mut UiDirtyTracker {
        &mut self.dirty_tracker
    }

    /// Clears `UiDirtyFlags` across `world` and drains dirty tracker bookkeeping after rendering.
    pub fn clear_world_dirty_flags(&mut self, world: &mut World) {
        self.dirty_tracker.clear_all(world);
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

    pub(crate) const fn switch_scanner_ref(&self) -> &UiSwitchScanner {
        &self.switch_scanner
    }

    /// Applies OpenType features, writing mode, ordered fallback families, and inline widgets.
    pub fn configure_typography(
        &mut self,
        features: ae_ui_core::UiOpenTypeFeatureSet,
        writing_mode: ae_ui_core::UiWritingMode,
        fallback_families: Vec<String>,
        inline_widgets: Vec<ae_ui_core::InlineWidgetSpan>,
    ) {
        self.renderer.configure_typography(
            features,
            writing_mode,
            fallback_families,
            inline_widgets,
        );
    }

    /// Configures arc-length curve placement (`Text-on-Path`) for subsequent text runs.
    pub fn set_text_path(&mut self, path: Option<ae_ui_core::ArcLengthPath>, start_distance: f32) {
        self.renderer.set_text_path(path, start_distance);
    }

    /// Configures active Ruby/furigana annotations paired cleanly onto matching base text spans.
    pub fn set_ruby_annotations(&mut self, annotations: Vec<ae_ui_core::RubyAnnotation>) {
        self.renderer.set_ruby_annotations(annotations);
    }

    /// Sets the active focused UI entity for `LocalPlayerId(0)` reflected in `AccessKit`.
    pub fn set_focused_entity(&mut self, entity: Option<Entity>) {
        self.focused_entities.insert(LocalPlayerId(0), entity);
    }

    /// Sets the focused UI entity for `player`.
    pub fn set_focused_entity_for_player(&mut self, player: LocalPlayerId, entity: Option<Entity>) {
        self.focused_entities.insert(player, entity);
    }

    /// Applies global accessibility settings onto both `AccessKit` sync and GPU rendering.
    pub fn set_accessibility(&mut self, settings: UiAccessibilitySettings) {
        self.accessibility = settings.sanitized();
        self.layout_solver
            .set_pseudo_localization(self.accessibility.pseudo_localization);
        self.renderer.set_accessibility(self.accessibility);
    }

    /// Returns the currently hovered UI entity, if any.
    #[must_use]
    pub const fn hovered_entity(&self) -> Option<Entity> {
        self.input_state.hovered_entity()
    }

    /// Returns the currently pressed UI entity, if any.
    #[must_use]
    pub const fn pressed_entity(&self) -> Option<Entity> {
        self.input_state.pressed_entity()
    }

    /// Merges and drains pending dirty tracker invalidations from an external runtime tracker.
    pub fn sync_dirty_tracker_from(&mut self, src: &mut UiDirtyTracker) {
        self.dirty_tracker.merge_and_drain_from(src);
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

    /// Cancels `device`'s active press and queues `PointerUp` without firing a click.
    pub fn cancel_device_press(&mut self, device: ae_ui_flow::UiInputDeviceId) {
        self.input_state.cancel_device_press(device);
    }

    /// Resets transient Play-session input, focus, IME, text-animator, live-region, and cached
    /// report state when transitioning between Play and Edit modes.
    pub fn reset_for_mode_transition(&mut self) {
        self.input_state.reset();
        self.focused_entities.clear();
        self.live_regions.clear();
        self.last_a11y_update = None;
        self.last_report = None;
        self.last_step_instant = None;
        self.text_animators.clear();
        self.text_anim_elapsed_sec = 0.0;
        self.stream_scratch.ime_preedit = None;
        self.particle_pools.clear();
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

    /// Resolves the active pointer cursor, preserving explicit `Custom` overrides or inferring
    /// contextual widget cursors (`Text`, `Pointer`, `ResizeHorizontal`/`Vertical`) over hover.
    #[must_use]
    pub fn effective_cursor_spec(&self, world: &World) -> ae_ui_core::UiCustomCursorSpec {
        self.input_state.effective_cursor_spec(world)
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
            crate::runtime_ui_debug::record_event_dispatch_debug(
                world,
                &self.input_state,
                &self.canvas_order,
                screen_pos,
                &res,
                dispatch_elapsed,
                &mut self.debugger,
            );
        }
        if matches!(kind, ae_ui_flow::UiEventKind::PointerDown { .. }) {
            let player = self
                .input_state
                .player_router()
                .owner_of(device)
                .unwrap_or(LocalPlayerId(0));
            let focus = self
                .input_state
                .focus_manager()
                .focused_entity(player)
                .or_else(|| res.as_ref().map(|(ent, _)| *ent));
            self.focused_entities.insert(player, focus);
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
            self.external_surfaces
                .release_if_unused(device, &mut self.renderer, world);
            return Ok(None);
        }

        let dpi_scale = sanitize_dpi_scale(target.scale_factor);
        let quality_profile = self.quality_table.profile_for(target.quality_tier);
        self.input_state.update_viewports(target.logical_size);

        self.snapshot.clear();
        self.last_a11y_update = None;
        self.frame_stats.reset_frame();
        self.stream_scratch.refresh(
            world,
            &self.renderer,
            &self.input_state,
            &self.focused_entities,
        );
        if self.debugger_capture_enabled {
            self.debugger.cpu_profiler.reset_frame();
        }
        for idx in 0..self.canvas_order.len() {
            let (_, _, entity, canvas) = self.canvas_order[idx];
            let (viewport_rect, vp_safe_area, projection) = self
                .input_state
                .resolve_canvas_projection(world, entity, canvas, target.logical_size);
            let solve_ctx = UiLayoutSolveContext {
                viewport_rect,
                safe_area: vp_safe_area,
                dpi_scale,
                default_direction: resolve_canvas_dir(canvas.direction),
                text_measurer: &self.text_measurer,
            };
            let (layout, rebuilt) = if self.debugger_capture_enabled {
                solve_canvas_with_profile(
                    &mut self.layout_solver,
                    world,
                    entity,
                    &solve_ctx,
                    &self.dirty_tracker,
                    self.input_state.layout_for(entity),
                    &mut self.debugger,
                )
            } else {
                self.layout_solver.solve_canvas_incremental_with_flag(
                    world,
                    entity,
                    &solve_ctx,
                    &self.dirty_tracker,
                    self.input_state.layout_for(entity),
                    None,
                )
            };
            step_canvas_particles(
                &mut self.particle_pools,
                world,
                &layout,
                dt_secs,
                quality_profile.ui_particles_max_count,
            );
            let stream = step_and_emit_canvas_stream(
                CanvasStreamEmitEnv {
                    world,
                    layout: &layout,
                    particle_pools: &self.particle_pools,
                    text_animators: &self.text_animators,
                    text_anim_elapsed_sec: self.text_anim_elapsed_sec,
                    text_measurer: &self.text_measurer,
                    interaction_states: &self.stream_scratch.interaction_states,
                    image_extents: &self.stream_scratch.image_extents,
                    icon_textures: &self.stream_scratch.icon_textures,
                    ime_preedit: self
                        .stream_scratch
                        .ime_preedit
                        .as_ref()
                        .map(|(ent, s)| (*ent, s.as_str())),
                    max_particles_budget: quality_profile.ui_particles_max_count,
                    reduce_motion: self.accessibility.reduce_motion,
                    pseudo_localization: self.accessibility.pseudo_localization,
                    debugger_capture_enabled: self.debugger_capture_enabled,
                    dirty_tracker: &self.dirty_tracker,
                },
                &mut self.debugger,
            );
            record_canvas_frame_stats(&mut self.frame_stats, world, &layout, &stream, rebuilt);
            self.input_state.record_stream_text_links(&stream);
            self.input_state.store_layout(entity, layout);
            if stream.items.is_empty() {
                continue;
            }
            self.snapshot
                .push_canvas(UiFrameCanvasPacket { stream, projection });
        }
        sync_accessibility_and_switch(
            AccessibilitySyncEnv {
                switch_access_enabled: self.switch_access_enabled,
                switch_scanner: &mut self.switch_scanner,
                focused_entities: &mut self.focused_entities,
                accessibility: &self.accessibility,
                accesskit_bridge: &mut self.accesskit_bridge,
                widget_registry: &self.widget_registry,
                live_region_nodes: &self.live_region_nodes,
                last_a11y_update: &mut self.last_a11y_update,
            },
            world,
            &self.canvas_order,
            &self.input_state,
            target.logical_size,
            dt_secs,
        );
        crate::runtime_ui_anchors::append_custom_cursor_quad(
            *self.input_state.active_cursor(),
            self.input_state.last_pointer_pos(),
            &mut self.snapshot,
        );
        self.input_state.retain_layouts(&self.canvas_order);
        self.particle_pools
            .retain(|ent, _| world.contains(*ent) && world.has::<UiParticleEmitter>(*ent));
        self.live_region_nodes.retain(|ent, _| world.contains(*ent));

        if !self.sync_frame_surfaces(device, encoder, world, &target) {
            self.dirty_tracker.clear_records_only();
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
        finalize_render_stats(&mut self.frame_stats, &report);
        self.dirty_tracker.clear_records_only();
        if self.debugger_capture_enabled {
            sync_budget_warning_strings(
                self.renderer.last_budget_warnings(),
                &mut self.debugger.budget_warnings,
            );
        }
        self.last_report = Some(report);
        Ok(Some(report))
    }
}
