// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # UI Designer Responsive Breakpoints, SafeArea Guides, Mock VM & WCAG Audit Pane
//!
//! Renders the right-hand declarative pane controlling responsive [`UiBreakpointPreset`]
//! selection, SafeArea / foldable hinge overlay toggles, Mock ViewModel preview substitution,
//! and clickable WCAG 2.1 contrast/touch-target warnings.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::super::types::{UiDesignerDraftInputs, UiDesignerState};
use super::audit_mock_tpl::{emit_mock_vm_editor, emit_template_override_section};
use super::splitter::emit_vertical_pane_splitter;
use crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_SPLIT_AUDIT;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiElement, UiRect, UiText};
use ae_uidesign::{
    DEFAULT_CANVAS_BACKDROP_RGB, UiA11yIssue, UiA11yIssueKind, UiBreakpointPreset,
    UiLocaleOverflowBadge, UiPseudoStateLock, UiSizingMode, audit_ui_accessibility,
    evaluate_locale_overflow,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_BP_ITEM_BASE;
pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_AUDIT_PANEL, UI_DESIGNER_TAG_AUDIT_SCROLL, UI_DESIGNER_TAG_AUDIT_TOGGLE_BTN,
    UI_DESIGNER_TAG_BREAKPOINT_AUTO_BTN, UI_DESIGNER_TAG_BREAKPOINT_BTN,
    UI_DESIGNER_TAG_MOCK_VM_BTN, UI_DESIGNER_TAG_SAFE_AREA_BTN, make_audit_issue_tag,
};

const BREAKPOINT_OPTIONS: &[AnchoredSelectOption<'_>] = &[
    AnchoredSelectOption::new(
        UI_DESIGNER_TAG_BP_ITEM_BASE.indexed(0).raw(),
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_MOBILE)),
        "Phone Portrait (390×844)",
    ),
    AnchoredSelectOption::new(
        UI_DESIGNER_TAG_BP_ITEM_BASE.indexed(1).raw(),
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_MOBILE)),
        "Phone Landscape (844×390)",
    ),
    AnchoredSelectOption::new(
        UI_DESIGNER_TAG_BP_ITEM_BASE.indexed(2).raw(),
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_TABLET)),
        "Tablet (1024×768)",
    ),
    AnchoredSelectOption::new(
        UI_DESIGNER_TAG_BP_ITEM_BASE.indexed(3).raw(),
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_MONITOR)),
        "Desktop 1080p (1920×1080)",
    ),
    AnchoredSelectOption::new(
        UI_DESIGNER_TAG_BP_ITEM_BASE.indexed(4).raw(),
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_MONITOR)),
        "Ultrawide (2560×1080)",
    ),
    AnchoredSelectOption::new(
        UI_DESIGNER_TAG_BP_ITEM_BASE.indexed(5).raw(),
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_TV)),
        "TV 10-Foot (1920×1080)",
    ),
    AnchoredSelectOption::new(
        UI_DESIGNER_TAG_BP_ITEM_BASE.indexed(6).raw(),
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_FOLDABLE)),
        "Foldable Dual (2208×1840)",
    ),
];

/// Draws SafeArea title-safe border lines and optional foldable hinge exclusion bands onto `pz`.
pub fn draw_safe_area_guides(
    pz: &mut PanZoomScope<'_, '_>,
    active_breakpoint: Option<UiBreakpointPreset>,
    show_safe_area_guides: bool,
) {
    if !show_safe_area_guides {
        return;
    }
    active_breakpoint.into_iter().for_each(|preset| {
        draw_safe_rect_outline(pz, preset.safe_area_rect());
        preset
            .hinge_rect()
            .into_iter()
            .for_each(|hinge| draw_hinge_band(pz, hinge));
    });
}

fn draw_safe_rect_outline(pz: &mut PanZoomScope<'_, '_>, safe: UiRect) {
    pz.draw_filled_rect_virtual(
        [safe.min_x, safe.min_y, safe.max_x, safe.max_y],
        Color::rgba(0.0, 0.0, 0.0, 0.0),
        Some(Color::rgba(0.20, 0.85, 0.95, 0.72)),
        1.5,
        0.0,
    );
}

fn draw_hinge_band(pz: &mut PanZoomScope<'_, '_>, hinge: UiRect) {
    pz.draw_filled_rect_virtual(
        [hinge.min_x, hinge.min_y, hinge.max_x, hinge.max_y],
        Color::rgba(0.96, 0.66, 0.16, 0.22),
        Some(Color::rgba(0.96, 0.66, 0.16, 0.75)),
        1.0,
        0.0,
    );
}

#[must_use]
pub(in crate::ui::iris_bridge::ui_designer) fn side_pane_style(width: f32) -> Style {
    Style::new()
        .width(width)
        .flex_shrink(0.0)
        .min_height(0.0)
        .clip_children(true)
        .flex_col()
        .gap(8.0)
        .padding_insets(Insets::new(8.0, 8.0, 8.0, 8.0))
        .background(Color::rgba(0.068, 0.074, 0.092, 0.98))
        .border(1.0, Color::rgba(0.16, 0.19, 0.25, 0.72))
}

#[must_use]
fn wcag_card_style() -> Style {
    side_card_style()
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .min_height(0.0)
        .clip_children(true)
}

#[must_use]
pub(in crate::ui::iris_bridge::ui_designer) fn side_card_style() -> Style {
    Style::new()
        .flex_col()
        .gap(8.0)
        .padding_insets(Insets::new(10.0, 10.0, 10.0, 10.0))
        .background(Color::rgba(0.098, 0.108, 0.135, 0.90))
        .border(1.0, Color::rgba(0.22, 0.26, 0.34, 0.32))
        .border_radius(6.0)
}

#[must_use]
pub(in crate::ui::iris_bridge::ui_designer) fn side_status_well_style() -> Style {
    Style::new()
        .flex_col()
        .gap(4.0)
        .padding_insets(Insets::new(8.0, 6.0, 8.0, 6.0))
        .background(Color::rgba(0.056, 0.063, 0.080, 0.82))
        .border(1.0, Color::rgba(0.16, 0.19, 0.25, 0.40))
        .border_radius(4.0)
}

pub(in crate::ui::iris_bridge::ui_designer) fn side_section_header(
    scope: &mut UiScope<'_>,
    name: &str,
    title: &str,
) {
    label_text(
        scope,
        name,
        title,
        10.5,
        Color::rgba(0.80, 0.86, 0.96, 0.96),
    );
}

#[must_use]
fn issue_row_style() -> Style {
    Style::new()
        .flex_col()
        .gap(2.0)
        .padding_insets(Insets::new(4.0, 6.0, 4.0, 6.0))
        .border_radius(3.0)
        .background(Color::rgba(0.16, 0.12, 0.08, 0.72))
        .hover_background(Color::rgba(0.24, 0.18, 0.10, 0.92))
}

#[must_use]
const fn issue_badge_color(kind: UiA11yIssueKind) -> Color {
    match kind {
        UiA11yIssueKind::LowContrastText | UiA11yIssueKind::LowContrastButton => {
            Color::rgba(0.96, 0.62, 0.20, 1.0)
        }
        UiA11yIssueKind::MissingButtonLabel | UiA11yIssueKind::MissingControlLabel => {
            Color::rgba(0.95, 0.36, 0.36, 1.0)
        }
        UiA11yIssueKind::InvalidControlRange => Color::rgba(0.95, 0.45, 0.55, 1.0),
        UiA11yIssueKind::SmallTouchTarget => Color::rgba(0.92, 0.80, 0.26, 1.0),
    }
}

#[must_use]
const fn issue_kind_label(kind: UiA11yIssueKind) -> &'static str {
    match kind {
        UiA11yIssueKind::LowContrastText => "Low Text Contrast",
        UiA11yIssueKind::LowContrastButton => "Low Button Contrast",
        UiA11yIssueKind::MissingButtonLabel => "Missing Button Label",
        UiA11yIssueKind::MissingControlLabel => "Missing Control Label",
        UiA11yIssueKind::InvalidControlRange => "Invalid Control Range",
        UiA11yIssueKind::SmallTouchTarget => "Small Touch Target",
    }
}

#[must_use]
const fn count_badge_color(count: usize) -> Color {
    if count == 0 {
        Color::rgba(0.26, 0.84, 0.56, 0.95)
    } else {
        Color::rgba(0.96, 0.62, 0.20, 0.95)
    }
}

pub(in crate::ui::iris_bridge::ui_designer) fn label_text(
    scope: &mut UiScope<'_>,
    name: &str,
    text: &str,
    size: f32,
    color: Color,
) {
    scope.label_styled_passive(name, text, size, color, TextAlign::Left, Style::new());
}

#[must_use]
fn audit_dropdown_width(pane_width: f32) -> f32 {
    (pane_width - 38.0).clamp(120.0, 480.0)
}

fn emit_breakpoint_controls(
    pane: &mut UiScope<'_>,
    pane_width: f32,
    state: &mut UiDesignerState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    side_section_header(pane, "UiBpHeader", "RESPONSIVE PREVIEW");
    pane.anchored_select_pill(
        AnchoredSelectPillSpec {
            popup_name: "UiBreakpointPopup",
            tag: UI_DESIGNER_TAG_BREAKPOINT_BTN,
            label: match state.active_breakpoint {
                Some(bp) => bp.short_label(),
                None => "Auto (Aspect)",
            },
            trigger_style: SelectPillTriggerStyle::DropdownSized {
                width: audit_dropdown_width(pane_width),
                height: 24.0,
            },
            popup_width: audit_dropdown_width(pane_width),
            placement: PopupPlacement::Below,
            options: BREAKPOINT_OPTIONS,
            selected_index: state.active_breakpoint.map(UiBreakpointPreset::index),
        },
        |idx| {
            state.active_breakpoint = Some(UiBreakpointPreset::from_index(idx));
            notifier.tag_redraw(PanelId::UiDesigner);
        },
    );
    pane.when(state.active_breakpoint.is_some(), |s| {
        s.add(
            ToolbarButton::new("Reset to Aspect")
                .tag(UI_DESIGNER_TAG_BREAKPOINT_AUTO_BTN)
                .tooltip("Clear device breakpoint override and follow toolbar aspect ratio"),
        )
        .on_click(|| {
            state.active_breakpoint = None;
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    });
}

fn emit_preview_toggles(
    pane: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    pane.add(
        ToolbarButton::new("SafeArea Guides")
            .active(state.show_safe_area_guides)
            .tag(UI_DESIGNER_TAG_SAFE_AREA_BTN)
            .tooltip("Toggle notch, overscan, and foldable hinge guide overlays"),
    )
    .on_click(|| {
        state.show_safe_area_guides = !state.show_safe_area_guides;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    pane.add(
        ToolbarButton::new("Mock ViewModel")
            .active(state.mock_vm.enabled)
            .tag(UI_DESIGNER_TAG_MOCK_VM_BTN)
            .tooltip("Toggle design-time Mock ViewModel preview overrides"),
    )
    .on_click(|| {
        state.mock_vm.enabled = !state.mock_vm.enabled;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    label_text(
        pane,
        "UiMockVmCount",
        StackString::<32>::from_args(format_args!("Mock keys: {}", state.mock_vm.values.len()))
            .as_str(),
        10.0,
        Color::rgba(0.58, 0.66, 0.78, 0.90),
    );
}

fn emit_issue_row(
    scroll: &mut UiScope<'_>,
    issue: &UiA11yIssue,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scroll
        .container_tagged(
            "UiWcagIssueRow",
            issue_row_style(),
            WidgetRole::Button,
            make_audit_issue_tag(issue.entity, issue.kind),
            |row| emit_issue_row_body(row, issue),
        )
        .response
        .on_click(|| {
            action_bus.emit(EngineUiAction::SelectEntity(Some(issue.entity)));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_issue_row_body(row: &mut UiScope<'_>, issue: &UiA11yIssue) {
    label_text(
        row,
        "UiWcagIssueKind",
        issue_kind_label(issue.kind),
        11.0,
        issue_badge_color(issue.kind),
    );
    label_text(
        row,
        "UiWcagIssueMsg",
        issue.message.as_str(),
        10.0,
        Color::rgba(0.84, 0.86, 0.90, 0.95),
    );
}

fn emit_wcag_section(
    pane: &mut UiScope<'_>,
    issues: &[UiA11yIssue],
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    pane.container_named(
        "UiWcagHeader",
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::SpaceBetween),
        |hdr| {
            side_section_header(hdr, "UiWcagTitle", "WCAG 2.1 AUDIT");
            hdr.status_pill(
                "UiWcagCountPill",
                "UiWcagCountText",
                None,
                StackString::<16>::from_args(format_args!("{}", issues.len())).as_str(),
                count_badge_color(issues.len()),
            );
        },
    );
    pane.when(issues.is_empty(), |s| {
        label_text(
            s,
            "UiWcagClean",
            "No AA contrast or touch issues.",
            10.0,
            Color::rgba(0.45, 0.86, 0.62, 0.95),
        );
    });
    pane.scroll_area(
        "UiWcagScroll",
        UI_DESIGNER_TAG_AUDIT_SCROLL,
        None,
        |scroll| {
            for issue in issues {
                emit_issue_row(scroll, issue, action_bus, notifier);
            }
        },
    );
}

fn sizing_mode_index(mode: UiSizingMode) -> usize {
    match mode {
        UiSizingMode::Fixed(_) => 0,
        UiSizingMode::Hug => 1,
        UiSizingMode::Fill { .. } => 2,
    }
}

fn index_to_sizing_mode(idx: usize) -> UiSizingMode {
    match idx {
        1 => UiSizingMode::Hug,
        2 => UiSizingMode::Fill { weight: 1.0 },
        _ => UiSizingMode::Fixed(160.0),
    }
}

const fn pseudo_lock_index(lock: UiPseudoStateLock) -> usize {
    match lock {
        UiPseudoStateLock::None => 0,
        UiPseudoStateLock::Hover => 1,
        UiPseudoStateLock::Pressed => 2,
        UiPseudoStateLock::Focused => 3,
        UiPseudoStateLock::Disabled => 4,
    }
}

const fn index_to_pseudo_lock(idx: usize) -> UiPseudoStateLock {
    match idx {
        1 => UiPseudoStateLock::Hover,
        2 => UiPseudoStateLock::Pressed,
        3 => UiPseudoStateLock::Focused,
        4 => UiPseudoStateLock::Disabled,
        _ => UiPseudoStateLock::None,
    }
}

const SIZING_MODE_LABELS: [&str; 3] = ["Fixed", "Hug", "Fill"];
const PSEUDO_LOCK_LABELS: [&str; 5] = ["None", ":hover", ":pressed", ":focused", ":disabled"];

fn emit_locale_badge_readout(pane: &mut UiScope<'_>, badge: UiLocaleOverflowBadge) {
    pane.status_pill(
        "UiLocaleOverflowPill",
        "UiLocaleOverflowText",
        None,
        StackString::<48>::from_args(format_args!(
            "{:?} {}",
            badge.direction,
            if badge.overflows {
                StackString::<24>::from_args(format_args!("+{:.0}px", badge.overflow_px))
            } else {
                StackString::<24>::from_args(format_args!("OK"))
            }
        ))
        .as_str(),
        if badge.overflows {
            Color::rgba(0.95, 0.35, 0.30, 0.95)
        } else {
            Color::rgba(0.35, 0.85, 0.55, 0.95)
        },
    );
}

/// Returns the lazily initialized shared `CosmicTextMeasurer` backing Designer text sizing.
pub(in crate::ui::iris_bridge::ui_designer) fn shared_text_measurer()
-> &'static ae_ui::unified_renderer::CosmicTextMeasurer {
    static MEASURER: std::sync::OnceLock<ae_ui::unified_renderer::CosmicTextMeasurer> =
        std::sync::OnceLock::new();
    MEASURER.get_or_init(ae_ui::unified_renderer::CosmicTextMeasurer::new)
}

/// Measures single-line logical text width via [`shared_text_measurer`].
pub(in crate::ui::iris_bridge::ui_designer) fn measure_ui_text_width(
    text: &str,
    font_size: f32,
) -> f32 {
    ae_ui::core::traits::UiTextMeasurer::measure_text(
        shared_text_measurer(),
        &ae_ui::core::traits::UiTextMeasureRequest::new(text, font_size, None),
    )
    .width
}

fn entity_locale_badge(
    world: &ae_ecs::World,
    ent: ae_ecs::Entity,
    txt: &UiText,
    canvas_w: f32,
    canvas_h: f32,
) -> UiLocaleOverflowBadge {
    evaluate_locale_overflow(
        &txt.text,
        measure_ui_text_width(&txt.text, txt.font_size),
        world
            .get_copied::<UiElement>(ent)
            .map_or(canvas_w, |el| el.compute_rect(canvas_w, canvas_h).width()),
    )
}

fn eval_selected_locale_badge(
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    canvas_w: f32,
    canvas_h: f32,
) -> UiLocaleOverflowBadge {
    selected
        .first()
        .copied()
        .and_then(|ent| {
            world
                .get_cloned::<UiText>(ent)
                .ok()
                .map(|txt| entity_locale_badge(world, ent, &txt, canvas_w, canvas_h))
        })
        .unwrap_or_else(|| evaluate_locale_overflow("OK", 16.0, canvas_w))
}

fn emit_productivity_section(
    pane: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    pane.prop_combobox_select_from(
        "Sizing",
        sizing_mode_index(state.sizing_mode_preview),
        &SIZING_MODE_LABELS,
        &[0, 1, 2],
        |idx| {
            state.sizing_mode_preview = index_to_sizing_mode(idx);
            notifier.tag_redraw(PanelId::UiDesigner);
        },
    );
    pane.prop_combobox_select_from(
        "State Lock",
        pseudo_lock_index(state.pseudo_state_lock),
        &PSEUDO_LOCK_LABELS,
        &[0, 1, 2, 3, 4],
        |idx| {
            state.pseudo_state_lock = index_to_pseudo_lock(idx);
            notifier.tag_redraw(PanelId::UiDesigner);
        },
    );
    label_text(
        pane,
        "UiDpiScaleReadout",
        StackString::<48>::from_args(format_args!(
            "DPI Scale ({:.0}w): {:.2}x",
            state.canvas_resolution()[0],
            state.dpi_scale_curve.evaluate(state.canvas_resolution()[0])
        ))
        .as_str(),
        10.0,
        Color::rgba(0.64, 0.78, 0.94, 0.95),
    );
    emit_locale_badge_readout(
        pane,
        eval_selected_locale_badge(
            world,
            selected,
            state.canvas_resolution()[0],
            state.canvas_resolution()[1],
        ),
    );
}

fn emit_wcag_card(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
    canvas_res: [f32; 2],
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    emit_wcag_section(
        card,
        &audit_ui_accessibility(
            world,
            UiRect::new(0.0, 0.0, canvas_res[0], canvas_res[1]),
            DEFAULT_CANVAS_BACKDROP_RGB,
        ),
        action_bus,
        notifier,
    );
}

/// Borrowed inputs for [`build_designer_audit_pane`], keeping its signature cohesive.
pub struct AuditPaneCtx<'a> {
    /// Active scene ECS world inspected for WCAG and template overrides.
    pub world: &'a ae_ecs::World,
    /// Currently selected UI entities.
    pub selected: &'a [ae_ecs::Entity],
    /// Designer state carrying breakpoints, guides, sizing preview, and mock VM state.
    pub state: &'a mut UiDesignerState,
    /// Editable draft input buffers backing mock VM and override fields.
    pub drafts: &'a mut UiDesignerDraftInputs,
    /// Draggable logical width of the Audit side pane.
    pub pane_width: &'a mut f32,
    /// Outbound editor action bus.
    pub action_bus: &'a mut ActionBus<EngineUiAction>,
    /// Deferred panel redraw notifier.
    pub notifier: &'a mut DeferredNotifier<PanelId>,
}

fn emit_audit_pane_body(pane: &mut UiScope<'_>, ctx: &mut AuditPaneCtx<'_>) {
    pane.container(side_card_style().flex_shrink(0.0), |card| {
        emit_breakpoint_controls(card, *ctx.pane_width, ctx.state, ctx.notifier);
        emit_productivity_section(card, ctx.world, ctx.selected, ctx.state, ctx.notifier);
        emit_preview_toggles(card, ctx.state, ctx.notifier);
        emit_mock_vm_editor(card, &mut ctx.state.mock_vm, ctx.drafts, ctx.notifier);
    });
    pane.container(side_card_style().flex_shrink(0.0), |card| {
        emit_template_override_section(
            card,
            ctx.world,
            ctx.selected,
            ctx.state,
            ctx.drafts,
            ctx.action_bus,
            ctx.notifier,
        );
    });
    pane.container(wcag_card_style(), |card| {
        emit_wcag_card(
            card,
            ctx.world,
            ctx.state.canvas_resolution(),
            ctx.action_bus,
            ctx.notifier,
        );
    });
}

/// Renders the right-hand responsive breakpoint, Mock ViewModel, and WCAG 2.1 audit pane when
/// `ctx.state.show_audit_pane` is `true`.
pub fn build_designer_audit_pane(scope: &mut UiScope<'_>, ctx: &mut AuditPaneCtx<'_>) {
    if !ctx.state.show_audit_pane {
        return;
    }
    emit_vertical_pane_splitter(
        scope,
        UI_DESIGNER_TAG_SPLIT_AUDIT,
        ctx.pane_width,
        true,
        ctx.notifier,
    );
    scope.container_tagged(
        "UiDesignerAuditPane",
        side_pane_style(*ctx.pane_width),
        WidgetRole::Default,
        UI_DESIGNER_TAG_AUDIT_PANEL,
        |pane| emit_audit_pane_body(pane, ctx),
    );
}
