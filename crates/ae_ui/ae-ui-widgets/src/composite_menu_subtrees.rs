// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Internal composition subtrees, `UiLayerStack` popup lifecycle (`dismiss_on_outside_click`),
//! and semantic sub-node synchronization for [`UiDropdown`], [`UiTabs`], [`UiTooltip`],
//! [`UiContextMenu`], and [`UiRadialMenu`].

use crate::registry_builtin::BuiltinWidget;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Parent, UiAnchor, UiButton, UiContextMenu, UiDirtyFlags, UiDropdown, UiElement,
    UiLayoutGroup, UiLayoutType, UiPanel, UiRadialMenu, UiRadioOption, UiTabs, UiText, UiTextInput,
    UiTooltip,
};
use ae_ui_core::contract::trait_def::UiWidgetAdapter;
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_flow::action_graph::{UiActionEvent, UiActionTrigger};
use ae_ui_flow::layers::{LocalPlayerId, UiLayerKind, UiLayerStack};
use ae_ui_reactive::style::UiStyleRef;
use serde::{Deserialize, Serialize};

const LAYOUT_AND_PAINT: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const PAINT_ONLY: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};

/// Spawned internal hierarchy handles for a composite [`UiDropdown`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiDropdownSubtree {
    /// Interactive button displaying current selection (`UiButton`, `.dropdown-trigger`).
    pub trigger_button: Entity,
    /// Floating list panel pushed into `UiLayerKind::Popup` when open (`UiPanel`, `.dropdown-popup`).
    pub popup_panel: Entity,
    /// Optional search field when `UiDropdown::filterable` is enabled (`.dropdown-filter`).
    pub filter_input: Entity,
    /// Selectable option item buttons (`UiButton`, `.dropdown-option`).
    pub option_buttons: Vec<Entity>,
    /// Active [`UiLayerStack`] layer ID while open.
    pub active_layer_id: Option<u64>,
}

/// Spawned internal hierarchy handles for a composite [`UiTabs`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTabsSubtree {
    /// Horizontal tab header bar container (`UiPanel`, `.tab-bar`).
    pub tab_bar: Entity,
    /// Individual selectable tab buttons (`UiRadioOption` semantic tabs, `.tab-item`).
    pub tab_buttons: Vec<Entity>,
    /// Associated page body panels toggled by `active_tab` (`UiPanel`, `.tab-content`).
    pub content_panels: Vec<Entity>,
}

/// Spawned internal hierarchy handles for a composite [`UiTooltip`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTooltipSubtree {
    /// Floating bubble container (`UiPanel`, `.tooltip-popup`).
    pub bubble_panel: Entity,
    /// Descriptive message label (`UiText`, `.tooltip-label`).
    pub label_text: Entity,
    /// Active popup layer ID while visible.
    pub active_layer_id: Option<u64>,
}

/// Spawned internal hierarchy handles for a composite [`UiContextMenu`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiContextMenuSubtree {
    /// Popup menu surface (`UiPanel`, `.context-menu-popup`).
    pub popup_panel: Entity,
    /// Ordered entry buttons (`UiButton`, `.context-menu-item` / `.context-menu-sep`).
    pub item_buttons: Vec<Entity>,
    /// Active popup layer ID while open.
    pub active_layer_id: Option<u64>,
}

/// Spawned internal hierarchy handles for a composite [`UiRadialMenu`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiRadialMenuSubtree {
    /// Radial ring background (`UiPanel`, `.radial-menu`).
    pub ring_panel: Entity,
    /// Individual pie sector buttons (`UiButton`, `.radial-sector`).
    pub sector_buttons: Vec<Entity>,
    /// Active popup layer ID while open.
    pub active_layer_id: Option<u64>,
}

/// Spawns `UiDropdown` inner template nodes (`trigger`, `popup_panel`, `filter_input`, `options`)
/// with selector classes for cascade styling and syncs initial selection text.
pub fn spawn_dropdown_subtree(world: &mut World, entity: Entity) -> Option<UiDropdownSubtree> {
    let dropdown = world.get_cloned::<UiDropdown>(entity).ok()?;
    ensure_host_style(world, entity, "UiDropdown", "dropdown-root");

    let trigger_button = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [200.0, 32.0])
        },
        UiButton::new(dropdown.display_text()),
        UiStyleRef::new("UiButton").with_class("dropdown-trigger"),
    ));

    let popup_panel = world.spawn((
        Parent(entity),
        UiElement {
            visible: dropdown.is_open,
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 34.0], [200.0, 140.0])
        },
        UiPanel::default(),
        UiLayoutGroup {
            layout_type: UiLayoutType::Vertical,
            spacing: 2.0,
            padding: [4.0; 4],
        },
        UiStyleRef::new("UiPanel").with_class("dropdown-popup"),
    ));

    let filter_input = world.spawn((
        Parent(popup_panel),
        UiElement {
            visible: dropdown.filterable,
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [192.0, 26.0])
        },
        UiTextInput {
            placeholder: "Filter...".to_string(),
            ..Default::default()
        },
        UiStyleRef::new("UiTextInput").with_class("dropdown-filter"),
    ));

    let option_buttons = dropdown
        .options
        .iter()
        .map(|label| {
            world.spawn((
                Parent(popup_panel),
                UiElement {
                    pivot: [0.0, 0.0],
                    ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [192.0, 26.0])
                },
                UiButton::new(label),
                UiStyleRef::new("UiButton").with_class("dropdown-option"),
            ))
        })
        .collect();

    let subtree = UiDropdownSubtree {
        trigger_button,
        popup_panel,
        filter_input,
        option_buttons,
        active_layer_id: None,
    };
    let _ = world.insert_one(entity, subtree.clone());
    Some(subtree)
}

/// Opens or closes a composite `UiDropdown`, managing its `UiLayerKind::Popup` layer with
/// `dismiss_on_outside_click = true`.
pub fn set_dropdown_open(
    world: &mut World,
    entity: Entity,
    open: bool,
    layers: &mut UiLayerStack,
    player: LocalPlayerId,
    mut dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let Ok((enabled, was_open)) =
        world.inspect::<UiDropdown, _>(entity, |d| (d.is_enabled, d.is_open))
    else {
        return false;
    };
    if open && !enabled {
        return false;
    }
    if was_open == open {
        return false;
    }
    if let Ok(d) = world.get_mut::<UiDropdown>(entity) {
        d.is_open = open;
    }
    let Ok(mut sub) = world.get_cloned::<UiDropdownSubtree>(entity) else {
        return true;
    };
    if open {
        if sub.active_layer_id.is_none() {
            sub.active_layer_id = Some(layers.push_layer(
                UiLayerKind::Popup,
                sub.popup_panel,
                Some(player),
                10,
                true,
            ));
        }
    } else if let Some(layer_id) = sub.active_layer_id.take() {
        let _ = layers.pop_by_id(layer_id);
    }
    set_visible(world, sub.popup_panel, open, dirty.as_deref_mut());
    let _ = world.insert_one(entity, sub);
    if let Some(t) = dirty {
        let _ = t.mark_dirty(world, entity, PAINT_ONLY, DirtyReason::StyleChanged);
    }
    true
}

/// Selects `option_idx` on `UiDropdown`, updates trigger text, closes popup layer, and emits
/// `ValueChanged`.
pub fn select_dropdown_option(
    world: &mut World,
    entity: Entity,
    option_idx: usize,
    layers: &mut UiLayerStack,
    player: LocalPlayerId,
    dirty: Option<&mut UiDirtyTracker>,
    events: &mut Vec<UiActionEvent>,
) -> bool {
    let changed = if let Ok(d) = world.get_mut::<UiDropdown>(entity) {
        d.select_index(option_idx)
    } else {
        return false;
    };
    let display = world
        .inspect::<UiDropdown, _>(entity, |d| d.display_text().to_string())
        .unwrap_or_default();
    if let Ok(sub) = world.get_cloned::<UiDropdownSubtree>(entity)
        && let Ok(btn) = world.get_mut::<UiButton>(sub.trigger_button)
    {
        btn.text = display;
    }
    let _ = set_dropdown_open(world, entity, false, layers, player, dirty);
    if changed {
        emit_value_changed(
            world,
            entity,
            BuiltinWidget::<UiDropdown>::static_type_name(),
            "selected_index",
            events,
        );
    }
    changed
}

/// Spawns `UiTabs` inner composition nodes (`tab_bar`, `.tab-item` headers, `.tab-content` panels).
pub fn spawn_tabs_subtree(world: &mut World, entity: Entity) -> Option<UiTabsSubtree> {
    let tabs = world.get_cloned::<UiTabs>(entity).ok()?;
    ensure_host_style(world, entity, "UiTabs", "tabs-root");

    let tab_bar = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [320.0, 32.0])
        },
        UiPanel::default(),
        UiLayoutGroup {
            layout_type: UiLayoutType::Horizontal,
            spacing: 4.0,
            padding: [2.0; 4],
        },
        UiStyleRef::new("UiPanel").with_class("tab-bar"),
    ));

    let mut tab_buttons = Vec::with_capacity(tabs.tab_titles.len());
    let mut content_panels = Vec::with_capacity(tabs.tab_titles.len());
    for (idx, title) in tabs.tab_titles.iter().enumerate() {
        let active = idx == tabs.active_tab;
        let tab_btn = world.spawn((
            Parent(tab_bar),
            UiElement {
                pivot: [0.0, 0.0],
                ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 28.0])
            },
            UiRadioOption::new(title, title).selected(active),
            UiStyleRef::new("UiRadioOption").with_class("tab-item"),
        ));
        let page = world.spawn((
            Parent(entity),
            UiElement {
                visible: active,
                pivot: [0.0, 0.0],
                ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 36.0], [320.0, 200.0])
            },
            UiPanel::default(),
            UiStyleRef::new("UiPanel").with_class("tab-content"),
        ));
        tab_buttons.push(tab_btn);
        content_panels.push(page);
    }

    let subtree = UiTabsSubtree {
        tab_bar,
        tab_buttons,
        content_panels,
    };
    let _ = world.insert_one(entity, subtree.clone());
    Some(subtree)
}

/// Switches `UiTabs` active tab index, toggling `.tab-item` selections and `.tab-content` visibility.
pub fn select_tab_index(
    world: &mut World,
    entity: Entity,
    tab_idx: usize,
    mut dirty: Option<&mut UiDirtyTracker>,
    events: &mut Vec<UiActionEvent>,
) -> bool {
    let changed = if let Ok(tabs) = world.get_mut::<UiTabs>(entity) {
        tabs.select_tab(tab_idx)
    } else {
        return false;
    };
    if !changed {
        return false;
    }
    if let Ok(sub) = world.get_cloned::<UiTabsSubtree>(entity) {
        for (idx, &btn) in sub.tab_buttons.iter().enumerate() {
            if let Ok(opt) = world.get_mut::<UiRadioOption>(btn) {
                opt.is_selected = idx == tab_idx;
            }
            if let Some(t) = dirty.as_deref_mut() {
                let _ = t.mark_dirty(world, btn, PAINT_ONLY, DirtyReason::StyleChanged);
            }
        }
        for (idx, &panel) in sub.content_panels.iter().enumerate() {
            set_visible(world, panel, idx == tab_idx, dirty.as_deref_mut());
        }
    }
    emit_value_changed(
        world,
        entity,
        BuiltinWidget::<UiTabs>::static_type_name(),
        "active_tab",
        events,
    );
    true
}

/// Spawns `UiTooltip` popup bubble (`UiPanel` + `UiText`) initially hidden.
pub fn spawn_tooltip_subtree(world: &mut World, entity: Entity) -> Option<UiTooltipSubtree> {
    let tip = world.get_cloned::<UiTooltip>(entity).ok()?;
    ensure_host_style(world, entity, "UiTooltip", "tooltip-root");

    let bubble_panel = world.spawn((
        Parent(entity),
        UiElement {
            visible: tip.is_visible,
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [8.0, 24.0], [tip.max_width, 32.0])
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("tooltip-popup"),
    ));
    let label_text = world.spawn((
        Parent(bubble_panel),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [6.0, 4.0], [tip.max_width - 12.0, 24.0])
        },
        UiText::new(tip.text, 12.0),
        UiStyleRef::new("UiText").with_class("tooltip-label"),
    ));

    let subtree = UiTooltipSubtree {
        bubble_panel,
        label_text,
        active_layer_id: None,
    };
    let _ = world.insert_one(entity, subtree.clone());
    Some(subtree)
}

/// Advances tooltip hover dwell time, pushing/removing a `UiLayerKind::Popup` layer on reveal/hide.
pub fn step_tooltip_hover(
    world: &mut World,
    entity: Entity,
    is_hovered: bool,
    dt_sec: f32,
    layers: &mut UiLayerStack,
    player: LocalPlayerId,
    dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let (changed, visible) = if let Ok(tip) = world.get_mut::<UiTooltip>(entity) {
        let ch = tip.step_hover(is_hovered, dt_sec);
        (ch, tip.is_visible)
    } else {
        return false;
    };
    if !changed {
        return false;
    }
    if let Ok(mut sub) = world.get_cloned::<UiTooltipSubtree>(entity) {
        if visible {
            if sub.active_layer_id.is_none() {
                sub.active_layer_id = Some(layers.push_layer(
                    UiLayerKind::Popup,
                    sub.bubble_panel,
                    Some(player),
                    50,
                    false,
                ));
            }
        } else if let Some(id) = sub.active_layer_id.take() {
            let _ = layers.pop_by_id(id);
        }
        set_visible(world, sub.bubble_panel, visible, dirty);
        let _ = world.insert_one(entity, sub);
    }
    true
}

/// Spawns `UiContextMenu` internal popup panel & itemized buttons (`.context-menu-item`).
pub fn spawn_context_menu_subtree(
    world: &mut World,
    entity: Entity,
) -> Option<UiContextMenuSubtree> {
    let menu = world.get_cloned::<UiContextMenu>(entity).ok()?;
    ensure_host_style(world, entity, "UiContextMenu", "context-menu-root");

    let popup_panel = world.spawn((
        Parent(entity),
        UiElement {
            visible: menu.is_open,
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(
                UiAnchor::TopLeft,
                menu.anchor_position,
                [180.0, (menu.items.len().max(1) as f32) * 28.0 + 8.0],
            )
        },
        UiPanel::default(),
        UiLayoutGroup {
            layout_type: UiLayoutType::Vertical,
            spacing: 2.0,
            padding: [4.0; 4],
        },
        UiStyleRef::new("UiPanel").with_class("context-menu-popup"),
    ));

    let item_buttons = menu
        .items
        .iter()
        .map(|item| {
            let mut btn = UiButton::new(&item.label);
            btn.is_enabled = item.is_enabled && !item.is_separator;
            let class_name = if item.is_separator {
                "context-menu-sep"
            } else {
                "context-menu-item"
            };
            world.spawn((
                Parent(popup_panel),
                UiElement {
                    pivot: [0.0, 0.0],
                    ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [172.0, 24.0])
                },
                btn,
                UiStyleRef::new("UiButton").with_class(class_name),
            ))
        })
        .collect();

    let subtree = UiContextMenuSubtree {
        popup_panel,
        item_buttons,
        active_layer_id: None,
    };
    let _ = world.insert_one(entity, subtree.clone());
    Some(subtree)
}

/// Opens a context menu at `pos` inside `UiLayerKind::Popup` (`dismiss_on_outside_click = true`).
pub fn open_context_menu(
    world: &mut World,
    entity: Entity,
    pos: [f32; 2],
    layers: &mut UiLayerStack,
    player: LocalPlayerId,
    dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let opened = if let Ok(menu) = world.get_mut::<UiContextMenu>(entity) {
        menu.open_at(pos)
    } else {
        return false;
    };
    let Ok(mut sub) = world.get_cloned::<UiContextMenuSubtree>(entity) else {
        return opened;
    };
    if sub.active_layer_id.is_none() {
        sub.active_layer_id =
            Some(layers.push_layer(UiLayerKind::Popup, sub.popup_panel, Some(player), 30, true));
    }
    if let Ok(elem) = world.get_mut::<UiElement>(sub.popup_panel) {
        elem.anchored_position = pos;
    }
    set_visible(world, sub.popup_panel, true, dirty);
    let _ = world.insert_one(entity, sub);
    true
}

/// Spawns `UiRadialMenu` internal ring & pie sector buttons (`.radial-sector`).
pub fn spawn_radial_menu_subtree(world: &mut World, entity: Entity) -> Option<UiRadialMenuSubtree> {
    let radial = world.get_cloned::<UiRadialMenu>(entity).ok()?;
    ensure_host_style(world, entity, "UiRadialMenu", "radial-menu-root");

    let ring_panel = world.spawn((
        Parent(entity),
        UiElement {
            visible: radial.is_open,
            pivot: [0.5, 0.5],
            ..UiElement::from_anchor(
                UiAnchor::Center,
                [0.0, 0.0],
                [radial.outer_radius * 2.0, radial.outer_radius * 2.0],
            )
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("radial-menu"),
    ));

    let sector_buttons = radial
        .items
        .iter()
        .map(|item| {
            let mut btn = UiButton::new(&item.label);
            btn.is_enabled = item.is_enabled;
            world.spawn((
                Parent(ring_panel),
                UiElement {
                    pivot: [0.5, 0.5],
                    ..UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [72.0, 28.0])
                },
                btn,
                UiStyleRef::new("UiButton").with_class("radial-sector"),
            ))
        })
        .collect();

    let subtree = UiRadialMenuSubtree {
        ring_panel,
        sector_buttons,
        active_layer_id: None,
    };
    let _ = world.insert_one(entity, subtree.clone());
    Some(subtree)
}

/// Opens a `UiRadialMenu` atop `UiLayerKind::Popup` with `dismiss_on_outside_click = true`.
pub fn open_radial_menu(
    world: &mut World,
    entity: Entity,
    layers: &mut UiLayerStack,
    player: LocalPlayerId,
    dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let Ok(enabled) = world.inspect::<UiRadialMenu, _>(entity, |r| r.is_enabled) else {
        return false;
    };
    if !enabled {
        return false;
    }
    if let Ok(r) = world.get_mut::<UiRadialMenu>(entity) {
        r.is_open = true;
    }
    if let Ok(mut sub) = world.get_cloned::<UiRadialMenuSubtree>(entity) {
        if sub.active_layer_id.is_none() {
            sub.active_layer_id =
                Some(layers.push_layer(UiLayerKind::Popup, sub.ring_panel, Some(player), 35, true));
        }
        set_visible(world, sub.ring_panel, true, dirty);
        let _ = world.insert_one(entity, sub);
    }
    true
}

/// Processes a pointer-down outside click via [`UiLayerStack::dismiss_outside_clicked_layers`] and
/// automatically closes matching `UiDropdown`, `UiContextMenu`, and `UiRadialMenu` subtrees.
pub fn dismiss_popups_on_outside_click(
    world: &mut World,
    layers: &mut UiLayerStack,
    player: LocalPlayerId,
    hit_entity: Option<Entity>,
    mut dirty: Option<&mut UiDirtyTracker>,
) -> usize {
    let dismissed = layers.dismiss_outside_clicked_layers(world, player, hit_entity);
    if dismissed.is_empty() {
        return 0;
    }
    let dismissed_roots: Vec<Entity> = dismissed.iter().map(|entry| entry.root_entity).collect();

    let dd_hosts: Vec<Entity> = world
        .query::<(Entity, &UiDropdownSubtree)>()
        .iter()
        .filter_map(|(host, sub)| dismissed_roots.contains(&sub.popup_panel).then_some(host))
        .collect();
    for host in dd_hosts {
        if let Ok(d) = world.get_mut::<UiDropdown>(host) {
            d.is_open = false;
        }
        if let Ok(mut sub) = world.get_cloned::<UiDropdownSubtree>(host) {
            sub.active_layer_id = None;
            set_visible(world, sub.popup_panel, false, dirty.as_deref_mut());
            let _ = world.insert_one(host, sub);
        }
    }

    let cm_hosts: Vec<Entity> = world
        .query::<(Entity, &UiContextMenuSubtree)>()
        .iter()
        .filter_map(|(host, sub)| dismissed_roots.contains(&sub.popup_panel).then_some(host))
        .collect();
    for host in cm_hosts {
        if let Ok(m) = world.get_mut::<UiContextMenu>(host) {
            m.is_open = false;
        }
        if let Ok(mut sub) = world.get_cloned::<UiContextMenuSubtree>(host) {
            sub.active_layer_id = None;
            set_visible(world, sub.popup_panel, false, dirty.as_deref_mut());
            let _ = world.insert_one(host, sub);
        }
    }

    let rm_hosts: Vec<Entity> = world
        .query::<(Entity, &UiRadialMenuSubtree)>()
        .iter()
        .filter_map(|(host, sub)| dismissed_roots.contains(&sub.ring_panel).then_some(host))
        .collect();
    for host in rm_hosts {
        if let Ok(r) = world.get_mut::<UiRadialMenu>(host) {
            r.is_open = false;
        }
        if let Ok(mut sub) = world.get_cloned::<UiRadialMenuSubtree>(host) {
            sub.active_layer_id = None;
            set_visible(world, sub.ring_panel, false, dirty.as_deref_mut());
            let _ = world.insert_one(host, sub);
        }
    }

    dismissed.len()
}

fn ensure_host_style(world: &mut World, entity: Entity, element_type: &str, class: &str) {
    if !world.has::<UiStyleRef>(entity) {
        let _ = world.insert_one(entity, UiStyleRef::new(element_type).with_class(class));
    }
}

fn set_visible(
    world: &mut World,
    entity: Entity,
    visible: bool,
    dirty: Option<&mut UiDirtyTracker>,
) {
    let changed = if let Ok(el) = world.get_mut::<UiElement>(entity) {
        if el.visible == visible {
            false
        } else {
            el.visible = visible;
            true
        }
    } else {
        false
    };
    if changed && let Some(tracker) = dirty {
        let _ = tracker.mark_dirty(
            world,
            entity,
            LAYOUT_AND_PAINT,
            DirtyReason::HierarchyChanged,
        );
    }
}

fn emit_value_changed(
    world: &World,
    entity: Entity,
    widget_type: &str,
    property: &str,
    events: &mut Vec<UiActionEvent>,
) {
    let guid = world.get_copied::<EntityGuid>(entity).ok();
    events.push(UiActionEvent::new(
        guid,
        UiActionTrigger::ValueChanged {
            widget_type: widget_type.to_string(),
            property: property.to_string(),
        },
    ));
}
