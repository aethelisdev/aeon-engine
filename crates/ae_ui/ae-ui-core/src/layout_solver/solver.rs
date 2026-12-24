// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Recursive hybrid `taffy 0.16` + `RectTransform` layout engine enforcing strict flow vs.
//! anchored ownership boundaries, intrinsic [`UiTextMeasurer`](crate::traits::UiTextMeasurer)
//! text wrapping, `UiSafeArea` insets, RTL mirroring, and `pixel_perfect` snapping.

use super::style_map::{
    TaffyStyleInput, apply_aspect_ratio_to_rect, apply_safe_area_to_rect, build_taffy_style,
    clean_finite, compute_canvas_scale_factor, mirror_element_for_rtl, mirror_hit_padding_for_rtl,
    resolve_direction, snap_rect_pixel_perfect,
};
use super::types::{
    SolvedCanvasLayout, SolvedNodeLayout, UiLayoutFlow, UiLayoutFlowKind, UiLayoutSolveContext,
};
use crate::rich_text::{UiTextOptions, measure_and_fit_rich_text};
use crate::text_edit::format_text_input_display;
use crate::traits::UiTextMeasureRequest;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, UiAspectRatio, UiCanvas, UiCanvasGroup, UiElement, UiLayoutDirection, UiLayoutGroup,
    UiPadding, UiRect, UiRenderTransform, UiSafeArea, UiSizeConstraint, UiText, UiTextInput,
};
use std::collections::BTreeMap;
use taffy::prelude as tf;

#[derive(Debug, Clone, Copy)]
struct TextMeasureCtx {
    entity: Entity,
    direction: UiLayoutDirection,
    has_text: bool,
}

#[derive(Debug, Clone, Copy)]
struct InheritedFrameState {
    direction: UiLayoutDirection,
    alpha: f32,
    visible: bool,
    pixel_perfect: bool,
    dpi_scale: f32,
}

struct FreeChildParams<'a> {
    entity: Entity,
    parent_entity: Entity,
    parent_rect: UiRect,
    inherited: InheritedFrameState,
    ctx: &'a UiLayoutSolveContext<'a>,
}

struct FlowSubtreeParams<'a> {
    container_entity: Entity,
    container_parent: Option<Entity>,
    container_rect: UiRect,
    inherited: InheritedFrameState,
    flow: UiLayoutFlow,
    ctx: &'a UiLayoutSolveContext<'a>,
    record_root_in_out: bool,
}

struct BuildNodeParams {
    entity: Entity,
    parent: Option<Entity>,
    explicit_flow: Option<UiLayoutFlow>,
    inherited: InheritedFrameState,
    in_overlay_parent: bool,
}

struct TaffyBuiltNode {
    entity: Entity,
    parent: Option<Entity>,
    taffy_id: tf::NodeId,
    flow_children: Vec<TaffyBuiltNode>,
    free_children: Vec<Entity>,
    inherited: InheritedFrameState,
    flow: Option<UiLayoutFlow>,
}

/// Reusable headless layout solver uniting `taffy 0.16` Flexbox/Grid/WrapBox/Overlay with
/// normalized `RectTransform` anchoring.
pub struct UiLayoutSolver {
    taffy: tf::TaffyTree<TextMeasureCtx>,
    children_by_parent: BTreeMap<u64, Vec<Entity>>,
    pub(super) last_canvas_hashes: BTreeMap<Entity, u64>,
    pseudo_localization: bool,
}

impl Default for UiLayoutSolver {
    fn default() -> Self {
        Self {
            taffy: tf::TaffyTree::new(),
            children_by_parent: BTreeMap::new(),
            last_canvas_hashes: BTreeMap::new(),
            pseudo_localization: false,
        }
    }
}

impl UiLayoutSolver {
    /// Creates a new reusable layout solver instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Enables or disables global runtime `1.5x` pseudolocalization layout expansion.
    pub fn set_pseudo_localization(&mut self, enabled: bool) {
        self.pseudo_localization = enabled;
    }

    /// Returns whether global runtime `1.5x` pseudolocalization layout expansion is enabled.
    #[must_use]
    pub const fn pseudo_localization(&self) -> bool {
        self.pseudo_localization
    }

    /// Solves the complete hierarchy rooted at `canvas_entity` under `ctx` without touching GPU state.
    ///
    /// Returns an empty [`SolvedCanvasLayout`] if `canvas_entity` is missing or `viewport_rect`
    /// has non-finite / non-positive extents.
    pub fn solve_canvas(
        &mut self,
        world: &World,
        canvas_entity: Entity,
        ctx: &UiLayoutSolveContext<'_>,
    ) -> SolvedCanvasLayout {
        self.solve_canvas_inner(world, canvas_entity, ctx, None)
    }

    /// Solves the hierarchy rooted at `canvas_entity` while reporting per-node self layout
    /// durations in microseconds (`Layout` phase) via `on_node_us`.
    pub fn solve_canvas_profiled(
        &mut self,
        world: &World,
        canvas_entity: Entity,
        ctx: &UiLayoutSolveContext<'_>,
        on_node_us: &mut dyn FnMut(Entity, f64),
    ) -> SolvedCanvasLayout {
        self.solve_canvas_inner(world, canvas_entity, ctx, Some(on_node_us))
    }

    pub(super) fn solve_canvas_inner(
        &mut self,
        world: &World,
        canvas_entity: Entity,
        ctx: &UiLayoutSolveContext<'_>,
        mut profile: Option<&mut dyn FnMut(Entity, f64)>,
    ) -> SolvedCanvasLayout {
        let mut out = SolvedCanvasLayout::default();
        if !world.contains(canvas_entity)
            || !ctx.viewport_rect.min_x.is_finite()
            || !ctx.viewport_rect.min_y.is_finite()
            || !ctx.viewport_rect.max_x.is_finite()
            || !ctx.viewport_rect.max_y.is_finite()
            || ctx.viewport_rect.width() <= 0.0
            || ctx.viewport_rect.height() <= 0.0
        {
            return out;
        }
        let root_t0 = profile.is_some().then(std::time::Instant::now);
        self.taffy.clear();

        let canvas = world
            .get_copied::<UiCanvas>(canvas_entity)
            .unwrap_or_default();
        let dpi_scale = if ctx.dpi_scale.is_finite() && ctx.dpi_scale > 0.0 {
            ctx.dpi_scale
        } else {
            1.0
        };
        let scale_factor = compute_canvas_scale_factor(
            canvas.scale_mode,
            ctx.viewport_rect.width(),
            ctx.viewport_rect.height(),
            dpi_scale,
        );
        out.canvas_entity = Some(canvas_entity);
        out.canvas_scale_factor = scale_factor;

        self.rebuild_parent_index(world);

        let root_dir = resolve_direction(Some(canvas.direction), ctx.default_direction);
        let root_elem = world.get_copied::<UiElement>(canvas_entity).ok();
        let root_visible = root_elem.is_none_or(|e| e.visible);
        let root_alpha = Self::resolve_node_alpha(world, canvas_entity, root_elem.as_ref(), 1.0);
        let mut root_rect = ctx.viewport_rect;
        if let Ok(safe) = world.get_copied::<UiSafeArea>(canvas_entity) {
            root_rect = apply_safe_area_to_rect(root_rect, &ctx.safe_area, &safe);
        }
        if canvas.pixel_perfect {
            root_rect = snap_rect_pixel_perfect(root_rect, dpi_scale);
        }

        let root_hit = Self::compute_hit_rect(root_rect, root_elem.as_ref(), root_dir);
        let root_rt = Self::read_sanitized_render_transform(world, canvas_entity);
        out.insert(SolvedNodeLayout {
            entity: canvas_entity,
            parent: None,
            rect: root_rect,
            hit_test_rect: root_hit,
            resolved_direction: root_dir,
            resolved_alpha: root_alpha,
            participated_in_flow: false,
            render_transform: root_rt,
            visible: root_visible,
        });

        let root_inherited = InheritedFrameState {
            direction: root_dir,
            alpha: root_alpha,
            visible: root_visible,
            pixel_perfect: canvas.pixel_perfect,
            dpi_scale,
        };
        if let (Some(t0), Some(cb)) = (root_t0, profile.as_deref_mut()) {
            cb(canvas_entity, t0.elapsed().as_secs_f64() * 1_000_000.0);
        }

        if let Some(flow) = Self::resolve_container_flow(world, canvas_entity) {
            self.solve_taffy_flow_subtree(
                world,
                &FlowSubtreeParams {
                    container_entity: canvas_entity,
                    container_parent: None,
                    container_rect: root_rect,
                    inherited: root_inherited,
                    flow,
                    ctx,
                    record_root_in_out: false,
                },
                &mut out,
                &mut profile,
            );
        } else {
            self.dispatch_free_children(
                world,
                (canvas_entity, root_rect),
                root_inherited,
                ctx,
                &mut out,
                &mut profile,
            );
        }

        out
    }

    fn rebuild_parent_index(&mut self, world: &World) {
        self.children_by_parent.clear();
        for (entity, parent) in world.query::<(Entity, &Parent)>().iter() {
            self.children_by_parent
                .entry(parent.0.to_bits().get())
                .or_default()
                .push(entity);
        }
        for list in self.children_by_parent.values_mut() {
            list.sort_by_key(|e| e.to_bits().get());
        }
    }

    fn resolve_container_flow(world: &World, entity: Entity) -> Option<UiLayoutFlow> {
        if let Ok(flow) = world.get_copied::<UiLayoutFlow>(entity) {
            return Some(flow);
        }
        if let Ok(group) = world.get_copied::<UiLayoutGroup>(entity) {
            return Some(UiLayoutFlow::from(&group));
        }
        None
    }

    fn resolve_node_alpha(
        world: &World,
        entity: Entity,
        elem: Option<&UiElement>,
        inherited_alpha: f32,
    ) -> f32 {
        let local_alpha = elem.map_or(1.0, |e| clean_finite(e.alpha, 1.0).clamp(0.0, 1.0));
        if let Ok(group) = world.get_copied::<UiCanvasGroup>(entity) {
            let group_alpha = clean_finite(group.alpha, 1.0).clamp(0.0, 1.0);
            let base = if group.ignore_parent_groups {
                1.0
            } else {
                inherited_alpha
            };
            base * group_alpha * local_alpha
        } else {
            inherited_alpha * local_alpha
        }
    }

    fn compute_hit_rect(
        rect: UiRect,
        elem: Option<&UiElement>,
        direction: UiLayoutDirection,
    ) -> UiRect {
        let Some(e) = elem else {
            return rect;
        };
        let is_rtl = direction == UiLayoutDirection::Rtl;
        rect.expanded_by(mirror_hit_padding_for_rtl(e.hit_test_padding, is_rtl))
    }

    fn dispatch_free_children(
        &mut self,
        world: &World,
        (parent_entity, parent_rect): (Entity, UiRect),
        inherited: InheritedFrameState,
        ctx: &UiLayoutSolveContext<'_>,
        out: &mut SolvedCanvasLayout,
        profile: &mut Option<&mut dyn FnMut(Entity, f64)>,
    ) {
        let children: Vec<Entity> = self
            .children_by_parent
            .get(&parent_entity.to_bits().get())
            .cloned()
            .unwrap_or_default();

        for child in children {
            self.solve_free_rect_child(
                world,
                &FreeChildParams {
                    entity: child,
                    parent_entity,
                    parent_rect,
                    inherited,
                    ctx,
                },
                out,
                profile,
            );
        }
    }

    fn solve_free_rect_child(
        &mut self,
        world: &World,
        params: &FreeChildParams<'_>,
        out: &mut SolvedCanvasLayout,
        profile: &mut Option<&mut dyn FnMut(Entity, f64)>,
    ) {
        let node_t0 = profile.is_some().then(std::time::Instant::now);
        let FreeChildParams {
            entity,
            parent_entity,
            parent_rect,
            inherited,
            ctx,
        } = *params;
        let elem = world.get_copied::<UiElement>(entity).ok();
        let node_dir = resolve_direction(
            world
                .get_copied::<UiCanvas>(entity)
                .ok()
                .map(|c| c.direction),
            inherited.direction,
        );
        let is_rtl = node_dir == UiLayoutDirection::Rtl;
        let visible = inherited.visible && elem.is_none_or(|e| e.visible);
        let alpha = Self::resolve_node_alpha(world, entity, elem.as_ref(), inherited.alpha);

        let mut rect = if let Some(ref e) = elem {
            let effective = mirror_element_for_rtl(e, is_rtl);
            effective.compute_rect_in_parent(parent_rect)
        } else {
            parent_rect
        };
        if let Ok(safe) = world.get_copied::<UiSafeArea>(entity) {
            rect = apply_safe_area_to_rect(rect, &ctx.safe_area, &safe);
        }
        if let Ok(aspect) = world.get_copied::<UiAspectRatio>(entity) {
            let pivot = elem.map_or([0.5, 0.5], |e| e.pivot);
            rect = apply_aspect_ratio_to_rect(rect, &aspect, pivot);
        }
        if inherited.pixel_perfect {
            rect = snap_rect_pixel_perfect(rect, inherited.dpi_scale);
        }

        let hit_test_rect = Self::compute_hit_rect(rect, elem.as_ref(), node_dir);
        let rt = Self::read_sanitized_render_transform(world, entity);
        out.insert(SolvedNodeLayout {
            entity,
            parent: Some(parent_entity),
            rect,
            hit_test_rect,
            resolved_direction: node_dir,
            resolved_alpha: alpha,
            participated_in_flow: false,
            render_transform: rt,
            visible,
        });

        let next_inherited = InheritedFrameState {
            direction: node_dir,
            alpha,
            visible,
            pixel_perfect: inherited.pixel_perfect,
            dpi_scale: inherited.dpi_scale,
        };
        if let (Some(t0), Some(cb)) = (node_t0, profile.as_deref_mut()) {
            cb(entity, t0.elapsed().as_secs_f64() * 1_000_000.0);
        }
        if let Some(flow) = Self::resolve_container_flow(world, entity) {
            self.solve_taffy_flow_subtree(
                world,
                &FlowSubtreeParams {
                    container_entity: entity,
                    container_parent: Some(parent_entity),
                    container_rect: rect,
                    inherited: next_inherited,
                    flow,
                    ctx,
                    record_root_in_out: false,
                },
                out,
                profile,
            );
        } else {
            self.dispatch_free_children(world, (entity, rect), next_inherited, ctx, out, profile);
        }
    }

    fn solve_taffy_flow_subtree(
        &mut self,
        world: &World,
        params: &FlowSubtreeParams<'_>,
        out: &mut SolvedCanvasLayout,
        profile: &mut Option<&mut dyn FnMut(Entity, f64)>,
    ) {
        let flow_t0 = profile.is_some().then(std::time::Instant::now);
        let FlowSubtreeParams {
            container_entity,
            container_parent,
            container_rect,
            inherited,
            flow,
            ctx,
            record_root_in_out,
        } = *params;
        let Ok(built_root) = self.build_taffy_node(
            world,
            BuildNodeParams {
                entity: container_entity,
                parent: container_parent,
                explicit_flow: Some(flow),
                inherited,
                in_overlay_parent: false,
            },
        ) else {
            return;
        };

        let container_w = container_rect.width().max(0.0);
        let container_h = container_rect.height().max(0.0);
        if let Ok(mut root_style) = self.taffy.style(built_root.taffy_id).cloned() {
            root_style.size = tf::Size {
                width: tf::Dimension::length(container_w),
                height: tf::Dimension::length(container_h),
            };
            let _ = self.taffy.set_style(built_root.taffy_id, root_style);
        }

        let available = tf::Size {
            width: tf::AvailableSpace::Definite(container_w),
            height: tf::AvailableSpace::Definite(container_h),
        };

        let text_measurer = ctx.text_measurer;
        let _ = self.taffy.compute_layout_with_measure(
            built_root.taffy_id,
            available,
            |inputs, _node_id, node_ctx, style| {
                let leaf_t0 = profile.is_some().then(std::time::Instant::now);
                let entity_opt = node_ctx
                    .as_deref()
                    .filter(|m| m.has_text)
                    .map(|m| (m.entity, m.direction));
                let measured = taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known_dims, avail_space| {
                        let Some((entity, direction)) = entity_opt else {
                            return tf::Size::ZERO;
                        };
                        let max_width = known_dims.width.or(match avail_space.width {
                            tf::AvailableSpace::Definite(w) => Some(w),
                            tf::AvailableSpace::MaxContent | tf::AvailableSpace::MinContent => None,
                        });
                        let max_height = known_dims.height.or(match avail_space.height {
                            tf::AvailableSpace::Definite(h) => Some(h),
                            tf::AvailableSpace::MaxContent | tf::AvailableSpace::MinContent => None,
                        });
                        let mut text_opts = world
                            .get_copied::<UiTextOptions>(entity)
                            .unwrap_or_default();
                        if self.pseudo_localization {
                            text_opts.pseudo_localization = true;
                        }
                        let measured = if world.has::<UiText>(entity) {
                            world
                                .inspect::<UiText, _>(entity, |txt| {
                                    let mut opts = text_opts;
                                    if txt.pseudo_localization {
                                        opts.pseudo_localization = true;
                                    }
                                    measure_and_fit_rich_text(
                                        &txt.text,
                                        txt.font_size,
                                        direction,
                                        max_width,
                                        max_height,
                                        &opts,
                                        text_measurer,
                                    )
                                    .measured
                                })
                                .unwrap_or_default()
                        } else {
                            world
                                .inspect::<UiTextInput, _>(entity, |input| {
                                    let edit = world
                                        .inspect::<crate::text_edit::UiTextEditState, _>(
                                            entity,
                                            Clone::clone,
                                        )
                                        .ok();
                                    let display = format_text_input_display(input, edit.as_ref());
                                    let font_size =
                                        if input.font_size.is_finite() && input.font_size > 0.0 {
                                            input.font_size
                                        } else {
                                            14.0
                                        };
                                    let wrap_width = if input.word_wrap || input.multiline {
                                        max_width
                                    } else {
                                        None
                                    };
                                    let req = UiTextMeasureRequest {
                                        text: &display,
                                        font_size,
                                        max_width: wrap_width,
                                        line_height_scale: 1.2,
                                        direction,
                                        font_id: 0,
                                    };
                                    text_measurer.measure_text(&req)
                                })
                                .unwrap_or_default()
                        };
                        tf::Size {
                            width: known_dims.width.unwrap_or(measured.width),
                            height: known_dims.height.unwrap_or(measured.height),
                        }
                    },
                );
                if let (Some(t0), Some(meta), Some(cb)) =
                    (leaf_t0, node_ctx, profile.as_deref_mut())
                {
                    cb(meta.entity, t0.elapsed().as_secs_f64() * 1_000_000.0);
                }
                measured
            },
        );
        if let (Some(t0), Some(cb)) = (flow_t0, profile.as_deref_mut()) {
            cb(container_entity, t0.elapsed().as_secs_f64() * 1_000_000.0);
        }

        self.collect_taffy_outputs(
            world,
            &built_root,
            (
                [container_rect.min_x, container_rect.min_y],
                record_root_in_out,
            ),
            ctx,
            out,
            profile,
        );
    }

    fn build_taffy_node(
        &mut self,
        world: &World,
        params: BuildNodeParams,
    ) -> Result<TaffyBuiltNode, taffy::TaffyError> {
        let BuildNodeParams {
            entity,
            parent,
            explicit_flow,
            inherited,
            in_overlay_parent,
        } = params;
        let elem = world.get_copied::<UiElement>(entity).ok();
        let flow = explicit_flow.or_else(|| Self::resolve_container_flow(world, entity));
        let padding = world.get_copied::<UiPadding>(entity).ok();
        let constraint = world.get_copied::<UiSizeConstraint>(entity).ok();
        let aspect = world.get_copied::<UiAspectRatio>(entity).ok();
        let has_text = world.has::<UiText>(entity) || world.has::<UiTextInput>(entity);
        let is_rtl = inherited.direction == UiLayoutDirection::Rtl;

        let style = build_taffy_style(&TaffyStyleInput {
            elem: elem.as_ref(),
            flow: flow.as_ref(),
            padding,
            constraint: constraint.as_ref(),
            aspect: aspect.as_ref(),
            in_overlay_parent,
            is_rtl,
            is_text_leaf: has_text,
        });

        let children: Vec<Entity> = self
            .children_by_parent
            .get(&entity.to_bits().get())
            .cloned()
            .unwrap_or_default();

        let is_flow_container = flow.is_some();
        let overlay_children = flow.is_some_and(|f| f.kind == UiLayoutFlowKind::Overlay);
        let mut flow_children = Vec::new();
        let mut child_taffy_ids = Vec::new();
        let mut free_children = Vec::new();

        for child in children {
            let child_elem = world.get_copied::<UiElement>(child).ok();
            let opts_out = child_elem.is_some_and(|e| e.ignore_layout);
            if is_flow_container && !opts_out {
                let child_visible = inherited.visible && child_elem.is_none_or(|e| e.visible);
                let child_alpha =
                    Self::resolve_node_alpha(world, child, child_elem.as_ref(), inherited.alpha);
                let child_dir = resolve_direction(
                    world
                        .get_copied::<UiCanvas>(child)
                        .ok()
                        .map(|c| c.direction),
                    inherited.direction,
                );
                let child_inherited = InheritedFrameState {
                    direction: child_dir,
                    alpha: child_alpha,
                    visible: child_visible,
                    pixel_perfect: inherited.pixel_perfect,
                    dpi_scale: inherited.dpi_scale,
                };
                let built = self.build_taffy_node(
                    world,
                    BuildNodeParams {
                        entity: child,
                        parent: Some(entity),
                        explicit_flow: None,
                        inherited: child_inherited,
                        in_overlay_parent: overlay_children,
                    },
                )?;
                child_taffy_ids.push(built.taffy_id);
                flow_children.push(built);
            } else {
                free_children.push(child);
            }
        }

        let taffy_id = self.taffy.new_with_children(style, &child_taffy_ids)?;
        let _ = self.taffy.set_node_context(
            taffy_id,
            Some(TextMeasureCtx {
                entity,
                direction: inherited.direction,
                has_text: has_text && flow_children.is_empty(),
            }),
        );

        Ok(TaffyBuiltNode {
            entity,
            parent,
            taffy_id,
            flow_children,
            free_children,
            inherited,
            flow,
        })
    }

    fn collect_taffy_outputs(
        &mut self,
        world: &World,
        node: &TaffyBuiltNode,
        (parent_origin, record_self): ([f32; 2], bool),
        ctx: &UiLayoutSolveContext<'_>,
        out: &mut SolvedCanvasLayout,
        profile: &mut Option<&mut dyn FnMut(Entity, f64)>,
    ) {
        let layout_rect = if let Ok(l) = self.taffy.layout(node.taffy_id) {
            let x = parent_origin[0] + l.location.x;
            let y = parent_origin[1] + l.location.y;
            UiRect::new(x, y, x + l.size.width.max(0.0), y + l.size.height.max(0.0))
        } else {
            UiRect::new(
                parent_origin[0],
                parent_origin[1],
                parent_origin[0],
                parent_origin[1],
            )
        };

        let mut rect = layout_rect;
        let elem = world.get_copied::<UiElement>(node.entity).ok();
        if record_self {
            if let Ok(safe) = world.get_copied::<UiSafeArea>(node.entity) {
                rect = apply_safe_area_to_rect(rect, &ctx.safe_area, &safe);
            }
            if node.inherited.pixel_perfect {
                rect = snap_rect_pixel_perfect(rect, node.inherited.dpi_scale);
            }
            let hit_test_rect =
                Self::compute_hit_rect(rect, elem.as_ref(), node.inherited.direction);
            let rt = Self::read_sanitized_render_transform(world, node.entity);
            out.insert(SolvedNodeLayout {
                entity: node.entity,
                parent: node.parent,
                rect,
                hit_test_rect,
                resolved_direction: node.inherited.direction,
                resolved_alpha: node.inherited.alpha,
                participated_in_flow: true,
                render_transform: rt,
                visible: node.inherited.visible,
            });
        } else if let Some(existing) = out.get(node.entity).copied() {
            rect = existing.rect;
        }

        for child in &node.flow_children {
            let _ = node.flow;
            self.collect_taffy_outputs(
                world,
                child,
                ([rect.min_x, rect.min_y], true),
                ctx,
                out,
                profile,
            );
        }

        for &free_child in &node.free_children {
            self.solve_free_rect_child(
                world,
                &FreeChildParams {
                    entity: free_child,
                    parent_entity: node.entity,
                    parent_rect: rect,
                    inherited: node.inherited,
                    ctx,
                },
                out,
                profile,
            );
        }
    }

    fn read_sanitized_render_transform(world: &World, entity: Entity) -> UiRenderTransform {
        let rt = world
            .get_copied::<UiRenderTransform>(entity)
            .unwrap_or_default();
        UiRenderTransform {
            translation: [
                clean_finite(rt.translation[0], 0.0),
                clean_finite(rt.translation[1], 0.0),
            ],
            scale: [
                clean_finite(rt.scale[0], 1.0),
                clean_finite(rt.scale[1], 1.0),
            ],
            rotation_deg: clean_finite(rt.rotation_deg, 0.0),
            shear: [
                clean_finite(rt.shear[0], 0.0),
                clean_finite(rt.shear[1], 0.0),
            ],
            pivot: [
                clean_finite(rt.pivot[0], 0.5),
                clean_finite(rt.pivot[1], 0.5),
            ],
        }
    }
}
