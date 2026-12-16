// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Minimal headless [`UiTestDriver`] orchestrating ECS UI hierarchy construction, dirty-reason
//! capture, `taffy` + `RectTransform` layout evaluation, pointer hit-testing, and finiteness checks.

use crate::golden::{LayoutTreeSnapshot, UiGoldenSnapshot};
use ae_ecs::{Entity, World};
use ae_plugin_api::{Parent, UiCanvas, UiDirtyFlags, UiElement, UiLayoutDirection, UiRect, UiText};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::layout_solver::{
    SafeAreaInsets, SolvedCanvasLayout, SolvedNodeLayout, UiLayoutSolveContext, UiLayoutSolver,
};
use ae_ui_core::rich_text::UiTextOptions;
use ae_ui_core::stats::UiFrameStats;
use ae_ui_core::trace::UiInspectorTrace;
use ae_ui_core::traits::UiTextMeasurer;
use ae_ui_reactive::draw_stream::{
    ResolvedUiDrawStream, UiDrawStreamContext, build_resolved_draw_stream,
};
use std::fmt;

/// Structural or floating-point invariant failure detected across a [`SolvedCanvasLayout`].
#[derive(Debug, Clone, PartialEq)]
pub struct UiLayoutInvariantViolation {
    /// Entity owning the malformed field (`None` for canvas-level properties such as scale).
    pub entity: Option<Entity>,
    /// Human-readable description of the violated invariant.
    pub detail: &'static str,
}

impl fmt::Display for UiLayoutInvariantViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.entity {
            Some(entity) => write!(
                f,
                "UI layout invariant violated on entity {}: {}",
                entity.to_bits().get(),
                self.detail
            ),
            None => write!(f, "UI layout invariant violated: {}", self.detail),
        }
    }
}

/// Headless, deterministic driver for authoring, stepping, hit-testing, and validating UI trees (`v0`).
///
/// Forms the early verification harness for `U1.5` and scales cleanly to `InputReplay` (`U2.4`)
/// and full end-to-end DSL scenarios (`U6.1`).
pub struct UiTestDriver {
    world: World,
    solver: UiLayoutSolver,
    dirty_tracker: UiDirtyTracker,
    trace: UiInspectorTrace,
    stats: UiFrameStats,
    viewport_rect: UiRect,
    safe_area: SafeAreaInsets,
    dpi_scale: f32,
    default_direction: UiLayoutDirection,
    last_layout: SolvedCanvasLayout,
}

impl UiTestDriver {
    /// Creates a new headless driver sized to `(viewport_width, viewport_height)` logical pixels.
    #[must_use]
    pub fn new(viewport_width: f32, viewport_height: f32) -> Self {
        Self {
            world: World::new(),
            solver: UiLayoutSolver::new(),
            dirty_tracker: UiDirtyTracker::new(),
            trace: UiInspectorTrace::new(),
            stats: UiFrameStats::default(),
            viewport_rect: UiRect {
                min_x: 0.0,
                min_y: 0.0,
                max_x: viewport_width,
                max_y: viewport_height,
            },
            safe_area: SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: UiLayoutDirection::Ltr,
            last_layout: SolvedCanvasLayout::default(),
        }
    }

    /// Configures simulated platform safe-area insets (notches, rounded corners, keyboard).
    pub fn set_safe_area(&mut self, safe_area: SafeAreaInsets) {
        self.safe_area = safe_area;
    }

    /// Configures physical display DPI ratio (`pixels_per_point`).
    pub fn set_dpi_scale(&mut self, dpi_scale: f32) {
        self.dpi_scale = dpi_scale;
    }

    /// Configures root inherited writing/layout direction (`Ltr` or `Rtl`).
    pub fn set_default_direction(&mut self, direction: UiLayoutDirection) {
        self.default_direction = direction;
    }

    /// Updates the logical viewport extent without mutating child entities.
    pub fn set_viewport_size(&mut self, width: f32, height: f32) {
        self.viewport_rect = UiRect {
            min_x: 0.0,
            min_y: 0.0,
            max_x: width,
            max_y: height,
        };
    }

    /// Borrows the internal ECS world.
    #[must_use]
    pub const fn world(&self) -> &World {
        &self.world
    }

    /// Mutably borrows the internal ECS world for attaching specialized components.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Borrows the dirty tracker.
    #[must_use]
    pub const fn dirty_tracker(&self) -> &UiDirtyTracker {
        &self.dirty_tracker
    }

    /// Mutably borrows the dirty tracker.
    pub fn dirty_tracker_mut(&mut self) -> &mut UiDirtyTracker {
        &mut self.dirty_tracker
    }

    /// Borrows the latest diagnostic trace (`dirty_reasons`, `last_hit_test_path`).
    #[must_use]
    pub const fn trace(&self) -> &UiInspectorTrace {
        &self.trace
    }

    /// Borrows the latest solved canvas layout snapshot.
    #[must_use]
    pub const fn last_layout(&self) -> &SolvedCanvasLayout {
        &self.last_layout
    }

    /// Borrows accumulated per-frame UI statistics.
    #[must_use]
    pub const fn stats(&self) -> &UiFrameStats {
        &self.stats
    }

    /// Spawns a root [`UiCanvas`] entity initialized with dirty tracking flags.
    pub fn spawn_canvas(&mut self, canvas: UiCanvas) -> Entity {
        let entity = self.world.spawn((canvas, UiDirtyFlags::clean()));
        self.dirty_tracker.mark_dirty(
            &mut self.world,
            entity,
            UiDirtyFlags::all(),
            DirtyReason::InitialSpawn,
        );
        entity
    }

    /// Spawns a child [`UiElement`] under `parent` and records [`DirtyReason::InitialSpawn`].
    pub fn spawn_element(&mut self, parent: Entity, element: UiElement) -> Entity {
        let entity = self
            .world
            .spawn((Parent(parent), element, UiDirtyFlags::clean()));
        self.dirty_tracker.mark_dirty(
            &mut self.world,
            entity,
            UiDirtyFlags::all(),
            DirtyReason::InitialSpawn,
        );
        entity
    }

    /// Spawns a child text node under `parent` with optional Rich Text shaping flags.
    pub fn spawn_text(
        &mut self,
        parent: Entity,
        element: UiElement,
        text: UiText,
        options: Option<UiTextOptions>,
    ) -> Entity {
        let entity = match options {
            Some(opts) => {
                self.world
                    .spawn((Parent(parent), element, text, opts, UiDirtyFlags::clean()))
            }
            None => self
                .world
                .spawn((Parent(parent), element, text, UiDirtyFlags::clean())),
        };
        self.dirty_tracker.mark_dirty(
            &mut self.world,
            entity,
            UiDirtyFlags::all(),
            DirtyReason::InitialSpawn,
        );
        entity
    }

    /// Records explicit invalidation flags and causal reason on `entity`.
    pub fn mark_dirty(
        &mut self,
        entity: Entity,
        flags: UiDirtyFlags,
        reason: DirtyReason,
    ) -> Option<Entity> {
        self.dirty_tracker
            .mark_dirty(&mut self.world, entity, flags, reason)
    }

    /// Captures active dirty reasons into `trace`, solves layout for `canvas`, updates `stats`,
    /// and resets dirty flags on the ECS world.
    pub fn step_layout(
        &mut self,
        canvas: Entity,
        measurer: &dyn UiTextMeasurer,
    ) -> &SolvedCanvasLayout {
        let ctx = UiLayoutSolveContext {
            viewport_rect: self.viewport_rect,
            safe_area: self.safe_area,
            dpi_scale: self.dpi_scale,
            default_direction: self.default_direction,
            text_measurer: measurer,
        };
        let solved = self.solver.solve_canvas(&self.world, canvas, &ctx);
        self.trace
            .record_dirty_snapshot(&self.dirty_tracker, solved.ordered_entities());
        self.stats.reset_frame();
        let rebuilds = u32::from(self.dirty_tracker.has_any_dirty() || !solved.is_empty());
        self.stats.record_layout_pass(solved.len(), rebuilds);
        self.last_layout = solved;
        self.dirty_tracker.clear_all(&mut self.world);
        &self.last_layout
    }

    /// Performs a traced pointer hit test at `[x, y]` against the latest solved layout.
    pub fn hit_test(&mut self, pointer: [f32; 2]) -> Option<Entity> {
        self.trace
            .record_hit_test(&self.world, &self.last_layout, pointer)
    }

    /// Emits a deterministic headless [`ResolvedUiDrawStream`] for the latest solved layout.
    #[must_use]
    pub fn build_draw_stream(&self, measurer: &dyn UiTextMeasurer) -> ResolvedUiDrawStream {
        build_resolved_draw_stream(
            &self.world,
            &self.last_layout,
            &UiDrawStreamContext::new(measurer),
        )
    }

    /// Captures a canonical, digest-sealed [`UiGoldenSnapshot`] of the current solved layout and
    /// [`ResolvedUiDrawStream`] at `frame_index`.
    #[must_use]
    pub fn capture_golden_snapshot(
        &self,
        frame_index: u64,
        measurer: &dyn UiTextMeasurer,
    ) -> UiGoldenSnapshot {
        let layout_tree = LayoutTreeSnapshot::from_solved(&self.world, &self.last_layout);
        let draw_stream = self.build_draw_stream(measurer);
        UiGoldenSnapshot::seal(frame_index, layout_tree, draw_stream, self.stats)
    }

    /// Returns the solved visual rectangle for `entity` from the latest layout step.
    #[must_use]
    pub fn node_rect(&self, entity: Entity) -> Option<UiRect> {
        self.last_layout.get(entity).map(|node| node.rect)
    }

    /// Validates that every solved node and canvas property is strictly finite (`!NaN`, `!inf`)
    /// and satisfies non-inverted rectangle invariants (`min <= max`).
    pub fn verify_layout_invariants(&self) -> Result<(), UiLayoutInvariantViolation> {
        if !self.last_layout.canvas_scale_factor.is_finite() {
            return Err(UiLayoutInvariantViolation {
                entity: self.last_layout.canvas_entity,
                detail: "canvas_scale_factor is non-finite",
            });
        }
        for &entity in self.last_layout.ordered_entities() {
            let Some(node) = self.last_layout.get(entity) else {
                continue;
            };
            validate_solved_node(node)?;
        }
        Ok(())
    }
}

fn validate_solved_node(node: &SolvedNodeLayout) -> Result<(), UiLayoutInvariantViolation> {
    if !rect_is_finite_and_ordered(node.rect) {
        return Err(UiLayoutInvariantViolation {
            entity: Some(node.entity),
            detail: "solved visual rect is non-finite or inverted",
        });
    }
    if !rect_is_finite_and_ordered(node.hit_test_rect) {
        return Err(UiLayoutInvariantViolation {
            entity: Some(node.entity),
            detail: "solved hit_test_rect is non-finite or inverted",
        });
    }
    if !node.resolved_alpha.is_finite()
        || !node.render_transform.translation[0].is_finite()
        || !node.render_transform.translation[1].is_finite()
        || !node.render_transform.scale[0].is_finite()
        || !node.render_transform.scale[1].is_finite()
        || !node.render_transform.rotation_deg.is_finite()
        || !node.render_transform.shear[0].is_finite()
        || !node.render_transform.shear[1].is_finite()
        || !node.render_transform.pivot[0].is_finite()
        || !node.render_transform.pivot[1].is_finite()
    {
        return Err(UiLayoutInvariantViolation {
            entity: Some(node.entity),
            detail: "resolved alpha or render_transform field is non-finite",
        });
    }
    Ok(())
}

const fn rect_is_finite_and_ordered(rect: UiRect) -> bool {
    rect.min_x.is_finite()
        && rect.min_y.is_finite()
        && rect.max_x.is_finite()
        && rect.max_y.is_finite()
        && rect.min_x <= rect.max_x
        && rect.min_y <= rect.max_y
}
