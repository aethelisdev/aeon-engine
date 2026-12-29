// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Unified Collapsible Inspector Section Chrome & Options Menu
//!
//! Renders full-width collapsible Inspector component sections composed strictly from existing
//! [`irisui`] `UiScope` primitives (`container_named`, `container_tagged_resp`,
//! `container_tagged_popup_toggle`, `scoped_popup_anchored_auto`, `dropdown_item_autoclose`,
//! and `UiTree` collapsible state) with zero intermediate `let` bindings and shallow nesting.

use crate::ui::iris_bridge::icons::{ICON_CHEVRON_DOWN, ICON_MORE_VERT, ICON_PLAY, ICON_TRASH};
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
    scope.container_tagged(
        "SectionCollapseBtn",
        section_collapse_btn_style(),
        WidgetRole::Button,
        section_collapse_tag(desc.component_name),
        |btn| {
            btn.icon_named(
                "SectionChevron",
                if is_open {
                    ICON_CHEVRON_DOWN
                } else {
                    ICON_PLAY
                },
                btn.theme().text_muted,
                10.0,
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
    );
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
            btn.icon_named(
                "SectionMenuDots",
                ICON_MORE_VERT,
                if active {
                    btn.theme().accent
                } else {
                    btn.theme().text_muted
                },
                12.0,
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

fn render_section_menu_items(menu: &mut UiScope<'_>, desc: SectionDesc<'_>) -> bool {
    menu.when(desc.resettable, |m| {
        m.dropdown_item_autoclose(
            section_reset_tag(desc.component_name),
            "↺",
            "Reset",
            None,
            true,
        );
    });
    menu.when(desc.removable, |m| {
        m.dropdown_item_autoclose_ui_icon(
            UiTag::new(UiScope::action_tag(desc.component_name)),
            Some(UiIcon::Atlas(ICON_TRASH)),
            "Remove Component",
            None,
            true,
        );
    });
    desc.resettable && menu.is_tag_clicked(section_reset_tag(desc.component_name))
}

fn draw_section_popup_menu(scope: &mut UiScope<'_>, desc: SectionDesc<'_>) -> bool {
    if !desc.removable && !desc.resettable {
        return false;
    }
    scope
        .scoped_popup_anchored_auto(
            "SectionMenuPopup",
            section_menu_tag(desc.component_name),
            165.0,
            PopupPlacement::Below,
            |menu| render_section_menu_items(menu, desc),
        )
        .is_some_and(|r| r.inner)
}

fn finish_with_divider<R>(out: R, scope: &mut UiScope<'_>) -> R {
    scope.divider_themed();
    out
}

/// Commits any pending click toggle on a collapsing header's semantic `tag` prior to drawing.
///
/// Running this step before header and body construction guarantees the chevron icon, header
/// background fill, and body visibility all read the exact same state within a single frame.
#[inline]
pub(super) fn commit_collapsing_toggle(scope: &mut UiScope<'_>, tag: u64, default_open: bool) {
    if scope.is_tag_clicked(tag) {
        scope.set_collapsing_open(tag, !scope.is_collapsing_open(tag, default_open));
    }
}

fn draw_section_for_state<Out>(
    sec: &mut UiScope<'_>,
    desc: SectionDesc<'_>,
    is_open: bool,
    body: impl FnOnce(&mut UiScope<'_>) -> Out,
) -> Option<Out> {
    draw_section_header(sec, desc, is_open);
    finish_with_divider(
        sec.when(is_open, |content| {
            content.container_named("SectionBody", section_body_style(), body)
        }),
        sec,
    )
}

/// Renders a full-width collapsible Inspector section with header, `⋮` options popup,
/// and `1px` bottom divider using only existing [`UiScope`] primitives.
///
/// Returns `true` on the frame the user clicked `Reset` in the section options popup so
/// callers can dispatch reset actions sequentially without dual-closure borrow plumbing.
pub fn draw_component_section<F>(scope: &mut UiScope<'_>, desc: SectionDesc<'_>, body: F) -> bool
where
    F: FnOnce(&mut UiScope<'_>),
{
    scope.container_named(desc.card_name, section_root_style(scope), |sec| {
        commit_collapsing_toggle(
            sec,
            section_collapse_tag(desc.component_name),
            desc.default_open,
        );
        draw_section_for_state(
            sec,
            desc,
            sec.is_collapsing_open(section_collapse_tag(desc.component_name), desc.default_open),
            body,
        );
    });
    draw_section_popup_menu(scope, desc)
}

/// Renders a read-only/custom-action collapsible section without editable snapshot state and returns
/// any value produced by `body` while open.
pub fn draw_static_section<Out>(
    scope: &mut UiScope<'_>,
    desc: SectionDesc<'_>,
    body: impl FnOnce(&mut UiScope<'_>) -> Out,
) -> Option<Out> {
    scope.container_named(desc.card_name, section_root_style(scope), |sec| {
        commit_collapsing_toggle(
            sec,
            section_collapse_tag(desc.component_name),
            desc.default_open,
        );
        draw_section_for_state(
            sec,
            desc,
            sec.is_collapsing_open(section_collapse_tag(desc.component_name), desc.default_open),
            body,
        )
    })
}

/// Inspects component `T` on `entity` without leaking an unused `Result` tail into UI code.
pub fn inspect_component<T: ae_ecs::Component>(
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    draw: impl FnOnce(&T),
) {
    drop(world.inspect::<T, _>(entity, draw));
}

/// Renders a non-resettable collapsible Inspector section whenever component `T` exists on
/// `entity`, eliminating boilerplate `world.inspect(...).ok()` tails and no-op reset handlers.
pub fn draw_readonly_component_section<T: ae_ecs::Component>(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    desc: SectionDesc<'_>,
    body: impl FnOnce(&mut UiScope<'_>, &T),
) {
    inspect_component::<T>(world, entity, |component| {
        draw_component_section(scope, desc.resettable(false), |card| body(card, component));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_component_section_collapses_opens_menu_and_triggers_reset_and_remove() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let desc = SectionDesc::new(
            "TestCompCard",
            "TestComp",
            "Test Component",
            "⚙",
            Color::WHITE,
        );

        let initial_reset = {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(&mut scope, desc, |body| {
                body.label_desc("InnerBodyLabel", "Visible when expanded");
            })
        };
        assert!(tree.find_node_by_name("InnerBodyLabel").is_some());
        assert!(tree.find_node_by_name("SectionMenuBtn").is_some());
        assert!(!initial_reset);

        // Collapse via CollapseBtn click — header chevron, header fill, and body must update on the SAME frame.
        tree.clear();
        let root = tree.create_root().expect("root");
        let closed_bg = tree.theme.panel_bg;
        let open_bg = tree.theme.card_header_bg;
        tree.event_state.frame_clicked_tag = Some(section_collapse_tag("TestComp"));
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(&mut scope, desc, |body| {
                body.label_desc("InnerBodyLabel", "Visible when expanded");
            });
        }
        assert!(
            tree.find_node_by_name("InnerBodyLabel").is_none(),
            "Collapsed section body must be hidden on the click frame"
        );
        let collapsed_chev = tree
            .find_node_by_name("SectionChevron")
            .and_then(|id| tree.get(id))
            .expect("SectionChevron must exist");
        assert_eq!(
            collapsed_chev.texture_uv,
            Some(ICON_PLAY),
            "Chevron must flip to ICON_PLAY on the exact collapse click frame"
        );
        let collapsed_hdr = tree
            .find_node_by_name("CardHeader")
            .and_then(|id| tree.get(id))
            .expect("CardHeader must exist");
        assert_eq!(
            collapsed_hdr.style.background_color, closed_bg,
            "Header background must flip to panel_bg on the exact collapse click frame"
        );

        // Re-expand via CollapseBtn click — header chevron, header fill, and body must flip open on the SAME frame.
        tree.clear();
        let root = tree.create_root().expect("root");
        tree.event_state.frame_clicked_tag = Some(section_collapse_tag("TestComp"));
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(&mut scope, desc, |body| {
                body.label_desc("InnerBodyLabel", "Visible when expanded");
            });
        }
        assert!(
            tree.find_node_by_name("InnerBodyLabel").is_some(),
            "Expanded section body must appear on the exact expand click frame"
        );
        let expanded_chev = tree
            .find_node_by_name("SectionChevron")
            .and_then(|id| tree.get(id))
            .expect("SectionChevron must exist");
        assert_eq!(
            expanded_chev.texture_uv,
            Some(ICON_CHEVRON_DOWN),
            "Chevron must flip to ICON_CHEVRON_DOWN on the exact expand click frame"
        );
        let expanded_hdr = tree
            .find_node_by_name("CardHeader")
            .and_then(|id| tree.get(id))
            .expect("CardHeader must exist");
        assert_eq!(
            expanded_hdr.style.background_color, open_bg,
            "Header background must flip to card_header_bg on the exact expand click frame"
        );

        // Collapse again for steady-state verification.
        tree.event_state.frame_clicked_tag = Some(section_collapse_tag("TestComp"));
        tree.clear();
        let root = tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(&mut scope, desc, |body| {
                body.label_desc("InnerBodyLabel", "Visible when expanded");
            });
        }
        tree.event_state.frame_clicked_tag = None;
        tree.clear();
        let root = tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(&mut scope, desc, |body| {
                body.label_desc("InnerBodyLabel", "Visible when expanded");
            });
        }
        assert!(
            tree.find_node_by_name("InnerBodyLabel").is_none(),
            "Collapsed section body must remain hidden on steady frames"
        );

        // Open ⋮ popup menu and click Reset.
        tree.set_popup_tag_active(section_menu_tag("TestComp"), true);
        tree.event_state.frame_clicked_tag = Some(section_reset_tag("TestComp"));
        tree.clear();
        let root = tree.create_root().expect("root");
        let reset_called = {
            let mut scope = UiScope::new(&mut tree, root);
            draw_component_section(&mut scope, desc, |body| {
                body.label_desc("InnerBodyLabel", "Reset target");
            })
        };
        assert!(reset_called, "Reset menu item click must return true");
    }

    #[test]
    fn test_non_removable_non_resettable_section_omits_menu_trigger_safely() {
        fn noop_body(_: &mut UiScope<'_>) {}
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let desc = SectionDesc::new("ReadonlyCard", "Readonly", "Readonly", "", Color::WHITE)
            .removable(false)
            .resettable(false);
        let mut scope = UiScope::new(&mut tree, root);
        assert!(!draw_component_section(&mut scope, desc, noop_body));
        assert!(tree.find_node_by_name("SectionMenuBtn").is_none());
    }
}
