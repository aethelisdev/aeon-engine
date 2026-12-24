// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! First-class `AccessKit` (`0.25.2`) accessibility tree projection and action routing bridge
//! translating [`UiWidget::semantics`](ae_ui_core::UiWidget::semantics) and solved UI layout
//! bounds into incremental [`accesskit::TreeUpdate`] payloads (`U4.3`).

use std::collections::{BTreeMap, BTreeSet};

use accesskit::{
    Action, ActionRequest, Live, Node, NodeId, Rect, Role, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    UiButton, UiCheckbox, UiElement, UiPanel, UiProgressBar, UiSlider, UiText, UiTextInput,
};
use ae_ui_core::{
    SolvedCanvasLayout, UiAccessibilitySettings, UiLiveRegionPoliteness, UiSemanticChecked,
    UiSemanticRole, UiSemantics, UiWidgetContext, UiWidgetRegistry,
};

/// Reserved `AccessKit` node identifier representing the root UI canvas window/area.
pub const ROOT_NODE_ID: NodeId = NodeId(u64::MAX);

/// Deterministic conversion mapping an ECS [`Entity`] to its `AccessKit` [`NodeId`].
#[inline]
#[must_use]
pub const fn entity_to_node_id(entity: Entity) -> NodeId {
    NodeId(entity.to_bits().get())
}

/// Maps an engine [`UiSemanticRole`] onto the corresponding `AccessKit` [`Role`].
#[must_use]
pub const fn map_semantic_role(role: UiSemanticRole) -> Role {
    match role {
        UiSemanticRole::Unknown => Role::Unknown,
        UiSemanticRole::Container => Role::GenericContainer,
        UiSemanticRole::Group => Role::Group,
        UiSemanticRole::Region => Role::Region,
        UiSemanticRole::Label => Role::Label,
        UiSemanticRole::Image => Role::Image,
        UiSemanticRole::Button => Role::Button,
        UiSemanticRole::CheckBox => Role::CheckBox,
        UiSemanticRole::RadioButton => Role::RadioButton,
        UiSemanticRole::ToggleSwitch => Role::Switch,
        UiSemanticRole::Slider => Role::Slider,
        UiSemanticRole::SpinBox => Role::SpinButton,
        UiSemanticRole::ProgressBar => Role::ProgressIndicator,
        UiSemanticRole::TextInput => Role::TextInput,
        UiSemanticRole::ComboBox => Role::ComboBox,
        UiSemanticRole::TabList => Role::TabList,
        UiSemanticRole::Tab => Role::Tab,
        UiSemanticRole::Menu => Role::Menu,
        UiSemanticRole::MenuItem => Role::MenuItem,
        UiSemanticRole::Tooltip => Role::Tooltip,
        UiSemanticRole::Dialog => Role::Dialog,
        UiSemanticRole::ScrollView => Role::ScrollView,
        UiSemanticRole::List => Role::List,
        UiSemanticRole::ListItem => Role::ListItem,
        UiSemanticRole::Tree => Role::Tree,
        UiSemanticRole::TreeItem => Role::TreeItem,
        UiSemanticRole::Table => Role::Table,
        UiSemanticRole::Cell => Role::GridCell,
        UiSemanticRole::Link => Role::Link,
        UiSemanticRole::Heading => Role::Heading,
        UiSemanticRole::ColorPicker => Role::ColorWell,
        UiSemanticRole::Keybind => Role::Button,
    }
}

/// Maps a tri-state [`UiSemanticChecked`] value onto [`accesskit::Toggled`].
#[inline]
#[must_use]
pub const fn map_checked_state(checked: UiSemanticChecked) -> Toggled {
    match checked {
        UiSemanticChecked::False => Toggled::False,
        UiSemanticChecked::True => Toggled::True,
        UiSemanticChecked::Mixed => Toggled::Mixed,
    }
}

/// Maps an engine [`UiLiveRegionPoliteness`] level onto [`accesskit::Live`].
#[inline]
#[must_use]
pub const fn map_live_politeness(politeness: UiLiveRegionPoliteness) -> Live {
    match politeness {
        UiLiveRegionPoliteness::Off => Live::Off,
        UiLiveRegionPoliteness::Polite => Live::Polite,
        UiLiveRegionPoliteness::Assertive => Live::Assertive,
    }
}

/// High-level accessibility action decoded from an incoming [`accesskit::ActionRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiA11yActionEvent {
    /// Activate/press target control (button, checkbox, link, menu item).
    Click {
        /// Raw ECS entity bits decoded from `request.target_node`.
        entity_bits: u64,
    },
    /// Transfer keyboard/gamepad focus to target control.
    Focus {
        /// Raw ECS entity bits decoded from `request.target_node`.
        entity_bits: u64,
    },
    /// Replace editable text value on a text input control.
    SetValue {
        /// Raw ECS entity bits decoded from `request.target_node`.
        entity_bits: u64,
        /// Replacement string value supplied by assistive technology.
        value: String,
    },
    /// Increment a numeric control (`Slider`, `SpinBox`).
    Increment {
        /// Raw ECS entity bits decoded from `request.target_node`.
        entity_bits: u64,
    },
    /// Decrement a numeric control (`Slider`, `SpinBox`).
    Decrement {
        /// Raw ECS entity bits decoded from `request.target_node`.
        entity_bits: u64,
    },
    /// Expand a collapsible control (`ComboBox`, `TreeItem`).
    Expand {
        /// Raw ECS entity bits decoded from `request.target_node`.
        entity_bits: u64,
    },
    /// Collapse an expandable control (`ComboBox`, `TreeItem`).
    Collapse {
        /// Raw ECS entity bits decoded from `request.target_node`.
        entity_bits: u64,
    },
}

/// Read-only inputs supplied to [`UiAccessKitBridge::build_tree_update`].
pub struct AccessKitSyncSpec<'a> {
    /// ECS world storing UI components and widget states.
    pub world: &'a World,
    /// Solved layout snapshot containing bounds, hierarchy, and visibility.
    pub layout: &'a SolvedCanvasLayout,
    /// Widget reflection registry projecting [`UiWidget::semantics`](ae_ui_core::UiWidget::semantics).
    pub registry: &'a UiWidgetRegistry,
    /// Currently focused entity for the active local player (validated against live nodes).
    pub focused_entity: Option<Entity>,
    /// Active accessibility settings (`screen_reader_enabled`, `text_scale`, etc.).
    pub settings: &'a UiAccessibilitySettings,
    /// Accessible window/canvas title placed on [`ROOT_NODE_ID`].
    pub root_label: &'a str,
    /// Root canvas logical bounds `[min_x, min_y, max_x, max_y]`.
    pub root_bounds: [f64; 4],
    /// Optional per-entity Live Region politeness overrides projected via [`map_live_politeness`].
    pub live_regions: Option<&'a BTreeMap<Entity, UiLiveRegionPoliteness>>,
}

/// Read-only inputs supplied to [`UiAccessKitBridge::build_multi_canvas_tree_update`].
pub struct MultiCanvasAccessKitSpec<'a> {
    /// ECS world storing UI components and widget states.
    pub world: &'a World,
    /// Active solved canvas layouts merged under [`ROOT_NODE_ID`].
    pub layouts: &'a [&'a SolvedCanvasLayout],
    /// Widget reflection registry projecting [`UiWidget::semantics`](ae_ui_core::UiWidget::semantics).
    pub registry: &'a UiWidgetRegistry,
    /// Currently focused entity for the active local player.
    pub focused_entity: Option<Entity>,
    /// Active accessibility settings.
    pub settings: &'a UiAccessibilitySettings,
    /// Accessible window/canvas title placed on [`ROOT_NODE_ID`].
    pub root_label: &'a str,
    /// Root canvas logical bounds `[min_x, min_y, max_x, max_y]`.
    pub root_bounds: [f64; 4],
    /// Optional per-entity Live Region politeness overrides.
    pub live_regions: Option<&'a BTreeMap<Entity, UiLiveRegionPoliteness>>,
}

/// Stateful incremental `AccessKit` tree synchronizer retaining the previous snapshot for diffs.
#[derive(Debug, Default)]
pub struct UiAccessKitBridge {
    previous_nodes: BTreeMap<NodeId, Node>,
    tree_initialized: bool,
    last_focus: Option<NodeId>,
}

impl UiAccessKitBridge {
    /// Creates an uninitialized bridge ready to emit a full initial [`TreeUpdate`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            previous_nodes: BTreeMap::new(),
            tree_initialized: false,
            last_focus: None,
        }
    }

    /// Resets cached snapshot state so the next update emits a complete initial tree.
    pub fn reset(&mut self) {
        self.previous_nodes.clear();
        self.tree_initialized = false;
        self.last_focus = None;
    }

    /// Builds an initial or incremental [`accesskit::TreeUpdate`] merging all active canvases
    /// in `spec.layouts` under [`ROOT_NODE_ID`].
    #[must_use]
    pub fn build_multi_canvas_tree_update(
        &mut self,
        spec: MultiCanvasAccessKitSpec<'_>,
    ) -> TreeUpdate {
        let mut live_nodes: BTreeMap<NodeId, Node> = BTreeMap::new();
        let mut children_map: BTreeMap<Option<Entity>, Vec<Entity>> = BTreeMap::new();
        let mut visible_entities: BTreeSet<Entity> = BTreeSet::new();
        for layout in spec.layouts {
            for &entity in layout.ordered_entities() {
                if layout.get(entity).is_some_and(|s| s.visible) {
                    visible_entities.insert(entity);
                }
            }
        }
        for layout in spec.layouts {
            for &entity in layout.ordered_entities() {
                if !visible_entities.contains(&entity) {
                    continue;
                }
                let Some(solved) = layout.get(entity) else {
                    continue;
                };
                let parent_key = solved.parent.filter(|p| visible_entities.contains(p));
                children_map.entry(parent_key).or_default().push(entity);
            }
        }
        for layout in spec.layouts {
            for &entity in layout.ordered_entities() {
                if !visible_entities.contains(&entity) {
                    continue;
                }
                let Some(solved) = layout.get(entity) else {
                    continue;
                };
                let ctx = UiWidgetContext::new(entity, spec.world)
                    .with_visible(solved.visible)
                    .with_interactable(solved.resolved_alpha > 0.0);
                let semantics = resolve_entity_semantics(spec.world, entity, &ctx, spec.registry);
                let mut node = node_from_semantics(&semantics, solved.rect);
                if let Some(politeness) =
                    spec.live_regions.and_then(|map| map.get(&entity)).copied()
                {
                    node.set_live(map_live_politeness(politeness));
                }
                if let Some(child_entities) = children_map.get(&Some(entity)) {
                    let ids: Vec<NodeId> = child_entities
                        .iter()
                        .copied()
                        .map(entity_to_node_id)
                        .collect();
                    node.set_children(ids);
                }
                live_nodes.insert(entity_to_node_id(entity), node);
            }
        }
        let mut root_node = Node::new(Role::Window);
        root_node.set_label(spec.root_label);
        root_node.set_bounds(Rect::new(
            spec.root_bounds[0],
            spec.root_bounds[1],
            spec.root_bounds[2],
            spec.root_bounds[3],
        ));
        if let Some(roots) = children_map.get(&None) {
            root_node.set_children(
                roots
                    .iter()
                    .copied()
                    .map(entity_to_node_id)
                    .collect::<Vec<_>>(),
            );
        }
        live_nodes.insert(ROOT_NODE_ID, root_node);
        let focus = spec
            .focused_entity
            .map(entity_to_node_id)
            .filter(|id| live_nodes.contains_key(id))
            .unwrap_or(ROOT_NODE_ID);
        let mut delta_nodes: Vec<(NodeId, Node)> = Vec::new();
        for (&id, node) in &live_nodes {
            if !self.tree_initialized || self.previous_nodes.get(&id) != Some(node) {
                delta_nodes.push((id, node.clone()));
            }
        }
        let tree = (!self.tree_initialized).then(|| {
            let mut info = TreeInfo::new(ROOT_NODE_ID);
            info.toolkit_name = Some("AeonEngine".to_owned());
            info.toolkit_version = Some(env!("CARGO_PKG_VERSION").to_owned());
            info
        });
        let _ = spec.settings;
        self.previous_nodes = live_nodes;
        self.tree_initialized = true;
        self.last_focus = Some(focus);
        TreeUpdate {
            nodes: delta_nodes,
            tree,
            tree_id: TreeId::ROOT,
            focus,
        }
    }

    /// Builds an initial or incremental [`accesskit::TreeUpdate`] reflecting the live UI tree,
    /// widget semantics, bounds, and validated focus target.
    #[must_use]
    pub fn build_tree_update(&mut self, spec: AccessKitSyncSpec<'_>) -> TreeUpdate {
        self.build_multi_canvas_tree_update(MultiCanvasAccessKitSpec {
            world: spec.world,
            layouts: &[spec.layout],
            registry: spec.registry,
            focused_entity: spec.focused_entity,
            settings: spec.settings,
            root_label: spec.root_label,
            root_bounds: spec.root_bounds,
            live_regions: spec.live_regions,
        })
    }

    /// Translates an incoming OS [`accesskit::ActionRequest`] into an engine [`UiA11yActionEvent`].
    ///
    /// Returns `None` for requests targeting [`ROOT_NODE_ID`] or unsupported actions.
    #[must_use]
    pub fn translate_action_request(&self, request: &ActionRequest) -> Option<UiA11yActionEvent> {
        let target = request.target_node;
        if target == ROOT_NODE_ID || !self.previous_nodes.contains_key(&target) {
            return None;
        }
        let entity_bits = target.0;
        match request.action {
            Action::Click => Some(UiA11yActionEvent::Click { entity_bits }),
            Action::Focus => Some(UiA11yActionEvent::Focus { entity_bits }),
            Action::Increment => Some(UiA11yActionEvent::Increment { entity_bits }),
            Action::Decrement => Some(UiA11yActionEvent::Decrement { entity_bits }),
            Action::Expand => Some(UiA11yActionEvent::Expand { entity_bits }),
            Action::Collapse => Some(UiA11yActionEvent::Collapse { entity_bits }),
            Action::SetValue => match &request.data {
                Some(accesskit::ActionData::Value(val)) => Some(UiA11yActionEvent::SetValue {
                    entity_bits,
                    value: val.to_string(),
                }),
                _ => None,
            },
            _ => None,
        }
    }

    /// Returns the most recently synchronized focus [`NodeId`], if initialized.
    #[must_use]
    pub const fn last_focus(&self) -> Option<NodeId> {
        self.last_focus
    }
}

fn node_from_semantics(sem: &UiSemantics, rect: ae_plugin_api::UiRect) -> Node {
    let mut node = Node::new(map_semantic_role(sem.role));
    node.set_bounds(Rect::new(
        f64::from(rect.min_x),
        f64::from(rect.min_y),
        f64::from(rect.max_x),
        f64::from(rect.max_y),
    ));
    if !sem.label.is_empty() {
        node.set_label(sem.label.as_str());
    }
    if let Some(val) = &sem.value {
        node.set_value(val.as_str());
    }
    if let Some(checked) = sem.checked {
        node.set_toggled(map_checked_state(checked));
    }
    if let Some(expanded) = sem.expanded {
        node.set_expanded(expanded);
        node.add_action(if expanded {
            Action::Collapse
        } else {
            Action::Expand
        });
    }
    if sem.disabled {
        node.set_disabled();
    } else {
        attach_default_actions(&mut node, sem.role);
    }
    if let Some(level) = sem
        .heading_level
        .and_then(|raw| ae_ui_core::UiHeadingLevel::from_u8(raw.clamp(1, 6)))
    {
        node.set_level(usize::from(level.level()));
    }
    if let Some([min, max, current]) = sem.value_range {
        node.set_min_numeric_value(f64::from(min));
        node.set_max_numeric_value(f64::from(max));
        node.set_numeric_value(f64::from(current));
    }
    node
}

fn attach_default_actions(node: &mut Node, role: UiSemanticRole) {
    match role {
        UiSemanticRole::Button
        | UiSemanticRole::CheckBox
        | UiSemanticRole::RadioButton
        | UiSemanticRole::ToggleSwitch
        | UiSemanticRole::MenuItem
        | UiSemanticRole::Tab
        | UiSemanticRole::Link
        | UiSemanticRole::Keybind => {
            node.add_action(Action::Focus);
            node.add_action(Action::Click);
        }
        UiSemanticRole::Slider | UiSemanticRole::SpinBox => {
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        UiSemanticRole::TextInput => {
            node.add_action(Action::Focus);
            node.add_action(Action::SetValue);
        }
        UiSemanticRole::ComboBox | UiSemanticRole::TreeItem => {
            node.add_action(Action::Focus);
            node.add_action(Action::Click);
        }
        _ => {}
    }
}

pub(crate) fn resolve_entity_semantics(
    world: &World,
    entity: Entity,
    ctx: &UiWidgetContext<'_>,
    registry: &UiWidgetRegistry,
) -> UiSemantics {
    if let Some(sem) = registry
        .registered_types()
        .into_iter()
        .find_map(|widget_type| registry.semantics(world, ctx, widget_type).ok())
    {
        return sem;
    }
    if let Ok(btn) = world.get_cloned::<UiButton>(entity) {
        return UiSemantics::new(UiSemanticRole::Button)
            .with_label(btn.text)
            .with_disabled(!btn.is_enabled || !ctx.interactable);
    }
    if let Ok(cb) = world.get_cloned::<UiCheckbox>(entity) {
        return UiSemantics::new(UiSemanticRole::CheckBox)
            .with_label(cb.label)
            .with_checked(cb.is_checked)
            .with_disabled(!cb.is_enabled || !ctx.interactable);
    }
    if let Ok(sl) = world.get_copied::<UiSlider>(entity) {
        return UiSemantics::new(UiSemanticRole::Slider)
            .with_value_range(sl.min, sl.max, sl.value)
            .with_disabled(!sl.is_enabled || !ctx.interactable);
    }
    if let Ok(ti) = world.get_cloned::<UiTextInput>(entity) {
        return UiSemantics::new(UiSemanticRole::TextInput)
            .with_value(ti.text)
            .with_label(ti.placeholder)
            .with_disabled(!ti.is_enabled || !ctx.interactable);
    }
    if let Ok(pb) = world.get_copied::<UiProgressBar>(entity) {
        return UiSemantics::new(UiSemanticRole::ProgressBar)
            .with_value_range(pb.min, pb.max, pb.value);
    }
    if let Ok(txt) = world.get_cloned::<UiText>(entity) {
        return UiSemantics::new(UiSemanticRole::Label).with_label(txt.text);
    }
    if world.get_copied::<UiPanel>(entity).is_ok() {
        return UiSemantics::new(UiSemanticRole::Container);
    }
    if world.get_copied::<UiElement>(entity).is_ok() {
        return UiSemantics::new(UiSemanticRole::Container);
    }
    UiSemantics::new(UiSemanticRole::Unknown)
}
