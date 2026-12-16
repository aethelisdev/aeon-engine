// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! High-scale virtualized list/grid offset indexing powered by an $O(\log N)$ `f64`-precision
//! Fenwick (Binary Indexed) prefix-sum tree supporting both fixed and variable item extents.

use serde::{Deserialize, Serialize};

/// Primary scroll axis for a [`UiVirtualListController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VirtualListOrientation {
    /// Vertically scrolling rows (supports multi-column grids when `cross_axis_count > 1`).
    #[default]
    Vertical,
    /// Horizontally scrolling columns (supports multi-row grids when `cross_axis_count > 1`).
    Horizontal,
}

/// Sizing policy determining how item extents along the scroll axis are indexed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum VirtualListItemSizeMode {
    /// Every item shares fixed `[width, height]` dimensions; `cross_axis_count` enables TileView grids.
    Fixed {
        /// Item `[width, height]` in logical pixels.
        item_size: [f32; 2],
        /// Number of items packed per row/column (`>= 1`).
        cross_axis_count: u32,
    },
    /// Dynamically sized rows/items initialized to `estimated_extent` and refined as items measure.
    Variable {
        /// Default initial main-axis extent in pixels assigned to unmeasured items.
        estimated_extent: f32,
    },
}

impl Default for VirtualListItemSizeMode {
    fn default() -> Self {
        Self::Fixed {
            item_size: [200.0, 36.0],
            cross_axis_count: 1,
        }
    }
}

/// Descriptor for one active pooled visual slot produced by [`UiVirtualListController::compute_visible_slots`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualSlotAssignment {
    /// Logical data item index bound to this pooled widget slot.
    pub item_index: usize,
    /// Cross-axis lane index (`0` for single-column lists; `0..cross_axis_count` for grids).
    pub lane_index: usize,
    /// Distance in pixels from the start of list content along the scroll axis.
    pub main_offset: f32,
    /// Main-axis pixel extent of this item.
    pub main_extent: f32,
}

/// $O(\log N)$ Fenwick prefix-sum tree maintaining item main-axis extents in `f64` precision to
/// prevent cumulative floating-point drift across 10,000+ variable-height rows.
#[derive(Debug, Clone, Default)]
pub struct FenwickExtentTree {
    extents: Vec<f32>,
    tree: Vec<f64>,
    total_extent: f64,
}

impl FenwickExtentTree {
    /// Creates an empty Fenwick extent tree.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Rebuilds all `item_count` entries to `initial_extent` in $O(N)$ linear time.
    ///
    /// Clamps negative or non-finite extents safely to `0.0`.
    pub fn rebuild(&mut self, item_count: usize, initial_extent: f32) {
        let clamped = sanitize_extent(initial_extent);
        self.extents.clear();
        self.extents.resize(item_count, clamped);
        self.tree.clear();
        self.tree.resize(item_count + 1, 0.0);

        let val = f64::from(clamped);
        for i in 1..=item_count {
            self.tree[i] += val;
            let parent = i + i.isolate_lowest_one();
            if parent <= item_count {
                let cur = self.tree[i];
                self.tree[parent] += cur;
            }
        }
        self.total_extent = val * (item_count as f64);
    }

    /// Rebuilds the tree directly from an explicit slice of per-item extents in $O(N)$ time.
    pub fn rebuild_from_extents(&mut self, extents: &[f32]) {
        let n = extents.len();
        self.extents.clear();
        self.extents.reserve(n);
        self.tree.clear();
        self.tree.resize(n + 1, 0.0);
        let mut total = 0.0_f64;

        for (idx, &raw) in extents.iter().enumerate() {
            let clean = sanitize_extent(raw);
            self.extents.push(clean);
            let val = f64::from(clean);
            total += val;
            let tree_idx = idx + 1;
            self.tree[tree_idx] += val;
            let parent = tree_idx + tree_idx.isolate_lowest_one();
            if parent <= n {
                let cur = self.tree[tree_idx];
                self.tree[parent] += cur;
            }
        }
        self.total_extent = total;
    }

    /// Updates the extent of item `index` to `new_extent` in $O(\log N)$ time.
    ///
    /// Returns the old sanitized extent on success, or `None` when `index` is out of bounds.
    pub fn update_extent(&mut self, index: usize, new_extent: f32) -> Option<f32> {
        let old = *self.extents.get(index)?;
        let clean = sanitize_extent(new_extent);
        if (clean - old).abs() <= f32::EPSILON {
            return Some(old);
        }
        self.extents[index] = clean;
        let delta = f64::from(clean) - f64::from(old);
        self.total_extent = (self.total_extent + delta).max(0.0);
        let n = self.extents.len();
        let mut i = index + 1;
        while i <= n {
            self.tree[i] += delta;
            i += i.isolate_lowest_one();
        }
        Some(old)
    }

    /// Returns the number of indexed items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.extents.len()
    }

    /// Returns `true` when zero items are indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.extents.is_empty()
    }

    /// Returns the stored extent of `index`, or `0.0` when out of bounds.
    #[must_use]
    pub fn extent_of(&self, index: usize) -> f32 {
        self.extents.get(index).copied().unwrap_or(0.0)
    }

    /// Returns the prefix sum `[0..index)` offset in logical pixels in $O(\log N)$ time.
    ///
    /// Clamps indices `>= self.len()` to [`Self::total_extent`].
    #[must_use]
    pub fn offset_of(&self, index: usize) -> f32 {
        let clamped = index.min(self.extents.len());
        if clamped == self.extents.len() {
            return self.total_extent();
        }
        let mut sum = 0.0_f64;
        let mut i = clamped;
        while i > 0 {
            sum += self.tree[i];
            i -= i.isolate_lowest_one();
        }
        sum.max(0.0) as f32
    }

    /// Returns the total summed content extent across all items.
    #[must_use]
    pub fn total_extent(&self) -> f32 {
        self.total_extent.max(0.0) as f32
    }

    /// Binary-lifts the Fenwick tree in $O(\log N)$ time to find the first item index whose
    /// trailing edge exceeds `scroll_offset`.
    #[must_use]
    pub fn find_index_at_offset(&self, scroll_offset: f32) -> usize {
        let n = self.extents.len();
        if n == 0 || !scroll_offset.is_finite() || scroll_offset <= 0.0 {
            return 0;
        }
        let target = f64::from(scroll_offset);
        if target >= self.total_extent {
            return n.saturating_sub(1);
        }

        let mut pos = 0usize;
        let mut acc = 0.0_f64;
        let mut bit = highest_power_of_two_le(n);
        while bit > 0 {
            let next = pos + bit;
            if next <= n && acc + self.tree[next] <= target {
                acc += self.tree[next];
                pos = next;
            }
            bit >>= 1;
        }
        pos.min(n - 1)
    }
}

#[inline]
fn sanitize_extent(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

#[inline]
const fn highest_power_of_two_le(n: usize) -> usize {
    if n == 0 {
        0
    } else {
        1usize << (usize::BITS - 1 - n.leading_zeros())
    }
}

/// Stateless/retained virtual scroll windowing controller computing only visible item slots
/// (plus overscan) without allocating or keeping offscreen ECS widget nodes alive.
#[derive(Debug, Clone)]
pub struct UiVirtualListController {
    /// Scroll axis orientation.
    pub orientation: VirtualListOrientation,
    /// Fixed grid vs variable-extent Fenwick sizing policy.
    pub size_mode: VirtualListItemSizeMode,
    /// Gap in logical pixels inserted between consecutive items along the scroll axis.
    pub item_spacing: f32,
    /// Number of extra items materialized before/after the visible viewport bounds.
    pub overscan_items: usize,
    /// Current scroll offset along the main axis in `[0.0, max_scroll]`.
    pub scroll_offset: f32,
    item_count: usize,
    fenwick: FenwickExtentTree,
}

impl Default for UiVirtualListController {
    fn default() -> Self {
        Self::new(
            VirtualListOrientation::Vertical,
            VirtualListItemSizeMode::default(),
        )
    }
}

impl UiVirtualListController {
    /// Creates a new virtual list controller with `overscan_items = 2`.
    #[must_use]
    pub fn new(orientation: VirtualListOrientation, size_mode: VirtualListItemSizeMode) -> Self {
        Self {
            orientation,
            size_mode,
            item_spacing: 0.0,
            overscan_items: 2,
            scroll_offset: 0.0,
            item_count: 0,
            fenwick: FenwickExtentTree::new(),
        }
    }

    /// Sets total dataset count cleanly (`O(1)` in fixed mode, `O(N)` initial rebuild in variable mode).
    pub fn set_item_count(&mut self, count: usize) {
        self.item_count = count;
        if let VirtualListItemSizeMode::Variable { estimated_extent } = self.size_mode {
            let stride = sanitize_extent(estimated_extent) + sanitize_extent(self.item_spacing);
            self.fenwick.rebuild(count, stride);
        }
    }

    /// Returns total logical dataset item count tracked by this controller.
    #[must_use]
    pub const fn item_count(&self) -> usize {
        self.item_count
    }

    /// Refines the measured main-axis extent of item `index` in variable-height mode (`O(log N)`).
    pub fn report_measured_item_extent(&mut self, index: usize, extent: f32) {
        if matches!(self.size_mode, VirtualListItemSizeMode::Variable { .. }) {
            let stride = sanitize_extent(extent) + sanitize_extent(self.item_spacing);
            let _ = self.fenwick.update_extent(index, stride);
        }
    }

    /// Returns total scrollable content extent along the main axis.
    #[must_use]
    pub fn total_content_extent(&self) -> f32 {
        if self.item_count == 0 {
            return 0.0;
        }
        let spacing = sanitize_extent(self.item_spacing);
        match self.size_mode {
            VirtualListItemSizeMode::Fixed {
                item_size,
                cross_axis_count,
            } => {
                let lanes = cross_axis_count.max(1) as usize;
                let lines = self.item_count.div_ceil(lanes);
                let step = match self.orientation {
                    VirtualListOrientation::Vertical => sanitize_extent(item_size[1]),
                    VirtualListOrientation::Horizontal => sanitize_extent(item_size[0]),
                };
                if lines == 0 {
                    0.0
                } else {
                    (lines as f32) * step + ((lines - 1) as f32) * spacing
                }
            }
            VirtualListItemSizeMode::Variable { .. } => {
                (self.fenwick.total_extent() - spacing).max(0.0)
            }
        }
    }

    /// Returns maximum valid scroll offset for a viewport of `viewport_main_extent`.
    #[must_use]
    pub fn max_scroll_offset(&self, viewport_main_extent: f32) -> f32 {
        let vp = sanitize_extent(viewport_main_extent);
        (self.total_content_extent() - vp).max(0.0)
    }

    /// Clamps [`Self::scroll_offset`] safely into `[0.0, max_scroll_offset]`, guarding `NaN`.
    pub fn clamp_scroll(&mut self, viewport_main_extent: f32) {
        if !self.scroll_offset.is_finite() {
            self.scroll_offset = 0.0;
        }
        let max_scroll = self.max_scroll_offset(viewport_main_extent);
        self.scroll_offset = self.scroll_offset.clamp(0.0, max_scroll);
    }

    /// Scrolls the minimum amount required so `item_index` sits inside the visible viewport.
    pub fn scroll_into_view(&mut self, item_index: usize, viewport_main_extent: f32) {
        if item_index >= self.item_count {
            return;
        }
        let vp = sanitize_extent(viewport_main_extent);
        if vp <= 0.0 {
            return;
        }
        let (offset, extent) = self.item_offset_and_extent(item_index);
        if offset < self.scroll_offset {
            self.scroll_offset = offset;
        } else if offset + extent > self.scroll_offset + vp {
            self.scroll_offset = offset + extent - vp;
        }
        self.clamp_scroll(vp);
    }

    /// Computes `[offset, main_extent]` for `item_index`.
    #[must_use]
    pub fn item_offset_and_extent(&self, item_index: usize) -> (f32, f32) {
        if item_index >= self.item_count {
            return (0.0, 0.0);
        }
        let spacing = sanitize_extent(self.item_spacing);
        match self.size_mode {
            VirtualListItemSizeMode::Fixed {
                item_size,
                cross_axis_count,
            } => {
                let lanes = cross_axis_count.max(1) as usize;
                let line = item_index / lanes;
                let extent = match self.orientation {
                    VirtualListOrientation::Vertical => sanitize_extent(item_size[1]),
                    VirtualListOrientation::Horizontal => sanitize_extent(item_size[0]),
                };
                ((line as f32) * (extent + spacing), extent)
            }
            VirtualListItemSizeMode::Variable { .. } => {
                let off = self.fenwick.offset_of(item_index);
                let ext = (self.fenwick.extent_of(item_index) - spacing).max(0.0);
                (off, ext)
            }
        }
    }

    /// Writes currently visible pooled item slots (plus overscan) into caller-owned `out` buffer
    /// so steady-state scrolling triggers zero heap allocations.
    pub fn compute_visible_slots(
        &self,
        viewport_main_extent: f32,
        out: &mut Vec<VirtualSlotAssignment>,
    ) {
        out.clear();
        let vp = sanitize_extent(viewport_main_extent);
        if self.item_count == 0 || vp <= 0.0 {
            return;
        }
        let scroll = if self.scroll_offset.is_finite() {
            self.scroll_offset.max(0.0)
        } else {
            0.0
        };
        match self.size_mode {
            VirtualListItemSizeMode::Fixed {
                item_size,
                cross_axis_count,
            } => {
                self.collect_fixed_slots(item_size, cross_axis_count, scroll, vp, out);
            }
            VirtualListItemSizeMode::Variable { .. } => {
                self.collect_variable_slots(scroll, vp, out);
            }
        }
    }

    fn collect_fixed_slots(
        &self,
        item_size: [f32; 2],
        cross_axis_count: u32,
        scroll: f32,
        vp: f32,
        out: &mut Vec<VirtualSlotAssignment>,
    ) {
        let lanes = cross_axis_count.max(1) as usize;
        let extent = match self.orientation {
            VirtualListOrientation::Vertical => sanitize_extent(item_size[1]),
            VirtualListOrientation::Horizontal => sanitize_extent(item_size[0]),
        };
        let stride = extent + sanitize_extent(self.item_spacing);
        if stride <= 0.0 {
            return;
        }
        let total_lines = self.item_count.div_ceil(lanes);
        let first_line =
            ((scroll / stride).floor().max(0.0) as usize).saturating_sub(self.overscan_items);
        let last_line = (((scroll + vp) / stride).ceil().max(0.0) as usize)
            .saturating_add(self.overscan_items)
            .min(total_lines);

        for line in first_line..last_line {
            let line_offset = (line as f32) * stride;
            for lane in 0..lanes {
                let item_index = line * lanes + lane;
                if item_index >= self.item_count {
                    break;
                }
                out.push(VirtualSlotAssignment {
                    item_index,
                    lane_index: lane,
                    main_offset: line_offset,
                    main_extent: extent,
                });
            }
        }
    }

    fn collect_variable_slots(&self, scroll: f32, vp: f32, out: &mut Vec<VirtualSlotAssignment>) {
        let spacing = sanitize_extent(self.item_spacing);
        let first_visible = self.fenwick.find_index_at_offset(scroll);
        let start = first_visible.saturating_sub(self.overscan_items);
        let end_target = scroll + vp;
        let end_visible = self.fenwick.find_index_at_offset(end_target);
        let end = (end_visible + 1 + self.overscan_items).min(self.item_count);

        let mut running_offset = self.fenwick.offset_of(start);
        for item_index in start..end {
            let stride = self.fenwick.extent_of(item_index);
            let main_extent = (stride - spacing).max(0.0);
            out.push(VirtualSlotAssignment {
                item_index,
                lane_index: 0,
                main_offset: running_offset,
                main_extent,
            });
            running_offset += stride;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fenwick_10000_variable_items_stress_and_binary_lifting() {
        const COUNT: usize = 10_000;
        let mut ctrl = UiVirtualListController::new(
            VirtualListOrientation::Vertical,
            VirtualListItemSizeMode::Variable {
                estimated_extent: 32.0,
            },
        );
        ctrl.item_spacing = 4.0;
        ctrl.overscan_items = 1;
        ctrl.set_item_count(COUNT);

        // Deterministically assign variable heights across all 10,000 items.
        let mut golden_offsets = Vec::with_capacity(COUNT + 1);
        let mut accum = 0.0_f64;
        golden_offsets.push(0.0_f32);
        for i in 0..COUNT {
            let h = 20.0 + ((i * 7) % 45) as f32;
            ctrl.report_measured_item_extent(i, h);
            accum += f64::from(h + 4.0);
            golden_offsets.push(accum as f32);
        }

        // Verify O(log N) prefix offsets match golden f64 sums across sparse checkpoints.
        for idx in [0, 1, 37, 512, 4095, 7777, 9999] {
            let (got_off, got_ext) = ctrl.item_offset_and_extent(idx);
            let expected_h = 20.0 + ((idx * 7) % 45) as f32;
            assert!((got_ext - expected_h).abs() < 1e-3);
            assert!(
                (got_off - golden_offsets[idx]).abs() < 1e-2,
                "idx={idx}: got {got_off} vs golden {}",
                golden_offsets[idx]
            );
        }

        // Scroll midway through 10,000 items into item #6500 and verify constant-size visible window.
        let target_offset = golden_offsets[6500] + 5.0;
        ctrl.scroll_offset = target_offset;
        let mut slots = Vec::new();
        ctrl.compute_visible_slots(400.0, &mut slots);
        assert!(
            slots.len() <= 25,
            "10,000-item list must materialize only visible viewport + overscan, got {}",
            slots.len()
        );
        assert!(slots.iter().any(|s| s.item_index == 6500));
        assert!(
            slots
                .iter()
                .all(|s| s.main_extent > 0.0 && s.main_offset.is_finite())
        );

        // Negative boundary: NaN scroll and out-of-bounds update must remain safe.
        ctrl.report_measured_item_extent(COUNT + 50, f32::NAN);
        ctrl.scroll_offset = f32::NAN;
        ctrl.clamp_scroll(400.0);
        assert_eq!(ctrl.scroll_offset, 0.0);
    }

    #[test]
    fn test_fixed_tile_grid_scroll_into_view_and_empty_bounds() {
        let mut grid = UiVirtualListController::new(
            VirtualListOrientation::Vertical,
            VirtualListItemSizeMode::Fixed {
                item_size: [100.0, 50.0],
                cross_axis_count: 4,
            },
        );
        let mut slots = Vec::new();
        grid.compute_visible_slots(200.0, &mut slots);
        assert!(slots.is_empty());

        grid.item_spacing = 10.0;
        grid.set_item_count(20); // 5 rows of 4 items: 5*50 + 4*10 = 290px total
        assert!((grid.total_content_extent() - 290.0).abs() < 1e-4);

        grid.scroll_into_view(18, 120.0); // row 4: offset 4*60 = 240..290 -> scroll = 170
        assert!((grid.scroll_offset - 170.0).abs() < 1e-4);
        grid.compute_visible_slots(120.0, &mut slots);
        assert!(
            slots
                .iter()
                .any(|s| s.item_index == 18 && s.lane_index == 2)
        );
    }
}
