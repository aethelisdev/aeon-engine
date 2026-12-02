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
use irisui::prelude::*;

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
                build_inspector_panel_with_scripts(
                    scope,
                    ctx.data.world,
                    ctx.data.editor_state.primary_selected(),
                    &mut self.inspected_entity_name,
                    Some(&mut InspectorScriptParams {
                        is_editing: ctx.data.is_editing,
                        is_play_paused: ctx.data.scripting.status.is_play_paused,
                        snapshots: ctx.data.scripting.entity_scripts,
                        action_bus: ctx.action_bus,
                    }),
                )
                .into_iter()
                .for_each(|act| ctx.action_bus.emit(act));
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

struct InspectorScriptParams<'a> {
    is_editing: bool,
    is_play_paused: bool,
    snapshots: &'a [ae_scripting::EntityScriptAttachmentSnapshot],
    action_bus: &'a mut irisui::workbench::ActionBus<crate::ui::types::EngineUiAction>,
}

/// Builds the complete Scene Inspector layout and returns any direct [`crate::ui::types::EngineUiAction`] emitted.
pub fn build_inspector_panel(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected_entity: Option<ae_ecs::Entity>,
    inspected_name: &mut String,
) -> Option<crate::ui::types::EngineUiAction> {
    build_inspector_panel_with_scripts(scope, world, selected_entity, inspected_name, None)
}

fn build_inspector_panel_with_scripts(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected_entity: Option<ae_ecs::Entity>,
    inspected_name: &mut String,
    script_ctx: Option<&mut InspectorScriptParams<'_>>,
) -> Option<crate::ui::types::EngineUiAction> {
    match selected_entity.filter(|e| world.contains(*e)) {
        Some(entity) => render_inspected_entity(scope, world, entity, inspected_name, script_ctx),
        None => {
            render_empty_selection_view(scope);
            None
        }
    }
}

/// Renders the full inspected entity view combining header, scrollable cards, and footer controls.
fn render_inspected_entity(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    inspected_name: &mut String,
    script_ctx: Option<&mut InspectorScriptParams<'_>>,
) -> Option<crate::ui::types::EngineUiAction> {
    combine_card_actions(
        combine_card_actions(
            combine_card_actions(
                combine_card_actions(
                    header::build_entity_header_modify_action(
                        scope,
                        entity,
                        &entity_display_name(world, entity),
                        inspected_name,
                        0.0,
                    ),
                    scope
                        .scroll_area(
                            "InspectorCardsContainer",
                            TAG_INSPECTOR_CARDS_CONTAINER,
                            None,
                            |cards_scope| {
                                render_inspector_cards(cards_scope, entity, world, script_ctx)
                            },
                        )
                        .inner,
                ),
                footer::build_inspector_footer(scope, world, Some(entity)),
            ),
            add_menu::draw_add_component_menu(scope, world, Some(entity)).1,
        ),
        color_picker_popup::build_color_picker_popup_with_action(scope, world, Some(entity)).1,
    )
}

/// Renders all registered and primary component inspection cards in a declarative flex column.
fn render_inspector_cards(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    world: &ae_ecs::World,
    script_ctx: Option<&mut InspectorScriptParams<'_>>,
) -> Option<crate::ui::types::EngineUiAction> {
    render_context_cards(scope, world, entity, script_ctx)
}

/// Evaluates primary cards followed by dynamic registry cards for the active rendering context.
fn render_context_cards(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    script_ctx: Option<&mut InspectorScriptParams<'_>>,
) -> Option<crate::ui::types::EngineUiAction> {
    combine_card_actions(
        render_primary_cards(scope, world, entity),
        combine_card_actions(
            render_script_stack_slot(scope, world, entity, script_ctx),
            render_registry_cards(scope, world, entity).or_else(|| {
                super::components::hierarchy::draw_parent_card_if_present(scope, world, entity)
            }),
        ),
    )
}

fn render_script_stack_slot(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    script_ctx: Option<&mut InspectorScriptParams<'_>>,
) -> Option<crate::ui::types::EngineUiAction> {
    scope.with_id("ScriptStack", |stack_scope| {
        super::components::draw_script_stack_card(
            stack_scope,
            &mut super::components::ScriptStackUiContext {
                world,
                entity,
                is_editing: script_ctx.as_ref().is_none_or(|c| c.is_editing),
                is_play_paused: script_ctx.as_ref().is_some_and(|c| c.is_play_paused),
                snapshots: script_ctx.as_ref().map_or(&[], |c| c.snapshots),
                action_bus: script_ctx.map(|c| c.action_bus as &mut _),
            },
        );
    });
    header::component_delete_action(scope, entity, "ScriptStack")
}

/// Combines two optional UI actions, evaluating both child branches.
#[inline]
pub fn combine_card_actions(
    primary: Option<crate::ui::types::EngineUiAction>,
    hierarchy: Option<crate::ui::types::EngineUiAction>,
) -> Option<crate::ui::types::EngineUiAction> {
    primary.or(hierarchy)
}

/// Renders the primary transform or UI layout card followed by the appearance card.
pub fn render_primary_cards(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
) -> Option<crate::ui::types::EngineUiAction> {
    if world.has::<ae_plugin_api::UiElement>(entity) {
        ui_transform::build_ui_transform_card(scope, world, entity);
        header::component_delete_action(scope, entity, ui_transform::UI_ELEMENT_COMPONENT_NAME)
    } else {
        transform::build_transform_card(scope, world, entity);
        appearance::build_appearance_card(scope, world, entity)
    }
}

/// Built-in component inspector card descriptor pairing canonical component name with its pure render function.
struct BuiltinComponentCard {
    /// Canonical component type name matching the card header action tag.
    name: &'static str,
    /// Pure rendering function pointer drawing the component card if present on entity.
    draw: fn(&mut UiScope<'_>, &ae_ecs::World, ae_ecs::Entity),
}

/// Ordered pipeline of all built-in attachable ECS component inspector cards.
///
/// Preserves deterministic inspection hierarchy layout order matching registration.
const BUILTIN_COMPONENT_CARDS: [BuiltinComponentCard; 36] = [
    // 1. Physics Components
    BuiltinComponentCard {
        name: "RigidBody",
        draw: super::components::draw_rigidbody_card,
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
    BuiltinComponentCard {
        name: "PlayerHealthBarTag",
        draw: super::components::draw_player_health_bar_tag_card,
    },
    BuiltinComponentCard {
        name: "ScoreDisplayTag",
        draw: super::components::draw_score_display_tag_card,
    },
    BuiltinComponentCard {
        name: "ReticleTag",
        draw: super::components::draw_reticle_tag_card,
    },
];

/// Renders all non-hierarchy component inspector cards via a direct pure function pipeline
/// and returns the first [`crate::ui::types::EngineUiAction::RemoveComponent`] whose card delete
/// button was clicked in this frame.
///
/// Every visible card is unconditionally evaluated: [`Option::or_else`] preserves the first
/// triggered action while guaranteeing that remaining cards are rendered without early returns.
pub fn render_registry_cards(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
) -> Option<crate::ui::types::EngineUiAction> {
    BUILTIN_COMPONENT_CARDS.iter().fold(None, |action, card| {
        scope.with_id(card.name, |card_scope| {
            (card.draw)(card_scope, world, entity);
        });
        action.or_else(|| header::component_delete_action(scope, entity, card.name))
    })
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
        |center| {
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
        },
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

        {
            let mut scope = UiScope::new(&mut tree, root);
            let action = render_registry_cards(&mut scope, &world, entity);
            assert!(
                action.is_none(),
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

        // Click delete button for RigidBody
        let delete_tag = UiScope::action_tag("RigidBody");
        tree.event_state.frame_clicked_tag = Some(delete_tag);

        {
            let mut scope = UiScope::new(&mut tree, root);
            let action = render_registry_cards(&mut scope, &world, entity);
            assert!(
                matches!(
                    action,
                    Some(crate::ui::types::EngineUiAction::RemoveComponent(
                        ent,
                        "RigidBody"
                    )) if ent == entity
                ),
                "Delete action must emit EngineUiAction::RemoveComponent for clicked card"
            );
        }
    }
}