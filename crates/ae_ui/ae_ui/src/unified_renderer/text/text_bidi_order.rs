// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Visual-order UAX #9 BiDi run reordering for shaped glyph slices.

use super::text_layout_cache::CachedShapedGlyph;
use ae_ui_reactive::localization::BidiVisualRun;

/// Reorders shaped glyphs on each wrapped line to match the visual sequence in `bidi_runs`.
///
/// Single-run LTR paragraphs return immediately without touching glyph coordinates. When mixed
/// or RTL runs change visual order, horizontal `x` offsets on that line are repacked left-to-right
/// starting at the line's original minimum `x`, preserving each glyph's measured advance width.
pub(crate) fn apply_bidi_visual_run_order(
    glyphs: &mut [CachedShapedGlyph],
    bidi_runs: &[BidiVisualRun],
) {
    if glyphs.len() <= 1 || bidi_runs.is_empty() || (bidi_runs.len() == 1 && !bidi_runs[0].is_rtl) {
        return;
    }

    let mut line_start = 0usize;
    while line_start < glyphs.len() {
        let base_y = glyphs[line_start].line_y;
        let mut line_end = line_start + 1;
        while line_end < glyphs.len() && (glyphs[line_end].line_y - base_y).abs() <= 0.5 {
            line_end += 1;
        }
        if line_end - line_start > 1 {
            reorder_single_line(&mut glyphs[line_start..line_end], bidi_runs);
        }
        line_start = line_end;
    }
}

fn reorder_single_line(line: &mut [CachedShapedGlyph], bidi_runs: &[BidiVisualRun]) {
    let mut x_sorted: Vec<(usize, f32)> = line.iter().enumerate().map(|(i, g)| (i, g.x)).collect();
    x_sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let origin_x = x_sorted[0].1;

    let mut advances = vec![0.0_f32; line.len()];
    for pos in 0..x_sorted.len() {
        let (orig_idx, cur_x) = x_sorted[pos];
        let next_x = x_sorted
            .get(pos + 1)
            .map_or(cur_x + line[orig_idx].font_size * 0.55, |(_, nx)| *nx);
        advances[orig_idx] = (next_x - cur_x).max(0.0);
    }

    let fallback_rank = bidi_runs.len();
    let mut keys: Vec<(usize, usize, usize)> = Vec::with_capacity(line.len());
    for (orig_idx, glyph) in line.iter().enumerate() {
        let (run_rank, intra_order) = bidi_runs
            .iter()
            .enumerate()
            .find(|(_, r)| r.byte_range.contains(&glyph.byte_start))
            .map_or((fallback_rank, glyph.byte_start), |(rank, run)| {
                let intra = if run.is_rtl {
                    usize::MAX.saturating_sub(glyph.byte_start)
                } else {
                    glyph.byte_start
                };
                (rank, intra)
            });
        keys.push((orig_idx, run_rank, intra_order));
    }
    keys.sort_by_key(|&(_, rank, intra)| (rank, intra));

    if keys.iter().enumerate().all(|(i, &(orig, _, _))| i == orig) {
        return;
    }

    let mut reordered = Vec::with_capacity(line.len());
    let mut cursor_x = origin_x;
    for (orig_idx, _, _) in keys {
        let mut g = line[orig_idx];
        g.x = cursor_x;
        cursor_x += advances[orig_idx];
        reordered.push(g);
    }
    line.copy_from_slice(&reordered);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic_text::{CacheKeyFlags, Weight, fontdb};

    fn dummy_glyph(byte_start: usize, x: f32, line_y: f32) -> CachedShapedGlyph {
        CachedShapedGlyph {
            font_id: fontdb::ID::dummy(),
            font_weight: Weight::NORMAL,
            glyph_id: byte_start as u16,
            font_size: 16.0,
            cache_key_flags: CacheKeyFlags::empty(),
            byte_start,
            char_index: byte_start,
            x,
            y: 0.0,
            x_offset: 0.0,
            y_offset: 0.0,
            line_y,
            is_inline_slot: false,
            is_color_emoji: false,
        }
    }

    #[test]
    fn mixed_ltr_rtl_bidi_runs_reorder_glyphs_visually_and_single_ltr_is_noop() {
        let mut ltr = vec![dummy_glyph(0, 0.0, 16.0), dummy_glyph(1, 10.0, 16.0)];
        let ltr_before = ltr.clone();
        apply_bidi_visual_run_order(
            &mut ltr,
            &[BidiVisualRun {
                byte_range: 0..2,
                text: "ab".to_owned(),
                level: 0,
                is_rtl: false,
            }],
        );
        assert_eq!(ltr, ltr_before);

        // Visual order places RTL bytes 2..4 (reversed internally: 3 then 2) before LTR 0..2.
        let mut mixed = vec![
            dummy_glyph(0, 0.0, 16.0),
            dummy_glyph(1, 10.0, 16.0),
            dummy_glyph(2, 20.0, 16.0),
            dummy_glyph(3, 30.0, 16.0),
        ];
        apply_bidi_visual_run_order(
            &mut mixed,
            &[
                BidiVisualRun {
                    byte_range: 2..4,
                    text: "אב".to_owned(),
                    level: 1,
                    is_rtl: true,
                },
                BidiVisualRun {
                    byte_range: 0..2,
                    text: "hi".to_owned(),
                    level: 0,
                    is_rtl: false,
                },
            ],
        );
        let order: Vec<usize> = mixed.iter().map(|g| g.byte_start).collect();
        assert_eq!(order, vec![3, 2, 0, 1]);
        assert!((mixed[0].x - 0.0).abs() < 1e-4);
        assert!(mixed[0].x < mixed[1].x && mixed[1].x < mixed[2].x && mixed[2].x < mixed[3].x);
    }
}
