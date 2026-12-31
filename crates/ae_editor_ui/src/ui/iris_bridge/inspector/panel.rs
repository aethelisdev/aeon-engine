// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Scene Inspector panel layout assembly and empty-selection renderer.

use super::add_menu;
use super::appearance;
pub use super::card_registry::{render_registry_cards, render_registry_cards_for_mode};
use super::color_picker_popup;
use super::footer;
use super::header;
use super::state::InspectorPanelState;
use super::transform;
use super::ui_transform;
use crate::ui::panel_registry::EditorPanelContext;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::iris_bridge::empty_state::{EmptyStateCardSpec, render_empty_state_card};
use crate::ui::iris_bridge::icons::ICON_GEAR;

/// Semantic tag for the Inspector root scroll panel container.
pub const TAG_INSPECTOR_PANEL_ROOT: u64 = 0xDAFF_0000;

/// Semantic tag for the Inspector scrollable cards container viewport.
pub const TAG_INSPECTOR_CARDS_CONTAINER: u64 = 0xDAFF_0001;

impl InspectorPanelState {
    /// Entrypoint invoked directly by [`irisui::workbench::ScopedPanelRegistry`].
    pub(crate) fn draw_panel(&mut self, scope: &mut UiScope<'_>, ctx: &mut EditorPanelContext<'_>) {
        self.last_entity_fingerprint = Self::capture_fingerprint(
            ctx.data.world,
            ctx.data.editor_state.primary_selected(),
            ctx.data.editor_state.component_registry,
        );
        match ctx.data.scripting.inspected_script_data {
            Some(doc) => {
                super::script_data_editor::render_script_data_inspector(
                    scope,
                    self,
                    doc,
                    ctx.data.world,
                    ctx.data.editor_state.primary_selected().is_some(),
                    ctx.action_bus,
                );
            }
            None => {
                build_inspector_panel_with_context(
                    scope,
                    ctx.data.world,
                    ctx.data.editor_state.primary_selected(),
                    &mut self.inspected_entity_name,
                    Some(&mut InspectorScriptCtx {
                        is_editing: ctx.data.is_editing,
                        is_play_paused: ctx.data.scripting.status.is_play_paused,
                        is_2d_mode: ctx.data.is_2d_mode,
                        snapshots: ctx.data.scripting.entity_scripts,
                        ui_widget_registry: self.ui_widget_registry.as_deref(),
                        line_editor: Some(&mut self.line_editor),
                    }),
                    ctx.data.physics_2d.settings,
                    ctx.action_bus,
                );
            }
        }
    }
}

#[inline]
fn entity_display_name(world: &ae_ecs::World, entity: ae_ecs::Entity) -> String {
    world
        .inspect::<ae_plugin_api::Name, _>(entity, |n| n.0.clone())
        .unwrap_or_else(|_| format!("Entity ({:?})", entity))
}

struct InspectorScriptCtx<'a> {
    is_editing: bool,
    is_play_paused: bool,
    is_2d_mode: bool,
    snapshots: &'a [ae_scripting::EntityScriptAttachmentSnapshot],
    ui_widget_registry: Option<&'a ae_ui::core::reflection::UiWidgetRegistry>,
    line_editor: Option<&'a mut crate::ui::line_renderer_types::LineRendererEditorState>,
}

/// Builds the complete Scene Inspector layout and emits all [`EngineUiAction`] commands onto `action_bus`.
pub fn build_inspector_panel(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected_entity: Option<ae_ecs::Entity>,
    inspected_name: &mut String,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    build_inspector_panel_with_context(
        scope,
        world,
        selected_entity,
        inspected_name,
        None,
        None,
        action_bus,
    );
}

fn build_inspector_panel_with_context(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected_entity: Option<ae_ecs::Entity>,
    inspected_name: &mut String,
    script_ctx: Option<&mut InspectorScriptCtx<'_>>,
    physics_2d_settings: Option<&ae_plugin_api::Physics2DSettings>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    match selected_entity.filter(|e| world.contains(*e)) {
        Some(entity) => render_inspected_entity(
            scope,
            world,
            entity,
            inspected_name,
            script_ctx,
            physics_2d_settings,
            action_bus,
        ),
        None => render_empty_selection_view(scope),
    }
}

use super::component_edit::emit_action_opt;

fn emit_add_menu_result(
    bus: &mut ActionBus<EngineUiAction>,
    (_, action): (Option<Rect>, Option<EngineUiAction>),
) {
    emit_action_opt(bus, action);
}

/// Renders the full inspected entity view combining header, scrollable cards, and footer controls.
fn render_inspected_entity(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    inspected_name: &mut String,
    mut script_ctx: Option<&mut InspectorScriptCtx<'_>>,
    physics_2d_settings: Option<&ae_plugin_api::Physics2DSettings>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    emit_action_opt(
        action_bus,
        header::build_entity_header_modify_action(
            scope,
            entity,
            &entity_display_name(world, entity),
            inspected_name,
            0.0,
        ),
    );
    scope.scroll_area(
        "InspectorCardsContainer",
        TAG_INSPECTOR_CARDS_CONTAINER,
        None,
        |cards_scope| {
            cards_scope.container_named(
                "InspectorSectionsRoot",
                Style::new()
                    .flex_col()
                    .align_items(AlignItems::Stretch)
                    .gap(0.0),
                |list| {
                    render_inspector_cards(
                        list,
                        entity,
                        world,
                        script_ctx.as_deref_mut(),
                        physics_2d_settings,
                        action_bus,
                    );
                },
            );
        },
    );
    emit_action_opt(
        action_bus,
        footer::build_inspector_footer(scope, world, Some(entity)),
    );
    emit_add_menu_result(
        action_bus,
        add_menu::draw_add_component_menu_for_mode(
            scope,
            world,
            Some(entity),
            script_ctx.as_deref().is_some_and(|c| c.is_2d_mode),
        ),
    );
    color_picker_popup::build_color_picker_popup(scope, world, Some(entity), action_bus);
}

/// Renders all registered and primary component inspection cards in a declarative flex column.
fn render_inspector_cards(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    world: &ae_ecs::World,
    mut script_ctx: Option<&mut InspectorScriptCtx<'_>>,
    physics_2d_settings: Option<&ae_plugin_api::Physics2DSettings>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_primary_cards_for_mode(
        scope,
        world,
        entity,
        script_ctx.as_deref().is_some_and(|c| c.is_2d_mode),
        action_bus,
    );
    render_script_stack_slot(scope, world, entity, script_ctx.as_deref(), action_bus);
    scope.with_id("Collider2D", |card_scope| {
        super::components::draw_collider_2d_card_with_settings(
            card_scope,
            world,
            entity,
            physics_2d_settings,
            action_bus,
        );
    });
    emit_action_opt(
        action_bus,
        header::component_delete_action(scope, entity, "Collider2D"),
    );
    scope.with_id("LineRenderer", |card_scope| {
        match script_ctx
            .as_deref_mut()
            .and_then(|c| c.line_editor.as_deref_mut())
        {
            Some(line_state) => super::components::draw_line_renderer_card_with_state(
                card_scope, world, entity, line_state, action_bus,
            ),
            None => {
                super::components::draw_line_renderer_card(card_scope, world, entity, action_bus)
            }
        }
    });
    emit_action_opt(
        action_bus,
        header::component_delete_action(scope, entity, "LineRenderer"),
    );
    super::card_registry::render_registry_cards_for_mode_and_edit(
        scope,
        world,
        entity,
        script_ctx.as_deref().is_some_and(|c| c.is_2d_mode),
        script_ctx.as_deref().is_none_or(|c| c.is_editing),
        action_bus,
    );
    scope.when_some(
        script_ctx.and_then(|c| c.ui_widget_registry),
        |cards_scope, reg| {
            super::components::draw_reflected_ui_widget_cards(
                cards_scope,
                world,
                entity,
                reg,
                action_bus,
            );
        },
    );
    emit_action_opt(
        action_bus,
        super::components::hierarchy::draw_parent_card_if_present(scope, world, entity),
    );
}

fn render_script_stack_slot(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    script_ctx: Option<&InspectorScriptCtx<'_>>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.with_id("ScriptStack", |stack_scope| {
        super::components::draw_script_stack_card(
            stack_scope,
            &mut super::components::ScriptStackUiContext {
                world,
                entity,
                is_editing: script_ctx.is_none_or(|c| c.is_editing),
                is_play_paused: script_ctx.is_some_and(|c| c.is_play_paused),
                snapshots: script_ctx.map_or(&[], |c| c.snapshots),
                action_bus: Some(action_bus),
            },
        );
    });
    emit_action_opt(
        action_bus,
        header::component_delete_action(scope, entity, "ScriptStack"),
    );
}

/// Renders the primary transform or UI layout card followed by `SpriteRenderer` (in 2D mode)
/// or the `Appearance` fallback card (in 3D mode).
pub fn render_primary_cards_for_mode(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if world.has::<ae_plugin_api::UiElement>(entity) {
        ui_transform::build_ui_transform_card(scope, world, entity, action_bus);
        emit_action_opt(
            action_bus,
            header::component_delete_action(scope, entity, ui_transform::UI_ELEMENT_COMPONENT_NAME),
        );
    } else {
        transform::build_transform_card_for_mode(scope, world, entity, is_2d_mode, action_bus);
        if is_2d_mode {
            render_primary_sprite_card(scope, world, entity, action_bus);
        } else {
            emit_action_opt(
                action_bus,
                appearance::build_appearance_card(scope, world, entity),
            );
        }
    }
}

fn render_primary_sprite_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.with_id("SpriteRenderer", |card_scope| {
        super::components::draw_sprite_renderer_card(card_scope, world, entity, action_bus);
    });
    emit_action_opt(
        action_bus,
        header::component_delete_action(scope, entity, "SpriteRenderer"),
    );
}

/// Renders the primary transform or UI layout card followed by the appearance card.
pub fn render_primary_cards(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_primary_cards_for_mode(scope, world, entity, false, action_bus);
}

fn render_empty_selection_card(center: &mut UiScope<'_>) {
    render_empty_state_card(
        center,
        &EmptyStateCardSpec {
            icon_uv: ICON_GEAR,
            icon_tint: Color::rgba(0.0, 0.85, 1.0, 0.65),
            title: "No Entity Selected",
            desc_line_1: "Select an entity in the hierarchy or viewport",
            desc_line_2: "to inspect and edit components.",
        },
    );
}

/// Renders the empty state placeholder when no entity is selected in the editor,
/// styled identically to the Material & Surface Studio empty card via declarative [`UiScope`].
fn render_empty_selection_view(scope: &mut UiScope<'_>) {
    scope.container_named(
        "InspectorEmptyCenter",
        Style::new()
            .flex_col()
            .flex_grow(1.0)
            .align_items(AlignItems::Stretch)
            .justify_content(JustifyContent::Center)
            .padding_insets(Insets::new(12.0, 12.0, 12.0, 12.0)),
        render_empty_selection_card,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inspector_empty_selection_view_renders_material_style_card() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let panel_rect = Rect::new(0.0, 0.0, 320.0, 600.0);

        let mut scope = UiScope::new(&mut tree, root);
        render_empty_selection_view(&mut scope);
        scope.finish_layout(panel_rect);

        // Verify EmptySelectionCard, EmptySelectionIcon, and EmptySelectionTitle exist in tree
        let card_rect = tree
            .node_named("EmptySelectionCard")
            .expect("EmptySelectionCard node must be created")
            .computed_rect;
        assert!(
            card_rect.y > 150.0 && card_rect.y + card_rect.height < 450.0,
            "EmptySelectionCard must be vertically centered in 600px panel, got {card_rect:?}"
        );
        assert_eq!(
            tree.node_named("EmptySelectionCard")
                .expect("EmptySelectionCard node must be created")
                .style
                .background_color,
            tree.theme().card_bg
        );
        assert_eq!(
            tree.node_named("EmptySelectionCard")
                .expect("EmptySelectionCard node must be created")
                .style
                .corner_radii
                .top_left,
            8.0
        );
        assert_eq!(
            tree.node_named("EmptySelectionIcon")
                .expect("EmptySelectionIcon node must be created")
                .texture_uv,
            Some(ICON_GEAR)
        );
        assert_eq!(
            tree.node_named("EmptySelectionIcon")
                .expect("EmptySelectionIcon node must be created")
                .texture_tint,
            Some(Color::rgba(0.0, 0.85, 1.0, 0.65))
        );
        assert_eq!(
            tree.node_named("EmptySelectionTitle")
                .expect("EmptySelectionTitle node must be created")
                .text
                .as_deref(),
            Some("No Entity Selected")
        );
    }

    #[test]
    fn test_render_registry_cards_pure_pipeline_renders_and_detects_delete_action() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((
            ae_plugin_api::RigidBody::default(),
            ae_light::Light::default(),
        ));
        let mut bus = ActionBus::new();

        {
            let mut scope = UiScope::new(&mut tree, root);
            render_registry_cards(&mut scope, &world, entity, &mut bus);
            assert!(
                bus.drain().next().is_none(),
                "No delete action should be emitted initially"
            );
        }

        assert!(
            tree.find_node_by_name("RigidBodyCard").is_some(),
            "RigidBodyCard must be rendered by pure pipeline"
        );
        assert!(
            tree.find_node_by_name("LightCard").is_some(),
            "LightCard must be rendered by pure pipeline"
        );

        // Open RigidBody section options menu and click Remove Component
        let rb_menu = crate::ui::iris_bridge::inspector::section::section_menu_tag("RigidBody");
        assert!(
            tree.iter().any(|(_, n)| n.tag == rb_menu),
            "RigidBodyCard must register options menu button"
        );
        tree.set_popup_tag_active(rb_menu, true);
        let delete_tag = UiScope::action_tag("RigidBody");
        tree.event_state.frame_clicked_tag = Some(delete_tag);

        {
            let mut scope = UiScope::new(&mut tree, root);
            render_registry_cards(&mut scope, &world, entity, &mut bus);
            let emitted: Vec<_> = bus.drain().collect();
            assert!(
                matches!(
                    emitted.as_slice(),
                    [EngineUiAction::RemoveComponent(ent, "RigidBody")] if *ent == entity
                ),
                "Delete action must emit EngineUiAction::RemoveComponent for clicked card"
            );
        }
    }

    #[test]
    fn test_2d_inspector_places_sprite_renderer_immediately_below_transform_without_duplication() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((
            ae_plugin_api::Position::default(),
            ae_plugin_api::Rotation::identity(),
            ae_plugin_api::Scale::one(),
            ae_plugin_api::SpriteRenderer::default(),
            ae_plugin_api::Collider2D::default(),
            ae_plugin_api::RigidBody2D::default(),
        ));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let mut bus = ActionBus::new();

        let mut script_ctx = InspectorScriptCtx {
            is_editing: true,
            is_play_paused: false,
            is_2d_mode: true,
            snapshots: &[],
            ui_widget_registry: None,
            line_editor: None,
        };
        {
            let mut scope = UiScope::new(&mut tree, root);
            render_inspector_cards(
                &mut scope,
                entity,
                &world,
                Some(&mut script_ctx),
                None,
                &mut bus,
            );
        }

        let ordered_names: Vec<String> = tree
            .iter()
            .filter_map(|(_, node)| node.name.clone())
            .filter(|name| {
                matches!(
                    name.as_str(),
                    "TransformCard" | "SpriteRendererCard" | "Collider2DCard" | "RigidBody2DCard"
                )
            })
            .collect();

        assert_eq!(
            ordered_names,
            vec![
                "TransformCard",
                "SpriteRendererCard",
                "Collider2DCard",
                "RigidBody2DCard"
            ],
            "2D inspector must place SpriteRendererCard directly under TransformCard without duplicates"
        );
    }

    #[test]
    fn test_2d_inspector_sprite_renderer_delete_and_absent_entity_negative_guard() {
        let mut world = ae_ecs::World::new();
        let plain_2d = world.spawn((
            ae_plugin_api::Position::default(),
            ae_plugin_api::Rotation::identity(),
            ae_plugin_api::Scale::one(),
        ));
        let sprite_ent = world.spawn((
            ae_plugin_api::Position::default(),
            ae_plugin_api::Rotation::identity(),
            ae_plugin_api::Scale::one(),
            ae_plugin_api::SpriteRenderer::default(),
        ));
        let mut script_ctx = InspectorScriptCtx {
            is_editing: true,
            is_play_paused: false,
            is_2d_mode: true,
            snapshots: &[],
            ui_widget_registry: None,
            line_editor: None,
        };

        // Negative case: entity without SpriteRenderer yields no SpriteRendererCard.
        let mut tree_empty = UiTree::new();
        let root_empty = tree_empty.create_root().expect("Root must be created");
        let mut bus_empty = ActionBus::new();
        {
            let mut scope = UiScope::new(&mut tree_empty, root_empty);
            render_inspector_cards(
                &mut scope,
                plain_2d,
                &world,
                Some(&mut script_ctx),
                None,
                &mut bus_empty,
            );
        }
        assert!(tree_empty.find_node_by_name("SpriteRendererCard").is_none());
        assert!(bus_empty.drain().next().is_none());

        // Positive delete case: primary-slot SpriteRenderer delete button emits RemoveComponent.
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let mut bus = ActionBus::new();
        tree.event_state.frame_clicked_tag = Some(UiScope::action_tag("SpriteRenderer"));
        {
            let mut scope = UiScope::new(&mut tree, root);
            render_inspector_cards(
                &mut scope,
                sprite_ent,
                &world,
                Some(&mut script_ctx),
                None,
                &mut bus,
            );
        }
        let emitted: Vec<_> = bus.drain().collect();
        assert!(
            matches!(
                emitted.as_slice(),
                [EngineUiAction::RemoveComponent(ent, "SpriteRenderer")] if *ent == sprite_ent
            ),
            "Clicking delete on primary-slot SpriteRenderer must emit RemoveComponent"
        );
    }
}
