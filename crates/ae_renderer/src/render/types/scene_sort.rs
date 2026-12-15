// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Draw-Key Contiguity Tracking & Conditional Instance Bucket Sorting
//!
//! Tracks whether extracted [`RenderInstanceItem`] buckets already form contiguous draw-state
//! runs (single-key uniform, non-decreasing sorted, or bounded disjoint run transitions) so
//! [`sort_bucket_if_needed`] skips redundant `O(N log N)` sorting on invariant buckets.

use ae_pbr::RenderInstanceItem;
use rayon::prelude::*;

pub(super) const PARALLEL_SORT_THRESHOLD: usize = 2048;
const MAX_INLINE_RUN_KEYS: usize = 8;

/// Hardware-instancing draw state key.
///
/// Palette-eligible primitive materials share `(double_sided, material_group = 0, texture = None)` so
/// multi-material untextured objects skip CPU sorting and coalesce into one GPU instanced batch.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub(super) struct DrawBatchKey {
    pub is_mirrored: bool,
    pub probe_id: u32,
    pub double_sided: bool,
    pub material_group: u32,
    pub texture: Option<crate::asset::AssetHandle>,
}

/// Stack-only, zero-allocation tracker verifying whether a bucket's draw keys already form
/// contiguous runs acceptable to forward/prepass/shadow batching without sorting.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct BucketRunTracker {
    first_key: Option<DrawBatchKey>,
    last_key: Option<DrawBatchKey>,
    all_uniform: bool,
    is_non_decreasing: bool,
    is_contiguous: bool,
    run_len: u8,
    run_keys: [DrawBatchKey; MAX_INLINE_RUN_KEYS],
}

impl Default for BucketRunTracker {
    #[inline]
    fn default() -> Self {
        Self {
            first_key: None,
            last_key: None,
            all_uniform: true,
            is_non_decreasing: true,
            is_contiguous: true,
            run_len: 0,
            run_keys: [DrawBatchKey::default(); MAX_INLINE_RUN_KEYS],
        }
    }
}

impl BucketRunTracker {
    /// Resets all tracking flags in `O(1)` without zeroing unused inline key slots.
    #[inline]
    pub(super) fn clear(&mut self) {
        self.first_key = None;
        self.last_key = None;
        self.all_uniform = true;
        self.is_non_decreasing = true;
        self.is_contiguous = true;
        self.run_len = 0;
    }

    /// Returns `true` when the bucket must be sorted to group identical keys contiguously.
    #[inline]
    pub(super) const fn needs_sort(&self) -> bool {
        !(self.all_uniform || self.is_non_decreasing || self.is_contiguous)
    }

    /// Records the next sequentially extracted [`DrawBatchKey`] in `O(1)` steady-state work.
    #[inline]
    pub(super) fn record_key(&mut self, key: DrawBatchKey) {
        let Some(prev) = self.last_key else {
            self.first_key = Some(key);
            self.last_key = Some(key);
            self.run_keys[0] = key;
            self.run_len = 1;
            return;
        };

        if prev == key {
            return;
        }

        self.all_uniform = false;
        if self.is_non_decreasing && prev > key {
            self.is_non_decreasing = false;
        }
        if self.is_contiguous {
            self.push_contiguous_transition(key);
        }
        self.last_key = Some(key);
    }

    /// Combines another worker's tracker appended sequentially after `self`.
    #[inline]
    pub(super) fn merge_other(&mut self, other: &Self) {
        let Some(other_first) = other.first_key else {
            return;
        };
        let Some(self_last) = self.last_key else {
            *self = *other;
            return;
        };

        self.all_uniform &= other.all_uniform && self.first_key == other.first_key;
        self.is_non_decreasing &= other.is_non_decreasing && self_last <= other_first;

        if self.is_contiguous && other.is_contiguous {
            let mut boundary_last = self_last;
            for &other_key in &other.run_keys[..other.run_len as usize] {
                if other_key == boundary_last {
                    continue;
                }
                self.push_contiguous_transition(other_key);
                if !self.is_contiguous {
                    break;
                }
                boundary_last = other_key;
            }
        } else {
            self.is_contiguous = false;
        }

        self.last_key = other.last_key;
    }

    #[inline]
    fn push_contiguous_transition(&mut self, key: DrawBatchKey) {
        let used = self.run_len as usize;
        if used >= MAX_INLINE_RUN_KEYS || self.run_keys[..used].contains(&key) {
            self.is_contiguous = false;
            return;
        }
        self.run_keys[used] = key;
        self.run_len += 1;
    }
}

/// Extracts the canonical hardware-instancing batch key for model/submesh instances.
#[inline]
pub(super) fn batch_sort_key(item: &RenderInstanceItem) -> DrawBatchKey {
    DrawBatchKey {
        is_mirrored: item.is_mirrored,
        probe_id: item.probe_id,
        double_sided: false,
        material_group: item.material_id,
        texture: item.texture,
    }
}

/// Extracts the GPU-palette-aware draw state key for primitive instances.
///
/// Untextured primitives with `material_overrides` coalesce into `material_group = 0` (split
/// solely by `double_sided`, `probe_id`, and `is_mirrored`), eliminating CPU sorting on multi-material scenes.
#[inline]
pub(super) fn primitive_batch_sort_key(
    item: &RenderInstanceItem,
    material_overrides: &[ae_plugin_api::PbrMaterial],
) -> DrawBatchKey {
    let spec = crate::render::engine::frame::forward_types::PrimitiveBatchSpec::from_item(
        item,
        material_overrides,
    );
    DrawBatchKey {
        is_mirrored: spec.is_mirrored,
        probe_id: spec.probe_id,
        double_sided: spec.double_sided,
        material_group: spec.material_id,
        texture: spec.override_tex,
    }
}

/// Result indicating whether bucket sorting ran or skipped in `O(1)`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum SortOutcome {
    Trivial,
    SkippedContiguous,
    Sorted,
}

fn sort_bucket_with_key<F>(
    items: &mut [RenderInstanceItem],
    tracker: &BucketRunTracker,
    key_fn: F,
) -> SortOutcome
where
    F: Fn(&RenderInstanceItem) -> DrawBatchKey + Sync,
{
    if items.len() <= 1 {
        return SortOutcome::Trivial;
    }
    if !tracker.needs_sort() {
        return SortOutcome::SkippedContiguous;
    }
    if items.len() >= PARALLEL_SORT_THRESHOLD {
        items.par_sort_unstable_by_key(key_fn);
    } else {
        items.sort_unstable_by_key(key_fn);
    }
    SortOutcome::Sorted
}

/// Sorts model/submesh `items` by [`batch_sort_key`] only when `items.len() > 1` and `tracker.needs_sort()`.
#[inline]
pub(super) fn sort_bucket_if_needed(
    items: &mut [RenderInstanceItem],
    tracker: &BucketRunTracker,
) -> SortOutcome {
    sort_bucket_with_key(items, tracker, batch_sort_key)
}

/// Sorts primitive `items` by [`primitive_batch_sort_key`] only when `items.len() > 1` and `tracker.needs_sort()`.
#[inline]
pub(super) fn sort_primitive_bucket_if_needed(
    items: &mut [RenderInstanceItem],
    tracker: &BucketRunTracker,
    material_overrides: &[ae_plugin_api::PbrMaterial],
) -> SortOutcome {
    sort_bucket_with_key(items, tracker, |item| {
        primitive_batch_sort_key(item, material_overrides)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_with_mat(material_id: u32) -> DrawBatchKey {
        DrawBatchKey {
            is_mirrored: false,
            probe_id: 0,
            double_sided: false,
            material_group: material_id,
            texture: None,
        }
    }

    #[test]
    fn test_bucket_run_tracker_skips_uniform_and_contiguous_multi_key_runs() {
        // Uniform single-key bucket skips sort.
        let mut uniform = BucketRunTracker::default();
        for _ in 0..16 {
            uniform.record_key(key_with_mat(1));
        }
        assert!(!uniform.needs_sort());

        // Descending contiguous archetypes [mat 3, mat 1, mat 2] still form 3 clean runs.
        let mut w0 = BucketRunTracker::default();
        w0.record_key(key_with_mat(3));
        w0.record_key(key_with_mat(3));
        let mut w1 = BucketRunTracker::default();
        w1.record_key(key_with_mat(1));
        w1.record_key(key_with_mat(2));
        w0.merge_other(&w1);
        assert!(
            !w0.needs_sort(),
            "Disjoint contiguous runs across workers must skip sorting"
        );

        // Many keys (> MAX_INLINE_RUN_KEYS) in ascending order stay sorted via is_non_decreasing.
        let mut many_sorted = BucketRunTracker::default();
        for mat in 0..24 {
            many_sorted.record_key(key_with_mat(mat));
        }
        assert!(!many_sorted.needs_sort());
    }

    #[test]
    fn test_bucket_run_tracker_rejects_interleaved_and_boundary_revisits() {
        // Interleaved revisit [1, 2, 1] must trigger sort.
        let mut interleaved = BucketRunTracker::default();
        interleaved.record_key(key_with_mat(1));
        interleaved.record_key(key_with_mat(2));
        interleaved.record_key(key_with_mat(1));
        assert!(interleaved.needs_sort());

        // Worker boundary revisit: [1, 2] + [2, 1] re-opens key 1 -> must trigger sort.
        let mut w0 = BucketRunTracker::default();
        w0.record_key(key_with_mat(1));
        w0.record_key(key_with_mat(2));
        let mut w1 = BucketRunTracker::default();
        w1.record_key(key_with_mat(2));
        w1.record_key(key_with_mat(1));
        w0.merge_other(&w1);
        assert!(w0.needs_sort());

        // Merging into a cleared tracker works cleanly.
        let mut cleared = BucketRunTracker::default();
        cleared.record_key(key_with_mat(1));
        cleared.record_key(key_with_mat(2));
        cleared.record_key(key_with_mat(1));
        assert!(cleared.needs_sort());
        cleared.clear();
        assert!(!cleared.needs_sort());
    }
}
