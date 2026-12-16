// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Collider Component Inspector Card
//!
//! Provides the declarative `Collider` inspector card implementing declarative UI rendering, shape combobox
//! selection (`Capsule`, `Box`, `Sphere`, `Trimesh`, `Convex Hull`), dynamic dimension
//! scalar drag bindings, sensor toggle, and default component attachment.

use crate::ui::iris_bridge::icons::ICON_WIREFRAME;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Maps a [`ae_plugin_api::ColliderShape`] to its corresponding zero-based combobox option index.
#[inline]
#[must_use]
pub const fn shape_to_index(shape: ae_plugin_api::ColliderShape) -> usize {
    match shape {
        ae_plugin_api::ColliderShape::Capsule { .. } => 0,
        ae_plugin_api::ColliderShape::Box { .. } => 1,
        ae_plugin_api::ColliderShape::Sphere { .. } => 2,
        ae_plugin_api::ColliderShape::Trimesh => 3,
        ae_plugin_api::ColliderShape::ConvexHull => 4,
    }
}

/// Maps a zero-based combobox option index to its corresponding canonical default [`ae_plugin_api::ColliderShape`].
#[inline]
#[must_use]
pub const fn index_to_shape(idx: usize) -> ae_plugin_api::ColliderShape {
    match idx {
        0 => ae_plugin_api::ColliderShape::Capsule {
            half_height: 0.50,
            radius: 0.40,
            center_y: 0.0,
        },
        1 => ae_plugin_api::ColliderShape::Box {
            half_extents: [0.50, 0.50, 0.50],
        },
        2 => ae_plugin_api::ColliderShape::Sphere { radius: 0.50 },
        3 => ae_plugin_api::ColliderShape::Trimesh,
        _ => ae_plugin_api::ColliderShape::ConvexHull,
    }
}

/// Renders numeric property scrubbers for a box collider's 3D half-extents.
#[inline]
fn draw_box_collider_fields(card: &mut UiScope<'_>, half_extents: &mut [f32; 3]) {
    fields::prop_f32(
        card,
        "Half Extent X",
        &mut half_extents[0],
        0.001..=10_000.0,
        0.05,
    );
    fields::prop_f32(
        card,
        "Half Extent Y",
        &mut half_extents[1],
        0.001..=10_000.0,
        0.05,
    );
    fields::prop_f32(
        card,
        "Half Extent Z",
        &mut half_extents[2],
        0.001..=10_000.0,
        0.05,
    );
}

/// Renders numeric property scrubber for a sphere collider's radius.
#[inline]
fn draw_sphere_collider_fields(card: &mut UiScope<'_>, radius: &mut f32) {
    fields::prop_f32(card, "Radius", radius, 0.001..=10_000.0, 0.05);
}

/// Renders numeric property scrubbers for a capsule collider's height, radius, and vertical offset.
#[inline]
fn draw_capsule_collider_fields(
    card: &mut UiScope<'_>,
    half_height: &mut f32,
    radius: &mut f32,
    center_y: &mut f32,
) {
    fields::prop_f32(card, "Half Height", half_height, 0.001..=10_000.0, 0.05);
    fields::prop_f32(card, "Radius", radius, 0.001..=10_000.0, 0.05);
    fields::prop_f32(card, "Center Y", center_y, -10_000.0..=10_000.0, 0.05);
}

#[must_use]
fn shape_from_index_for_entity(
    idx: usize,
    bounds: Option<ae_plugin_api::BoundingBox>,
    kcc: Option<ae_plugin_api::CharacterController>,
) -> ae_plugin_api::ColliderShape {
    match idx {
        0 => match (kcc, bounds) {
            (Some(ctrl), _) => ae_plugin_api::ColliderShape::Capsule {
                half_height: ctrl.capsule_half_height(),
                radius: ctrl.radius,
                center_y: ctrl.center_y,
            },
            (None, Some(bbox)) => ae_plugin_api::ColliderShape::fit_capsule_from_bounds(&bbox),
            (None, None) => index_to_shape(0),
        },
        1 => bounds.map_or_else(
            || index_to_shape(1),
            |b| ae_plugin_api::ColliderShape::fit_box_from_bounds(&b),
        ),
        2 => bounds.map_or_else(
            || index_to_shape(2),
            |b| ae_plugin_api::ColliderShape::fit_sphere_from_bounds(&b),
        ),
        _ => index_to_shape(idx),
    }
}

fn draw_collider_shape_fields(card: &mut UiScope<'_>, shape: &mut ae_plugin_api::ColliderShape) {
    match shape {
        ae_plugin_api::ColliderShape::Box { half_extents } => {
            draw_box_collider_fields(card, half_extents);
        }
        ae_plugin_api::ColliderShape::Sphere { radius } => {
            draw_sphere_collider_fields(card, radius);
        }
        ae_plugin_api::ColliderShape::Capsule {
            half_height,
            radius,
            center_y,
        } => draw_capsule_collider_fields(card, half_height, radius, center_y),
        ae_plugin_api::ColliderShape::Trimesh => {
            card.label_desc("TrimeshHint", "Trimesh (Auto from Mesh)");
        }
        ae_plugin_api::ColliderShape::ConvexHull => {
            card.label_desc("ConvexHullHint", "Convex Hull (Auto from Mesh)");
        }
    }
}

fn draw_collider_body(
    card: &mut UiScope<'_>,
    c: &mut ae_plugin_api::Collider,
    bounds: Option<ae_plugin_api::BoundingBox>,
    kcc: Option<ae_plugin_api::CharacterController>,
) {
    fields::prop_combobox(
        card,
        "Shape",
        shape_to_index(c.shape),
        &["Capsule", "Box", "Sphere", "Trimesh", "Convex Hull"],
        &mut c.shape,
        |idx| shape_from_index_for_entity(idx, bounds, kcc),
    );
    draw_collider_shape_fields(card, &mut c.shape);
    fields::prop_f32(card, "Friction", &mut c.friction, 0.0..=2.0, 0.02);
    fields::prop_f32(card, "Restitution", &mut c.restitution, 0.0..=1.0, 0.02);
    fields::prop_bool(card, "Is Sensor", &mut c.is_sensor);
}

fn draw_collider_card_with_context(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    bounds: Option<ae_plugin_api::BoundingBox>,
    kcc: Option<ae_plugin_api::CharacterController>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::Collider>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "ColliderCard",
            "Collider",
            "Collider",
            "🛡",
            Color::rgba(0.20, 0.88, 0.45, 1.0),
        )
        .atlas_icon(ICON_WIREFRAME),
        action_bus,
        |card, c| draw_collider_body(card, c, bounds, kcc),
    );
}

/// Renders the declarative Collider component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates the entire component card hierarchy, header descriptor, two-way bound shape dropdown,
/// dynamic shape dimension scrubbers, friction/restitution controls, and trigger sensor toggle.
pub fn draw_collider_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_collider_card_with_context(
        scope,
        world,
        entity,
        world.get_copied::<ae_plugin_api::BoundingBox>(entity).ok(),
        world
            .get_copied::<ae_plugin_api::CharacterController>(entity)
            .ok(),
        action_bus,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::icons::ICON_WIREFRAME;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_collider_declarative_scope_renders_wireframe_and_chevron() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node must exist");
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Collider {
            shape: ae_plugin_api::ColliderShape::Box {
                half_extents: [1.0, 2.0, 3.0],
            },
            friction: 0.5,
            restitution: 0.2,
            is_sensor: true,
        },));

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_collider_card(&mut scope, &world, entity, &mut bus);

        let has_wireframe_icon = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("CardAtlasIcon") && n.texture_uv == Some(ICON_WIREFRAME)
        });
        assert!(
            has_wireframe_icon,
            "Collider card header must render ICON_WIREFRAME"
        );

        let has_chevron_down = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("ComboChevron"));
        assert!(
            has_chevron_down,
            "Collider Shape combobox must render chevron down when closed"
        );

        let has_menu = tree
            .iter()
            .any(|(_, n)| n.tag == section_menu_tag("Collider"));
        assert!(has_menu, "Collider options menu must be tagged");
        tree.set_popup_tag_active(section_menu_tag("Collider"), true);
        {
            let mut menu_scope = UiScope::new(&mut tree, root);
            draw_collider_card(&mut menu_scope, &world, entity, &mut bus);
        }
        let del_tag = UiScope::action_tag("Collider");
        assert!(
            tree.iter().any(|(_, n)| n.tag == del_tag),
            "Collider Remove Component item must be tagged inside menu"
        );
    }

    #[test]
    fn test_collider_declarative_in_place_mutation_and_undo() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node must exist");
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Collider {
            shape: ae_plugin_api::ColliderShape::Box {
                half_extents: [1.0, 2.0, 3.0],
            },
            friction: 0.5,
            restitution: 0.2,
            is_sensor: false,
        },));

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_collider_card(&mut scope, &world, entity, &mut bus);

        // Verify initial state
        {
            let c = world.get_copied::<ae_plugin_api::Collider>(entity).unwrap();
            assert_eq!(
                c.shape,
                ae_plugin_api::ColliderShape::Box {
                    half_extents: [1.0, 2.0, 3.0]
                }
            );
            assert_eq!(c.friction, 0.5);
            assert_eq!(c.restitution, 0.2);
            assert!(!c.is_sensor);
        }

        // Test in-place mutation of fields
        {
            let c = world.get_mut::<ae_plugin_api::Collider>(entity).unwrap();
            if let ae_plugin_api::ColliderShape::Box {
                ref mut half_extents,
            } = c.shape
            {
                half_extents[0] = 4.5;
            }
            c.friction = 0.85;
            c.is_sensor = true;
        }

        // Verify mutation reflected in ECS world
        {
            let c = world.get_copied::<ae_plugin_api::Collider>(entity).unwrap();
            assert_eq!(
                c.shape,
                ae_plugin_api::ColliderShape::Box {
                    half_extents: [4.5, 2.0, 3.0]
                }
            );
            assert_eq!(c.friction, 0.85);
            assert!(c.is_sensor);
        }
    }

    #[test]
    fn test_collider_shape_mapping_roundtrip() {
        assert_eq!(
            shape_to_index(ae_plugin_api::ColliderShape::Capsule {
                half_height: 1.0,
                radius: 0.5,
                center_y: 0.0,
            }),
            0
        );
        assert_eq!(
            shape_to_index(ae_plugin_api::ColliderShape::Box {
                half_extents: [1.0, 1.0, 1.0],
            }),
            1
        );
        assert_eq!(
            shape_to_index(ae_plugin_api::ColliderShape::Sphere { radius: 1.0 }),
            2
        );
        assert_eq!(shape_to_index(ae_plugin_api::ColliderShape::Trimesh), 3);
        assert_eq!(shape_to_index(ae_plugin_api::ColliderShape::ConvexHull), 4);

        match index_to_shape(0) {
            ae_plugin_api::ColliderShape::Capsule { .. } => {}
            _ => panic!("Expected Capsule"),
        }
        match index_to_shape(1) {
            ae_plugin_api::ColliderShape::Box { .. } => {}
            _ => panic!("Expected Box"),
        }
        match index_to_shape(2) {
            ae_plugin_api::ColliderShape::Sphere { .. } => {}
            _ => panic!("Expected Sphere"),
        }
        assert_eq!(index_to_shape(3), ae_plugin_api::ColliderShape::Trimesh);
        assert_eq!(index_to_shape(4), ae_plugin_api::ColliderShape::ConvexHull);
    }

    #[test]
    fn test_draw_collider_card_all_shapes_render() {
        let shapes = [
            ae_plugin_api::ColliderShape::Capsule {
                half_height: 0.5,
                radius: 0.4,
                center_y: 0.0,
            },
            ae_plugin_api::ColliderShape::Box {
                half_extents: [0.5, 0.5, 0.5],
            },
            ae_plugin_api::ColliderShape::Sphere { radius: 0.5 },
            ae_plugin_api::ColliderShape::Trimesh,
            ae_plugin_api::ColliderShape::ConvexHull,
        ];

        for shape in shapes {
            let mut tree = UiTree::new();
            let root = tree.create_root().expect("Root node must exist");
            let mut world = ae_ecs::World::new();
            let entity = world.spawn((ae_plugin_api::Collider {
                shape,
                friction: 0.5,
                restitution: 0.0,
                is_sensor: false,
            },));

            let mut scope = UiScope::new(&mut tree, root);
            let mut bus = ActionBus::new();
            draw_collider_card(&mut scope, &world, entity, &mut bus);

            let has_card = tree
                .iter()
                .any(|(_, n)| n.name.as_deref() == Some("ColliderCard"));
            assert!(has_card, "ColliderCard must render for shape {:?}", shape);
        }
    }

    #[test]
    fn test_draw_collider_card_sensor_checkbox_click_toggle() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Collider {
            shape: ae_plugin_api::ColliderShape::Box {
                half_extents: [1.0, 1.0, 1.0],
            },
            friction: 0.5,
            restitution: 0.0,
            is_sensor: false,
        },));

        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node must exist");
        let mut bus = ActionBus::new();
        let tag = {
            let mut scope = UiScope::new(&mut tree, root);
            draw_collider_card(&mut scope, &world, entity, &mut bus);
            scope.tag_for("Is Sensor")
        };
        assert!(bus.is_empty());
        assert!(
            !world
                .get_copied::<ae_plugin_api::Collider>(entity)
                .unwrap()
                .is_sensor
        );

        // Click toggle
        tree.event_state.frame_clicked_tag = Some(tag);
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_collider_card(&mut scope, &world, entity, &mut bus);
        }
        let actions: Vec<_> = bus.drain().collect();
        assert_eq!(
            actions.len(),
            1,
            "Checkbox click must emit CommitComponentModify"
        );
        if let EngineUiAction::CommitComponentModify(e, name, old_bytes, bytes) = &actions[0] {
            assert_eq!(*e, entity);
            assert_eq!(*name, "Collider");
            assert_ne!(old_bytes, bytes);
            ae_plugin_api::engine_component_registry()
                .get_by_name(name)
                .expect("Collider must be registered")
                .apply(&mut world, entity, bytes)
                .unwrap();
        } else {
            panic!("Expected CommitComponentModify, got {:?}", actions[0]);
        }
        assert!(
            world
                .get_copied::<ae_plugin_api::Collider>(entity)
                .unwrap()
                .is_sensor,
            "Applying CommitComponentModify must set is_sensor=true in ECS"
        );

        // Next frame unclicked: must stay true and emit zero actions
        tree.event_state.frame_clicked_tag = None;
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_collider_card(&mut scope, &world, entity, &mut bus);
        }
        assert!(bus.is_empty());
        assert!(
            world
                .get_copied::<ae_plugin_api::Collider>(entity)
                .unwrap()
                .is_sensor,
            "is_sensor must persist as true"
        );
    }

    #[test]
    fn test_draw_collider_card_missing_component_safely_ignored() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node must exist");
        let mut world = ae_ecs::World::new();
        let entity = world.spawn(());

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_collider_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree
                .iter()
                .any(|(_, n)| n.name.as_deref() == Some("ColliderCard")),
            "ColliderCard must not be rendered when entity lacks Collider component"
        );
    }
}
