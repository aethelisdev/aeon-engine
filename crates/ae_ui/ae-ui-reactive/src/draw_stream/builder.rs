// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless draw stream builder converting a [`SolvedCanvasLayout`] and ECS UI components into a
//! canonical [`ResolvedUiDrawStream`] in deterministic back-to-front painter order.

use super::effects_emit::{
    BoxShadowEmitSpec, emit_box_shadows, emit_vector_canvas, fetch_shader_effect,
    promote_panel_quad_to_gradient, promote_text_runs_to_gradient, scaled_gradient,
};
use super::emitters::{
    EmitScratch, NodeEmitTarget, emit_button, emit_checkbox, emit_image, emit_panel,
    emit_progress_bar, emit_slider, emit_text_or_input,
};
use super::surface_emit::{
    ParticleEmitSpec, emit_particle_pool, emit_render_target_surface, fetch_retained_layer,
};
use super::types::{
    CURRENT_DRAW_STREAM_VERSION, ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream,
    canonicalize_f32, canonicalize_rect, canonicalize_render_transform,
};
use crate::animation::UiTextAnimator;
use crate::style::UiInteractionState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, UiCanvas, UiCanvasGroup, UiElement, UiFilterOp, UiFilterStack, UiGradient,
    UiLayerBlendMeta, UiMask, UiMaskShape, UiRenderTransform,
};
use ae_ui_core::contract::UiResolvedWidgetStyle;
use ae_ui_core::layout_solver::{SolvedCanvasLayout, SolvedNodeLayout};
use ae_ui_core::particles::UiParticlePool;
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
    /// Optional action glyph texture handle IDs keyed by `[action:action_name]` identifiers.
    pub action_icon_textures: Option<&'a BTreeMap<String, u64>>,
    /// Optional pre-stepped deterministic UI particle pools keyed by emitter entity.
    pub particle_pools: Option<&'a BTreeMap<Entity, &'a UiParticlePool>>,
    /// Maximum total UI particles emitted across this canvas (`UiQualityProfile::ui_particles_max_count`).
    pub max_particles_budget: u32,
    /// Global runtime toggle enabling `1.5x` pseudolocalization expansion for layout/paint testing.
    pub pseudo_localization: bool,
    /// Optional active IME composition string `(entity, preedit_text)` rendered pre-commit.
    pub ime_preedit: Option<(Entity, &'a str)>,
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
            action_icon_textures: None,
            particle_pools: None,
            max_particles_budget: 1024,
            pseudo_localization: false,
            ime_preedit: None,
        }
    }
}

/// Builds a deterministic, backend-agnostic [`ResolvedUiDrawStream`] from `world` and `layout`.
///
/// Emits draw commands in hierarchical painter order (parent stacking contexts with per-sibling
/// `z_index` ascending, breaking ties by pre-order tree traversal index) with unified
/// `PushClip`/`PopClip` and `PushLayer`/`PopLayer` scoping so geometry, text, masks, and
/// isolated layers stay aligned for golden snapshot diffs and pass-splitting GPU
/// rendering
#[must_use]
pub fn build_resolved_draw_stream(
    world: &World,
    layout: &SolvedCanvasLayout,
    ctx: &UiDrawStreamContext<'_>,
) -> ResolvedUiDrawStream {
    build_resolved_draw_stream_inner(world, layout, ctx, None)
}

/// Builds a [`ResolvedUiDrawStream`] while reporting each emitted node's self draw-emission
/// duration in microseconds (`DrawEmit` phase) via `on_node_us`.
#[must_use]
pub fn build_resolved_draw_stream_profiled(
    world: &World,
    layout: &SolvedCanvasLayout,
    ctx: &UiDrawStreamContext<'_>,
    on_node_us: &mut dyn FnMut(Entity, f64),
) -> ResolvedUiDrawStream {
    build_resolved_draw_stream_inner(world, layout, ctx, Some(on_node_us))
}

fn build_resolved_draw_stream_inner(
    world: &World,
    layout: &SolvedCanvasLayout,
    ctx: &UiDrawStreamContext<'_>,
    profile: Option<&mut dyn FnMut(Entity, f64)>,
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

    let mut children_map: BTreeMap<Option<u64>, Vec<(i32, usize, &SolvedNodeLayout)>> =
        BTreeMap::new();
    for (order_idx, &entity) in layout.ordered_entities().iter().enumerate() {
        let Some(node) = layout.get(entity) else {
            continue;
        };
        let z_index = world
            .get_copied::<UiElement>(entity)
            .map_or(0, |e| e.z_index);
        let parent_key = node
            .parent
            .filter(|p| layout.get(*p).is_some())
            .map(|p| p.to_bits().get());
        children_map
            .entry(parent_key)
            .or_default()
            .push((z_index, order_idx, node));
    }
    for list in children_map.values_mut() {
        list.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    }

    let mut env = SubtreeEmitEnv {
        world,
        children_map: &children_map,
        ctx,
        profile,
    };
    let mut scratch = EmitScratch::default();
    let mut remaining_particles = ctx.max_particles_budget;
    if let Some(roots) = children_map.get(&None) {
        for &(z_index, _, node) in roots {
            emit_node_subtree(
                &mut env,
                node,
                z_index,
                1.0,
                &mut remaining_particles,
                &mut stream,
                &mut scratch,
            );
        }
    }

    stream
}

struct SubtreeEmitEnv<'a, 'b, 'p> {
    world: &'a World,
    children_map: &'b BTreeMap<Option<u64>, Vec<(i32, usize, &'a SolvedNodeLayout)>>,
    ctx: &'b UiDrawStreamContext<'a>,
    profile: Option<&'p mut dyn FnMut(Entity, f64)>,
}

fn emit_node_subtree(
    env: &mut SubtreeEmitEnv<'_, '_, '_>,
    node: &SolvedNodeLayout,
    z_index: i32,
    isolated_alpha_scale: f32,
    remaining_particles: &mut u32,
    stream: &mut ResolvedUiDrawStream,
    scratch: &mut EmitScratch,
) {
    if !node.visible || node.rect.width() <= 0.0 || node.rect.height() <= 0.0 {
        return;
    }

    let world = env.world;
    let style = env
        .ctx
        .resolved_styles
        .and_then(|map| map.get(&node.entity));
    let style_opacity = style.and_then(|s| s.opacity).unwrap_or(1.0);
    let total_alpha = canonicalize_f32(node.resolved_alpha * style_opacity).clamp(0.0, 1.0);
    if total_alpha <= 0.0 {
        return;
    }

    let relative_alpha = if isolated_alpha_scale > 0.0 {
        canonicalize_f32(total_alpha / isolated_alpha_scale).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let guid = world.get_copied::<EntityGuid>(node.entity).ok();
    let node_bits = node.entity.to_bits().get();
    let isolated_group = world
        .get_copied::<UiCanvasGroup>(node.entity)
        .is_ok_and(|g| g.isolated_layer);
    let blend_mode = world
        .get_copied::<UiLayerBlendMeta>(node.entity)
        .map_or(*b"norm", |meta| meta.blend_mode);
    let has_custom_blend = blend_mode != *b"norm";
    let filters = canonicalized_filters(world, node.entity);
    let mask = world.get_copied::<UiMask>(node.entity).ok();
    let soft_mask = mask.is_some_and(|m| {
        matches!(
            m.shape,
            UiMaskShape::AlphaTexture {
                threshold: None,
                ..
            }
        )
    });
    let isolated = isolated_group || !filters.is_empty() || soft_mask || has_custom_blend;
    let pushed_layer = isolated || !is_identity_render_transform(node.render_transform);
    let emitted_layer_alpha = if isolated { relative_alpha } else { 1.0 };
    if pushed_layer {
        stream.items.push(ResolvedUiDrawItem::PushLayer {
            node_bits,
            guid,
            alpha: emitted_layer_alpha,
            isolated,
            bounds: canonicalize_rect(node.rect),
            transform: canonicalize_render_transform(node.render_transform),
            filters,
            blend_mode,
        });
    }

    if let Some(mask_comp) = mask {
        stream.items.push(ResolvedUiDrawItem::PushClip {
            node_bits,
            clip: ResolvedUiClipRect::from_mask(node.rect, &mask_comp),
        });
    }

    let next_isolated_scale = if isolated {
        total_alpha
    } else {
        isolated_alpha_scale
    };
    let local_emit_alpha = if next_isolated_scale > 0.0 {
        canonicalize_f32(total_alpha / next_isolated_scale).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let target = NodeEmitTarget {
        world,
        node,
        z_index,
        guid,
        alpha: local_emit_alpha,
        style,
        ctx: env.ctx,
    };
    let retained = fetch_retained_layer(world, node.entity);
    if let Some(layer) = retained {
        stream.items.push(ResolvedUiDrawItem::PushRetainedLayer {
            node_bits,
            cache_key: layer.cache_key,
            bounds: canonicalize_rect(node.rect),
            force_dirty: layer.dirty,
            render_every_n_frames: layer.render_every_n_frames,
        });
    }
    let shader_effect = fetch_shader_effect(world, node.entity);
    if let Some(effect) = shader_effect {
        stream.items.push(ResolvedUiDrawItem::PushShaderEffect {
            node_bits,
            bounds: canonicalize_rect(node.rect),
            effect,
        });
    }
    let body_t0 = env.profile.is_some().then(std::time::Instant::now);
    emit_node_body(&target, remaining_particles, stream, scratch);
    if let (Some(t0), Some(cb)) = (body_t0, env.profile.as_deref_mut()) {
        cb(node.entity, t0.elapsed().as_secs_f64() * 1_000_000.0);
    }

    if let Some(children) = env.children_map.get(&Some(node_bits)) {
        for &(child_z, _, child_node) in children {
            emit_node_subtree(
                env,
                child_node,
                child_z,
                next_isolated_scale,
                remaining_particles,
                stream,
                scratch,
            );
        }
    }

    if shader_effect.is_some() {
        stream.items.push(ResolvedUiDrawItem::PopShaderEffect);
    }
    if retained.is_some() {
        stream.items.push(ResolvedUiDrawItem::PopRetainedLayer);
    }
    if mask.is_some() {
        stream.items.push(ResolvedUiDrawItem::PopClip);
    }
    if pushed_layer {
        stream.items.push(ResolvedUiDrawItem::PopLayer);
    }
}

fn emit_node_body(
    target: &NodeEmitTarget<'_>,
    remaining_particles: &mut u32,
    stream: &mut ResolvedUiDrawStream,
    scratch: &mut EmitScratch,
) {
    let world = target.world;
    let entity = target.node.entity;
    let node_gradient = world
        .get_cloned::<UiGradient>(entity)
        .ok()
        .map(|g| scaled_gradient(&g, target.alpha));

    emit_box_shadows(
        world,
        BoxShadowEmitSpec {
            entity,
            guid: target.guid,
            z_index: target.z_index,
            rect: target.node.rect,
            alpha: target.alpha,
            style: target.style,
            inset_pass: false,
        },
        stream,
    );

    let panel_start = stream.items.len();
    emit_panel(target, stream);
    if let Some(grad) = node_gradient.as_ref() {
        promote_panel_quad_to_gradient(panel_start, grad, stream);
    }
    emit_image(target, stream, &mut scratch.quads, &mut scratch.triangles);
    emit_render_target_surface(
        world,
        entity,
        target.guid,
        target.z_index,
        target.node.rect,
        target.alpha,
        stream,
    );
    emit_vector_canvas(
        world,
        entity,
        target.guid,
        target.z_index,
        target.node.rect,
        target.alpha,
        stream,
    );
    emit_progress_bar(target, stream);
    emit_slider(target, stream);
    emit_checkbox(target, stream);
    let button_start = stream.items.len();
    emit_button(target, stream);
    if let Some(grad) = node_gradient.as_ref() {
        promote_panel_quad_to_gradient(button_start, grad, stream);
    }
    let text_start = stream.items.len();
    emit_text_or_input(target, stream, &mut scratch.glyphs);
    if let Some(grad) = node_gradient.as_ref() {
        promote_text_runs_to_gradient(text_start, grad, stream);
    }
    emit_particle_pool(
        ParticleEmitSpec {
            world,
            entity,
            guid: target.guid,
            z_index: target.z_index,
            alpha: target.alpha,
            pools: target.ctx.particle_pools,
        },
        remaining_particles,
        stream,
    );
    emit_box_shadows(
        world,
        BoxShadowEmitSpec {
            entity,
            guid: target.guid,
            z_index: target.z_index,
            rect: target.node.rect,
            alpha: target.alpha,
            style: target.style,
            inset_pass: true,
        },
        stream,
    );
}

fn canonicalized_filters(world: &World, entity: Entity) -> Vec<UiFilterOp> {
    world
        .inspect::<UiFilterStack, _>(entity, |stack| {
            stack
                .ops
                .iter()
                .map(|op| match *op {
                    UiFilterOp::Blur(r) => UiFilterOp::Blur(canonicalize_f32(r).max(0.0)),
                    UiFilterOp::Brightness(v) => {
                        UiFilterOp::Brightness(canonicalize_f32(v).max(0.0))
                    }
                    UiFilterOp::Contrast(v) => UiFilterOp::Contrast(canonicalize_f32(v).max(0.0)),
                    UiFilterOp::Saturate(v) => UiFilterOp::Saturate(canonicalize_f32(v).max(0.0)),
                    UiFilterOp::DropShadow {
                        offset,
                        blur_radius,
                        color,
                    } => UiFilterOp::DropShadow {
                        offset: [canonicalize_f32(offset[0]), canonicalize_f32(offset[1])],
                        blur_radius: canonicalize_f32(blur_radius).max(0.0),
                        color: [
                            canonicalize_f32(color[0]).clamp(0.0, 1.0),
                            canonicalize_f32(color[1]).clamp(0.0, 1.0),
                            canonicalize_f32(color[2]).clamp(0.0, 1.0),
                            canonicalize_f32(color[3]).clamp(0.0, 1.0),
                        ],
                    },
                    UiFilterOp::BackdropFilter {
                        blur_radius,
                        brightness,
                        contrast,
                        saturate,
                    } => UiFilterOp::BackdropFilter {
                        blur_radius: canonicalize_f32(blur_radius).max(0.0),
                        brightness: canonicalize_f32(brightness).max(0.0),
                        contrast: canonicalize_f32(contrast).max(0.0),
                        saturate: canonicalize_f32(saturate).max(0.0),
                    },
                })
                .collect()
        })
        .unwrap_or_default()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::UiInteractionState;
    use ae_plugin_api::{UiButton, UiCanvas, UiCheckbox, UiElement, UiSlider, UiTextInput};
    use ae_ui_core::{MonospaceMockTextMeasurer, UiLayoutSolver};
    use std::collections::BTreeMap;

    #[test]
    fn disabled_controls_dim_alpha_and_password_ime_preedit_is_masked() {
        let mut world = World::new();
        let canvas = world.spawn((
            UiCanvas::default(),
            UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
        ));
        let sl_on = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [8.0, 8.0], [100.0, 20.0]),
            UiSlider::default(),
        ));
        let sl_off = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [8.0, 36.0], [100.0, 20.0]),
            UiSlider {
                is_enabled: false,
                ..UiSlider::default()
            },
        ));
        let cb_off = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [8.0, 64.0], [24.0, 24.0]),
            UiCheckbox {
                is_enabled: false,
                is_checked: true,
                ..UiCheckbox::default()
            },
        ));
        let btn = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [8.0, 96.0], [100.0, 28.0]),
            UiButton {
                disabled_color: [0.1, 0.2, 0.3, 1.0],
                ..UiButton::default()
            },
        ));
        let pw = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::new(
                ae_plugin_api::UiAnchor::TopLeft,
                [8.0, 132.0],
                [140.0, 28.0],
            ),
            UiTextInput {
                text: "ab".to_owned(),
                is_password: true,
                password_mask_char: '*',
                ..UiTextInput::default()
            },
        ));

        let mut solver = UiLayoutSolver::new();
        let measurer = MonospaceMockTextMeasurer::default();
        let solve_ctx = ae_ui_core::layout_solver::UiLayoutSolveContext {
            viewport_rect: ae_plugin_api::UiRect::new(0.0, 0.0, 300.0, 300.0),
            safe_area: ae_ui_core::layout_solver::SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        };
        let layout = solver.solve_canvas(&world, canvas, &solve_ctx);

        let mut states = BTreeMap::new();
        states.insert(
            btn,
            UiInteractionState {
                disabled: true,
                ..UiInteractionState::default()
            },
        );
        let ctx = UiDrawStreamContext {
            interaction_states: Some(&states),
            ime_preedit: Some((pw, "xy")),
            ..UiDrawStreamContext::new(&measurer)
        };
        let stream = build_resolved_draw_stream(&world, &layout, &ctx);

        let first_quad_alpha = |ent: Entity| {
            stream.items.iter().find_map(|item| match item {
                ResolvedUiDrawItem::Quad {
                    node_bits, quad, ..
                } if *node_bits == ent.to_bits().get() => Some(quad.color[3]),
                _ => None,
            })
        };
        let on_a = first_quad_alpha(sl_on).expect("slider on");
        let off_a = first_quad_alpha(sl_off).expect("slider off");
        assert!(off_a < on_a);
        assert!(first_quad_alpha(cb_off).expect("cb off") < 0.9);

        let btn_color = stream
            .items
            .iter()
            .find_map(|item| match item {
                ResolvedUiDrawItem::Quad {
                    node_bits, quad, ..
                } if *node_bits == btn.to_bits().get() => Some(quad.color),
                _ => None,
            })
            .expect("btn quad");
        assert_eq!(btn_color, [0.1, 0.2, 0.3, 1.0]);

        let pw_texts: Vec<&str> = stream
            .items
            .iter()
            .filter_map(|item| match item {
                ResolvedUiDrawItem::TextRun { node_bits, run, .. }
                    if *node_bits == pw.to_bits().get() =>
                {
                    Some(run.text.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(pw_texts, vec!["****"]);
        let _ = sl_on;
    }

    #[test]
    fn rich_text_links_emit_underline_and_action_glyphs_resolve_textures() {
        let mut world = World::new();
        let canvas = world.spawn((
            UiCanvas::default(),
            UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
        ));
        let txt = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::new(
                ae_plugin_api::UiAnchor::TopLeft,
                [10.0, 10.0],
                [200.0, 32.0],
            ),
            ae_plugin_api::UiText {
                text: "[action:jump] <a href=\"https://example.invalid\">Docs</a>".to_owned(),
                font_size: 16.0,
                ..ae_plugin_api::UiText::default()
            },
        ));
        let measurer = ae_ui_core::MonospaceMockTextMeasurer::default();
        let mut solver = ae_ui_core::UiLayoutSolver::new();
        let layout = solver.solve_canvas(
            &world,
            canvas,
            &ae_ui_core::UiLayoutSolveContext {
                viewport_rect: ae_plugin_api::UiRect::new(0.0, 0.0, 256.0, 128.0),
                safe_area: ae_ui_core::layout_solver::SafeAreaInsets::default(),
                dpi_scale: 1.0,
                default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
                text_measurer: &measurer,
            },
        );
        let mut action_icons = BTreeMap::new();
        action_icons.insert("jump".to_owned(), 42);
        let ctx = UiDrawStreamContext {
            action_icon_textures: Some(&action_icons),
            ..UiDrawStreamContext::new(&measurer)
        };
        let stream = build_resolved_draw_stream(&world, &layout, &ctx);

        let txt_run = stream
            .items
            .iter()
            .find_map(|item| match item {
                ResolvedUiDrawItem::TextRun { node_bits, run, .. }
                    if *node_bits == txt.to_bits().get() =>
                {
                    Some(run)
                }
                _ => None,
            })
            .expect("text run");
        assert_eq!(txt_run.inline_icons.len(), 1);
        assert_eq!(txt_run.inline_icons[0].texture_id, 42);
        assert_eq!(txt_run.links.len(), 1);
        let link = &txt_run.links[0];
        assert_eq!(link.href, "https://example.invalid");
        let mid = [
            (link.rect.min_x + link.rect.max_x) * 0.5,
            (link.rect.min_y + link.rect.max_y) * 0.5,
        ];
        assert_eq!(
            super::super::types::hit_test_text_link(&txt_run.links, mid),
            Some("https://example.invalid")
        );
        assert_eq!(
            super::super::types::hit_test_text_link(&txt_run.links, [f32::NAN, mid[1]]),
            None
        );
        // At least one underline Quad emitted for the hyperlink span.
        assert!(stream.items.iter().any(|item| matches!(
            item,
            ResolvedUiDrawItem::Quad { node_bits, quad, .. }
                if *node_bits == txt.to_bits().get() && (quad.rect.height() - 1.0).abs() < 1e-3
        )));
    }
}
