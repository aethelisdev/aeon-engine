// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-destructive UI Designer preview evaluators reusing [`UiStyleEngine`] for forced
//! `:hover`/`:pressed`/`:focused`/`:disabled` cascade resolution and [`UiLayoutSolver`] for
//! multi-child Taffy `Hug`/`Fill`/`Fixed` reflow simulation without mutating the live `World`.

use super::productivity::{UiPseudoStateLock, UiSizingMode, resolve_axis_extent};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, UiButton, UiCanvas, UiElement, UiImage, UiLayoutDirection, UiLayoutGroup, UiPanel,
    UiRect, UiText,
};
use ae_ui_core::SafeAreaInsets;
use ae_ui_core::contract::UiResolvedWidgetStyle;
use ae_ui_core::layout_solver::{UiLayoutSolveContext, UiLayoutSolver};
use ae_ui_core::traits::{UiTextMeasureRequest, UiTextMeasurer};
use ae_ui_reactive::style::selector::StyleMatchNode;
use ae_ui_reactive::style::{
    UiInteractionState, UiStyleEngine, UiStyleRef, UiStyleSheetAsset, UiThemeAsset,
};
use std::collections::BTreeMap;

/// Computed multi-child reflow bounds returned by [`solve_sizing_reflow_preview`].
#[derive(Debug, Clone, PartialEq)]
pub struct UiSizingReflowPreview {
    /// Original entity ID paired with its simulated Taffy layout rectangle.
    pub solved_rects: Vec<(Entity, UiRect)>,
    /// Simulated rectangle for the selected entity itself.
    pub selected_rect: UiRect,
}

/// Converts a Designer [`UiPseudoStateLock`] into [`UiInteractionState`] selector flags.
#[must_use]
pub const fn pseudo_lock_to_interaction_state(lock: UiPseudoStateLock) -> UiInteractionState {
    match lock {
        UiPseudoStateLock::None => UiInteractionState {
            hovered: false,
            pressed: false,
            focused: false,
            disabled: false,
            checked: false,
            rtl: false,
        },
        UiPseudoStateLock::Hover => UiInteractionState {
            hovered: true,
            pressed: false,
            focused: false,
            disabled: false,
            checked: false,
            rtl: false,
        },
        UiPseudoStateLock::Pressed => UiInteractionState {
            hovered: true,
            pressed: true,
            focused: false,
            disabled: false,
            checked: false,
            rtl: false,
        },
        UiPseudoStateLock::Focused => UiInteractionState {
            hovered: false,
            pressed: false,
            focused: true,
            disabled: false,
            checked: false,
            rtl: false,
        },
        UiPseudoStateLock::Disabled => UiInteractionState {
            hovered: false,
            pressed: false,
            focused: false,
            disabled: true,
            checked: false,
            rtl: false,
        },
    }
}

/// Resolves the live [`UiResolvedWidgetStyle`] for `entity` under forced pseudo-state `lock`
/// against `theme` and `stylesheet` without mutating `world`.
///
/// Returns `None` when `lock == UiPseudoStateLock::None` or when no stylesheet declaration matches.
#[must_use]
pub fn resolve_locked_pseudo_style(
    world: &World,
    entity: Entity,
    theme: &UiThemeAsset,
    stylesheet: &UiStyleSheetAsset,
    lock: UiPseudoStateLock,
) -> Option<UiResolvedWidgetStyle> {
    if lock == UiPseudoStateLock::None || !world.contains(entity) {
        return None;
    }
    let target_ref = style_ref_for_entity(world, entity)?;
    let mut ancestors = Vec::new();
    let mut cur = entity;
    for _ in 0..32 {
        let Ok(parent) = world.get_copied::<Parent>(cur) else {
            break;
        };
        if !world.contains(parent.0) {
            break;
        }
        if let Some(p_ref) = style_ref_for_entity(world, parent.0) {
            ancestors.push((p_ref, UiInteractionState::default()));
        }
        cur = parent.0;
    }
    let ancestor_refs: Vec<StyleMatchNode<'_>> = ancestors.iter().map(|(r, s)| (r, *s)).collect();

    let mut engine = UiStyleEngine::new();
    engine.set_theme(theme.clone()).ok()?;
    engine.upsert_stylesheet(stylesheet.clone()).ok()?;
    let state = pseudo_lock_to_interaction_state(lock);
    let trace = engine.resolve_style_for_chain((&target_ref, state), &ancestor_refs);
    if trace.matched_selectors.is_empty() && trace.sources.is_empty() {
        return None;
    }
    Some(trace.resolved_style)
}

fn style_ref_for_entity(world: &World, entity: Entity) -> Option<UiStyleRef> {
    if let Ok(existing) = world.get_cloned::<UiStyleRef>(entity) {
        return Some(existing);
    }
    if world.has::<UiButton>(entity) {
        return Some(UiStyleRef::new("UiButton"));
    }
    if world.has::<UiPanel>(entity) {
        return Some(UiStyleRef::new("UiPanel"));
    }
    if world.has::<UiText>(entity) {
        return Some(UiStyleRef::new("UiText"));
    }
    if world.has::<UiImage>(entity) {
        return Some(UiStyleRef::new("UiImage"));
    }
    None
}

/// Clones `selected`'s enclosing [`UiCanvas`] hierarchy into a scratch `World`, applies `mode`
/// non-destructively onto the cloned `selected` element, and runs [`UiLayoutSolver::solve_canvas`]
/// to obtain real multi-child Taffy reflow rectangles.
///
/// Returns `None` when `selected` is missing, has no `UiElement`, or `viewport_rect` is invalid.
#[must_use]
pub fn solve_sizing_reflow_preview(
    world: &World,
    selected: Entity,
    mode: UiSizingMode,
    viewport_rect: UiRect,
    measurer: &dyn UiTextMeasurer,
) -> Option<UiSizingReflowPreview> {
    if !world.contains(selected)
        || !world.has::<UiElement>(selected)
        || !viewport_rect.min_x.is_finite()
        || !viewport_rect.max_x.is_finite()
        || viewport_rect.width() <= 0.0
        || viewport_rect.height() <= 0.0
    {
        return None;
    }

    let root = find_canvas_or_top_root(world, selected);
    let mut scratch = World::new();
    let mut orig_to_clone: BTreeMap<Entity, Entity> = BTreeMap::new();
    let mut order: Vec<Entity> = Vec::new();
    collect_subtree_bfs(world, root, &mut order);

    let root_clone = spawn_cloned_node(world, &mut scratch, root, None, true);
    orig_to_clone.insert(root, root_clone);

    for &orig in order.iter().skip(1) {
        let parent_clone = world
            .get_copied::<Parent>(orig)
            .ok()
            .and_then(|p| orig_to_clone.get(&p.0).copied());
        let cloned = spawn_cloned_node(world, &mut scratch, orig, parent_clone, false);
        orig_to_clone.insert(orig, cloned);
    }

    let selected_clone = *orig_to_clone.get(&selected)?;
    apply_sizing_mode_override(
        world,
        &mut scratch,
        selected,
        selected_clone,
        mode,
        viewport_rect,
        measurer,
    );

    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(
        &scratch,
        root_clone,
        &UiLayoutSolveContext {
            viewport_rect,
            safe_area: SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: UiLayoutDirection::Ltr,
            text_measurer: measurer,
        },
    );
    let selected_rect = solved.get(selected_clone)?.rect;
    let mut solved_rects = Vec::with_capacity(orig_to_clone.len());
    for (orig, cloned) in orig_to_clone {
        if let Some(node) = solved.get(cloned) {
            solved_rects.push((orig, node.rect));
        }
    }
    Some(UiSizingReflowPreview {
        solved_rects,
        selected_rect,
    })
}

fn find_canvas_or_top_root(world: &World, start: Entity) -> Entity {
    let mut cur = start;
    for _ in 0..64 {
        if world.has::<UiCanvas>(cur) {
            return cur;
        }
        let Ok(parent) = world.get_copied::<Parent>(cur) else {
            break;
        };
        if !world.contains(parent.0) {
            break;
        }
        cur = parent.0;
    }
    cur
}

fn collect_subtree_bfs(world: &World, root: Entity, out: &mut Vec<Entity>) {
    let mut children_map: BTreeMap<Entity, Vec<Entity>> = BTreeMap::new();
    for (ent, parent) in world.query::<(Entity, &Parent)>().iter() {
        children_map.entry(parent.0).or_default().push(ent);
    }
    for list in children_map.values_mut() {
        list.sort_by_key(|e| e.to_bits().get());
    }
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(root);
    while let Some(cur) = queue.pop_front() {
        out.push(cur);
        if let Some(kids) = children_map.get(&cur) {
            for &kid in kids {
                queue.push_back(kid);
            }
        }
    }
}

fn spawn_cloned_node(
    src: &World,
    dst: &mut World,
    orig: Entity,
    parent_clone: Option<Entity>,
    force_canvas: bool,
) -> Entity {
    let el = src.get_copied::<UiElement>(orig).unwrap_or_default();
    let cloned = dst.spawn((el,));
    if let Some(p) = parent_clone {
        let _ = dst.insert(cloned, (Parent(p),));
    }
    if let Ok(canvas) = src.get_copied::<UiCanvas>(orig) {
        let _ = dst.insert(cloned, (canvas,));
    } else if force_canvas {
        let _ = dst.insert(cloned, (UiCanvas::default(),));
    }
    if let Ok(lg) = src.get_copied::<UiLayoutGroup>(orig) {
        let _ = dst.insert(cloned, (lg,));
    }
    if let Ok(txt) = src.get_cloned::<UiText>(orig) {
        let _ = dst.insert(cloned, (txt,));
    }
    if let Ok(panel) = src.get_copied::<UiPanel>(orig) {
        let _ = dst.insert(cloned, (panel,));
    }
    if let Ok(btn) = src.get_cloned::<UiButton>(orig) {
        let _ = dst.insert(cloned, (btn,));
    }
    if let Ok(img) = src.get_copied::<UiImage>(orig) {
        let _ = dst.insert(cloned, (img,));
    }
    cloned
}

fn apply_sizing_mode_override(
    src: &World,
    dst: &mut World,
    orig: Entity,
    cloned: Entity,
    mode: UiSizingMode,
    viewport_rect: UiRect,
    measurer: &dyn UiTextMeasurer,
) {
    let content_w = src
        .get_cloned::<UiText>(orig)
        .ok()
        .map(|txt| {
            measurer
                .measure_text(&UiTextMeasureRequest::new(&txt.text, txt.font_size, None))
                .width
                + 16.0
        })
        .unwrap_or_else(|| {
            src.get_copied::<UiElement>(orig)
                .map_or(64.0, |e| e.size_delta[0].max(1.0))
        });
    let parent_w = src
        .get_copied::<Parent>(orig)
        .ok()
        .and_then(|p| src.get_copied::<UiElement>(p.0).ok())
        .map_or(viewport_rect.width(), |pe| {
            pe.compute_rect(viewport_rect.width(), viewport_rect.height())
                .width()
        });
    let target_w = resolve_axis_extent(mode, content_w, parent_w);
    let _ = dst.mutate::<UiElement, _>(cloned, |el| {
        if matches!(mode, UiSizingMode::Fill { .. }) {
            el.anchor_min[0] = 0.0;
            el.anchor_max[0] = 1.0;
            el.size_delta[0] = 0.0;
            el.anchored_position[0] = 0.0;
        } else {
            el.size_delta[0] = target_w;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{UiAnchor, UiLayoutType};
    use ae_ui_core::traits::MonospaceMockTextMeasurer;
    use ae_ui_reactive::style::{UiStyleDeclValue, UiStyleProperty, UiStyleRuleDecl, UiTokenValue};

    #[test]
    fn resolve_locked_pseudo_style_applies_real_stylesheet_hover_and_pressed() {
        let mut world = World::new();
        let btn = world.spawn((UiButton::default(), UiStyleRef::new("UiButton")));
        let theme = UiThemeAsset::dark_default();
        let mut sheet = UiStyleSheetAsset::new("preview");
        sheet.add_rule(
            "UiButton:hover",
            vec![UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::Literal(UiTokenValue::Color([0.1, 0.7, 0.9, 1.0])),
            }],
        );
        sheet.add_rule(
            "UiButton:pressed",
            vec![UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::Literal(UiTokenValue::Color([0.9, 0.3, 0.1, 1.0])),
            }],
        );

        assert!(
            resolve_locked_pseudo_style(&world, btn, &theme, &sheet, UiPseudoStateLock::None)
                .is_none()
        );
        let hover =
            resolve_locked_pseudo_style(&world, btn, &theme, &sheet, UiPseudoStateLock::Hover)
                .expect("hover resolved");
        assert_eq!(hover.background_color, Some([0.1, 0.7, 0.9, 1.0]));
        let pressed =
            resolve_locked_pseudo_style(&world, btn, &theme, &sheet, UiPseudoStateLock::Pressed)
                .expect("pressed resolved");
        assert_eq!(pressed.background_color, Some([0.9, 0.3, 0.1, 1.0]));
    }

    #[test]
    fn sizing_reflow_preview_shifts_sibling_in_horizontal_layout_without_mutating_world() {
        let mut world = World::new();
        let canvas = world.spawn((
            UiCanvas::default(),
            UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
        ));
        let row = world.spawn((
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [400.0, 60.0]),
            UiLayoutGroup {
                layout_type: UiLayoutType::Horizontal,
                spacing: 10.0,
                padding: [0.0; 4],
            },
        ));
        let first = world.spawn((
            Parent(row),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [80.0, 40.0]),
            UiText::new("Hello World", 16.0),
        ));
        let second = world.spawn((
            Parent(row),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [80.0, 40.0]),
        ));

        let measurer = MonospaceMockTextMeasurer::default();
        let vp = UiRect::new(0.0, 0.0, 400.0, 200.0);
        let fixed =
            solve_sizing_reflow_preview(&world, first, UiSizingMode::Fixed(80.0), vp, &measurer)
                .expect("fixed preview");
        let wider =
            solve_sizing_reflow_preview(&world, first, UiSizingMode::Fixed(180.0), vp, &measurer)
                .expect("wider preview");

        let fixed_second_x = fixed
            .solved_rects
            .iter()
            .find(|(e, _)| *e == second)
            .expect("second fixed")
            .1
            .min_x;
        let wider_second_x = wider
            .solved_rects
            .iter()
            .find(|(e, _)| *e == second)
            .expect("second wider")
            .1
            .min_x;
        assert!(
            wider_second_x > fixed_second_x + 50.0,
            "expected sibling to reflow right: {fixed_second_x} -> {wider_second_x}"
        );
        // Live world remains completely untouched.
        assert_eq!(
            world
                .get_copied::<UiElement>(first)
                .expect("orig")
                .size_delta[0],
            80.0
        );
        // Negative case: invalid viewport rejected safely.
        assert!(
            solve_sizing_reflow_preview(
                &world,
                first,
                UiSizingMode::Hug,
                UiRect::new(0.0, 0.0, 0.0, 10.0),
                &measurer,
            )
            .is_none()
        );
    }
}
