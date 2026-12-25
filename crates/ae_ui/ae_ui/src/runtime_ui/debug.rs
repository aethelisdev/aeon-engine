// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Debugger swap-buffer synchronization, budget-warning string reuse, and profiled canvas
//! layout/draw helpers shared by Play-mode and Edit-mode diagnostic capture.

use crate::accesskit_bridge::{MultiCanvasAccessKitSpec, UiAccessKitBridge};
use crate::live_debugger::UiDebuggerState;
use crate::runtime_ui_input::RuntimeUiInputState;
use crate::unified_renderer::gpu_profiler::UiBudgetWarning;
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiCanvas, UiLayoutDirection, UiParticleEmitter};
use ae_ui_core::{
    SolvedCanvasLayout, UiAccessibilitySettings, UiDirtyTracker, UiFrameStats, UiHdrConfig,
    UiLayoutSolveContext, UiLayoutSolver, UiLiveRegionPoliteness, UiParticlePool, UiQualityTier,
    UiSwitchScanner, UiTextMeasurer, UiWidgetCostPhase, UiWidgetRegistry,
};
use ae_ui_reactive::{
    BindingDiagnostic, ResolvedUiDrawStream, UiDrawStreamContext, UiStyleEngine,
    build_resolved_draw_stream_profiled,
};
use std::collections::BTreeMap;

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

/// Captures pointer hit-test probe, event trace, and `EventDispatch` timing when capture is active.
pub(crate) fn record_event_dispatch_debug(
    world: &World,
    input_state: &RuntimeUiInputState,
    canvas_order: &[(i32, u64, Entity, UiCanvas)],
    screen_pos: [f32; 2],
    res: &Option<(Entity, ae_ui_flow::UiEventTrace)>,
    dispatch_elapsed: std::time::Duration,
    debugger: &mut UiDebuggerState,
) {
    if let Some(&(_, _, canvas_ent, _)) = canvas_order.last()
        && let Some(layout) = input_state.layout_for(canvas_ent)
    {
        let _ = debugger.pick_at(world, layout, screen_pos);
    }
    if let Some((ent, trace)) = res {
        debugger.push_event_trace(trace.clone());
        debugger.cpu_profiler.record_phase_duration(
            *ent,
            UiWidgetCostPhase::EventDispatch,
            dispatch_elapsed,
        );
    }
}

/// Swaps all per-frame telemetry buffers from `src` into `dst` without cloning, then clears
/// `src` so its reclaimed allocations are reused next frame.
pub(crate) fn swap_debugger_state(
    src: &mut UiDebuggerState,
    dst: &mut UiDebuggerState,
    frame_stats: UiFrameStats,
) {
    std::mem::swap(&mut src.inspector_trace, &mut dst.inspector_trace);
    std::mem::swap(&mut src.cpu_profiler, &mut dst.cpu_profiler);
    std::mem::swap(&mut src.style_traces, &mut dst.style_traces);
    std::mem::swap(&mut src.binding_diagnostics, &mut dst.binding_diagnostics);
    std::mem::swap(&mut src.recent_events, &mut dst.recent_events);
    std::mem::swap(&mut src.budget_warnings, &mut dst.budget_warnings);
    if src.selected_entity.is_some() {
        dst.selected_entity = src.selected_entity;
    }
    dst.frame_stats = frame_stats;
    src.clear_frame_samples();
}

/// Copies warning messages from `warnings` into `dst`, reusing existing `String` allocations.
pub(crate) fn sync_budget_warning_strings(warnings: &[UiBudgetWarning], dst: &mut Vec<String>) {
    dst.truncate(warnings.len());
    for (idx, w) in warnings.iter().enumerate() {
        if let Some(slot) = dst.get_mut(idx) {
            slot.clear();
            slot.push_str(&w.message);
        } else {
            dst.push(w.message.clone());
        }
    }
}

pub(crate) struct AccessibilitySyncEnv<'a> {
    pub(crate) switch_access_enabled: bool,
    pub(crate) switch_scanner: &'a mut UiSwitchScanner,
    pub(crate) focused_entities: &'a mut BTreeMap<ae_ui_flow::LocalPlayerId, Option<Entity>>,
    pub(crate) accessibility: &'a UiAccessibilitySettings,
    pub(crate) accesskit_bridge: &'a mut UiAccessKitBridge,
    pub(crate) widget_registry: &'a UiWidgetRegistry,
    pub(crate) live_region_nodes: &'a BTreeMap<Entity, UiLiveRegionPoliteness>,
    pub(crate) last_a11y_update: &'a mut Option<accesskit::TreeUpdate>,
}

pub(crate) fn is_interactive_switch_target(world: &World, ent: Entity) -> bool {
    world.has::<ae_plugin_api::UiButton>(ent)
        || world.has::<ae_plugin_api::UiCheckbox>(ent)
        || world.has::<ae_plugin_api::UiSlider>(ent)
        || world.has::<ae_plugin_api::UiSpinBox>(ent)
        || world.has::<ae_plugin_api::UiRadioOption>(ent)
        || world.has::<ae_plugin_api::UiTextInput>(ent)
        || world.has::<ae_plugin_api::UiDropdown>(ent)
        || world.has::<ae_plugin_api::UiTabs>(ent)
        || world.has::<ae_plugin_api::UiColorPicker>(ent)
        || world.has::<ae_plugin_api::UiKeybindWidget>(ent)
        || world.has::<ae_plugin_api::UiActionBar>(ent)
}

pub(crate) fn sync_accessibility_and_switch(
    env: AccessibilitySyncEnv<'_>,
    world: &World,
    canvas_order: &[(i32, u64, Entity, UiCanvas)],
    input_state: &crate::runtime_ui_input::RuntimeUiInputState,
    logical_size: [f32; 2],
    dt_secs: f32,
) {
    if env.switch_access_enabled {
        let mut visible_ids = Vec::new();
        for &(_, _, canvas_ent, _) in canvas_order {
            if let Some(layout) = input_state.layout_for(canvas_ent) {
                for &ent in layout.ordered_entities() {
                    if layout.get(ent).is_some_and(|n| n.visible)
                        && is_interactive_switch_target(world, ent)
                    {
                        visible_ids.push(ent.to_bits().get());
                    }
                }
            }
        }
        env.switch_scanner.set_targets(visible_ids);
        if let Some(next_bits) = env.switch_scanner.advance_time(dt_secs) {
            let next_ent = canvas_order.iter().find_map(|&(_, _, canvas_ent, _)| {
                input_state.layout_for(canvas_ent).and_then(|layout| {
                    layout
                        .ordered_entities()
                        .iter()
                        .copied()
                        .find(|ent| ent.to_bits().get() == next_bits)
                })
            });
            env.focused_entities
                .insert(ae_ui_flow::LocalPlayerId(0), next_ent);
        }
    }
    if env.accessibility.screen_reader_enabled && !canvas_order.is_empty() {
        let primary_focus = env
            .focused_entities
            .get(&ae_ui_flow::LocalPlayerId(0))
            .copied()
            .flatten();
        let active_layouts: Vec<&SolvedCanvasLayout> = canvas_order
            .iter()
            .filter_map(|&(_, _, canvas_ent, _)| input_state.layout_for(canvas_ent))
            .collect();
        if !active_layouts.is_empty() {
            let update =
                env.accesskit_bridge
                    .build_multi_canvas_tree_update(MultiCanvasAccessKitSpec {
                        world,
                        layouts: &active_layouts,
                        registry: env.widget_registry,
                        focused_entity: primary_focus,
                        settings: env.accessibility,
                        root_label: "Aeon Runtime UI",
                        root_bounds: [
                            0.0,
                            0.0,
                            f64::from(logical_size[0]),
                            f64::from(logical_size[1]),
                        ],
                        live_regions: Some(env.live_region_nodes),
                    });
            *env.last_a11y_update = Some(update);
        }
    }
}

/// Solves a canvas layout incrementally and records per-node self `Layout` durations inside `dbg`.
pub(crate) fn solve_canvas_with_profile(
    solver: &mut UiLayoutSolver,
    world: &World,
    canvas_entity: ae_ecs::Entity,
    ctx: &UiLayoutSolveContext<'_>,
    dirty_tracker: &UiDirtyTracker,
    prev_layout: Option<&SolvedCanvasLayout>,
    dbg: &mut UiDebuggerState,
) -> (SolvedCanvasLayout, bool) {
    let mut on_us = |ent, us: f64| {
        dbg.record_cpu_us(ent, UiWidgetCostPhase::Layout, us);
    };
    solver.solve_canvas_incremental_with_flag(
        world,
        canvas_entity,
        ctx,
        dirty_tracker,
        prev_layout,
        Some(&mut on_us),
    )
}

/// Accumulates layout/paint rebuilds, culled node counts, primitives, and active virtual list
/// telemetry for one canvas into `stats`.
pub(crate) fn record_canvas_frame_stats(
    stats: &mut UiFrameStats,
    world: &World,
    layout: &SolvedCanvasLayout,
    stream: &ResolvedUiDrawStream,
    rebuilt: bool,
) {
    stats.record_layout_pass(layout.ordered_entities().len(), u32::from(rebuilt));
    stats.record_primitives(stream.quad_count, stream.triangle_count, stream.glyph_count);
    stats.paint_rebuilds = stats
        .paint_rebuilds
        .saturating_add(u32::try_from(stream.items.len()).unwrap_or(u32::MAX));
    let mut culled = 0u32;
    for &ent in layout.ordered_entities() {
        if let Some(node) = layout.get(ent)
            && (!node.visible || node.rect.width() <= 0.0 || node.rect.height() <= 0.0)
        {
            culled = culled.saturating_add(1);
        }
    }
    stats.culled_nodes = stats.culled_nodes.saturating_add(culled);
    for (ent, vlist) in world
        .query::<(Entity, &ae_plugin_api::UiVirtualList)>()
        .iter()
    {
        if layout.get(ent).is_none() {
            continue;
        }
        let item_count = world
            .inspect::<ae_ui_core::UiVirtualListController, _>(ent, |c| c.item_count())
            .unwrap_or(vlist.item_count);
        let active_slots = world
            .inspect::<crate::widgets::UiVirtualListSubtree, _>(ent, |s| s.row_slots.len())
            .unwrap_or(0);
        stats.virtual_list_total_items = stats
            .virtual_list_total_items
            .saturating_add(u32::try_from(item_count).unwrap_or(u32::MAX));
        stats.virtual_list_active_slots = stats
            .virtual_list_active_slots
            .saturating_add(u32::try_from(active_slots).unwrap_or(u32::MAX));
    }
}

/// Finalizes frame-level GPU draw call and batch telemetry from [`crate::UiRenderReport`].
pub(crate) fn finalize_render_stats(
    stats: &mut UiFrameStats,
    report: &crate::unified_renderer::UiRenderReport,
) {
    let batches = u32::try_from(report.batch_count).unwrap_or(u32::MAX);
    stats.batch_count = stats.batch_count.saturating_add(batches);
    stats.draw_calls = stats.draw_calls.saturating_add(batches);
}

/// Emits a draw stream while recording per-node self `DrawEmit` durations and dirty provenance.
pub(crate) fn emit_stream_with_profile(
    world: &World,
    layout: &SolvedCanvasLayout,
    stream_ctx: &UiDrawStreamContext<'_>,
    dirty_tracker: &UiDirtyTracker,
    dbg: &mut UiDebuggerState,
) -> ResolvedUiDrawStream {
    let stream = build_resolved_draw_stream_profiled(world, layout, stream_ctx, &mut |ent, us| {
        dbg.record_cpu_us(ent, UiWidgetCostPhase::DrawEmit, us);
    });
    dbg.record_dirty_snapshot(dirty_tracker, layout.ordered_entities());
    stream
}

/// Resolves `Inherit` direction to `Ltr` for root canvas layout passes.
pub(crate) const fn resolve_canvas_dir(dir: UiLayoutDirection) -> UiLayoutDirection {
    if matches!(dir, UiLayoutDirection::Inherit) {
        UiLayoutDirection::Ltr
    } else {
        dir
    }
}

/// Sanitizes a platform DPI scale factor into a strictly positive finite multiplier.
pub(crate) fn sanitize_dpi_scale(scale_factor: f32) -> f32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

/// Collects and sorts all [`UiCanvas`] roots deterministically by `(sorting_order, entity_bits)`.
pub(crate) fn collect_sorted_canvases(world: &World, out: &mut Vec<(i32, u64, Entity, UiCanvas)>) {
    out.clear();
    for (entity, canvas) in world.query::<(Entity, &UiCanvas)>().iter() {
        out.push((
            canvas.sorting_order,
            entity.to_bits().get(),
            entity,
            *canvas,
        ));
    }
    out.sort_by_key(|(order, bits, _, _)| (*order, *bits));
}

/// Borrowed subsystems used by [`run_edit_mode_diagnostics_pass`].
pub(crate) struct EditModeDiagEnv<'a> {
    pub(crate) layout_solver: &'a mut UiLayoutSolver,
    pub(crate) text_measurer: &'a dyn UiTextMeasurer,
    pub(crate) input_state: &'a mut RuntimeUiInputState,
    pub(crate) canvas_order: &'a mut Vec<(i32, u64, Entity, UiCanvas)>,
    pub(crate) dirty_tracker: &'a UiDirtyTracker,
    pub(crate) debugger: &'a mut UiDebuggerState,
    pub(crate) frame_stats: &'a mut UiFrameStats,
    pub(crate) warnings: &'a [UiBudgetWarning],
}

/// Advances all active [`UiParticleEmitter`] pools belonging to `layout` entities.
pub(crate) fn step_canvas_particles(
    particle_pools: &mut BTreeMap<Entity, UiParticlePool>,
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
        let pool = particle_pools.entry(entity).or_default();
        let _ = pool.step(dt_secs, &emitter, origin, budget_limit);
    }
}

/// Executes CPU-only layout, draw-stream, dirty provenance, style trace, and per-widget
/// profiling across every [`UiCanvas`] in `world` during Edit mode.
pub(crate) fn run_edit_mode_diagnostics_pass(
    env: EditModeDiagEnv<'_>,
    world: &World,
    logical_size: [f32; 2],
    scale_factor: f32,
    style_engine: &UiStyleEngine,
    binding_diagnostics: &[BindingDiagnostic],
) {
    if !logical_size[0].is_finite()
        || !logical_size[1].is_finite()
        || logical_size[0] <= 0.0
        || logical_size[1] <= 0.0
    {
        return;
    }
    collect_sorted_canvases(world, env.canvas_order);
    if env.canvas_order.is_empty() {
        return;
    }
    let dpi_scale = sanitize_dpi_scale(scale_factor);
    env.input_state.update_viewports(logical_size);
    env.frame_stats.reset_frame();
    env.debugger.cpu_profiler.reset_frame();
    let mut all_entities = Vec::new();
    for idx in 0..env.canvas_order.len() {
        let (_, _, entity, canvas) = env.canvas_order[idx];
        let (viewport_rect, vp_safe_area, _) =
            env.input_state
                .resolve_canvas_projection(world, entity, canvas, logical_size);
        let solve_ctx = UiLayoutSolveContext {
            viewport_rect,
            safe_area: vp_safe_area,
            dpi_scale,
            default_direction: resolve_canvas_dir(canvas.direction),
            text_measurer: env.text_measurer,
        };
        let prev_layout = env.input_state.layout_for(entity);
        let (layout, rebuilt) = solve_canvas_with_profile(
            env.layout_solver,
            world,
            entity,
            &solve_ctx,
            env.dirty_tracker,
            prev_layout,
            env.debugger,
        );
        let stream_ctx = UiDrawStreamContext::new(env.text_measurer);
        let stream =
            emit_stream_with_profile(world, &layout, &stream_ctx, env.dirty_tracker, env.debugger);
        all_entities.extend_from_slice(layout.ordered_entities());
        record_canvas_frame_stats(env.frame_stats, world, &layout, &stream, rebuilt);
        env.input_state.store_layout(entity, layout);
    }
    env.input_state.retain_layouts(env.canvas_order);
    if let Some(ptr) = env.input_state.last_pointer_pos() {
        for &(_, _, canvas_ent, _) in env.canvas_order.iter().rev() {
            if let Some(layout) = env.input_state.layout_for(canvas_ent)
                && env.debugger.pick_at(world, layout, ptr).is_some()
            {
                break;
            }
        }
    }
    let trace_start = std::time::Instant::now();
    env.debugger
        .record_style_traces(style_engine, &all_entities);
    env.debugger
        .copy_binding_diagnostics_from(binding_diagnostics);
    if let Some(&(_, _, canvas_ent, _)) = env.canvas_order.first() {
        env.debugger.cpu_profiler.record_phase_duration(
            canvas_ent,
            UiWidgetCostPhase::StyleCascade,
            trace_start.elapsed(),
        );
    }
    sync_budget_warning_strings(env.warnings, &mut env.debugger.budget_warnings);
}

impl crate::runtime_ui_pass::UnifiedRuntimeUiPass {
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
            .copy_binding_diagnostics_from(binding_diagnostics);
    }

    /// Records frame-level `StyleCascade` and `Binding` microsecond durations into the profiler.
    pub fn record_runtime_phase_timings(&mut self, style_cascade_us: f64, binding_us: f64) {
        if !self.debugger_capture_enabled {
            return;
        }
        if let Some(&(_, _, canvas_ent, _)) = self.canvas_order.first() {
            if style_cascade_us > 0.0 {
                self.debugger.record_cpu_us(
                    canvas_ent,
                    UiWidgetCostPhase::StyleCascade,
                    style_cascade_us,
                );
            }
            if binding_us > 0.0 {
                self.debugger
                    .record_cpu_us(canvas_ent, UiWidgetCostPhase::Binding, binding_us);
            }
        }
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
        self.dirty_tracker.clear_records_only();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unified_renderer::gpu_profiler::UiBudgetWarningKind;
    use ae_plugin_api::{Parent, UiAnchor, UiCanvas, UiElement, UiText};
    use ae_ui_core::{MonospaceMockTextMeasurer, UiQualityTier};

    #[test]
    fn swap_debugger_state_preserves_toggles_and_reuses_warning_buffers() {
        let mut src = UiDebuggerState::new();
        let mut dst = UiDebuggerState::new();
        dst.enabled = true;
        dst.show_hit_test_overlay = false;
        let warnings = vec![UiBudgetWarning {
            kind: UiBudgetWarningKind::DrawCallExceeded,
            tier: UiQualityTier::Low,
            observed: 30.0,
            limit: 24.0,
            message: "UI draw calls 30 exceeded Low budget 24".to_string(),
        }];

        sync_budget_warning_strings(&warnings, &mut src.budget_warnings);
        let ptr_before = src.budget_warnings[0].as_ptr();
        let stats = ae_ui_core::UiFrameStats {
            quad_count: 7,
            ..ae_ui_core::UiFrameStats::default()
        };

        swap_debugger_state(&mut src, &mut dst, stats);
        assert!(dst.enabled);
        assert!(!dst.show_hit_test_overlay);
        assert_eq!(dst.frame_stats.quad_count, 7);
        assert_eq!(dst.budget_warnings.len(), 1);
        assert_eq!(dst.budget_warnings[0].as_ptr(), ptr_before);
        assert!(src.budget_warnings.is_empty());

        // `selected_entity` survives swap when source snapshot has no new pick.
        let mut world = World::new();
        let kept = world.spawn(());
        dst.selected_entity = Some(kept);
        src.selected_entity = None;
        swap_debugger_state(&mut src, &mut dst, stats);
        assert_eq!(dst.selected_entity, Some(kept));

        // Re-syncing into reclaimed src buffer stays non-empty and reuses slot without panicking.
        sync_budget_warning_strings(&warnings, &mut src.budget_warnings);
        assert_eq!(src.budget_warnings[0], warnings[0].message);
    }

    #[test]
    fn profiled_layout_and_draw_emit_record_per_node_samples() {
        let mut world = World::new();
        let canvas = world.spawn((UiCanvas::default(),));
        let child = world.spawn((
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 10.0], [120.0, 32.0]),
            UiText::new("Hello", 14.0),
        ));
        let measurer = MonospaceMockTextMeasurer::default();
        let mut solver = UiLayoutSolver::new();
        let mut dbg = UiDebuggerState::new();
        let tracker = UiDirtyTracker::new();
        let ctx = UiLayoutSolveContext {
            viewport_rect: ae_plugin_api::UiRect::new(0.0, 0.0, 400.0, 300.0),
            safe_area: ae_ui_core::SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        };
        let (layout, _rebuilt) =
            solve_canvas_with_profile(&mut solver, &world, canvas, &ctx, &tracker, None, &mut dbg);
        let stream_ctx = UiDrawStreamContext::new(&measurer);
        let _stream = emit_stream_with_profile(&world, &layout, &stream_ctx, &tracker, &mut dbg);

        assert!(dbg.cpu_profiler.cost_for(canvas).is_some());
        assert!(dbg.cpu_profiler.cost_for(child).is_some());
    }

    #[test]
    fn incremental_solve_flag_and_frame_stats_count_culling_and_clean_skips() {
        let mut world = World::new();
        let canvas = world.spawn((UiCanvas::default(),));
        let visible_lbl = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [4.0, 4.0], [80.0, 24.0]),
            UiText::new("Hi", 14.0),
        ));
        let hidden_elem = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement {
                visible: false,
                ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [40.0, 20.0])
            },
        ));
        let measurer = MonospaceMockTextMeasurer::default();
        let mut solver = UiLayoutSolver::new();
        let mut dbg = UiDebuggerState::new();
        let mut tracker = UiDirtyTracker::new();
        let _ = tracker.mark_dirty(
            &mut world,
            visible_lbl,
            ae_plugin_api::UiDirtyFlags::all(),
            ae_ui_core::DirtyReason::TextChanged,
        );
        let ctx = UiLayoutSolveContext {
            viewport_rect: ae_plugin_api::UiRect::new(0.0, 0.0, 400.0, 300.0),
            safe_area: ae_ui_core::SafeAreaInsets::default(),
            dpi_scale: sanitize_dpi_scale(f32::NAN),
            default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        };
        assert!((ctx.dpi_scale - 1.0).abs() < 1e-6);

        let (layout_1, rebuilt_1) =
            solve_canvas_with_profile(&mut solver, &world, canvas, &ctx, &tracker, None, &mut dbg);
        assert!(rebuilt_1);
        let stream_ctx = UiDrawStreamContext::new(&measurer);
        let stream_1 = emit_stream_with_profile(&world, &layout_1, &stream_ctx, &tracker, &mut dbg);
        let mut stats = UiFrameStats::default();
        record_canvas_frame_stats(&mut stats, &world, &layout_1, &stream_1, rebuilt_1);
        assert_eq!(stats.layout_rebuilds, 1);
        assert!(stats.paint_rebuilds > 0);
        assert!(stats.culled_nodes >= 1);
        let _ = hidden_elem;

        // Clear dirty records and run again -> incremental layout hit skips rebuild (`0`).
        tracker.clear_records_only();
        let (layout_2, rebuilt_2) = solve_canvas_with_profile(
            &mut solver,
            &world,
            canvas,
            &ctx,
            &tracker,
            Some(&layout_1),
            &mut dbg,
        );
        assert!(!rebuilt_2);
        let mut clean_stats = UiFrameStats::default();
        record_canvas_frame_stats(&mut clean_stats, &world, &layout_2, &stream_1, rebuilt_2);
        assert_eq!(clean_stats.layout_rebuilds, 0);
    }

    #[test]
    fn hover_transitions_multiplayer_dismiss_and_effective_cursor_spec() {
        let mut world = World::new();
        let canvas = world.spawn((UiCanvas::default(),));
        let btn = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 40.0]),
            ae_plugin_api::UiButton::default(),
        ));
        let txt = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [120.0, 0.0], [100.0, 40.0]),
            ae_plugin_api::UiTextInput::default(),
        ));
        let measurer = MonospaceMockTextMeasurer::default();
        let mut solver = UiLayoutSolver::new();
        let ctx = UiLayoutSolveContext {
            viewport_rect: ae_plugin_api::UiRect::new(0.0, 0.0, 400.0, 300.0),
            safe_area: ae_ui_core::SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        };
        let layout = solver.solve_canvas(&world, canvas, &ctx);

        let mut state = RuntimeUiInputState::new();
        state.store_layout(canvas, layout);
        state.player_router_mut().bind_device(
            ae_ui_flow::UiInputDeviceId::Gamepad(1),
            ae_ui_flow::LocalPlayerId(1),
        );
        let order = [(0, canvas.to_bits().get(), canvas, UiCanvas::default())];

        assert!(
            state
                .dispatch_pointer_event(
                    &world,
                    &order,
                    ae_ui_flow::UiInputDeviceId::Gamepad(1),
                    [20.0, 20.0],
                    ae_ui_flow::UiEventKind::PointerMove,
                )
                .is_some()
        );
        assert_eq!(state.drain_hover_transitions(), vec![(btn, true, 1)]);
        assert_eq!(
            state.effective_cursor_spec(&world).shape,
            ae_ui_core::UiCursorShape::Pointer
        );

        let _ = state.dispatch_pointer_event(
            &world,
            &order,
            ae_ui_flow::UiInputDeviceId::Gamepad(1),
            [140.0, 20.0],
            ae_ui_flow::UiEventKind::PointerMove,
        );
        assert_eq!(
            state.drain_hover_transitions(),
            vec![(btn, false, 1), (txt, true, 1)]
        );
        assert_eq!(
            state.effective_cursor_spec(&world).shape,
            ae_ui_core::UiCursorShape::Text
        );

        state.set_custom_cursor(ae_ui_core::UiCustomCursorSpec::new(
            ae_ui_core::UiCursorShape::Custom(99),
            [4.0, 4.0],
        ));
        assert_eq!(
            state.effective_cursor_spec(&world).shape,
            ae_ui_core::UiCursorShape::Custom(99)
        );

        let _ = state.dispatch_pointer_event(
            &world,
            &order,
            ae_ui_flow::UiInputDeviceId::Gamepad(1),
            [380.0, 280.0],
            ae_ui_flow::UiEventKind::PointerDown { button: 0 },
        );
        let (_, dismiss) = state.drain_dismissed_state();
        assert_eq!(dismiss, vec![(1, None)]);

        let prev_pos = state.last_pointer_pos();
        assert!(
            state
                .dispatch_pointer_event(
                    &world,
                    &order,
                    ae_ui_flow::UiInputDeviceId::KeyboardMouse,
                    [f32::NAN, 10.0],
                    ae_ui_flow::UiEventKind::PointerMove,
                )
                .is_none()
        );
        assert_eq!(state.last_pointer_pos(), prev_pos);
    }
}
