// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Scene Inspector panel layout assembly and empty-selection renderer.

use super::add_menu;
use super::appearance;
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
                    Some(&InspectorScriptCtx {
                        is_editing: ctx.data.is_editing,
                        is_play_paused: ctx.data.scripting.status.is_play_paused,
                        is_2d_mode: ctx.data.is_2d_mode,
                        snapshots: ctx.data.scripting.entity_scripts,
                        ui_widget_registry: match self.ui_widget_registry.as_deref() {
                            Some(reg) => reg,
                            None => ae_ui::default_ui_widget_registry(),
                        },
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
    ui_widget_registry: &'a ae_ui::core::reflection::UiWidgetRegistry,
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
    script_ctx: Option<&InspectorScriptCtx<'_>>,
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
    script_ctx: Option<&InspectorScriptCtx<'_>>,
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
                        script_ctx,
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
            script_ctx.is_some_and(|c| c.is_2d_mode),
        ),
    );
    color_picker_popup::build_color_picker_popup(scope, world, Some(entity), action_bus);
}

/// Renders all registered and primary component inspection cards in a declarative flex column.
fn render_inspector_cards(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    world: &ae_ecs::World,
    script_ctx: Option<&InspectorScriptCtx<'_>>,
    physics_2d_settings: Option<&ae_plugin_api::Physics2DSettings>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_primary_cards_for_mode(
        scope,
        world,
        entity,
        script_ctx.is_some_and(|c| c.is_2d_mode),
        action_bus,
    );
    render_script_stack_slot(scope, world, entity, script_ctx, action_bus);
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
    render_registry_cards_for_mode(
        scope,
        world,
        entity,
        script_ctx.is_some_and(|c| c.is_2d_mode),
        action_bus,
    );
    super::components::draw_reflected_ui_widget_cards(
        scope,
        world,
        entity,
        match script_ctx {
            Some(c) => c.ui_widget_registry,
            None => ae_ui::default_ui_widget_registry(),
        },
        action_bus,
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

/// Built-in component inspector card descriptor pairing canonical component name with its pure render function.
struct BuiltinComponentCard {
    /// Canonical component type name matching the card header action tag.
    name: &'static str,
    /// Pure rendering function pointer drawing the component card and emitting actions onto `ActionBus`.
    draw: fn(&mut UiScope<'_>, &ae_ecs::World, ae_ecs::Entity, &mut ActionBus<EngineUiAction>),
}

/// Ordered pipeline of all built-in attachable ECS component inspector cards.
///
/// Preserves deterministic inspection hierarchy layout order matching registration.
const BUILTIN_COMPONENT_CARDS: &[BuiltinComponentCard] = &[
    // 1. Physics Components (3D & 2D)
    BuiltinComponentCard {
        name: "RigidBody",
        draw: super::components::draw_rigidbody_card,
    },
    BuiltinComponentCard {
        name: "RigidBody2D",
        draw: super::components::draw_rigidbody_2d_card,
    },
    BuiltinComponentCard {
        name: "Velocity2D",
        draw: super::components::draw_velocity_2d_card,
    },
    BuiltinComponentCard {
        name: "ConstantForce2D",
        draw: super::components::draw_constant_force_2d_card,
    },
    BuiltinComponentCard {
        name: "Joint2D",
        draw: super::components::draw_joint_2d_card,
    },
    BuiltinComponentCard {
        name: "Effector2D",
        draw: super::components::draw_effector_2d_card,
    },
    BuiltinComponentCard {
        name: "CharacterController2D",
        draw: super::components::draw_character_controller_2d_card,
    },
    BuiltinComponentCard {
        name: "Collider",
        draw: super::components::draw_collider_card,
    },
    BuiltinComponentCard {
        name: "PhysicsMaterial",
        draw: super::components::draw_physics_material_card,
    },
    // 2. Character & Gameplay Components
    BuiltinComponentCard {
        name: "CharacterController",
        draw: super::components::draw_character_controller_card,
    },
    BuiltinComponentCard {
        name: "CharacterAction",
        draw: super::components::draw_character_action_card,
    },
    BuiltinComponentCard {
        name: "PlayerTag",
        draw: super::components::draw_player_tag_card,
    },
    BuiltinComponentCard {
        name: "Velocity",
        draw: super::components::draw_velocity_card,
    },
    BuiltinComponentCard {
        name: "Rotator",
        draw: super::components::draw_rotator_card,
    },
    BuiltinComponentCard {
        name: "MovingPlatform",
        draw: super::components::draw_moving_platform_card,
    },
    BuiltinComponentCard {
        name: "TriggerZone",
        draw: super::components::draw_trigger_zone_card,
    },
    BuiltinComponentCard {
        name: "DestructibleTarget",
        draw: super::components::draw_destructible_target_card,
    },
    BuiltinComponentCard {
        name: "ScriptTag",
        draw: super::components::draw_script_tag_card,
    },
    // 3. Rendering, LOD & Illumination Components
    BuiltinComponentCard {
        name: "CameraRig",
        draw: super::components::draw_camera_rig_card,
    },
    BuiltinComponentCard {
        name: "Light",
        draw: super::components::draw_light_card,
    },
    BuiltinComponentCard {
        name: "Emissive",
        draw: super::components::draw_emissive_card,
    },
    BuiltinComponentCard {
        name: "PbrMaterial",
        draw: super::components::draw_pbr_material_card,
    },
    BuiltinComponentCard {
        name: "ReflectionProbe",
        draw: super::components::draw_reflection_probe_card,
    },
    BuiltinComponentCard {
        name: "ModelMesh",
        draw: super::components::draw_model_mesh_card,
    },
    BuiltinComponentCard {
        name: "Shape",
        draw: super::components::draw_shape_card,
    },
    BuiltinComponentCard {
        name: "LodGroup",
        draw: super::components::draw_lod_group_card,
    },
    BuiltinComponentCard {
        name: "SpriteRenderer",
        draw: super::components::draw_sprite_renderer_card,
    },
    // 4. Skeletal Animation Components
    BuiltinComponentCard {
        name: "AnimationPlayer",
        draw: super::components::draw_animation_player_card,
    },
    // 5. Audio Components
    BuiltinComponentCard {
        name: "AudioSource",
        draw: super::components::draw_audio_source_card,
    },
    BuiltinComponentCard {
        name: "AudioListener",
        draw: super::components::draw_audio_listener_card,
    },
    // 6. In-Game 2D UI & HUD Components
    BuiltinComponentCard {
        name: "UiElement",
        draw: super::components::draw_ui_element_card,
    },
    BuiltinComponentCard {
        name: "UiPanel",
        draw: super::components::draw_ui_panel_card,
    },
    BuiltinComponentCard {
        name: "UiText",
        draw: super::components::draw_ui_text_card,
    },
    BuiltinComponentCard {
        name: "UiProgressBar",
        draw: super::components::draw_ui_progress_bar_card,
    },
    BuiltinComponentCard {
        name: "UiButton",
        draw: super::components::draw_ui_button_card,
    },
    BuiltinComponentCard {
        name: "UiImage",
        draw: super::components::draw_ui_image_card,
    },
    BuiltinComponentCard {
        name: "UiSlider",
        draw: super::components::draw_ui_slider_card,
    },
    BuiltinComponentCard {
        name: "UiCheckbox",
        draw: super::components::draw_ui_checkbox_card,
    },
    BuiltinComponentCard {
        name: "UiTextInput",
        draw: super::components::draw_ui_text_input_card,
    },
    BuiltinComponentCard {
        name: "UiLayoutGroup",
        draw: super::components::draw_ui_layout_group_card,
    },
];

fn render_registry_card_for_mode(
    card: &BuiltinComponentCard,
    card_scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    match card.name {
        "CameraRig" => {
            super::components::draw_camera_rig_card_for_mode(
                card_scope, world, entity, is_2d_mode, action_bus,
            );
        }
        "AudioSource" => {
            super::components::draw_audio_source_card_for_mode(
                card_scope, world, entity, is_2d_mode, action_bus,
            );
        }
        _ => (card.draw)(card_scope, world, entity, action_bus),
    }
}

/// Renders all non-hierarchy component inspector cards for the active editor dimension (`is_2d_mode`).
///
/// In 2D mode, 3D-only component cards are omitted; in 3D mode, all component cards remain available.
pub fn render_registry_cards_for_mode(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    BUILTIN_COMPONENT_CARDS
        .iter()
        .filter(|card| {
            !is_2d_mode
                || (ae_scene::is_component_visible_in_2d(card.name)
                    && (card.name != "SpriteRenderer"
                        || world.has::<ae_plugin_api::UiElement>(entity)))
        })
        .for_each(|card| {
            scope.with_id(card.name, |card_scope| {
                render_registry_card_for_mode(
                    card, card_scope, world, entity, is_2d_mode, action_bus,
                );
            });
            emit_action_opt(
                action_bus,
                header::component_delete_action(scope, entity, card.name),
            );
        });
}

/// Renders all non-hierarchy component inspector cards via a direct pure function pipeline
/// and emits card edit or remove actions directly onto `action_bus`.
pub fn render_registry_cards(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_registry_cards_for_mode(scope, world, entity, false, action_bus);
}

fn render_empty_selection_icon_row(card: &mut UiScope<'_>) {
    card.container_named(
        "EmptyIconRow",
        Style::new()
            .flex_row()
            .justify_content(JustifyContent::Center)
            .height(30.0),
        |r| {
            r.icon_named(
                "EmptyWorldIcon",
                crate::ui::iris_bridge::icons::ICON_WORLD,
                Color::rgba(0.0, 0.85, 1.0, 0.65),
                28.0,
            );
        },
    );
}

fn render_empty_selection_card(center: &mut UiScope<'_>) {
    center.container_named(
        "EmptySelectionCard",
        Style::new()
            .flex_col()
            .background(center.theme().card_bg)
            .border(1.0, center.theme().card_border)
            .border_radius(8.0)
            .padding_insets(Insets::new(14.0, 14.0, 14.0, 14.0))
            .gap(4.0),
        |card| {
            render_empty_selection_icon_row(card);
            card.label_styled_passive(
                "EmptySelectionTitle",
                "No Entity Selected",
                12.0,
                Color::rgba(0.90, 0.92, 0.95, 1.0),
                TextAlign::Left,
                Style::new().height(18.0),
            );
            card.label_styled_passive(
                "EmptySelectionDesc1",
                "Select an entity in the hierarchy or viewport",
                10.5,
                Color::rgba(0.55, 0.58, 0.64, 1.0),
                TextAlign::Left,
                Style::new().height(16.0),
            );
            card.label_styled_passive(
                "EmptySelectionDesc2",
                "to inspect and edit components.",
                10.5,
                Color::rgba(0.55, 0.58, 0.64, 1.0),
                TextAlign::Left,
                Style::new().height(16.0),
            );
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

        // Verify EmptySelectionCard, EmptyWorldIcon, and EmptySelectionTitle exist in tree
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
            tree.node_named("EmptyWorldIcon")
                .expect("EmptyWorldIcon node must be created")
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

        let script_ctx = InspectorScriptCtx {
            is_editing: true,
            is_play_paused: false,
            is_2d_mode: true,
            snapshots: &[],
            ui_widget_registry: ae_ui::default_ui_widget_registry(),
        };
        {
            let mut scope = UiScope::new(&mut tree, root);
            render_inspector_cards(
                &mut scope,
                entity,
                &world,
                Some(&script_ctx),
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
        let script_ctx = InspectorScriptCtx {
            is_editing: true,
            is_play_paused: false,
            is_2d_mode: true,
            snapshots: &[],
            ui_widget_registry: ae_ui::default_ui_widget_registry(),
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
                Some(&script_ctx),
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
                Some(&script_ctx),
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
