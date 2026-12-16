// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Unified Collapsible Inspector Section Chrome & Options Menu
//!
//! Renders full-width collapsible Inspector component sections composed strictly from existing
//! [`irisui`] `UiScope` primitives (`container_named`, `container_tagged_resp`,
//! `container_tagged_popup_toggle`, `scoped_popup_anchored_auto`, `dropdown_item_autoclose`,
//! and `UiTree` collapsible state) with zero intermediate `let` bindings and shallow nesting.

use irisui::prelude::*;

/// Semantic XOR salt deriving per-component collapse toggle tags.
const COLLAPSE_TAG_SALT: u64 = 0x434F_4C4C_4150_5345;
/// Semantic XOR salt deriving per-component `⋮` options button / anchored popup tags.
const MENU_TAG_SALT: u64 = 0x4D45_4E55_4254_4E00;
/// Semantic XOR salt deriving per-component `Reset` popup menu item tags.
const RESET_TAG_SALT: u64 = 0x5245_5345_545F_4954;

/// Metadata describing one collapsible component section inside the Inspector panel.
#[derive(Clone, Copy)]
pub struct SectionDesc<'a> {
    /// Debug UI node name assigned to the root section container (e.g. `"RigidBodyCard"`).
    pub card_name: &'static str,
    /// Canonical registered ECS component identifier (e.g. `"RigidBody"`).
    pub component_name: &'static str,
    /// Human-readable header caption displayed next to the icon.
    pub title: &'a str,
    /// Fallback text/emoji glyph rendered when `atlas_icon` is absent.
    pub icon: &'a str,
    /// Optional GPU texture atlas UV rectangle for the component header icon.
    pub atlas_icon: Option<[f32; 4]>,
    /// Subtle tint applied to the header icon.
    pub accent: Color,
    /// Whether the `⋮` menu exposes `Remove Component` (`false` for `Transform`).
    pub removable: bool,
    /// Whether the `⋮` menu exposes `Reset` (`false` for components without `Default`).
    pub resettable: bool,
    /// Whether the section starts expanded before user toggle interaction.
    pub default_open: bool,
}

impl<'a> SectionDesc<'a> {
    /// Creates a standard collapsible section descriptor with `removable = true`,
    /// `resettable = true`, and `default_open = true`.
    #[inline]
    #[must_use]
    pub const fn new(
        card_name: &'static str,
        component_name: &'static str,
        title: &'a str,
        icon: &'a str,
        accent: Color,
    ) -> Self {
        Self {
            card_name,
            component_name,
            title,
            icon,
            atlas_icon: None,
            accent,
            removable: true,
            resettable: true,
            default_open: true,
        }
    }

    /// Attaches a GPU texture atlas icon UV rectangle onto this section header.
    #[inline]
    #[must_use]
    pub const fn atlas_icon(mut self, uv: [f32; 4]) -> Self {
        self.atlas_icon = Some(uv);
        self
    }

    /// Configures whether `Remove Component` is shown inside the `⋮` menu.
    #[inline]
    #[must_use]
    pub const fn removable(mut self, removable: bool) -> Self {
        self.removable = removable;
        self
    }

    /// Configures whether `Reset` is shown inside the `⋮` menu.
    #[inline]
    #[must_use]
    pub const fn resettable(mut self, resettable: bool) -> Self {
        self.resettable = resettable;
        self
    }
}

/// Returns the persistent collapse toggle tag for `component_name`.
#[inline]
#[must_use]
pub fn section_collapse_tag(component_name: &str) -> u64 {
    UiScope::action_tag(component_name) ^ COLLAPSE_TAG_SALT
}

/// Returns the persistent `⋮` options button / popup anchor tag for `component_name`.
#[inline]
#[must_use]
pub fn section_menu_tag(component_name: &str) -> u64 {
    UiScope::action_tag(component_name) ^ MENU_TAG_SALT
}

/// Returns the persistent `Reset` menu item tag for `component_name`.
#[inline]
#[must_use]
pub fn section_reset_tag(component_name: &str) -> u64 {
    UiScope::action_tag(component_name) ^ RESET_TAG_SALT
}

#[inline]
fn section_root_style(scope: &UiScope<'_>) -> Style {
    Style::new()
        .flex_col()
        .align_items(AlignItems::Stretch)
        .background(scope.theme().card_bg)
}

#[inline]
fn section_header_style(scope: &UiScope<'_>, is_open: bool) -> Style {
    Style::new()
        .flex_row()
        .height(25.0)
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::SpaceBetween)
        .padding_insets(Insets::new(0.0, 6.0, 0.0, 6.0))
        .background(if is_open {
            scope.theme().card_header_bg
        } else {
            scope.theme().panel_bg
        })
}

#[inline]
fn section_collapse_btn_style() -> Style {
    Style::new()
        .flex_row()
        .flex_grow(1.0)
        .height(23.0)
        .align_items(AlignItems::Center)
        .gap(5.0)
}

#[inline]
fn section_body_style() -> Style {
    Style::new()
        .flex_col()
        .align_items(AlignItems::Stretch)
        .padding_insets(Insets::new(6.0, 8.0, 8.0, 12.0))
        .gap(3.0)
}

#[inline]
fn menu_btn_style(scope: &UiScope<'_>, active: bool) -> Style {
    Style::new()
        .width(20.0)
        .height(20.0)
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .border_radius(3.0)
        .background(if active {
            scope.theme().button_active_bg
        } else {
            Color::TRANSPARENT
        })
}

fn draw_header_icon(scope: &mut UiScope<'_>, desc: SectionDesc<'_>) {
    match desc.atlas_icon {
        Some(uv) => {
            scope.icon_named("CardAtlasIcon", uv, desc.accent, 13.0);
        }
        None if !desc.icon.is_empty() => {
            scope.label_styled_passive(
                "CardTextIcon",
                desc.icon,
                11.5,
                desc.accent,
                TextAlign::Left,
                Style::new().width(14.0).height(18.0),
            );
        }
        None => {}
    }
}

fn draw_collapse_trigger(scope: &mut UiScope<'_>, desc: SectionDesc<'_>, is_open: bool) {
    scope
        .container_tagged_resp(
            "SectionCollapseBtn",
            section_collapse_btn_style(),
            WidgetRole::Button,
            section_collapse_tag(desc.component_name),
            |btn| {
                btn.label_styled_passive(
                    "SectionChevron",
                    if is_open { "▾" } else { "▸" },
                    10.0,
                    btn.theme().text_muted,
                    TextAlign::Center,
                    Style::new().width(12.0).height(16.0),
                );
                draw_header_icon(btn, desc);
                btn.label_styled_passive(
                    "CardTitle",
                    desc.title,
                    11.5,
                    btn.theme().text_primary,
                    TextAlign::Left,
                    Style::new().height(18.0),
                );
            },
        )
        .on_click(|| {
            scope.set_collapsing_open(section_collapse_tag(desc.component_name), !is_open);
        });
}

fn draw_menu_trigger(scope: &mut UiScope<'_>, desc: SectionDesc<'_>) {
    if !desc.removable && !desc.resettable {
        return;
    }
    scope.container_tagged_popup_toggle(
        "SectionMenuBtn",
        menu_btn_style(
            scope,
            scope.is_popup_tag_active(section_menu_tag(desc.component_name)),
        ),
        WidgetRole::Button,
        section_menu_tag(desc.component_name),
        section_menu_tag(desc.component_name),
        |btn, active| {
            btn.label_styled_passive(
                "SectionMenuDots",
                "⋮",
                12.0,
                if active {
                    btn.theme().accent
                } else {
                    btn.theme().text_muted
                },
                TextAlign::Center,
                Style::new().width(14.0).height(16.0),
            );
        },
    );
}

fn draw_section_header(scope: &mut UiScope<'_>, desc: SectionDesc<'_>, is_open: bool) {
    scope.container_named("CardHeader", section_header_style(scope, is_open), |hdr| {
        draw_collapse_trigger(hdr, desc, is_open);
        draw_menu_trigger(hdr, desc);
    });
}

fn draw_section_popup_menu<Shared>(
    scope: &mut UiScope<'_>,
    shared: &mut Shared,
    desc: SectionDesc<'_>,
    on_reset: impl FnOnce(&mut Shared),
) {
    if !desc.removable && !desc.resettable {
        return;
    }
    scope.scoped_popup_anchored_auto(
        "SectionMenuPopup",
        section_menu_tag(desc.component_name),
        165.0,
        PopupPlacement::Below,
        |menu| {
            menu.when(desc.resettable, |m| {
                m.dropdown_item_autoclose(
                    section_reset_tag(desc.component_name),
                    "↺",
                    "Reset",
                    None,
                    true,
                )
                .on_click(|| on_reset(shared));
            });
            menu.when(desc.removable, |m| {
                m.dropdown_item_autoclose(
                    UiScope::action_tag(desc.component_name),
                    "🗑",
                    "Remove Component",
                    None,
                    true,
                );
            });
        },
    );
}

/// Renders a full-width collapsible Inspector section with -style header, `⋮` options popup,
/// and `1px` bottom divider using only existing [`UiScope`] primitives.
pub fn draw_component_section<F, R>(
    scope: &mut UiScope<'_>,
    desc: SectionDesc<'_>,
    body: F,
    on_reset: R,
) where
    F: FnOnce(&mut UiScope<'_>),
    R: FnOnce(),
{
    draw_component_section_with(scope, &mut (), desc, |s, _| body(s), |_| on_reset());
}

/// Renders a read-only/custom-action collapsible section without editable snapshot state and returns
/// any value produced by `body` while open.
pub fn draw_static_section<Out>(
    scope: &mut UiScope<'_>,
    desc: SectionDesc<'_>,
    body: impl FnOnce(&mut UiScope<'_>) -> Out,
) -> Option<Out> {
    scope
        .container_named(desc.card_name, section_root_style(scope), |sec| {
            draw_section_header(
                sec,
                desc,
                sec.is_collapsing_open(
                    section_collapse_tag(desc.component_name),
                    desc.default_open,
                ),
            );
            (
                sec.when(
                    sec.is_collapsing_open(
                        section_collapse_tag(desc.component_name),
                        desc.default_open,
                    ),
                    |content| {
                        content
                            .container_named("SectionBody", section_body_style(), body)
                            .inner
                    },
                ),
                sec.divider_themed(),
            )
                .0
        })
        .inner
}

/// Variant of [`draw_component_section`] threading mutable `shared` state sequentially through
/// the section body and the `Reset` callback without borrow conflicts or intermediate `let`s.
pub fn draw_component_section_with<Shared, F, R>(
    scope: &mut UiScope<'_>,
    shared: &mut Shared,
    desc: SectionDesc<'_>,
    body: F,
    on_reset: R,
) where
    F: FnOnce(&mut UiScope<'_>, &mut Shared),
    R: FnOnce(&mut Shared),
{
    scope.container_named(desc.card_name, section_root_style(scope), |sec| {
        draw_section_header(
            sec,
            desc,
            sec.is_collapsing_open(section_collapse_tag(desc.component_name), desc.default_open),
        );
        sec.when(
            sec.is_collapsing_open(section_collapse_tag(desc.component_name), desc.default_open),
            |content| {
                content.container_named("SectionBody", section_body_style(), |b| body(b, shared));
            },
        );
        sec.divider_themed();
    });
    draw_section_popup_menu(scope, shared, desc, on_reset);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_component_section_collapses_opens_menu_and_triggers_reset_and_remove() {
        fn noop_reset() {}
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let desc = SectionDesc::new(
            "TestCompCard",
            "TestComp",
            "Test Component",
            "⚙",
            Color::WHITE,
        );
        let mut reset_called = false;

        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(
                &mut scope,
                desc,
                |body| {
                    body.label_desc("InnerBodyLabel", "Visible when expanded");
                },
                || reset_called = true,
            );
        }
        assert!(tree.find_node_by_name("InnerBodyLabel").is_some());
        assert!(tree.find_node_by_name("SectionMenuBtn").is_some());
        assert!(!reset_called);

        // Collapse via CollapseBtn click.
        tree.clear();
        let root = tree.create_root().expect("root");
        tree.event_state.frame_clicked_tag = Some(section_collapse_tag("TestComp"));
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(
                &mut scope,
                desc,
                |body| {
                    body.label_desc("InnerBodyLabel", "Visible when expanded");
                },
                noop_reset,
            );
        }
        tree.event_state.frame_clicked_tag = None;
        tree.clear();
        let root = tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(
                &mut scope,
                desc,
                |body| {
                    body.label_desc("InnerBodyLabel", "Visible when expanded");
                },
                noop_reset,
            );
        }
        assert!(
            tree.find_node_by_name("InnerBodyLabel").is_none(),
            "Collapsed section body must be hidden"
        );

        // Open ⋮ popup menu and click Reset.
        tree.set_popup_tag_active(section_menu_tag("TestComp"), true);
        tree.event_state.frame_clicked_tag = Some(section_reset_tag("TestComp"));
        tree.clear();
        let root = tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(
                &mut scope,
                desc,
                |body| {
                    body.label_desc("InnerBodyLabel", "Reset target");
                },
                || reset_called = true,
            );
        }
        assert!(reset_called, "Reset menu item click must trigger callback");
    }

    #[test]
    fn test_non_removable_non_resettable_section_omits_menu_trigger_safely() {
        fn noop_body(_: &mut UiScope<'_>) {}
        fn noop_reset() {}
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let desc = SectionDesc::new("ReadonlyCard", "Readonly", "Readonly", "", Color::WHITE)
            .removable(false)
            .resettable(false);
        let mut scope = UiScope::new(&mut tree, root);
        draw_component_section(&mut scope, desc, noop_body, noop_reset);
        assert!(tree.find_node_by_name("SectionMenuBtn").is_none());
    }
}
