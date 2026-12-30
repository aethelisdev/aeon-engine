// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Toggle Pills & Filter Pills
//!
//! Provides mode selection pills, segmented toggle tabs, and severity filter pills on [`UiScope`].

use crate::declarative::scope::core::UiScope;
use crate::declarative::types::WidgetResponse;
use irisui_core::{
    AlignItems, Color, Insets, JustifyContent, Style, TextAlign, UiIcon, WidgetCursor, WidgetRole,
};

impl<'a> UiScope<'a> {
    /// Emits a severity-colored filter pill tab with an optional leading [`UiIcon`].
    pub fn filter_pill_tagged(
        &mut self,
        icon: Option<UiIcon>,
        label: &str,
        is_active: bool,
        accent_color: Color,
        width: f32,
        tag: u64,
    ) -> WidgetResponse {
        let node_id = self.tree.create_node();
        if let Some(node) = self.tree.get_mut(node_id) {
            node.tag = tag;
        }
        let _ = self.tree.add_child(self.parent, node_id);
        let (clicked, hovered, _) = self.check_interaction(node_id);
        let is_effective_active = is_active || clicked;
        let (bg, border_c, border_w, text_color) = if is_effective_active {
            (
                Color::rgba(
                    (accent_color.r * 0.45).clamp(0.08, 0.50),
                    (accent_color.g * 0.45).clamp(0.08, 0.50),
                    (accent_color.b * 0.45).clamp(0.08, 0.50),
                    0.52,
                ),
                accent_color,
                1.5,
                Color::WHITE,
            )
        } else if hovered {
            (
                Color::rgba(
                    (accent_color.r * 0.28).clamp(0.05, 0.35),
                    (accent_color.g * 0.28).clamp(0.05, 0.35),
                    (accent_color.b * 0.28).clamp(0.05, 0.35),
                    0.32,
                ),
                Color::rgba(accent_color.r, accent_color.g, accent_color.b, 0.75),
                1.0,
                Color::WHITE,
            )
        } else {
            (
                Color::rgba(
                    (accent_color.r * 0.18).clamp(0.03, 0.22),
                    (accent_color.g * 0.18).clamp(0.03, 0.22),
                    (accent_color.b * 0.18).clamp(0.03, 0.22),
                    0.22,
                ),
                Color::rgba(accent_color.r, accent_color.g, accent_color.b, 0.42),
                1.0,
                Color::rgba(
                    (0.70 + accent_color.r * 0.30).min(1.0),
                    (0.70 + accent_color.g * 0.30).min(1.0),
                    (0.70 + accent_color.b * 0.30).min(1.0),
                    1.0,
                ),
            )
        };
        if let Some(node) = self.tree.get_mut(node_id) {
            node.interactive = true;
            node.role = WidgetRole::Button;
            node.cursor = Some(WidgetCursor::Pointer);
            node.font_size = 11.0;
            node.line_height = 24.0;
            node.text_align = TextAlign::Center;
            node.text_color = text_color;
            if icon.is_none() {
                node.set_text(label);
            }
            let mut style = Style::new()
                .flex_row()
                .gap(4.0)
                .width(width)
                .height(24.0)
                .flex_shrink(0.0)
                .padding_insets(Insets::new(2.0, 6.0, 2.0, 6.0))
                .background(bg)
                .border(border_w, border_c)
                .border_radius(4.0)
                .align_items(AlignItems::Center)
                .justify_content(JustifyContent::Center);
            if !is_effective_active {
                style = style
                    .hover_background(Color::rgba(
                        (accent_color.r * 0.28).clamp(0.05, 0.35),
                        (accent_color.g * 0.28).clamp(0.05, 0.35),
                        (accent_color.b * 0.28).clamp(0.05, 0.35),
                        0.32,
                    ))
                    .hover_border(
                        1.0,
                        Color::rgba(accent_color.r, accent_color.g, accent_color.b, 0.75),
                    );
                node.hover_text_color = Some(Color::WHITE);
            }
            node.set_style(style);
        }
        if let Some(ui_icon) = icon {
            let mut inner = self.child_scope(node_id);
            inner.ui_icon(ui_icon, text_color, 12.0);
            inner.label_styled_passive(
                "FilterPillText",
                label,
                11.0,
                text_color,
                TextAlign::Left,
                Style::new(),
            );
        }
        WidgetResponse::new(node_id, clicked, hovered, false)
    }

    /// Emits a filter pill whose caption is formatted into a zero-heap [`irisui_core::StackString`].
    pub fn filter_pill_tagged_fmt<const N: usize, F>(
        &mut self,
        is_active: bool,
        accent_color: Color,
        width: f32,
        tag: u64,
        fmt_fn: F,
    ) -> WidgetResponse
    where
        F: FnOnce(&mut irisui_core::StackString<N>),
    {
        let mut buf = irisui_core::StackString::<N>::new();
        fmt_fn(&mut buf);
        self.filter_pill_tagged(None, buf.as_str(), is_active, accent_color, width, tag)
    }
}
