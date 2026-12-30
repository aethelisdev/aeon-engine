// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Shared Declarative Empty-State Card
//!
//! Renders consistent placeholder cards across Inspector and Material Studio using a
//! centered icon row and left-aligned fixed-height passive labels so glyph edges never
//! drift horizontally under estimated character-width sizing.

use irisui::prelude::*;

/// Static configuration descriptor for a panel empty-state card.
///
/// Groups the icon atlas UV, tint, heading, and two description lines so sibling editor
/// panels share a single card geometry and typography definition.
pub(crate) struct EmptyStateCardSpec {
    /// Atlas UV rectangle for the leading `28x28` icon (matching the panel tab icon).
    pub icon_uv: [f32; 4],
    /// Foreground tint applied to the leading icon.
    pub icon_tint: Color,
    /// Card heading rendered directly beneath the icon row.
    pub title: &'static str,
    /// First line of muted explanatory text.
    pub desc_line_1: &'static str,
    /// Second line of muted explanatory text.
    pub desc_line_2: &'static str,
}

/// Renders a standard Inspector-style empty-state card without a trailing action footer.
///
/// Uses left-aligned [`UiScope::label_styled_passive`] rows inside a stretched column so
/// text aligns consistently with the card edge regardless of proportional glyph widths.
pub(crate) fn render_empty_state_card(scope: &mut UiScope<'_>, spec: &EmptyStateCardSpec) {
    render_empty_state_card_opt_footer(scope, spec, None::<fn(&mut UiScope<'_>)>);
}

/// Renders a standard Inspector-style empty-state card followed by a trailing footer scope.
///
/// The icon row stays centered while the title and description lines remain flush left
/// with fixed row heights matching the Scene Inspector empty selection card.
pub(crate) fn render_empty_state_card_with_footer(
    scope: &mut UiScope<'_>,
    spec: &EmptyStateCardSpec,
    footer: impl FnOnce(&mut UiScope<'_>),
) {
    render_empty_state_card_opt_footer(scope, spec, Some(footer));
}

fn render_empty_state_card_opt_footer(
    scope: &mut UiScope<'_>,
    spec: &EmptyStateCardSpec,
    footer: Option<impl FnOnce(&mut UiScope<'_>)>,
) {
    scope.container_named(
        "EmptySelectionCard",
        Style::new()
            .flex_col()
            .min_width(100.0)
            .background(scope.theme().card_bg)
            .border(1.0, scope.theme().card_border)
            .border_radius(8.0)
            .padding_insets(Insets::new(14.0, 14.0, 14.0, 14.0))
            .gap(4.0),
        |card| {
            render_empty_state_icon_row(card, spec.icon_uv, spec.icon_tint);
            card.label_styled_passive(
                "EmptySelectionTitle",
                spec.title,
                12.0,
                Color::rgba(0.90, 0.92, 0.95, 1.0),
                TextAlign::Left,
                Style::new().height(18.0),
            );
            card.label_styled_passive(
                "EmptySelectionDesc1",
                spec.desc_line_1,
                10.5,
                Color::rgba(0.55, 0.58, 0.64, 1.0),
                TextAlign::Left,
                Style::new().height(16.0),
            );
            card.label_styled_passive(
                "EmptySelectionDesc2",
                spec.desc_line_2,
                10.5,
                Color::rgba(0.55, 0.58, 0.64, 1.0),
                TextAlign::Left,
                Style::new().height(16.0),
            );
            card.when_some(footer, |footer_scope, render_footer| {
                render_footer(footer_scope);
            });
        },
    );
}

fn render_empty_state_icon_row(card: &mut UiScope<'_>, icon_uv: [f32; 4], icon_tint: Color) {
    card.container_named(
        "EmptyIconRow",
        Style::new()
            .flex_row()
            .justify_content(JustifyContent::Center)
            .height(30.0),
        |r| {
            r.icon_named("EmptySelectionIcon", icon_uv, icon_tint, 28.0);
        },
    );
}
