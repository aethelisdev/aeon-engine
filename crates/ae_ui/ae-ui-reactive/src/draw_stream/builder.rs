// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless draw stream builder converting a [`SolvedCanvasLayout`] and ECS UI components into a
//! canonical [`ResolvedUiDrawStream`] in deterministic back-to-front painter order.

use super::emitters::{
    EmitScratch, NodeEmitTarget, emit_button, emit_checkbox, emit_image, emit_panel,
    emit_progress_bar, emit_slider, emit_text_or_input,
};
use super::types::{
    CURRENT_DRAW_STREAM_VERSION, ResolvedUiDrawItem, ResolvedUiDrawStream, canonicalize_f32,
    canonicalize_rect, canonicalize_render_transform,
};
use crate::animation::UiTextAnimator;
use crate::style::UiInteractionState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{EntityGuid, UiCanvas, UiCanvasGroup, UiElement, UiRenderTransform};
use ae_ui_core::contract::UiResolvedWidgetStyle;
use ae_ui_core::layout_solver::{SolvedCanvasLayout, SolvedNodeLayout};
use ae_ui_core::traits::UiTextMeasurer;
use std::collections::BTreeMap;

/// Shared read-only inputs supplied to [`build_resolved_draw_stream`].
pub struct UiDrawStreamContext<'a> {
    /// CPU text measurer used for fitting Rich Text and button captions.
    pub text_measurer: &'a dyn UiTextMeasurer,
    /// Optional per-entity live interaction states (hover/pressed/disabled) driving visual states.
    pub interaction_states: Option<&'a BTreeMap<Entity, UiInteractionState>>,
    /// Optional pre-resolved stylesheet cascade overrides keyed by entity.
    pub resolved_styles: Option<&'a BTreeMap<Entity, UiResolvedWidgetStyle>>,
    /// Optional per-entity per-glyph text animation evaluator `(animator, elapsed_seconds)`.
    pub text_animators: Option<&'a BTreeMap<Entity, (&'a UiTextAnimator, f32)>>,
    /// Mirrors accessibility `ReduceMotion` preference into glyph animation sampling.
    pub reduce_motion: bool,
    /// Optional texture extent metadata (`[width, height]`) keyed by `sprite_id`.
    pub image_extents: Option<&'a BTreeMap<u64, [f32; 2]>>,
    /// Optional inline icon texture handle IDs keyed by `[icon:asset_key]` identifiers.
    pub icon_textures: Option<&'a BTreeMap<String, u64>>,
}

impl<'a> UiDrawStreamContext<'a> {
    /// Constructs a minimal draw stream context backed solely by `text_measurer`.
    #[must_use]
    pub const fn new(text_measurer: &'a dyn UiTextMeasurer) -> Self {
        Self {
            text_measurer,
            interaction_states: None,
            resolved_styles: None,
            text_animators: None,
            reduce_motion: false,
            image_extents: None,
            icon_textures: None,
        }
    }
}

/// Builds a deterministic, backend-agnostic [`ResolvedUiDrawStream`] from `world` and `layout`.
///
/// Emits draw commands in back-to-front painter order (`z_index` ascending, breaking ties by
/// pre-order tree traversal index) with unified `PushClip`/`PopClip` and `PushLayer`/`PopLayer`
/// scoping so geometry and text remain strictly aligned for golden snapshot diffs (`U2.4`) and
/// pass-splitting GPU rendering (`U4.1a`).
#[must_use]
pub fn build_resolved_draw_stream(
    world: &World,
    layout: &SolvedCanvasLayout,
    ctx: &UiDrawStreamContext<'_>,
) -> ResolvedUiDrawStream {
    let (canvas_guid, sorting_order) = match layout.canvas_entity {
        Some(canvas) => (
            world.get_copied::<EntityGuid>(canvas).ok(),
            world
                .get_copied::<UiCanvas>(canvas)
                .map_or(0, |c| c.sorting_order),
        ),
        None => (None, 0),
    };

    let mut stream = ResolvedUiDrawStream {
        format_version: CURRENT_DRAW_STREAM_VERSION,
        canvas_entity_bits: layout.canvas_entity.map(|e| e.to_bits().get()),
        canvas_guid,
        sorting_order,
        items: Vec::new(),
        quad_count: 0,
        triangle_count: 0,
        text_run_count: 0,
        glyph_count: 0,
    };

    let mut ordered_nodes = collect_painter_order_nodes(world, layout);
    let mut scratch = EmitScratch::default();

    for (z_index, _pre_order, node) in ordered_nodes.drain(..) {
        emit_node_draw_items(world, node, z_index, ctx, &mut stream, &mut scratch);
    }

    stream
}

fn collect_painter_order_nodes<'a>(
    world: &World,
    layout: &'a SolvedCanvasLayout,
) -> Vec<(i32, usize, &'a SolvedNodeLayout)> {
    let mut nodes: Vec<(i32, usize, &SolvedNodeLayout)> = layout
        .ordered_entities()
        .iter()
        .enumerate()
        .filter_map(|(order_idx, &entity)| {
            let node = layout.get(entity)?;
            let z_index = world
                .get_copied::<UiElement>(entity)
                .map_or(0, |e| e.z_index);
            Some((z_index, order_idx, node))
        })
        .collect();
    nodes.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    nodes
}

fn emit_node_draw_items(
    world: &World,
    node: &SolvedNodeLayout,
    z_index: i32,
    ctx: &UiDrawStreamContext<'_>,
    stream: &mut ResolvedUiDrawStream,
    scratch: &mut EmitScratch,
) {
    if !node.visible || node.rect.width() <= 0.0 || node.rect.height() <= 0.0 {
        return;
    }

    let style = ctx.resolved_styles.and_then(|map| map.get(&node.entity));
    let style_opacity = style.and_then(|s| s.opacity).unwrap_or(1.0);
    let alpha = canonicalize_f32(node.resolved_alpha * style_opacity).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return;
    }

    let guid = world.get_copied::<EntityGuid>(node.entity).ok();
    let node_bits = node.entity.to_bits().get();
    let isolated_group = world
        .get_copied::<UiCanvasGroup>(node.entity)
        .is_ok_and(|g| g.isolated_layer);
    let pushed_layer = isolated_group || !is_identity_render_transform(node.render_transform);
    if pushed_layer {
        stream.items.push(ResolvedUiDrawItem::PushLayer {
            node_bits,
            guid,
            alpha,
            isolated: isolated_group,
            bounds: canonicalize_rect(node.rect),
            transform: canonicalize_render_transform(node.render_transform),
        });
    }

    let target = NodeEmitTarget {
        world,
        node,
        z_index,
        guid,
        alpha,
        style,
        ctx,
    };

    emit_panel(&target, stream);
    emit_image(&target, stream, &mut scratch.quads);
    emit_progress_bar(&target, stream);
    emit_slider(&target, stream);
    emit_checkbox(&target, stream);
    emit_button(&target, stream);
    emit_text_or_input(&target, stream, &mut scratch.glyphs);

    if pushed_layer {
        stream.items.push(ResolvedUiDrawItem::PopLayer);
    }
}

#[inline]
const fn is_identity_render_transform(t: UiRenderTransform) -> bool {
    t.translation[0] == 0.0
        && t.translation[1] == 0.0
        && t.scale[0] == 1.0
        && t.scale[1] == 1.0
        && t.rotation_deg == 0.0
        && t.shear[0] == 0.0
        && t.shear[1] == 0.0
}
