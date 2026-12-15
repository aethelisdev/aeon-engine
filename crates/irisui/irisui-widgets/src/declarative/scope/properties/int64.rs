// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 64-Bit Signed Integer Property Scrubbers (`prop_i64`)
//!
//! Provides two-way bound `i64` scalar property scrubbers on [`UiScope`] with explicit bounds
//! clamping and finite float-range guarding for drag scrubbing and inline numeric editing.

use crate::declarative::scope::core::UiScope;
use crate::declarative::widget::{NumericDrag, ScalarResponse};
use std::ops::RangeInclusive;

/// Maximum exact integer magnitude representable cleanly inside `f32` drag scrubbing (`2^24 - 1`).
const MAX_EXACT_F32_INT: i64 = 16_777_215;

impl<'a> UiScope<'a> {
    /// Emits a declarative 64-bit signed integer property scrubber row modifying `value` in-place.
    ///
    /// Evaluates continuous horizontal drag scrubbing and inline numeric keyboard expressions with
    /// zero fractional digits (`decimals: 0`), clamping committed edits within `range`.
    pub fn prop_i64(
        &mut self,
        label: &str,
        value: &mut i64,
        range: RangeInclusive<i64>,
    ) -> ScalarResponse {
        self.prop_i64_styled(label, value, range, None, None)
    }

    /// Emits a declarative 64-bit signed integer property scrubber row with explicit label and box widths.
    ///
    /// Safeguards against inverted `range` inputs or `i64` bounds exceeding `f32` exact integer
    /// representation so non-finite drag states are never produced.
    pub fn prop_i64_styled(
        &mut self,
        label: &str,
        value: &mut i64,
        range: RangeInclusive<i64>,
        label_width: Option<f32>,
        box_width: Option<f32>,
    ) -> ScalarResponse {
        let (raw_min, raw_max) = (*range.start(), *range.end());
        let (safe_min, safe_max) = if raw_min <= raw_max {
            (raw_min, raw_max)
        } else {
            (raw_max, raw_min)
        };
        let drag_min = safe_min.clamp(-MAX_EXACT_F32_INT, MAX_EXACT_F32_INT) as f32;
        let drag_max = safe_max.clamp(-MAX_EXACT_F32_INT, MAX_EXACT_F32_INT) as f32;

        let tag = self.tag_for(label);
        let mut f_val = (*value).clamp(safe_min, safe_max) as f32;
        let mut builder = NumericDrag::new(label, &mut f_val)
            .range(drag_min..=drag_max)
            .speed(1.0)
            .decimals(0)
            .tag(tag);

        if let Some(lw) = label_width {
            builder = builder.label_width(lw);
        }
        if let Some(bw) = box_width {
            builder = builder.box_width(bw);
        }

        let resp = self.add(builder);
        if (resp.changed() || resp.committed()) && f_val.is_finite() {
            let rounded = f_val.round();
            let clamped = if rounded >= i64::MAX as f32 {
                safe_max
            } else if rounded <= i64::MIN as f32 {
                safe_min
            } else {
                (rounded as i64).clamp(safe_min, safe_max)
            };
            *value = clamped;
            self.tree.mark_scope_changed();
        }

        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui_core::{InteractionEvent, Point, Rect, UiTree};

    #[test]
    fn test_prop_i64_renders_and_clamps_inverted_or_bounded_ranges() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let pill_tag = {
            let scope = UiScope::new(&mut tree, root);
            scope.tag_for("Ammo Count")
        };
        tree.tag_rects
            .insert(pill_tag, Rect::new(0.0, 0.0, 80.0, 22.0));

        let mut ammo = 10_i64;
        let drag_right = [(
            pill_tag,
            InteractionEvent::Drag {
                delta: Point::new(50.0, 0.0),
            },
        )];
        {
            let mut scope = UiScope::with_tagged_interactions(&mut tree, root, &drag_right, None);
            let mut changed_cb = None;
            scope
                .prop_i64("Ammo Count", &mut ammo, 0..=25)
                .on_change(|v| changed_cb = Some(v as i64));
            assert!(ammo > 10 && ammo <= 25);
            assert_eq!(changed_cb, Some(ammo));
        }

        // Negative boundary: inverted range (min > max) safely normalizes and preserves finite clamp.
        let mut unbounded = 5_000_000_000_i64;
        let drag_left = [(
            pill_tag,
            InteractionEvent::Drag {
                delta: Point::new(-20.0, 0.0),
            },
        )];
        let mut scope = UiScope::with_tagged_interactions(&mut tree, root, &drag_left, None);
        scope.prop_i64("Ammo Count", &mut unbounded, RangeInclusive::new(100, -10));
        assert!((-10..=100).contains(&unbounded));
    }
}
