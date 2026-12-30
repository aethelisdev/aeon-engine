// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Top Toolbar
//!
//! Renders the 34px flex-flow top control strip featuring an `anchored_select_pill` for
//! canvas aspect ratio selection, stack-formatted zoom controls, snap cycling, anchor/grid
//! toggles, pane toggles, and the `Add Element` palette trigger without imperative bindings or
//! heap allocations.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::editors::{UI_DESIGNER_TAG_ANIM_TOGGLE_BTN, UI_DESIGNER_TAG_LOGIC_TOGGLE_BTN};
use super::panes::{
    UI_DESIGNER_TAG_AUDIT_TOGGLE_BTN, UI_DESIGNER_TAG_DEBUG_TOGGLE_BTN,
    UI_DESIGNER_TAG_DIFF_TOGGLE_BTN, UI_DESIGNER_TAG_PROTO_TOGGLE_BTN,
};
use super::popups::{ASPECT_RATIO_OPTIONS, ASPECT_RATIO_PRESETS, aspect_ratio_index};
use super::types::{
    UI_DESIGNER_TAG_ADD_ELEMENT_BTN, UI_DESIGNER_TAG_ANCHORS_BTN, UI_DESIGNER_TAG_ASPECT_BTN,
    UI_DESIGNER_TAG_GRID_BTN, UI_DESIGNER_TAG_HEATMAP_BTN, UI_DESIGNER_TAG_OUTLINER_TOGGLE_BTN,
    UI_DESIGNER_TAG_PUSH_DEVICE_BTN, UI_DESIGNER_TAG_RULERS_BTN, UI_DESIGNER_TAG_SMART_SNAP_BTN,
    UI_DESIGNER_TAG_SNAP_BTN, UI_DESIGNER_TAG_TOOLBAR, UI_DESIGNER_TAG_ZOOM_IN,
    UI_DESIGNER_TAG_ZOOM_OUT, UI_DESIGNER_TAG_ZOOM_RESET, UiDesignerHostAction, UiDesignerState,
};
use crate::ui::iris_bridge::icons::ICON_SNAP_GRID;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Height of the UI Designer top control bar in screen pixels.
pub const UI_DESIGNER_TOOLBAR_HEIGHT: f32 = 34.0;

#[inline]
#[must_use]
const fn cycle_snap_grid(current: Option<f32>) -> Option<f32> {
    match current {
        None => Some(8.0),
        Some(s) if s < 10.0 => Some(16.0),
        Some(s) if s < 20.0 => Some(32.0),
        Some(_) => None,
    }
}

#[must_use]
fn toolbar_style() -> Style {
    Style::new()
        .height(UI_DESIGNER_TOOLBAR_HEIGHT)
        .flex_shrink(0.0)
        .flex_row()
        .align_items(AlignItems::Center)
        .padding_insets(Insets::new(5.0, 8.0, 5.0, 8.0))
        .gap(6.0)
        .background(Color::rgba(0.080, 0.088, 0.110, 0.98))
        .border(1.0, Color::rgba(0.18, 0.21, 0.28, 0.90))
        .box_shadow(0.0, 2.0, 8.0, Color::rgba(0.0, 0.0, 0.0, 0.60))
}

fn toolbar_divider(tb: &mut UiScope<'_>) {
    tb.vertical_divider(20.0, Color::rgba(0.22, 0.25, 0.32, 0.80));
}

fn emit_aspect_picker(
    tb: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    tb.anchored_select_pill(
        AnchoredSelectPillSpec {
            popup_name: "AspectRatioPopup",
            tag: UI_DESIGNER_TAG_ASPECT_BTN,
            label: StackString::<48>::from_args(format_args!(
                "📐 {} ▾",
                state.aspect_ratio.label()
            ))
            .as_str(),
            trigger_style: SelectPillTriggerStyle::DropdownSized {
                width: 142.0,
                height: 24.0,
            },
            popup_width: 175.0,
            placement: PopupPlacement::Below,
            options: ASPECT_RATIO_OPTIONS,
            selected_index: Some(aspect_ratio_index(state.aspect_ratio)),
        },
        |idx| {
            state.aspect_ratio = ASPECT_RATIO_PRESETS[idx.min(ASPECT_RATIO_PRESETS.len() - 1)];
            notifier.tag_redraw(PanelId::UiDesigner);
        },
    );
}

fn emit_zoom_controls(
    tb: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    tb.add(
        ToolbarButton::new("−")
            .width(24.0)
            .tag(UI_DESIGNER_TAG_ZOOM_OUT)
            .tooltip("Zoom out canvas"),
    )
    .on_click(|| {
        state.zoom = (state.zoom - 0.1).clamp(0.2, 5.0);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::from_args(format_args!("{:.0}%", state.zoom * 100.0))
            .width(50.0)
            .tag(UI_DESIGNER_TAG_ZOOM_RESET)
            .tooltip("Reset canvas zoom to 100% and center view"),
    )
    .on_click(|| {
        state.zoom = 1.0;
        state.pan_offset = [0.0, 0.0];
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("+")
            .width(24.0)
            .tag(UI_DESIGNER_TAG_ZOOM_IN)
            .tooltip("Zoom in canvas"),
    )
    .on_click(|| {
        state.zoom = (state.zoom + 0.1).clamp(0.2, 5.0);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn snap_button_widget(snap_grid: Option<f32>) -> ToolbarButton {
    match snap_grid {
        Some(step) => ToolbarButton::from_args(format_args!("Snap: {step:.0}px")),
        None => ToolbarButton::new("Snap: Free"),
    }
    .width(82.0)
    .tag(UI_DESIGNER_TAG_SNAP_BTN)
    .tooltip("Toggle grid snap interval (Free, 8px, 16px, 32px)")
}

fn emit_view_toggles(
    tb: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    tb.add(snap_button_widget(state.snap_grid)).on_click(|| {
        state.snap_grid = cycle_snap_grid(state.snap_grid);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Anchors")
            .icon(crate::ui::iris_bridge::icons::ICON_ANCHOR)
            .active(state.show_anchor_guides)
            .tag(UI_DESIGNER_TAG_ANCHORS_BTN)
            .tooltip("Toggle anchor guides and snap visualization"),
    )
    .on_click(|| {
        state.show_anchor_guides = !state.show_anchor_guides;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Grid")
            .icon(ICON_SNAP_GRID)
            .active(state.show_grid)
            .tag(UI_DESIGNER_TAG_GRID_BTN)
            .tooltip("Toggle canvas background alignment grid"),
    )
    .on_click(|| {
        state.show_grid = !state.show_grid;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Smart")
            .active(state.smart_snap_enabled)
            .tag(UI_DESIGNER_TAG_SMART_SNAP_BTN)
            .tooltip("Toggle magnetic edge/center smart snapping guides"),
    )
    .on_click(|| {
        state.smart_snap_enabled = !state.smart_snap_enabled;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Rulers")
            .active(state.show_rulers)
            .tag(UI_DESIGNER_TAG_RULERS_BTN)
            .tooltip("Toggle graduated horizontal and vertical canvas rulers"),
    )
    .on_click(|| {
        state.show_rulers = !state.show_rulers;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Heat")
            .active(state.show_overdraw_heatmap)
            .tag(UI_DESIGNER_TAG_HEATMAP_BTN)
            .tooltip("Toggle CPU overdraw depth heatmap overlay"),
    )
    .on_click(|| {
        state.show_overdraw_heatmap = !state.show_overdraw_heatmap;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_pane_toggles(
    tb: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    debug_enabled: &mut bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    tb.add(
        ToolbarButton::new("Outliner")
            .active(state.show_outliner)
            .tag(UI_DESIGNER_TAG_OUTLINER_TOGGLE_BTN)
            .tooltip("Toggle UI Outliner hierarchy side panel"),
    )
    .on_click(|| {
        state.show_outliner = !state.show_outliner;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Audit")
            .active(state.show_audit_pane)
            .tag(UI_DESIGNER_TAG_AUDIT_TOGGLE_BTN)
            .tooltip("Toggle responsive breakpoints, Mock ViewModel, and WCAG audit pane"),
    )
    .on_click(|| {
        state.show_audit_pane = !state.show_audit_pane;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Anim")
            .active(state.anim_editor.show_panel)
            .tag(UI_DESIGNER_TAG_ANIM_TOGGLE_BTN)
            .tooltip("Toggle .aeuianim timeline and keyframe curve editor"),
    )
    .on_click(|| {
        state.anim_editor.show_panel = !state.anim_editor.show_panel;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Logic")
            .active(state.show_logic_pane)
            .tag(UI_DESIGNER_TAG_LOGIC_TOGGLE_BTN)
            .tooltip("Toggle visual state machine and .aeuiaction rule graph editors"),
    )
    .on_click(|| {
        state.show_logic_pane = !state.show_logic_pane;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Proto")
            .active(state.show_prototype_pane)
            .tag(UI_DESIGNER_TAG_PROTO_TOGGLE_BTN)
            .tooltip("Toggle Template Variant Catalog and clickable Screen Flow prototype"),
    )
    .on_click(|| {
        state.show_prototype_pane = !state.show_prototype_pane;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Diff")
            .active(state.show_diff_pane)
            .tag(UI_DESIGNER_TAG_DIFF_TOGGLE_BTN)
            .tooltip("Toggle text UI asset visual git diff preview"),
    )
    .on_click(|| {
        state.show_diff_pane = !state.show_diff_pane;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Debug")
            .active(*debug_enabled)
            .tag(UI_DESIGNER_TAG_DEBUG_TOGGLE_BTN)
            .tooltip("Toggle Live UI Debugger, hit-test overlays, and CPU profiler"),
    )
    .on_click(|| {
        *debug_enabled = !*debug_enabled;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_selection_pill(row: &mut UiScope<'_>, selected_count: usize) {
    row.status_pill(
        "SelectedCountPill",
        "SelectedCountText",
        None,
        StackString::<24>::from_args(format_args!("{selected_count} selected")).as_str(),
        Color::rgba(0.28, 0.72, 0.96, 0.95),
    );
}

fn emit_push_device_button(tb: &mut UiScope<'_>, action_bus: &mut ActionBus<EngineUiAction>) {
    tb.add(
        ToolbarButton::new("Push")
            .width(52.0)
            .tag(UI_DESIGNER_TAG_PUSH_DEVICE_BTN)
            .tooltip("Push active theme, stylesheet, and UI tree to runtime via AETP"),
    )
    .on_click(|| {
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::PushToDevice,
        ));
    });
}

fn emit_add_element_button(tb: &mut UiScope<'_>) {
    tb.add_popup_trigger(
        Button::new("Add Element")
            .width(118.0)
            .fill(Color::rgba(0.20, 0.90, 0.60, 0.25))
            .text_color(Color::rgba(0.20, 0.90, 0.60, 1.0))
            .tag(UI_DESIGNER_TAG_ADD_ELEMENT_BTN)
            .tooltip("Open UI element creation palette"),
        UI_DESIGNER_TAG_ADD_ELEMENT_BTN,
    );
}

fn emit_toolbar_inner(
    tb: &mut UiScope<'_>,
    selected_count: usize,
    state: &mut UiDesignerState,
    debug_enabled: &mut bool,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    emit_aspect_picker(tb, state, notifier);
    toolbar_divider(tb);
    emit_zoom_controls(tb, state, notifier);
    toolbar_divider(tb);
    emit_view_toggles(tb, state, notifier);
    emit_pane_toggles(tb, state, debug_enabled, notifier);
    tb.when(selected_count > 1, |row| {
        emit_selection_pill(row, selected_count)
    });
    toolbar_divider(tb);
    emit_push_device_button(tb, action_bus);
    emit_add_element_button(tb);
}

/// Emits the 34px top control bar inside the flex-column UI Designer panel container.
pub fn build_designer_toolbar(
    scope: &mut UiScope<'_>,
    selected_count: usize,
    state: &mut UiDesignerState,
    debug_enabled: &mut bool,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "UiDesignerToolbar",
        toolbar_style(),
        WidgetRole::Default,
        UI_DESIGNER_TAG_TOOLBAR,
        |tb| {
            emit_toolbar_inner(
                tb,
                selected_count,
                state,
                debug_enabled,
                action_bus,
                notifier,
            )
        },
    );
}
