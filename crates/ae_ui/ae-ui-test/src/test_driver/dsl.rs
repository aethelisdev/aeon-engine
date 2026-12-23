// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! High-level fluent DSL assertions and interaction helpers layered directly onto [`UiTestDriver`].
//!
//! Keeps end-to-end tests concise and strictly deterministic without coupling `ae-ui-test` to
//! concrete runtime widget or windowing crates.

use super::driver::{UiLayoutInvariantViolation, UiTestDriver};
use crate::golden::{UiGoldenDiff, UiGoldenError, UiGoldenSnapshot, compare_golden_snapshots};
use ae_ecs::Entity;
use ae_plugin_api::{UiDirtyFlags, UiRect, UiText};
use ae_ui_core::dirty::DirtyReason;
use ae_ui_core::traits::UiTextMeasurer;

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
