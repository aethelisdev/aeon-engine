// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Theme-driven flexbox style builders for the `Export Project` window so every control scales
//! cleanly without fixed pixel widths or misaligned input columns.

use irisui::prelude::*;
use irisui::widgets::declarative::scope::ComboRowLayout;

/// Width of the left sidebar tab strip in logical pixels.
pub const EXPORT_SIDEBAR_WIDTH: f32 = 164.0;
/// Uniform label column width across all form and budget rows.
pub const EXPORT_LABEL_WIDTH: f32 = 160.0;

/// Returns the root vertical layout housing the split workspace and sticky footer.
#[must_use]
pub fn export_root_style() -> Style {
    Style::new()
        .flex_col()
        .flex_grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
}

/// Returns the horizontal layout splitting sidebar tabs from the scrollable tab body.
#[must_use]
pub fn export_split_style() -> Style {
    Style::new()
        .flex_row()
        .flex_grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
}

/// Returns the fixed-width left navigation sidebar container style.
#[must_use]
pub fn export_sidebar_style() -> Style {
    Style::new()
        .flex_col()
        .width(EXPORT_SIDEBAR_WIDTH)
        .flex_shrink(0.0)
        .padding_insets(Insets::new(8.0, 0.0, 8.0, 0.0))
}

/// Returns the sticky bottom footer bar housing live export progress and action buttons.
#[must_use]
pub fn export_footer_style(theme: &Theme) -> Style {
    Style::new()
        .flex_col()
        .flex_shrink(0.0)
        .gap(8.0)
        .padding_insets(Insets::new(12.0, 16.0, 12.0, 16.0))
        .background(theme.toolbar_bg)
}

/// Returns a horizontal form row style aligning label and flexible control cleanly.
#[must_use]
pub fn export_form_row_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(10.0)
        .min_width(0.0)
}

/// Returns the fixed-width form label column style preventing staircase inputs.
#[must_use]
pub fn export_label_style() -> Style {
    Style::new().width(EXPORT_LABEL_WIDTH).flex_shrink(0.0)
}

/// Returns a flexible container wrapping a text input or control to fill remaining width.
#[must_use]
pub fn export_field_flex_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .flex_grow(1.0)
        .min_width(0.0)
        .gap(6.0)
}

/// Returns a full-width progress bar track style.
#[must_use]
pub fn export_progress_track_style(theme: &Theme) -> Style {
    Style::new()
        .flex_row()
        .height(8.0)
        .flex_grow(1.0)
        .min_width(0.0)
        .border_radius(4.0)
        .background(theme.scrollbar_track)
        .border(1.0, theme.card_border)
}

/// Returns a flexible action bar row style aligned to the trailing edge.
#[must_use]
pub fn export_footer_actions_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::SpaceBetween)
        .gap(8.0)
}

/// Returns a compact button strip style for secondary right/left action groups.
#[must_use]
pub fn export_button_group_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(6.0)
}

/// Returns a subtle rounded button style used for compact utility triggers (`Browse`, `Refresh`).
#[must_use]
pub fn export_compact_btn_style(theme: &Theme, hovered: bool) -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .height(26.0)
        .padding_insets(Insets::new(0.0, 10.0, 0.0, 10.0))
        .border_radius(4.0)
        .flex_shrink(0.0)
        .background(if hovered {
            theme.button_hover_bg
        } else {
            theme.button_idle_bg
        })
        .border(1.0, theme.button_border)
}

/// Returns the primary or secondary footer button style.
#[must_use]
pub fn export_footer_btn_style(
    theme: &Theme,
    primary: bool,
    hovered: bool,
    disabled: bool,
) -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .height(30.0)
        .padding_insets(Insets::new(0.0, 16.0, 0.0, 16.0))
        .border_radius(4.0)
        .flex_shrink(0.0)
        .background(if disabled {
            theme.panel_bg
        } else if primary && hovered {
            theme.accent_hover
        } else if primary {
            theme.accent
        } else if hovered {
            theme.button_hover_bg
        } else {
            theme.button_idle_bg
        })
        .border(
            1.0,
            if primary && !disabled {
                theme.accent
            } else {
                theme.button_border
            },
        )
}

/// Returns a clean key-value status chip row style inside summary cards.
#[must_use]
pub fn export_kv_row_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::SpaceBetween)
        .gap(8.0)
        .min_width(0.0)
}

/// Returns the combobox row layout matching [`EXPORT_LABEL_WIDTH`] cleanly.
#[must_use]
pub const fn export_combo_layout() -> ComboRowLayout {
    ComboRowLayout::new(EXPORT_LABEL_WIDTH, 280.0)
}
