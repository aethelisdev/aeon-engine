// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dynamic horizontal-shelf glyph atlas allocator with deterministic LRU eviction and span
//! coalescing.
//!
//! Protects glyphs active in `current_frame` against mid-frame UV invalidation while reclaiming
//! cold entries from earlier frames whenever the backing GPU texture fills up.

use std::collections::{BTreeMap, HashMap};

const ATLAS_PADDING_PX: u32 = 2;

/// Unique key identifying a cached glyph entry in either the bitmap or MSDF atlas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphAtlasKey {
    /// Underlying `cosmic_text` rasterization key (font, glyph id, size bits, subpixel bins).
    pub cache_key: cosmic_text::CacheKey,
    /// Distinguishes hinted bitmap entries (`0`) from vector MSDF tiles (`1`).
    pub is_msdf: bool,
}

/// Allocated atlas rectangle and arbitrary per-glyph placement metadata stored by callers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasEntry<M: Copy> {
    /// Physical top-left texel X inside the owning atlas texture.
    pub x: u32,
    /// Physical top-left texel Y inside the owning atlas texture.
    pub y: u32,
    /// Useful glyph width in texels excluding padding.
    pub width: u32,
    /// Useful glyph height in texels excluding padding.
    pub height: u32,
    /// Normalized atlas UV rectangle `[u0, v0, u1, v1]`.
    pub uv_rect: [f32; 4],
    /// Caller metadata (bearing offsets or MSDF plane bounds).
    pub meta: M,
}

/// Allocation failure surfaced when an atlas cannot fit the requested glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtlasOverflowError {
    /// Requested glyph exceeds the physical atlas dimensions (`width` or `height`).
    ExceedsAtlasDimensions,
    /// All cached entries belong to the active frame and cannot be safely evicted mid-frame.
    ActiveFrameExhausted,
}

#[derive(Debug, Clone, Copy)]
struct FreeSpan {
    x: u32,
    width: u32,
}

#[derive(Debug, Clone)]
struct ShelfRow {
    y: u32,
    height: u32,
    free_spans: Vec<FreeSpan>,
    live_count: usize,
}

#[derive(Debug, Clone, Copy)]
struct PendingSpan {
    shelf_index: usize,
    x: u32,
    w: u32,
    h: u32,
    padded_w: u32,
}

#[derive(Debug, Clone, Copy)]
struct StoredEntry<M: Copy> {
    entry: AtlasEntry<M>,
    shelf_index: usize,
    padded_width: u32,
    last_used_frame: u64,
    lru_seq: u64,
}

/// Telemetry counters summarizing dynamic atlas capacity, active residents, and LRU evictions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AtlasAllocatorStats {
    /// Current number of cached glyph slots in this atlas.
    pub active_entries: usize,
    /// Cumulative count of evicted cold entries across frames.
    pub eviction_count: u64,
    /// Cumulative number of current-frame overflows that could not safely evict older frames.
    pub active_frame_overflow_count: u64,
    /// Total allocated shelf count currently carved out of `[0..atlas_height]`.
    pub shelf_count: usize,
    /// Current frame counter tracked by [`DynamicAtlasAllocator::begin_frame`].
    pub current_frame: u64,
}

/// CPU spatial shelf allocator with bounded-frame-safe LRU eviction and adjacent span coalescing.
pub struct DynamicAtlasAllocator<M: Copy> {
    width: u32,
    height: u32,
    next_shelf_y: u32,
    current_frame: u64,
    next_lru_seq: u64,
    shelves: Vec<ShelfRow>,
    entries: HashMap<GlyphAtlasKey, Option<StoredEntry<M>>>,
    lru_order: BTreeMap<(u64, u64), GlyphAtlasKey>,
    eviction_count: u64,
    active_frame_overflow_count: u64,
}

impl<M: Copy> DynamicAtlasAllocator<M> {
    /// Creates an empty shelf allocator covering a square `[size, size]` texel surface.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.max(16),
            height: height.max(16),
            next_shelf_y: ATLAS_PADDING_PX,
            current_frame: 1,
            next_lru_seq: 1,
            shelves: Vec::with_capacity(32),
            entries: HashMap::with_capacity(256),
            lru_order: BTreeMap::new(),
            eviction_count: 0,
            active_frame_overflow_count: 0,
        }
    }

    /// Advances the frame clock so entries from earlier frames become eligible for LRU eviction.
    pub fn begin_frame(&mut self) {
        self.current_frame = self.current_frame.saturating_add(1);
    }

    /// Returns atlas dimensions `[width, height]` in texels.
    #[must_use]
    pub const fn extent(&self) -> [u32; 2] {
        [self.width, self.height]
    }

    /// Returns live allocation and LRU eviction statistics.
    #[must_use]
    pub fn stats(&self) -> AtlasAllocatorStats {
        AtlasAllocatorStats {
            active_entries: self.lru_order.len(),
            eviction_count: self.eviction_count,
            active_frame_overflow_count: self.active_frame_overflow_count,
            shelf_count: self.shelves.len(),
            current_frame: self.current_frame,
        }
    }

    /// Looks up a previously cached entry, refreshing its LRU timestamp when present.
    ///
    /// Returns `Some(None)` if this key was explicitly recorded as an empty non-drawing glyph.
    pub fn touch(&mut self, key: GlyphAtlasKey) -> Option<Option<AtlasEntry<M>>> {
        let new_seq = self.next_lru_seq;
        let slot = self.entries.get_mut(&key)?;
        match slot {
            None => Some(None),
            Some(stored) => {
                let old_stamp = (stored.last_used_frame, stored.lru_seq);
                if stored.last_used_frame != self.current_frame {
                    self.lru_order.remove(&old_stamp);
                    stored.last_used_frame = self.current_frame;
                    stored.lru_seq = new_seq;
                    let entry = stored.entry;
                    self.lru_order.insert((self.current_frame, new_seq), key);
                    self.next_lru_seq = self.next_lru_seq.saturating_add(1);
                    return Some(Some(entry));
                }
                Some(Some(stored.entry))
            }
        }
    }

    /// Records a zero-area empty glyph (such as space) without consuming atlas texels.
    pub fn insert_empty(&mut self, key: GlyphAtlasKey) {
        self.entries.insert(key, None);
    }

    /// Allocates atlas space `(width, height)` for `key`, evicting cold LRU slots on overflow.
    pub fn allocate(
        &mut self,
        key: GlyphAtlasKey,
        w: u32,
        h: u32,
        meta: M,
    ) -> Result<AtlasEntry<M>, AtlasOverflowError> {
        let padded_w = w.saturating_add(ATLAS_PADDING_PX);
        let padded_h = h.saturating_add(ATLAS_PADDING_PX);
        if w == 0
            || h == 0
            || padded_w + ATLAS_PADDING_PX > self.width
            || padded_h + ATLAS_PADDING_PX > self.height
        {
            return Err(AtlasOverflowError::ExceedsAtlasDimensions);
        }

        if let Some((shelf_index, x)) = self.try_find_or_open_shelf(padded_w, padded_h) {
            return Ok(self.commit_allocation(
                key,
                PendingSpan {
                    shelf_index,
                    x,
                    w,
                    h,
                    padded_w,
                },
                meta,
            ));
        }

        while self.evict_oldest_cold_entry() {
            if let Some((shelf_index, x)) = self.try_find_or_open_shelf(padded_w, padded_h) {
                return Ok(self.commit_allocation(
                    key,
                    PendingSpan {
                        shelf_index,
                        x,
                        w,
                        h,
                        padded_w,
                    },
                    meta,
                ));
            }
        }

        self.active_frame_overflow_count = self.active_frame_overflow_count.saturating_add(1);
        Err(AtlasOverflowError::ActiveFrameExhausted)
    }

    fn alloc_seq(&mut self) -> u64 {
        let seq = self.next_lru_seq;
        self.next_lru_seq = self.next_lru_seq.saturating_add(1);
        seq
    }

    fn commit_allocation(
        &mut self,
        key: GlyphAtlasKey,
        span: PendingSpan,
        meta: M,
    ) -> AtlasEntry<M> {
        let y = self.shelves[span.shelf_index].y;
        self.shelves[span.shelf_index].live_count += 1;
        let inv_w = 1.0 / (self.width as f32);
        let inv_h = 1.0 / (self.height as f32);
        let entry = AtlasEntry {
            x: span.x,
            y,
            width: span.w,
            height: span.h,
            uv_rect: [
                (span.x as f32) * inv_w,
                (y as f32) * inv_h,
                ((span.x + span.w) as f32) * inv_w,
                ((y + span.h) as f32) * inv_h,
            ],
            meta,
        };
        let lru_seq = self.alloc_seq();
        let stored = StoredEntry {
            entry,
            shelf_index: span.shelf_index,
            padded_width: span.padded_w,
            last_used_frame: self.current_frame,
            lru_seq,
        };
        if let Some(Some(prev)) = self.entries.insert(key, Some(stored)) {
            self.lru_order.remove(&(prev.last_used_frame, prev.lru_seq));
        }
        self.lru_order.insert((self.current_frame, lru_seq), key);
        entry
    }

    fn try_find_or_open_shelf(&mut self, padded_w: u32, padded_h: u32) -> Option<(usize, u32)> {
        let max_acceptable_h = padded_h.saturating_mul(2).saturating_add(4);
        for (idx, shelf) in self.shelves.iter_mut().enumerate() {
            if shelf.height >= padded_h
                && shelf.height <= max_acceptable_h
                && let Some(x) = claim_span(&mut shelf.free_spans, padded_w)
            {
                return Some((idx, x));
            }
        }
        // Fallback: allow any taller shelf if exact vertical budget is tight.
        for (idx, shelf) in self.shelves.iter_mut().enumerate() {
            if shelf.height >= padded_h
                && let Some(x) = claim_span(&mut shelf.free_spans, padded_w)
            {
                return Some((idx, x));
            }
        }
        if self.next_shelf_y.saturating_add(padded_h) <= self.height {
            let y = self.next_shelf_y;
            self.next_shelf_y = self.next_shelf_y.saturating_add(padded_h);
            let idx = self.shelves.len();
            let mut spans = vec![FreeSpan {
                x: ATLAS_PADDING_PX,
                width: self.width.saturating_sub(ATLAS_PADDING_PX),
            }];
            let x = claim_span(&mut spans, padded_w)?;
            self.shelves.push(ShelfRow {
                y,
                height: padded_h,
                free_spans: spans,
                live_count: 0,
            });
            return Some((idx, x));
        }
        None
    }

    fn evict_oldest_cold_entry(&mut self) -> bool {
        let Some((&stamp, &key)) = self.lru_order.iter().next() else {
            return false;
        };
        if stamp.0 >= self.current_frame {
            return false;
        }
        self.lru_order.remove(&stamp);
        let Some(Some(stored)) = self.entries.remove(&key) else {
            return false;
        };
        let shelf = &mut self.shelves[stored.shelf_index];
        shelf.live_count = shelf.live_count.saturating_sub(1);
        return_and_coalesce_span(
            &mut shelf.free_spans,
            FreeSpan {
                x: stored.entry.x,
                width: stored.padded_width,
            },
        );
        self.eviction_count = self.eviction_count.saturating_add(1);
        self.reclaim_trailing_empty_shelves();
        true
    }

    fn reclaim_trailing_empty_shelves(&mut self) {
        while let Some(last) = self.shelves.last() {
            if last.live_count == 0 {
                let y = last.y;
                self.shelves.pop();
                self.next_shelf_y = y;
            } else {
                break;
            }
        }
    }
}

fn claim_span(spans: &mut Vec<FreeSpan>, needed: u32) -> Option<u32> {
    let pos = spans.iter().position(|s| s.width >= needed)?;
    let x = spans[pos].x;
    if spans[pos].width == needed {
        spans.remove(pos);
    } else {
        spans[pos].x = spans[pos].x.saturating_add(needed);
        spans[pos].width -= needed;
    }
    Some(x)
}

fn return_and_coalesce_span(spans: &mut Vec<FreeSpan>, span: FreeSpan) {
    spans.push(span);
    spans.sort_by_key(|s| s.x);
    let mut write_idx = 0usize;
    for read_idx in 0..spans.len() {
        let curr = spans[read_idx];
        if write_idx > 0
            && spans[write_idx - 1]
                .x
                .saturating_add(spans[write_idx - 1].width)
                == curr.x
        {
            spans[write_idx - 1].width = spans[write_idx - 1].width.saturating_add(curr.width);
        } else {
            spans[write_idx] = curr;
            write_idx += 1;
        }
    }
    spans.truncate(write_idx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic_text::{CacheKey, CacheKeyFlags};

    fn fake_key(glyph_id: u16, is_msdf: bool) -> GlyphAtlasKey {
        let (cache_key, _, _) = CacheKey::new(
            cosmic_text::fontdb::ID::dummy(),
            glyph_id,
            24.0,
            (0.0, 0.0),
            cosmic_text::Weight::NORMAL,
            CacheKeyFlags::empty(),
        );
        GlyphAtlasKey { cache_key, is_msdf }
    }

    #[test]
    fn stress_atlas_overflow_evicts_cold_lru_slots_and_protects_active_frame() {
        let mut atlas = DynamicAtlasAllocator::<u32>::new(64, 64);

        // Over 12 frames insert 16x16 glyphs (capacity ~3x3 = 9 slots); verifies multi-frame LRU eviction.
        for frame in 0..12_u16 {
            atlas.begin_frame();
            for item in 0..4_u16 {
                let key = fake_key(frame * 10 + item, false);
                let slot = atlas
                    .allocate(key, 16, 16, u32::from(frame))
                    .expect("cold frames evict cleanly");
                assert!(slot.x + slot.width <= 64 && slot.y + slot.height <= 64);
            }
        }
        assert!(atlas.stats().eviction_count > 10);

        // Touch the first key from current frame and verify same-frame exhaustion fails cleanly without corrupting active slots.
        let mut overflow_hit = false;
        for extra in 500..540_u16 {
            if atlas.allocate(fake_key(extra, false), 16, 16, 0).is_err() {
                overflow_hit = true;
                break;
            }
        }
        assert!(overflow_hit);
        assert!(atlas.stats().active_frame_overflow_count >= 1);
        assert_eq!(
            atlas.allocate(fake_key(999, false), 128, 16, 0),
            Err(AtlasOverflowError::ExceedsAtlasDimensions)
        );
    }
}
