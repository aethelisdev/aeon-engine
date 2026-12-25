// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! High-level fluent DSL assertions and interaction helpers layered directly onto [`UiTestDriver`].
//!
//! Keeps end-to-end tests concise and strictly deterministic without coupling `ae-ui-test` to
//! concrete runtime widget or windowing crates.

use super::driver::{UiLayoutInvariantViolation, UiTestDriver};
use crate::golden::{UiGoldenDiff, UiGoldenError, UiGoldenSnapshot, compare_golden_snapshots};
use ae_ecs::Entity;
use ae_plugin_api::{UiDirtyFlags, UiElement, UiRect, UiText};
use ae_ui_core::dirty::DirtyReason;
use ae_ui_core::input_feel::{ScrollAxisState, ScrollFeelConfig};
use ae_ui_core::layout_solver::SafeAreaInsets;
use ae_ui_core::reflection::{UiPropertyValue, UiWidgetRegistry};
use ae_ui_core::split_screen::{
    UiPlayerViewport, UiSplitScreenLayout, compute_split_screen_viewports,
};
use ae_ui_core::text_edit::{UiImeEvent, UiTextEditConfig, UiTextEditState, UiTextInputCommand};
use ae_ui_core::traits::{MemoryClipboard, UiFeedbackQueue, UiTextMeasurer};
use ae_ui_reactive::binding::{UiBindingEngine, UiBindingStepReport};

/// Screen-stack transition operation executed by [`UiTestDriver::flow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiDslFlowOp<'a> {
    /// Pushes `screen_id` onto the top of the screen stack.
    Push(&'a str),
    /// Pops the top screen when `stack.len() > 1`.
    Pop,
    /// Replaces the top screen with `screen_id` (or pushes if empty).
    Replace(&'a str),
}

/// Lightweight accessibility snapshot returned by [`UiTestDriver::accesskit`].
#[derive(Debug, Clone, PartialEq)]
pub struct UiDslA11ySnapshot {
    /// Target UI entity handle.
    pub entity: Entity,
    /// Whether the solved node is visible in the active layout.
    pub visible: bool,
    /// Solved visual bounds in logical pixels.
    pub bounds: UiRect,
    /// Resolved text label when a [`UiText`] component is present.
    pub label: Option<String>,
    /// Whether the node accepts pointer/focus interaction.
    pub raycast_target: bool,
}

/// Checks whether `rtl` horizontally mirrors `ltr` across `[0.0, container_width]` within `eps`.
#[must_use]
pub fn is_rtl_mirrored(ltr: UiRect, rtl: UiRect, container_width: f32, eps: f32) -> bool {
    if !container_width.is_finite() || !eps.is_finite() || eps < 0.0 {
        return false;
    }
    let expected_min_x = container_width - ltr.max_x;
    let expected_max_x = container_width - ltr.min_x;
    (rtl.min_x - expected_min_x).abs() <= eps
        && (rtl.max_x - expected_max_x).abs() <= eps
        && (rtl.min_y - ltr.min_y).abs() <= eps
        && (rtl.max_y - ltr.max_y).abs() <= eps
}

impl UiTestDriver {
    /// Performs a traced pointer hit-test at `pointer` and returns the winning entity, if any.
    pub fn click_at(&mut self, pointer: [f32; 2]) -> Option<Entity> {
        self.hit_test(pointer)
    }

    /// Commits UTF-8 text into `entity`'s [`UiText`] component and marks layout+paint dirty.
    ///
    /// Returns `false` when `entity` lacks a [`UiText`] component.
    pub fn type_text(&mut self, entity: Entity, text: &str) -> bool {
        let updated = self
            .world_mut()
            .get_mut::<UiText>(entity)
            .map(|ui_text| {
                ui_text.text.clear();
                ui_text.text.push_str(text);
            })
            .is_ok();
        if updated {
            let _ = self.mark_dirty(
                entity,
                UiDirtyFlags {
                    layout_dirty: true,
                    paint_dirty: true,
                    ..UiDirtyFlags::clean()
                },
                DirtyReason::TextChanged,
            );
        }
        updated
    }

    /// Asserts that `entity`'s solved visual rectangle matches `expected` within `eps` pixels.
    pub fn assert_rect_approx(
        &self,
        entity: Entity,
        expected: UiRect,
        eps: f32,
    ) -> Result<(), UiLayoutInvariantViolation> {
        let Some(actual) = self.node_rect(entity) else {
            return Err(UiLayoutInvariantViolation {
                entity: Some(entity),
                detail: "entity missing from solved layout",
            });
        };
        let within = eps.is_finite()
            && eps >= 0.0
            && (actual.min_x - expected.min_x).abs() <= eps
            && (actual.min_y - expected.min_y).abs() <= eps
            && (actual.max_x - expected.max_x).abs() <= eps
            && (actual.max_y - expected.max_y).abs() <= eps;
        if within {
            Ok(())
        } else {
            Err(UiLayoutInvariantViolation {
                entity: Some(entity),
                detail: "solved visual rect diverged beyond epsilon",
            })
        }
    }

    /// Simulates a hold-to-confirm gesture at `pointer` across fixed virtual ticks.
    ///
    /// Returns the winning entity once accumulated hold time reaches `required_secs`, or `None`
    /// if the hit target changes, misses, or inputs are non-finite / non-positive.
    pub fn hold_confirm(
        &mut self,
        pointer: [f32; 2],
        required_secs: f32,
        step_dt: f32,
        max_steps: u32,
    ) -> Option<Entity> {
        if !required_secs.is_finite()
            || !step_dt.is_finite()
            || required_secs <= 0.0
            || step_dt <= 0.0
        {
            return None;
        }
        let target = self.hit_test(pointer)?;
        let mut elapsed = 0.0_f32;
        for _ in 0..max_steps {
            if self.hit_test(pointer) != Some(target) {
                return None;
            }
            elapsed += step_dt;
            if elapsed + 1e-5 >= required_secs {
                return Some(target);
            }
        }
        None
    }

    /// Moves focus geometrically from `current` toward normalized `direction` among visible,
    /// raycast-enabled solved nodes inside the latest layout.
    #[must_use]
    pub fn focus_move(&self, current: Entity, direction: [f32; 2]) -> Option<Entity> {
        let len_sq = direction[0] * direction[0] + direction[1] * direction[1];
        if !len_sq.is_finite() || len_sq <= 1e-6 {
            return None;
        }
        let len = len_sq.sqrt();
        let dir = [direction[0] / len, direction[1] / len];
        let origin = rect_center(self.node_rect(current)?);
        let mut best: Option<(Entity, f32)> = None;
        for &ent in self.last_layout().ordered_entities() {
            if ent == current {
                continue;
            }
            let Some(node) = self.last_layout().get(ent) else {
                continue;
            };
            if !node.visible
                || !self
                    .world()
                    .get_copied::<UiElement>(ent)
                    .is_ok_and(|e| e.raycast_target)
            {
                continue;
            }
            let c = rect_center(node.rect);
            let dx = c[0] - origin[0];
            let dy = c[1] - origin[1];
            let proj = dx * dir[0] + dy * dir[1];
            if proj <= 1e-3 {
                continue;
            }
            let perp = (dx * dir[1] - dy * dir[0]).abs();
            let score = proj + perp * 2.0;
            if best.is_none_or(|(_, best_score)| score < best_score) {
                best = Some((ent, score));
            }
        }
        best.map(|(ent, _)| ent)
    }

    /// Applies `delta_px` onto `axis`, steps scroll physics by `dt_secs`, and returns the offset.
    pub fn scroll(
        &self,
        axis: &mut ScrollAxisState,
        delta_px: f32,
        dt_secs: f32,
        config: &ScrollFeelConfig,
        reduce_motion: bool,
    ) -> f32 {
        if delta_px.is_finite() {
            axis.offset += delta_px;
        }
        let _ = axis.step(dt_secs, config, &[], reduce_motion);
        axis.offset
    }

    /// Hit-tests both endpoints of a pointer drag gesture, returning `(source, drop_target)`.
    pub fn drag_drop(
        &mut self,
        start: [f32; 2],
        end: [f32; 2],
    ) -> (Option<Entity>, Option<Entity>) {
        (self.hit_test(start), self.hit_test(end))
    }

    /// Steps real [`UiTextEditState`] IME composition (`Preedit`, optional `Commit`) onto `entity`.
    ///
    /// Preserves committed text in `edit_state.text` while rendering uncommitted `preedit` in the
    /// visual [`UiText`] label (and syncing committed text back onto `UiTextInput` when present).
    /// Returns `false` when `entity` lacks both [`UiText`] and [`ae_plugin_api::UiTextInput`].
    pub fn type_ime_composed(
        &mut self,
        entity: Entity,
        edit_state: &mut UiTextEditState,
        preedit: &str,
        commit: Option<&str>,
        config: &UiTextEditConfig,
    ) -> bool {
        if !self.world().has::<UiText>(entity)
            && !self.world().has::<ae_plugin_api::UiTextInput>(entity)
        {
            return false;
        }
        let mut clipboard = MemoryClipboard::default();
        let mut feedback = UiFeedbackQueue::default();
        let cursor = (!preedit.is_empty()).then_some((0, preedit.len()));
        let _ = edit_state.step(
            UiTextInputCommand::Ime(UiImeEvent::Preedit {
                text: preedit.to_string(),
                cursor_bytes: cursor,
            }),
            config,
            &mut clipboard,
            &mut feedback,
        );
        if let Some(final_text) = commit {
            let _ = edit_state.step(
                UiTextInputCommand::Ime(UiImeEvent::Commit(final_text.to_string())),
                config,
                &mut clipboard,
                &mut feedback,
            );
        }
        let display = edit_state.render_display_text(config);
        let mut changed = false;
        if let Ok(ui_text) = self.world_mut().get_mut::<UiText>(entity) {
            ui_text.text = display;
            changed = true;
        }
        if let Ok(input) = self
            .world_mut()
            .get_mut::<ae_plugin_api::UiTextInput>(entity)
        {
            input.text.clone_from(&edit_state.text);
            changed = true;
        }
        if changed {
            let _ = self.mark_dirty(
                entity,
                UiDirtyFlags {
                    layout_dirty: true,
                    paint_dirty: true,
                    ..UiDirtyFlags::clean()
                },
                DirtyReason::TextChanged,
            );
        }
        changed
    }

    /// Applies UTF-8 IME `preedit` and optional `commit` onto `entity` via [`Self::type_ime_composed`],
    /// seeding a transient [`UiTextEditState`] from the entity's current text buffer.
    pub fn type_ime(&mut self, entity: Entity, preedit: &str, commit: Option<&str>) -> bool {
        let existing = self
            .world()
            .get_cloned::<ae_plugin_api::UiTextInput>(entity)
            .map(|inp| inp.text)
            .or_else(|_| self.world().get_cloned::<UiText>(entity).map(|t| t.text))
            .unwrap_or_default();
        let mut edit_state = UiTextEditState::with_text(existing);
        let config = UiTextEditConfig::default();
        self.type_ime_composed(entity, &mut edit_state, preedit, commit, &config)
    }

    /// Writes `value` into `engine`'s ViewModel `vm_name[key]` and runs binding evaluation.
    pub fn viewmodel(
        &mut self,
        engine: &mut UiBindingEngine,
        vm_name: &str,
        key: &str,
        value: UiPropertyValue,
        registry: &UiWidgetRegistry,
    ) -> UiBindingStepReport {
        let _ = engine.get_or_create_view_model_mut(vm_name).set(key, value);
        let world = self.world_mut();
        engine.evaluate(world, registry, None)
    }

    /// Applies a lightweight DAG-safe screen-stack operation onto `stack`, returning the active top ID.
    ///
    /// Architectural boundary: `ae-ui-test` intentionally sits below `ae-ui-flow` in the workspace
    /// DAG (zero circular dependency on runtime widgets/flow). For full transition, guard, and
    /// lifecycle verification against `UiScreenFlowController`, use the integration tests in `ae_ui`.
    pub fn flow(&self, stack: &mut Vec<String>, op: UiDslFlowOp<'_>) -> Option<String> {
        match op {
            UiDslFlowOp::Push(screen_id) => stack.push(screen_id.to_string()),
            UiDslFlowOp::Pop if stack.len() > 1 => {
                let _ = stack.pop();
            }
            UiDslFlowOp::Pop => {}
            UiDslFlowOp::Replace(screen_id) => {
                if let Some(top) = stack.last_mut() {
                    top.clear();
                    top.push_str(screen_id);
                } else {
                    stack.push(screen_id.to_string());
                }
            }
        }
        stack.last().cloned()
    }

    /// Resolves the [`UiPlayerViewport`] slice for `player_index` under `layout`.
    #[must_use]
    pub fn split_screen(
        &self,
        screen_size: [f32; 2],
        layout: UiSplitScreenLayout,
        safe_area: SafeAreaInsets,
        player_index: u8,
    ) -> Option<UiPlayerViewport> {
        compute_split_screen_viewports(layout, screen_size, safe_area)
            .into_iter()
            .find(|vp| vp.player_index == player_index)
    }

    /// Returns a headless accessibility snapshot for `entity` from the latest solved layout.
    #[must_use]
    pub fn accesskit(&self, entity: Entity) -> Option<UiDslA11ySnapshot> {
        let node = self.last_layout().get(entity)?;
        let label = self
            .world()
            .get_cloned::<UiText>(entity)
            .ok()
            .map(|t| t.text);
        let raycast_target = self
            .world()
            .get_copied::<UiElement>(entity)
            .is_ok_and(|e| e.raycast_target);
        Some(UiDslA11ySnapshot {
            entity,
            visible: node.visible,
            bounds: node.rect,
            label,
            raycast_target,
        })
    }

    /// Captures a canonical golden snapshot at `frame_index` and compares it against `expected`
    /// within `float_epsilon`.
    pub fn verify_golden_matches(
        &self,
        expected: &UiGoldenSnapshot,
        frame_index: u64,
        float_epsilon: f32,
        measurer: &dyn UiTextMeasurer,
    ) -> Result<UiGoldenDiff, UiGoldenError> {
        let actual = self.capture_golden_snapshot(frame_index, measurer);
        compare_golden_snapshots(expected, &actual, float_epsilon)
    }
}

const fn rect_center(rect: UiRect) -> [f32; 2] {
    [
        (rect.min_x + rect.max_x) * 0.5,
        (rect.min_y + rect.max_y) * 0.5,
    ]
}
