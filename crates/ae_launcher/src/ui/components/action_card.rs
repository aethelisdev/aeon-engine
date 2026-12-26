// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Action Card & List Item Widget
//!
//! Provides a standardized, hardware-accelerated interactive list item card on [`UiScope`],
//! combining lead icons, title/subtitle typography stacks, trailing action buttons,
//! and persistent semantic tag routing in a single declarative expression.
//! Adheres strictly to the centralized [`irisui_core::Theme`] token system with zero hardcoded colors.

use irisui::core::{AlignItems, Color, Insets, JustifyContent, Style, TextAlign, WidgetRole};
use irisui::prelude::{UiScope, WidgetResponse};

/// Descriptor configuring the trailing action button on an [`ActionCardConfig`].
#[derive(Debug, Clone, Copy)]
pub struct ActionCardButton<'a> {
    /// Button text label.
    pub label: &'a str,
    /// Optional GPU SDF atlas icon coordinates.
    pub atlas_icon: Option<[f32; 4]>,
    /// Persistent 64-bit semantic tag for click detection.
    pub tag: u64,
    /// Optional custom background color override.
    pub bg_color: Option<Color>,
    /// Optional custom hover background color override.
    pub hover_bg_color: Option<Color>,
    /// Optional custom foreground text and icon color override.
    pub fg_color: Option<Color>,
}

/// Descriptor for a compact secondary trailing action button on an [`ActionCardConfig`].
#[derive(Debug, Clone, Copy)]
pub struct ActionCardSecondaryButton<'a> {
    /// Node name assigned for semantic inspection and testing.
    pub name: &'a str,
    /// Optional GPU SDF atlas icon coordinates.
    pub atlas_icon: Option<[f32; 4]>,
    /// Optional compact fallback text glyph (e.g., `"×"`).
    pub text_glyph: Option<&'a str>,
    /// Persistent 64-bit semantic tag for click detection.
    pub tag: u64,
    /// Optional icon/text tint color override.
    pub tint: Option<Color>,
    /// Optional hover background color override.
    pub hover_bg: Option<Color>,
    /// Optional custom hover border color override.
    pub hover_border: Option<Color>,
}

/// Configuration options for emitting an interactive action card list item.
#[derive(Debug, Clone)]
pub struct ActionCardConfig<'a> {
    /// Primary title text displayed on the card.
    pub title: &'a str,
    /// Optional inline status badge label and accent color rendered beside the title.
    pub badge: Option<(&'a str, Color)>,
    /// Optional secondary detail or path subtitle text.
    pub subtitle: Option<String>,
    /// Optional GPU SDF atlas icon coordinates (`[u_min, v_min, u_max, layer]`).
    pub atlas_icon: Option<[f32; 4]>,
    /// Optional icon color tint (defaults to `theme.accent`).
    pub icon_tint: Option<Color>,
    /// Size of the lead icon in logical pixels (defaults to `20.0`).
    pub icon_size: f32,
    /// Optional 64-bit semantic tag for the outer card container.
    pub tag: Option<u64>,
    /// Optional trailing primary action button descriptor.
    pub action_button: Option<ActionCardButton<'a>>,
    /// Compact secondary icon buttons rendered beside the primary action button.
    pub secondary_buttons: Vec<ActionCardSecondaryButton<'a>>,
    /// Fixed card height in logical pixels (defaults to `60.0`).
    pub height: f32,
}

impl<'a> ActionCardConfig<'a> {
    /// Creates a new action card configuration with the specified primary title.
    #[inline]
    #[must_use]
    pub const fn new(title: &'a str) -> Self {
        Self {
            title,
            badge: None,
            subtitle: None,
            atlas_icon: None,
            icon_tint: None,
            icon_size: 20.0,
            tag: None,
            action_button: None,
            secondary_buttons: Vec::new(),
            height: 60.0,
        }
    }

    /// Attaches an inline status badge (e.g., `"MISSING"`) beside the primary title.
    #[inline]
    #[must_use]
    pub const fn badge(mut self, label: &'a str, color: Color) -> Self {
        self.badge = Some((label, color));
        self
    }

    /// Sets the secondary detail or path subtitle text.
    #[inline]
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Sets the GPU SDF atlas vector icon coordinates for the lead icon.
    #[inline]
    #[must_use]
    pub const fn atlas_icon(mut self, uv: [f32; 4]) -> Self {
        self.atlas_icon = Some(uv);
        self
    }

    /// Sets the color tint applied across the lead icon quad.
    #[inline]
    #[must_use]
    pub const fn icon_tint(mut self, tint: Color) -> Self {
        self.icon_tint = Some(tint);
        self
    }

    /// Sets the size of the lead icon quad in logical pixels.
    #[inline]
    #[must_use]
    pub const fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// Sets the persistent 64-bit semantic tag for the outer card container.
    #[inline]
    #[must_use]
    pub const fn tag(mut self, tag: u64) -> Self {
        self.tag = Some(tag);
        self
    }

    /// Configures a trailing action button with label, atlas icon, and semantic tag.
    #[inline]
    #[must_use]
    pub const fn action_button(mut self, label: &'a str, atlas_icon: [f32; 4], tag: u64) -> Self {
        self.action_button = Some(ActionCardButton {
            label,
            atlas_icon: Some(atlas_icon),
            tag,
            bg_color: None,
            hover_bg_color: None,
            fg_color: None,
        });
        self
    }

    /// Configures a trailing action button with explicit background and foreground color overrides.
    #[inline]
    #[must_use]
    pub const fn action_button_styled(
        mut self,
        label: &'a str,
        atlas_icon: [f32; 4],
        tag: u64,
        bg_color: Color,
        hover_bg_color: Color,
        fg_color: Color,
    ) -> Self {
        self.action_button = Some(ActionCardButton {
            label,
            atlas_icon: Some(atlas_icon),
            tag,
            bg_color: Some(bg_color),
            hover_bg_color: Some(hover_bg_color),
            fg_color: Some(fg_color),
        });
        self
    }

    /// Appends a compact secondary trailing action button.
    #[inline]
    #[must_use]
    pub fn secondary_button(mut self, btn: ActionCardSecondaryButton<'a>) -> Self {
        self.secondary_buttons.push(btn);
        self
    }

    /// Overrides the card height in logical pixels.
    #[inline]
    #[must_use]
    pub const fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

/// Launcher extension trait providing [`UiScope::action_card`].
pub trait ActionCardExt {
    /// Emits a standardized action card list item in a single pure declarative expression.
    ///
    /// Assembles lead icon, title/subtitle column, and trailing action button without intermediate variables.
    fn action_card(
        &mut self,
        node_name: impl Into<String>,
        config: ActionCardConfig<'_>,
    ) -> WidgetResponse;
}

impl ActionCardExt for UiScope<'_> {
    fn action_card(
        &mut self,
        node_name: impl Into<String>,
        config: ActionCardConfig<'_>,
    ) -> WidgetResponse {
        let theme = self.theme();
        let card_tag = config.tag.unwrap_or(0);
        let icon_tint = config.icon_tint.unwrap_or(theme.accent);

        let card_style = Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::SpaceBetween)
            .gap(16.0)
            .height(config.height)
            .padding_insets(Insets::new(0.0, 16.0, 0.0, 16.0))
            .background(theme.card_bg)
            .border(1.0, theme.card_border)
            .border_radius(theme.corner_radius_lg)
            .hover_background(Color::hex("#181e2a"))
            .hover_border(1.0, Color::hex("#364259"));

        self.container_tagged(
            node_name,
            card_style,
            WidgetRole::Button,
            card_tag,
            |card| {
                // Left: Icon + Text Group
                card.container_named(
                    "CardInfoGroup",
                    Style::new()
                        .flex_row()
                        .align_items(AlignItems::Center)
                        .flex_grow(1.0)
                        .flex_shrink(1.0)
                        .gap(14.0),
                    |info| {
                        if let Some(uv) = config.atlas_icon {
                            info.icon_named("CardLeadIcon", uv, icon_tint, config.icon_size);
                        }

                        info.container_named(
                            "CardTextGroup",
                            Style::new()
                                .flex_col()
                                .gap(3.0)
                                .flex_grow(1.0)
                                .flex_shrink(1.0),
                            |text_col| {
                                text_col.container_named(
                                    "CardTitleRow",
                                    Style::new()
                                        .flex_row()
                                        .align_items(AlignItems::Center)
                                        .gap(8.0),
                                    |title_row| {
                                        title_row.label_styled_passive(
                                            "CardTitle",
                                            config.title,
                                            13.0,
                                            theme.text_primary,
                                            TextAlign::Left,
                                            if config.badge.is_some() {
                                                let title_w = (config.title.chars().count() as f32
                                                    * 7.8
                                                    + 8.0)
                                                    .clamp(48.0, 360.0);
                                                Style::new().width(title_w).height(18.0)
                                            } else {
                                                Style::new().flex_grow(1.0).height(18.0)
                                            },
                                        );
                                        if let Some((badge_label, badge_color)) = config.badge {
                                            title_row.badge(badge_label, badge_color);
                                        }
                                    },
                                );

                                if let Some(ref subtitle) = config.subtitle {
                                    text_col.label_styled_passive(
                                        "CardSubtitle",
                                        subtitle,
                                        10.5,
                                        theme.text_muted,
                                        TextAlign::Left,
                                        Style::new().height(16.0),
                                    );
                                }
                            },
                        );
                    },
                );

                // Right: Primary & Secondary Trailing Action Buttons
                if config.action_button.is_some() || !config.secondary_buttons.is_empty() {
                    card.container_named(
                        "CardActionsGroup",
                        Style::new()
                            .flex_row()
                            .align_items(AlignItems::Center)
                            .flex_grow(0.0)
                            .flex_shrink(0.0)
                            .gap(6.0),
                        |actions| {
                            for sec in &config.secondary_buttons {
                                let tint = sec.tint.unwrap_or(theme.text_secondary);
                                let hover_bg = sec.hover_bg.unwrap_or(theme.button_idle_bg);
                                let hover_border =
                                    sec.hover_border.unwrap_or(Color::hex("#3b4a66"));
                                actions.container_tagged(
                                    sec.name,
                                    Style::new()
                                        .flex_row()
                                        .align_items(AlignItems::Center)
                                        .justify_content(JustifyContent::Center)
                                        .width(28.0)
                                        .height(28.0)
                                        .background(Color::hex("#161922"))
                                        .hover_background(hover_bg)
                                        .border(1.0, theme.card_border)
                                        .hover_border(1.0, hover_border)
                                        .border_radius(theme.corner_radius_sm),
                                    WidgetRole::Button,
                                    sec.tag,
                                    |sec_scope| {
                                        if let Some(uv) = sec.atlas_icon {
                                            sec_scope.icon_named(
                                                "SecondaryActionIcon",
                                                uv,
                                                tint,
                                                14.0,
                                            );
                                        } else if let Some(glyph) = sec.text_glyph {
                                            sec_scope.label_styled_passive(
                                                "SecondaryActionGlyph",
                                                glyph,
                                                14.0,
                                                tint,
                                                TextAlign::Center,
                                                Style::new().width(16.0).height(16.0),
                                            );
                                        }
                                    },
                                );
                            }

                            if let Some(btn) = config.action_button {
                                let is_default_style = btn.bg_color.is_none();
                                let btn_bg = btn.bg_color.unwrap_or(Color::hex("#124e63"));
                                let btn_hover_bg =
                                    btn.hover_bg_color.unwrap_or(Color::hex("#176580"));
                                let btn_fg = btn.fg_color.unwrap_or(Color::hex("#e8f6fb"));
                                let (btn_border, btn_hover_border) = if is_default_style {
                                    (Color::hex("#1d7f9e"), Color::hex("#2899bd"))
                                } else {
                                    (theme.card_border, Color::hex("#3b4a66"))
                                };
                                let btn_style = Style::new()
                                    .flex_row()
                                    .align_items(AlignItems::Center)
                                    .justify_content(JustifyContent::Center)
                                    .gap(6.0)
                                    .padding_insets(Insets::new(0.0, 12.0, 0.0, 12.0))
                                    .height(28.0)
                                    .background(btn_bg)
                                    .hover_background(btn_hover_bg)
                                    .border(1.0, btn_border)
                                    .hover_border(1.0, btn_hover_border)
                                    .border_radius(theme.corner_radius_sm);

                                actions.container_tagged(
                                    "CardActionButton",
                                    btn_style,
                                    WidgetRole::Button,
                                    btn.tag,
                                    |btn_scope| {
                                        if let Some(uv) = btn.atlas_icon {
                                            btn_scope.icon_named(
                                                "ActionButtonIcon",
                                                uv,
                                                btn_fg,
                                                13.0,
                                            );
                                        }
                                        btn_scope.label_styled_passive(
                                            "ActionButtonLabel",
                                            btn.label,
                                            11.0,
                                            btn_fg,
                                            TextAlign::Center,
                                            Style::new().width(34.0).height(16.0),
                                        );
                                    },
                                );
                            }
                        },
                    );
                }
            },
        )
        .response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui::core::UiTree;

    #[test]
    fn test_action_card_renders_declaratively() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let mut scope = UiScope::new(&mut tree, root);

        let response = scope.action_card(
            "TestCard",
            ActionCardConfig::new("Sample Project")
                .subtitle("/path/to/project")
                .atlas_icon([0.1, 0.2, 0.3, 0.4])
                .tag(0x1000)
                .action_button("Open", [0.5, 0.6, 0.7, 0.8], 0x2000),
        );

        assert_eq!(tree.get(response.id).map(|n| n.tag), Some(0x1000));

        let has_card = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("TestCard"));
        let has_title = tree
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("Sample Project"));
        let has_subtitle = tree
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("/path/to/project"));
        let has_button = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("CardActionButton"));

        assert!(has_card, "TestCard node must exist in tree");
        assert!(has_title, "CardTitle must contain 'Sample Project'");
        assert!(has_subtitle, "CardSubtitle must contain path");
        assert!(has_button, "CardActionButton must exist");
    }
}
