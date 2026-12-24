// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Incremental canvas layout reuse gated by [`UiDirtyTracker`] and structural/property input
//! checksums so clean frames avoid rebuilding `taffy` node trees.

use super::solver::UiLayoutSolver;
use super::types::{SolvedCanvasLayout, UiLayoutSolveContext};
use super::types::{UiLayoutFlow, UiLayoutFlowKind};
use crate::dirty::UiDirtyTracker;
use crate::rich_text::UiTextOptions;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, UiAspectRatio, UiCanvas, UiCanvasGroup, UiElement, UiLayoutGroup, UiPadding,
    UiSafeArea, UiSizeConstraint, UiText, UiTextInput,
};

#[inline]
fn hash_bytes(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
}

#[inline]
fn hash_f32(h: &mut u64, v: f32) {
    hash_bytes(h, &v.to_bits().to_le_bytes());
}

fn compute_canvas_input_hash(
    world: &World,
    canvas_entity: Entity,
    ctx: &UiLayoutSolveContext<'_>,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    hash_f32(&mut h, ctx.viewport_rect.min_x);
    hash_f32(&mut h, ctx.viewport_rect.min_y);
    hash_f32(&mut h, ctx.viewport_rect.max_x);
    hash_f32(&mut h, ctx.viewport_rect.max_y);
    hash_f32(&mut h, ctx.dpi_scale);
    hash_bytes(&mut h, &[ctx.default_direction as u8]);
    hash_f32(&mut h, ctx.safe_area.left);
    hash_f32(&mut h, ctx.safe_area.top);
    hash_f32(&mut h, ctx.safe_area.right);
    hash_f32(&mut h, ctx.safe_area.bottom);

    let mut stack = vec![canvas_entity];
    while let Some(ent) = stack.pop() {
        if !world.contains(ent) {
            return 0;
        }
        hash_bytes(&mut h, &ent.to_bits().get().to_le_bytes());
        if let Ok(c) = world.get_copied::<UiCanvas>(ent) {
            hash_bytes(&mut h, &[c.direction as u8, u8::from(c.pixel_perfect)]);
            match c.scale_mode {
                ae_plugin_api::UiCanvasScaleMode::ConstantPixelSize { scale_factor } => {
                    hash_bytes(&mut h, &[0]);
                    hash_f32(&mut h, scale_factor);
                }
                ae_plugin_api::UiCanvasScaleMode::ScaleWithScreenSize {
                    reference_resolution,
                    match_width_or_height,
                } => {
                    hash_bytes(&mut h, &[1]);
                    hash_f32(&mut h, reference_resolution[0]);
                    hash_f32(&mut h, reference_resolution[1]);
                    hash_f32(&mut h, match_width_or_height);
                }
                ae_plugin_api::UiCanvasScaleMode::ConstantPhysicalSize { fallback_dpi } => {
                    hash_bytes(&mut h, &[2]);
                    hash_f32(&mut h, fallback_dpi);
                }
            }
        }
        if let Ok(s) = world.get_copied::<UiSafeArea>(ent) {
            hash_bytes(
                &mut h,
                &[
                    u8::from(s.apply_left),
                    u8::from(s.apply_top),
                    u8::from(s.apply_right),
                    u8::from(s.apply_bottom),
                ],
            );
        }
        if let Ok(g) = world.get_copied::<UiCanvasGroup>(ent) {
            hash_f32(&mut h, g.alpha);
        }
        if let Ok(el) = world.get_copied::<UiElement>(ent) {
            hash_f32(&mut h, el.anchor_min[0]);
            hash_f32(&mut h, el.anchor_min[1]);
            hash_f32(&mut h, el.anchor_max[0]);
            hash_f32(&mut h, el.anchor_max[1]);
            hash_f32(&mut h, el.anchored_position[0]);
            hash_f32(&mut h, el.anchored_position[1]);
            hash_f32(&mut h, el.size_delta[0]);
            hash_f32(&mut h, el.size_delta[1]);
            hash_f32(&mut h, el.pivot[0]);
            hash_f32(&mut h, el.pivot[1]);
            hash_bytes(&mut h, &[u8::from(el.visible), u8::from(el.ignore_layout)]);
            hash_bytes(&mut h, &el.z_index.to_le_bytes());
        }
        if let Ok(lg) = world.get_copied::<UiLayoutGroup>(ent) {
            hash_bytes(&mut h, &[lg.layout_type as u8]);
            hash_f32(&mut h, lg.spacing);
            for p in lg.padding {
                hash_f32(&mut h, p);
            }
        }
        if let Ok(pad) = world.get_copied::<UiPadding>(ent) {
            for p in [pad.left, pad.top, pad.right, pad.bottom] {
                hash_f32(&mut h, p);
            }
        }
        if let Ok(sc) = world.get_copied::<UiSizeConstraint>(ent) {
            for opt in [
                sc.min_width,
                sc.min_height,
                sc.max_width,
                sc.max_height,
                sc.flex_basis,
            ] {
                hash_bytes(&mut h, &[u8::from(opt.is_some())]);
                if let Some(p) = opt {
                    hash_f32(&mut h, p);
                }
            }
            hash_f32(&mut h, sc.flex_grow);
            hash_f32(&mut h, sc.flex_shrink);
        }
        if let Ok(ar) = world.get_copied::<UiAspectRatio>(ent) {
            hash_bytes(&mut h, &[ar.mode as u8]);
            hash_f32(&mut h, ar.ratio);
        }
        let _ = world.inspect::<UiText, ()>(ent, |txt| {
            hash_bytes(&mut h, txt.text.as_bytes());
            hash_f32(&mut h, txt.font_size);
            hash_bytes(&mut h, &[u8::from(txt.pseudo_localization)]);
        });
        let _ = world.inspect::<UiTextOptions, ()>(ent, |opts| {
            hash_bytes(
                &mut h,
                &[
                    u8::from(opts.rich_text),
                    u8::from(opts.auto_fit),
                    u8::from(opts.pseudo_localization),
                    opts.overflow as u8,
                ],
            );
            hash_f32(&mut h, opts.min_font_size);
            hash_f32(&mut h, opts.max_font_size);
            hash_f32(&mut h, opts.line_height_scale);
        });
        if let Ok(flow) = world.get_copied::<UiLayoutFlow>(ent) {
            let kind_tag = match flow.kind {
                UiLayoutFlowKind::Horizontal => 0,
                UiLayoutFlowKind::Vertical => 1,
                UiLayoutFlowKind::Grid { columns } => {
                    hash_bytes(&mut h, &columns.to_le_bytes());
                    2
                }
                UiLayoutFlowKind::WrapBox => 3,
                UiLayoutFlowKind::Overlay => 4,
            };
            hash_bytes(
                &mut h,
                &[kind_tag, flow.align_items as u8, flow.justify_content as u8],
            );
            hash_bytes(&mut h, &flow.default_grid_columns.to_le_bytes());
            hash_f32(&mut h, flow.spacing);
            hash_f32(&mut h, flow.cross_spacing);
            for p in [
                flow.padding.left,
                flow.padding.top,
                flow.padding.right,
                flow.padding.bottom,
            ] {
                hash_f32(&mut h, p);
            }
        }
        let _ = world.inspect::<UiTextInput, ()>(ent, |inp| {
            hash_bytes(&mut h, inp.text.as_bytes());
            hash_f32(&mut h, inp.font_size);
            hash_bytes(
                &mut h,
                &[u8::from(inp.multiline), u8::from(inp.is_password)],
            );
        });
        for (child, parent) in world.query::<(Entity, &Parent)>().iter() {
            if parent.0 == ent {
                stack.push(child);
            }
        }
    }
    h
}

impl UiLayoutSolver {
    /// Reuses `prev_layout` when `dirty_tracker` reports zero full-tree and relayout-boundary
    /// invalidations and the canvas subtree input hash matches; otherwise runs a full solve and
    /// returns `(layout, did_rebuild)`.
    pub fn solve_canvas_incremental_with_flag(
        &mut self,
        world: &World,
        canvas_entity: Entity,
        ctx: &UiLayoutSolveContext<'_>,
        dirty_tracker: &UiDirtyTracker,
        prev_layout: Option<&SolvedCanvasLayout>,
        profile: Option<&mut dyn FnMut(Entity, f64)>,
    ) -> (SolvedCanvasLayout, bool) {
        let roots = dirty_tracker.dirty_relayout_roots();
        let input_hash = compute_canvas_input_hash(world, canvas_entity, ctx);
        let can_reuse = !dirty_tracker.is_full_tree_layout_dirty()
            && roots.is_empty()
            && input_hash != 0
            && self.last_canvas_hashes.get(&canvas_entity) == Some(&input_hash)
            && prev_layout
                .is_some_and(|prev| prev.canvas_entity == Some(canvas_entity) && !prev.is_empty());
        if can_reuse && let Some(prev) = prev_layout {
            return (prev.clone(), false);
        }
        let solved = self.solve_canvas_inner(world, canvas_entity, ctx, profile);
        if input_hash != 0 && !solved.is_empty() {
            self.last_canvas_hashes.insert(canvas_entity, input_hash);
        } else {
            self.last_canvas_hashes.remove(&canvas_entity);
        }
        (solved, true)
    }

    /// Reuses `prev_layout` when `dirty_tracker` reports zero full-tree and relayout-boundary
    /// invalidations and the canvas subtree input hash matches; otherwise runs a full solve.
    pub fn solve_canvas_incremental(
        &mut self,
        world: &World,
        canvas_entity: Entity,
        ctx: &UiLayoutSolveContext<'_>,
        dirty_tracker: &UiDirtyTracker,
        prev_layout: Option<&SolvedCanvasLayout>,
        profile: Option<&mut dyn FnMut(Entity, f64)>,
    ) -> SolvedCanvasLayout {
        self.solve_canvas_incremental_with_flag(
            world,
            canvas_entity,
            ctx,
            dirty_tracker,
            prev_layout,
            profile,
        )
        .0
    }
}
