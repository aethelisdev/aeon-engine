// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Debugger swap-buffer synchronization, budget-warning string reuse, and profiled canvas
//! layout/draw helpers shared by Play-mode and Edit-mode diagnostic capture.

use crate::accesskit_bridge::{AccessKitSyncSpec, UiAccessKitBridge};
use crate::live_debugger::UiDebuggerState;
use crate::runtime_ui_input::RuntimeUiInputState;
use crate::unified_renderer::gpu_profiler::UiBudgetWarning;
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiCanvas, UiLayoutDirection, UiParticleEmitter};
use ae_ui_core::{
    SolvedCanvasLayout, UiAccessibilitySettings, UiDirtyTracker, UiFrameStats,
    UiLayoutSolveContext, UiLayoutSolver, UiLiveRegionPoliteness, UiParticlePool, UiSwitchScanner,
    UiTextMeasurer, UiWidgetCostPhase, UiWidgetRegistry,
};
use ae_ui_reactive::{
    BindingDiagnostic, ResolvedUiDrawStream, UiDrawStreamContext, UiStyleEngine,
    build_resolved_draw_stream_profiled,
};
use std::collections::BTreeMap;

pub(crate) struct CanvasStreamEmitEnv<'a> {
    pub world: &'a World,
    pub layout: &'a SolvedCanvasLayout,
    pub particle_pools: &'a BTreeMap<Entity, UiParticlePool>,
    pub text_animators: &'a BTreeMap<Entity, ae_ui_reactive::UiTextAnimator>,
    pub text_anim_elapsed_sec: f32,
    pub text_measurer: &'a dyn UiTextMeasurer,
    pub max_particles_budget: u32,
    pub reduce_motion: bool,
    pub debugger_capture_enabled: bool,
    pub dirty_tracker: &'a UiDirtyTracker,
}

pub(crate) fn step_and_emit_canvas_stream(
    env: CanvasStreamEmitEnv<'_>,
    debugger: &mut UiDebuggerState,
) -> ResolvedUiDrawStream {
    let pool_refs: BTreeMap<Entity, &UiParticlePool> = env
        .particle_pools
        .iter()
        .map(|(&ent, pool)| (ent, pool))
        .collect();
    let anim_refs: BTreeMap<Entity, (&ae_ui_reactive::UiTextAnimator, f32)> = env
        .text_animators
        .iter()
        .map(|(&ent, anim)| (ent, (anim, env.text_anim_elapsed_sec)))
        .collect();
    let mut stream_ctx = UiDrawStreamContext::new(env.text_measurer);
    stream_ctx.max_particles_budget = env.max_particles_budget;
    stream_ctx.reduce_motion = env.reduce_motion;
    if !anim_refs.is_empty() {
        stream_ctx.text_animators = Some(&anim_refs);
    }
    if !pool_refs.is_empty() {
        stream_ctx.particle_pools = Some(&pool_refs);
    }
    if env.debugger_capture_enabled {
        emit_stream_with_profile(
            env.world,
            env.layout,
            &stream_ctx,
            env.dirty_tracker,
            debugger,
        )
    } else {
        ae_ui_reactive::build_resolved_draw_stream(env.world, env.layout, &stream_ctx)
    }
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

pub(crate) fn sync_accessibility_and_switch(
    env: AccessibilitySyncEnv<'_>,
    world: &World,
    layout: &SolvedCanvasLayout,
    logical_size: [f32; 2],
    dt_secs: f32,
) {
    if env.switch_access_enabled {
        let visible_ids: Vec<u64> = layout
            .ordered_entities()
            .iter()
            .copied()
            .filter(|&ent| layout.get(ent).is_some_and(|n| n.visible))
            .map(|ent| ent.to_bits().get())
            .collect();
        env.switch_scanner.set_targets(visible_ids);
        if let Some(next_bits) = env.switch_scanner.advance_time(dt_secs) {
            let next_ent = layout
                .ordered_entities()
                .iter()
                .copied()
                .find(|ent| ent.to_bits().get() == next_bits);
            env.focused_entities
                .insert(ae_ui_flow::LocalPlayerId(0), next_ent);
        }
    }
    if env.accessibility.screen_reader_enabled {
        let primary_focus = env
            .focused_entities
            .get(&ae_ui_flow::LocalPlayerId(0))
            .copied()
            .flatten();
        let update = env.accesskit_bridge.build_tree_update(AccessKitSyncSpec {
            world,
            layout,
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

/// Solves a canvas layout incrementally and records per-node self `Layout` durations inside `dbg`.
pub(crate) fn solve_canvas_with_profile(
    solver: &mut UiLayoutSolver,
    world: &World,
    canvas_entity: ae_ecs::Entity,
    ctx: &UiLayoutSolveContext<'_>,
    dirty_tracker: &UiDirtyTracker,
    prev_layout: Option<&SolvedCanvasLayout>,
    dbg: &mut UiDebuggerState,
) -> SolvedCanvasLayout {
    let mut on_us = |ent, us: f64| {
        dbg.record_cpu_us(ent, UiWidgetCostPhase::Layout, us);
    };
    solver.solve_canvas_incremental(
        world,
        canvas_entity,
        ctx,
        dirty_tracker,
        prev_layout,
        Some(&mut on_us),
    )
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
        let layout = solve_canvas_with_profile(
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
        env.frame_stats
            .record_layout_pass(layout.ordered_entities().len(), 1);
        env.frame_stats.record_primitives(
            stream.quad_count,
            stream.triangle_count,
            stream.glyph_count,
        );
        env.input_state.store_layout(entity, layout);
    }
    env.input_state.retain_layouts(env.canvas_order);
    env.debugger
        .record_style_traces(style_engine, &all_entities);
    env.debugger
        .copy_binding_diagnostics_from(binding_diagnostics);
    sync_budget_warning_strings(env.warnings, &mut env.debugger.budget_warnings);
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
        let layout =
            solve_canvas_with_profile(&mut solver, &world, canvas, &ctx, &tracker, None, &mut dbg);
        let stream_ctx = UiDrawStreamContext::new(&measurer);
        let _stream = emit_stream_with_profile(&world, &layout, &stream_ctx, &tracker, &mut dbg);

        assert!(dbg.cpu_profiler.cost_for(canvas).is_some());
        assert!(dbg.cpu_profiler.cost_for(child).is_some());
    }
}
