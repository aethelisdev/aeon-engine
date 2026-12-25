// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-destructive UI Designer preview evaluators reusing [`UiStyleEngine`] for forced
//! `:hover`/`:pressed`/`:focus`/`:disabled` cascade resolution and [`UiLayoutSolver`] for
//! multi-child Taffy `Hug`/`Fill`/`Fixed` reflow simulation without mutating the live `World`.

use super::productivity::{UiPseudoStateLock, UiSizingMode};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, UiAspectRatio, UiButton, UiCanvas, UiCanvasGroup, UiCheckbox, UiColorPicker, UiElement,
    UiImage, UiLayoutDirection, UiLayoutGroup, UiLayoutType, UiPadding, UiPanel, UiProgressBar,
    UiRadioOption, UiRect, UiRenderTransform, UiSafeArea, UiSizeConstraint, UiSlider, UiSpinBox,
    UiText, UiTextInput, UiToggleGroup,
};
use ae_ui_core::SafeAreaInsets;
use ae_ui_core::contract::UiResolvedWidgetStyle;
use ae_ui_core::layout_solver::{
    UiLayoutAlign, UiLayoutFlow, UiLayoutFlowKind, UiLayoutJustify, UiLayoutSolveContext,
    UiLayoutSolver,
};
use ae_ui_core::traits::UiTextMeasurer;
use ae_ui_reactive::style::selector::StyleMatchNode;
use ae_ui_reactive::style::{
    UiInteractionState, UiStyleDeclValue, UiStyleEngine, UiStyleProperty, UiStyleRef,
    UiStyleRuleDecl, UiStyleSheetAsset, UiThemeAsset, UiTokenValue,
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

fn token_decl(property: UiStyleProperty, token: &str) -> UiStyleRuleDecl {
    UiStyleRuleDecl {
        property,
        value: UiStyleDeclValue::TokenRef(token.to_string()),
    }
}

/// Builds the baseline token-backed pseudo-state stylesheet evaluated inside [`UiStyleEngine`]
/// at lower precedence than the user's `.aeuistyle` asset, avoiding hardcoded tint tables.
#[must_use]
pub fn baseline_pseudo_stylesheet() -> UiStyleSheetAsset {
    let mut sheet = UiStyleSheetAsset::new("__designer_baseline__");
    sheet.add_rule(
        "*:hover",
        vec![
            token_decl(UiStyleProperty::BackgroundColor, "color.surface"),
            token_decl(UiStyleProperty::BorderColor, "color.accent"),
            token_decl(UiStyleProperty::BorderWidth, "border.thin"),
            token_decl(UiStyleProperty::CornerRadius, "radius.md"),
        ],
    );
    sheet.add_rule(
        "*:pressed",
        vec![
            token_decl(UiStyleProperty::BackgroundColor, "color.accent"),
            token_decl(UiStyleProperty::BorderColor, "color.text"),
            token_decl(UiStyleProperty::BorderWidth, "border.thin"),
            token_decl(UiStyleProperty::CornerRadius, "radius.md"),
        ],
    );
    sheet.add_rule(
        "*:focus",
        vec![
            token_decl(UiStyleProperty::BackgroundColor, "color.surface"),
            token_decl(UiStyleProperty::BorderColor, "color.accent"),
            UiStyleRuleDecl {
                property: UiStyleProperty::BorderWidth,
                value: UiStyleDeclValue::Literal(UiTokenValue::Float(2.0)),
            },
            token_decl(UiStyleProperty::CornerRadius, "radius.md"),
        ],
    );
    sheet.add_rule(
        "*:disabled",
        vec![
            token_decl(UiStyleProperty::BackgroundColor, "color.surface"),
            token_decl(UiStyleProperty::BorderColor, "color.border"),
            token_decl(UiStyleProperty::BorderWidth, "border.thin"),
            token_decl(UiStyleProperty::CornerRadius, "radius.md"),
            UiStyleRuleDecl {
                property: UiStyleProperty::Opacity,
                value: UiStyleDeclValue::Literal(UiTokenValue::Float(0.45)),
            },
            UiStyleRuleDecl {
                property: UiStyleProperty::Disabled,
                value: UiStyleDeclValue::Literal(UiTokenValue::Bool(true)),
            },
        ],
    );
    sheet
}

/// Resolves the live [`UiResolvedWidgetStyle`] for `entity` under forced pseudo-state `lock`
/// against `theme`, token-backed baseline rules, and user `stylesheet` without mutating `world`.
///
/// User stylesheet rules always override baseline rules via [`UiStyleEngine`] cascade order.
/// Returns `None` when `lock == UiPseudoStateLock::None` or `entity` is missing from `world`.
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
    engine
        .upsert_stylesheet(baseline_pseudo_stylesheet())
        .ok()?;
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
    let kind = if world.has::<UiButton>(entity) {
        "UiButton"
    } else if world.has::<UiPanel>(entity) {
        "UiPanel"
    } else if world.has::<UiText>(entity) {
        "UiText"
    } else if world.has::<UiImage>(entity) {
        "UiImage"
    } else if world.has::<UiSlider>(entity) {
        "UiSlider"
    } else if world.has::<UiCheckbox>(entity) {
        "UiCheckbox"
    } else if world.has::<UiTextInput>(entity) {
        "UiTextInput"
    } else if world.has::<UiProgressBar>(entity) {
        "UiProgressBar"
    } else if world.has::<UiColorPicker>(entity) {
        "UiColorPicker"
    } else if world.has::<UiRadioOption>(entity) {
        "UiRadioOption"
    } else if world.has::<UiSpinBox>(entity) {
        "UiSpinBox"
    } else if world.has::<UiToggleGroup>(entity) {
        "UiToggleGroup"
    } else if world.has::<UiElement>(entity) {
        "UiElement"
    } else {
        return None;
    };
    Some(UiStyleRef::new(kind))
}

/// Clones `selected`'s enclosing [`UiCanvas`] hierarchy into a scratch `World`, applies `mode`
/// as genuine Taffy sizing/flex constraints (never mutating `world`), and executes
/// [`UiLayoutSolver::solve_canvas`] to obtain real multi-child reflow rectangles.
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
        || !viewport_rect.min_y.is_finite()
        || !viewport_rect.max_x.is_finite()
        || !viewport_rect.max_y.is_finite()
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
    let parent_flow_kind = resolve_parent_flow_kind(world, selected);
    let selected_is_flow =
        world.has::<UiLayoutFlow>(selected) || world.has::<UiLayoutGroup>(selected);
    let has_text_leaf = world.has::<UiText>(selected) || world.has::<UiTextInput>(selected);
    let wrap_in_scratch_host = matches!(mode, UiSizingMode::Hug)
        && parent_flow_kind.is_none()
        && (selected_is_flow || has_text_leaf);

    let (solve_root, solve_viewport) = if wrap_in_scratch_host {
        let parent_rect = compute_original_parent_rect(world, selected, viewport_rect);
        let orig_el = world.get_copied::<UiElement>(selected).unwrap_or_default();
        let orig_rect = orig_el.compute_rect(parent_rect.width(), parent_rect.height());
        let host_rect = UiRect::new(
            parent_rect.min_x + orig_rect.min_x,
            parent_rect.min_y + orig_rect.min_y,
            (parent_rect.min_x + parent_rect.width())
                .max(parent_rect.min_x + orig_rect.min_x + 1.0),
            (parent_rect.min_y + orig_rect.height().max(1.0))
                .min(parent_rect.min_y + parent_rect.height().max(1.0)),
        );
        let host = scratch.spawn((
            UiCanvas::default(),
            UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
            UiLayoutFlow {
                kind: UiLayoutFlowKind::Horizontal,
                align_items: UiLayoutAlign::Start,
                justify_content: UiLayoutJustify::Start,
                ..UiLayoutFlow::default()
            },
        ));
        let _ = scratch.insert(selected_clone, (Parent(host),));
        apply_taffy_sizing_override(
            &mut scratch,
            selected_clone,
            mode,
            Some(UiLayoutFlowKind::Horizontal),
        );
        (host, host_rect)
    } else {
        apply_taffy_sizing_override(&mut scratch, selected_clone, mode, parent_flow_kind);
        (root_clone, viewport_rect)
    };

    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(
        &scratch,
        solve_root,
        &UiLayoutSolveContext {
            viewport_rect: solve_viewport,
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

fn resolve_parent_flow_kind(world: &World, entity: Entity) -> Option<UiLayoutFlowKind> {
    if world
        .get_copied::<UiElement>(entity)
        .is_ok_and(|e| e.ignore_layout)
    {
        return None;
    }
    let parent = world.get_copied::<Parent>(entity).ok()?.0;
    if !world.contains(parent) {
        return None;
    }
    if let Ok(flow) = world.get_copied::<UiLayoutFlow>(parent) {
        return Some(flow.kind);
    }
    world
        .get_copied::<UiLayoutGroup>(parent)
        .ok()
        .map(|lg| match lg.layout_type {
            UiLayoutType::Horizontal => UiLayoutFlowKind::Horizontal,
            UiLayoutType::Vertical => UiLayoutFlowKind::Vertical,
            UiLayoutType::Grid => UiLayoutFlowKind::Grid { columns: 2 },
        })
}

fn compute_original_parent_rect(world: &World, entity: Entity, viewport_rect: UiRect) -> UiRect {
    world
        .get_copied::<Parent>(entity)
        .ok()
        .and_then(|p| world.get_copied::<UiElement>(p.0).ok())
        .map_or(viewport_rect, |pe| {
            let local = pe.compute_rect(viewport_rect.width(), viewport_rect.height());
            UiRect::new(
                viewport_rect.min_x + local.min_x,
                viewport_rect.min_y + local.min_y,
                viewport_rect.min_x + local.max_x,
                viewport_rect.min_y + local.max_y,
            )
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
    if let Ok(flow) = src.get_copied::<UiLayoutFlow>(orig) {
        let _ = dst.insert(cloned, (flow,));
    }
    if let Ok(lg) = src.get_copied::<UiLayoutGroup>(orig) {
        let _ = dst.insert(cloned, (lg,));
    }
    if let Ok(constraint) = src.get_copied::<UiSizeConstraint>(orig) {
        let _ = dst.insert(cloned, (constraint,));
    }
    if let Ok(aspect) = src.get_copied::<UiAspectRatio>(orig) {
        let _ = dst.insert(cloned, (aspect,));
    }
    if let Ok(pad) = src.get_copied::<UiPadding>(orig) {
        let _ = dst.insert(cloned, (pad,));
    }
    if let Ok(safe) = src.get_copied::<UiSafeArea>(orig) {
        let _ = dst.insert(cloned, (safe,));
    }
    if let Ok(cg) = src.get_copied::<UiCanvasGroup>(orig) {
        let _ = dst.insert(cloned, (cg,));
    }
    if let Ok(rt) = src.get_copied::<UiRenderTransform>(orig) {
        let _ = dst.insert(cloned, (rt,));
    }
    if let Ok(txt) = src.get_cloned::<UiText>(orig) {
        let _ = dst.insert(cloned, (txt,));
    }
    if let Ok(input) = src.get_cloned::<UiTextInput>(orig) {
        let _ = dst.insert(cloned, (input,));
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

fn apply_taffy_sizing_override(
    dst: &mut World,
    cloned: Entity,
    mode: UiSizingMode,
    parent_flow: Option<UiLayoutFlowKind>,
) {
    let mut constraint = dst
        .get_copied::<UiSizeConstraint>(cloned)
        .unwrap_or_default();
    match (mode, parent_flow) {
        (UiSizingMode::Fixed(px), _) => {
            let safe_w = if px.is_finite() { px.max(0.0) } else { 0.0 };
            let _ = dst.mutate::<UiElement, _>(cloned, |el| {
                el.size_delta[0] = safe_w;
            });
            constraint.flex_grow = 0.0;
            constraint.flex_basis = None;
            let _ = dst.insert(cloned, (constraint,));
        }
        (UiSizingMode::Hug, Some(_)) => {
            let _ = dst.mutate::<UiElement, _>(cloned, |el| {
                el.size_delta[0] = 0.0;
            });
            constraint.flex_grow = 0.0;
            constraint.flex_shrink = 0.0;
            constraint.flex_basis = None;
            let _ = dst.insert(cloned, (constraint,));
        }
        (UiSizingMode::Hug, None) => {
            let _ = dst.mutate::<UiElement, _>(cloned, |el| {
                el.size_delta[0] = 0.0;
            });
        }
        (
            UiSizingMode::Fill { weight },
            Some(UiLayoutFlowKind::Horizontal | UiLayoutFlowKind::WrapBox),
        ) => {
            let grow = if weight.is_finite() && weight > 0.0 {
                weight
            } else {
                0.0
            };
            let _ = dst.mutate::<UiElement, _>(cloned, |el| {
                el.size_delta[0] = 0.0;
            });
            constraint.flex_grow = grow;
            constraint.flex_shrink = 1.0;
            constraint.flex_basis = Some(0.0);
            let _ = dst.insert(cloned, (constraint,));
        }
        (UiSizingMode::Fill { weight }, Some(_)) => {
            let _ = dst.mutate::<UiElement, _>(cloned, |el| {
                if weight.is_finite() && weight > 0.0 {
                    el.size_delta[0] = 0.0;
                }
            });
        }
        (UiSizingMode::Fill { weight }, None) => {
            let _ = dst.mutate::<UiElement, _>(cloned, |el| {
                if weight.is_finite() && weight > 0.0 {
                    el.anchor_min[0] = 0.0;
                    el.anchor_max[0] = 1.0;
                    el.size_delta[0] = 0.0;
                    el.anchored_position[0] = 0.0;
                } else {
                    el.size_delta[0] = 0.0;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::UiAnchor;
    use ae_ui_core::traits::MonospaceMockTextMeasurer;

    #[test]
    fn resolve_locked_pseudo_style_uses_theme_tokens_and_allows_user_overrides() {
        let mut world = World::new();
        let btn = world.spawn((UiButton::default(), UiStyleRef::new("UiButton")));
        let dark = UiThemeAsset::dark_default();
        let light = UiThemeAsset::light_default();
        let empty_sheet = UiStyleSheetAsset::new("preview");

        assert!(
            resolve_locked_pseudo_style(&world, btn, &dark, &empty_sheet, UiPseudoStateLock::None)
                .is_none()
        );
        let dark_hover =
            resolve_locked_pseudo_style(&world, btn, &dark, &empty_sheet, UiPseudoStateLock::Hover)
                .expect("dark hover");
        let light_hover = resolve_locked_pseudo_style(
            &world,
            btn,
            &light,
            &empty_sheet,
            UiPseudoStateLock::Hover,
        )
        .expect("light hover");
        assert_ne!(dark_hover.background_color, light_hover.background_color);
        assert_ne!(dark_hover.border_color, light_hover.border_color);

        let pressed = resolve_locked_pseudo_style(
            &world,
            btn,
            &dark,
            &empty_sheet,
            UiPseudoStateLock::Pressed,
        )
        .expect("pressed");
        assert_ne!(pressed.background_color, dark_hover.background_color);

        let focused = resolve_locked_pseudo_style(
            &world,
            btn,
            &dark,
            &empty_sheet,
            UiPseudoStateLock::Focused,
        )
        .expect("focused");
        assert_eq!(focused.border_width, Some(2.0));

        let disabled = resolve_locked_pseudo_style(
            &world,
            btn,
            &dark,
            &empty_sheet,
            UiPseudoStateLock::Disabled,
        )
        .expect("disabled");
        assert_eq!(disabled.opacity, Some(0.45));
        assert_eq!(disabled.disabled, Some(true));

        let mut user_sheet = UiStyleSheetAsset::new("user");
        user_sheet.add_rule(
            "UiButton:hover",
            vec![UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::Literal(UiTokenValue::Color([0.1, 0.7, 0.9, 1.0])),
            }],
        );
        user_sheet.add_rule(
            "UiButton:pressed",
            vec![UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::Literal(UiTokenValue::Color([0.9, 0.3, 0.1, 1.0])),
            }],
        );
        let override_hover =
            resolve_locked_pseudo_style(&world, btn, &dark, &user_sheet, UiPseudoStateLock::Hover)
                .expect("override hover");
        assert_eq!(override_hover.background_color, Some([0.1, 0.7, 0.9, 1.0]));
        let override_pressed = resolve_locked_pseudo_style(
            &world,
            btn,
            &dark,
            &user_sheet,
            UiPseudoStateLock::Pressed,
        )
        .expect("override pressed");
        assert_eq!(
            override_pressed.background_color,
            Some([0.9, 0.3, 0.1, 1.0])
        );
    }

    #[test]
    fn taffy_hug_and_fill_reflow_multi_child_row_without_mutating_world() {
        let mut world = World::new();
        let canvas = world.spawn((
            UiCanvas::default(),
            UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
        ));
        let row = world.spawn((
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [500.0, 60.0]),
            UiLayoutGroup {
                layout_type: UiLayoutType::Horizontal,
                spacing: 10.0,
                padding: [0.0; 4],
            },
        ));
        let first = world.spawn((
            Parent(row),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [120.0, 40.0]),
            UiText::new("Hi", 16.0),
        ));
        let second = world.spawn((
            Parent(row),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [80.0, 40.0]),
        ));
        let third = world.spawn((
            Parent(row),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [60.0, 40.0]),
        ));

        let measurer = MonospaceMockTextMeasurer::default();
        let vp = UiRect::new(0.0, 0.0, 500.0, 200.0);

        let fixed =
            solve_sizing_reflow_preview(&world, first, UiSizingMode::Fixed(120.0), vp, &measurer)
                .expect("fixed");
        let hug = solve_sizing_reflow_preview(&world, first, UiSizingMode::Hug, vp, &measurer)
            .expect("hug");
        let fill = solve_sizing_reflow_preview(
            &world,
            first,
            UiSizingMode::Fill { weight: 1.0 },
            vp,
            &measurer,
        )
        .expect("fill");

        let x_of = |preview: &UiSizingReflowPreview, ent: Entity| {
            preview
                .solved_rects
                .iter()
                .find(|(e, _)| *e == ent)
                .expect("entity solved")
                .1
                .min_x
        };

        assert!(hug.selected_rect.width() < fixed.selected_rect.width());
        assert!(x_of(&hug, second) < x_of(&fixed, second));
        assert!(x_of(&hug, third) < x_of(&fixed, third));

        assert!(
            (fill.selected_rect.width() - 340.0).abs() < 1e-2,
            "expected fill width 340, got {}",
            fill.selected_rect.width()
        );
        assert!(x_of(&fill, second) > x_of(&fixed, second));
        assert!(x_of(&fill, third) > x_of(&fixed, third));

        assert_eq!(
            world
                .get_copied::<UiElement>(first)
                .expect("orig")
                .size_delta[0],
            120.0
        );
        assert!(!world.has::<UiSizeConstraint>(first));
    }

    #[test]
    fn taffy_hug_shrink_wraps_standalone_multi_child_container_and_handles_invalid_inputs() {
        let mut world = World::new();
        let canvas = world.spawn((
            UiCanvas::default(),
            UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
        ));
        let container = world.spawn((
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 10.0], [420.0, 60.0]),
            UiLayoutFlow {
                kind: UiLayoutFlowKind::Horizontal,
                spacing: 10.0,
                padding: UiPadding {
                    left: 8.0,
                    top: 4.0,
                    right: 8.0,
                    bottom: 4.0,
                },
                align_items: UiLayoutAlign::Start,
                justify_content: UiLayoutJustify::Start,
                ..UiLayoutFlow::default()
            },
        ));
        let _c1 = world.spawn((
            Parent(container),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [50.0, 30.0]),
        ));
        let _c2 = world.spawn((
            Parent(container),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [70.0, 30.0]),
        ));
        let _c3 = world.spawn((
            Parent(container),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [40.0, 30.0]),
        ));

        let measurer = MonospaceMockTextMeasurer::default();
        let vp = UiRect::new(0.0, 0.0, 600.0, 200.0);
        let hug = solve_sizing_reflow_preview(&world, container, UiSizingMode::Hug, vp, &measurer)
            .expect("container hug");
        assert!(
            (hug.selected_rect.width() - 196.0).abs() < 1e-2,
            "expected container hug 196, got {}",
            hug.selected_rect.width()
        );

        assert!(
            solve_sizing_reflow_preview(
                &world,
                container,
                UiSizingMode::Hug,
                UiRect::new(0.0, 0.0, 0.0, 10.0),
                &measurer,
            )
            .is_none()
        );
        let bad_fill = solve_sizing_reflow_preview(
            &world,
            container,
            UiSizingMode::Fill { weight: f32::NAN },
            vp,
            &measurer,
        )
        .expect("nan fill does not panic");
        assert!(bad_fill.selected_rect.width().is_finite());
    }
}
