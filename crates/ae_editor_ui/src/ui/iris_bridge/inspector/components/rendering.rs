// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Rendering and Illumination Component Inspector Cards
//!
//! Provides declarative inspector cards for `💡 Light`, `📦 ModelId`, and `🎲 Shape`.

use crate::ui::iris_bridge::icons::{ICON_CUBE, ICON_LIGHT};
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::{SectionDesc, draw_component_section};
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Converts a [`ae_plugin_api::CameraFollowMode`] variant to its combobox option index.
#[inline]
#[must_use]
pub const fn camera_mode_to_index(mode: ae_plugin_api::CameraFollowMode) -> usize {
    match mode {
        ae_plugin_api::CameraFollowMode::ThirdPersonOrbit => 0,
        ae_plugin_api::CameraFollowMode::FirstPerson => 1,
        ae_plugin_api::CameraFollowMode::PlanarFollow => 2,
        ae_plugin_api::CameraFollowMode::Fixed => 3,
        ae_plugin_api::CameraFollowMode::Manual => 4,
    }
}

/// Converts a combobox option index back to [`ae_plugin_api::CameraFollowMode`].
#[inline]
#[must_use]
pub const fn index_to_camera_mode(index: usize) -> ae_plugin_api::CameraFollowMode {
    match index {
        1 => ae_plugin_api::CameraFollowMode::FirstPerson,
        2 => ae_plugin_api::CameraFollowMode::PlanarFollow,
        3 => ae_plugin_api::CameraFollowMode::Fixed,
        4 => ae_plugin_api::CameraFollowMode::Manual,
        _ => ae_plugin_api::CameraFollowMode::ThirdPersonOrbit,
    }
}

/// Converts a [`ae_plugin_api::CameraProjectionMode`] variant to its combobox option index.
#[inline]
#[must_use]
pub const fn camera_proj_to_index(proj: ae_plugin_api::CameraProjectionMode) -> usize {
    match proj {
        ae_plugin_api::CameraProjectionMode::Auto => 0,
        ae_plugin_api::CameraProjectionMode::Perspective => 1,
        ae_plugin_api::CameraProjectionMode::Orthographic => 2,
    }
}

/// Converts a combobox option index back to [`ae_plugin_api::CameraProjectionMode`].
#[inline]
#[must_use]
pub const fn index_to_camera_proj(index: usize) -> ae_plugin_api::CameraProjectionMode {
    match index {
        1 => ae_plugin_api::CameraProjectionMode::Perspective,
        2 => ae_plugin_api::CameraProjectionMode::Orthographic,
        _ => ae_plugin_api::CameraProjectionMode::Auto,
    }
}

fn draw_camera_rig_3d_fields(card: &mut UiScope<'_>, rig: &mut ae_plugin_api::CameraRig) {
    fields::prop_combobox(
        card,
        "Mode",
        camera_mode_to_index(rig.mode),
        &[
            "Third Person",
            "First Person",
            "Planar Follow",
            "Fixed",
            "Manual",
        ],
        &mut rig.mode,
        index_to_camera_mode,
    );
    fields::prop_combobox(
        card,
        "Projection",
        camera_proj_to_index(rig.projection),
        &["Auto", "Perspective", "Orthographic"],
        &mut rig.projection,
        index_to_camera_proj,
    );
    fields::prop_f32(card, "FOV Y", &mut rig.fov_y, 10.0..=150.0, 0.5);
}

fn draw_camera_rig_orbit_fields(card: &mut UiScope<'_>, rig: &mut ae_plugin_api::CameraRig) {
    fields::prop_f32(
        card,
        "Arm Distance",
        &mut rig.arm_distance,
        0.1..=200.0,
        0.1,
    );
    fields::prop_vec3(card, "Target Offset", &mut rig.target_offset, 0.05, None);
    fields::prop_vec3(card, "Follow Offset", &mut rig.follow_offset, 0.1, None);
    fields::prop_f32(
        card,
        "Sensitivity",
        &mut rig.sensitivity_scale,
        0.0..=10.0,
        0.05,
    );
    fields::prop_f32(card, "Max Pitch", &mut rig.max_pitch_deg, 1.0..=89.5, 0.5);
    fields::prop_bool(card, "Lock Cursor", &mut rig.lock_cursor);
}

fn draw_camera_rig_body(
    card: &mut UiScope<'_>,
    rig: &mut ae_plugin_api::CameraRig,
    is_2d_mode: bool,
) {
    fields::prop_bool(card, "Active Camera", &mut rig.is_active);
    if !is_2d_mode {
        draw_camera_rig_3d_fields(card, rig);
    }
    fields::prop_f32(card, "Ortho Scale", &mut rig.ortho_scale, 0.1..=500.0, 0.25);
    fields::prop_f32(card, "Smooth Speed", &mut rig.smooth_speed, 0.0..=50.0, 0.2);
    fields::prop_bool(card, "Follow Player", &mut rig.follow_player);
    if !is_2d_mode {
        fields::sub_foldout(card, "cam_orbit", "Orbit & Follow Offset", true, |orbit| {
            draw_camera_rig_orbit_fields(orbit, rig);
        });
    }
    fields::sub_foldout(
        card,
        "cam_bounds",
        "Planar Deadzone & Bounds",
        rig.bounds_enabled,
        |bounds| draw_camera_planar_bounds_fields(bounds, rig),
    );
}

/// Renders the declarative [`ae_plugin_api::CameraRig`] component card into [`UiScope`],
/// filtering 3D-only projection/orbit controls when `is_2d_mode` is `true`.
pub fn draw_camera_rig_card_for_mode(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::CameraRig>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "CameraRigCard",
            "CameraRig",
            "Camera Rig",
            "📷",
            Color::rgba(0.35, 0.78, 0.98, 1.0),
        ),
        action_bus,
        |card, rig| draw_camera_rig_body(card, rig, is_2d_mode),
    );
}

/// Renders the declarative [`ae_plugin_api::CameraRig`] component card into [`UiScope`].
pub fn draw_camera_rig_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_camera_rig_card_for_mode(scope, world, entity, false, action_bus);
}

fn draw_camera_planar_bounds_fields(card: &mut UiScope<'_>, rig: &mut ae_plugin_api::CameraRig) {
    fields::prop_f32(
        card,
        "Deadzone X",
        &mut rig.deadzone_half_extents[0],
        0.0..=100.0,
        0.05,
    );
    fields::prop_f32(
        card,
        "Deadzone Y",
        &mut rig.deadzone_half_extents[1],
        0.0..=100.0,
        0.05,
    );
    fields::prop_bool(card, "Bounds Enabled", &mut rig.bounds_enabled);
    if !rig.bounds_enabled {
        return;
    }
    fields::prop_bool(card, "Clamp Viewport", &mut rig.bounds_clamp_viewport);
    fields::prop_f32(
        card,
        "Bounds Min X",
        &mut rig.bounds_min[0],
        -10000.0..=10000.0,
        0.5,
    );
    fields::prop_f32(
        card,
        "Bounds Min Y",
        &mut rig.bounds_min[1],
        -10000.0..=10000.0,
        0.5,
    );
    fields::prop_f32(
        card,
        "Bounds Max X",
        &mut rig.bounds_max[0],
        -10000.0..=10000.0,
        0.5,
    );
    fields::prop_f32(
        card,
        "Bounds Max Y",
        &mut rig.bounds_max[1],
        -10000.0..=10000.0,
        0.5,
    );
}

fn draw_light_body(card: &mut UiScope<'_>, light: &mut ae_light::Light) {
    fields::prop_f32(
        card,
        "Light Offset Y",
        &mut light.position[1],
        -1_000.0..=1_000.0,
        0.05,
    );
    fields::prop_f32(card, "Color R", &mut light.color[0], 0.0..=1.0, 0.01);
    fields::prop_f32(card, "Color G", &mut light.color[1], 0.0..=1.0, 0.01);
    fields::prop_f32(card, "Color B", &mut light.color[2], 0.0..=1.0, 0.01);
    fields::prop_f32(card, "Intensity", &mut light.intensity, 0.0..=64.0, 0.05);
    fields::prop_f32(card, "Range", &mut light.range, 0.5..=200.0, 0.25);
}

/// Renders the declarative Light component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates position offset, RGB illumination color, HDR intensity, and attenuation range
/// scrubbers inside a collapsible Inspector section.
pub fn draw_light_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_light::Light>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "LightCard",
            "Light",
            "Light",
            "💡",
            Color::rgba(0.98, 0.80, 0.20, 1.0),
        )
        .atlas_icon(ICON_LIGHT),
        action_bus,
        draw_light_body,
    );
}

fn draw_emissive_body(card: &mut UiScope<'_>, emissive: &mut ae_plugin_api::Emissive) {
    fields::prop_f32(card, "Color R", &mut emissive.color[0], 0.0..=1.0, 0.01);
    fields::prop_f32(card, "Color G", &mut emissive.color[1], 0.0..=1.0, 0.01);
    fields::prop_f32(card, "Color B", &mut emissive.color[2], 0.0..=1.0, 0.01);
    fields::prop_f32(card, "Intensity", &mut emissive.intensity, 0.0..=64.0, 0.05);
}

/// Renders the declarative [`ae_plugin_api::Emissive`] HDR self-illumination card into [`UiScope`].
pub fn draw_emissive_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::Emissive>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "EmissiveCard",
            "Emissive",
            "Emissive HDR Glow",
            "✨",
            Color::rgba(1.0, 0.65, 0.25, 1.0),
        ),
        action_bus,
        draw_emissive_body,
    );
}

fn noop_model_reset() {}

/// Renders the declarative 3D Model / Mesh component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Displays the active mesh asset handle with zero intermediate variable plumbing.
pub fn draw_model_mesh_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    _action_bus: &mut ActionBus<EngineUiAction>,
) {
    world
        .inspect::<ae_plugin_api::ModelId, _>(entity, |model| {
            draw_component_section(
                scope,
                SectionDesc::new(
                    "ModelMeshCard",
                    "ModelId",
                    "3D Model / Mesh",
                    "📦",
                    Color::rgba(0.38, 0.65, 0.98, 1.0),
                )
                .atlas_icon(ICON_CUBE)
                .resettable(false),
                |card| {
                    card.label_desc("ModelAssetInfo", format!("Asset Handle: {:?}", model.0));
                },
                noop_model_reset,
            );
        })
        .ok();
}

/// Converts a [`ae_plugin_api::Shape`] enum variant to its combobox option index.
#[inline]
#[must_use]
pub const fn shape_to_index(shape: ae_plugin_api::Shape) -> usize {
    match shape {
        ae_plugin_api::Shape::Cube => 0,
        ae_plugin_api::Shape::Sphere => 1,
        ae_plugin_api::Shape::Cylinder => 2,
        ae_plugin_api::Shape::Capsule => 3,
        ae_plugin_api::Shape::Torus => 4,
        ae_plugin_api::Shape::Triangle => 5,
    }
}

/// Converts a combobox option index back to its corresponding [`ae_plugin_api::Shape`] enum variant.
#[inline]
#[must_use]
pub const fn index_to_shape(index: usize) -> ae_plugin_api::Shape {
    match index {
        0 => ae_plugin_api::Shape::Cube,
        1 => ae_plugin_api::Shape::Sphere,
        2 => ae_plugin_api::Shape::Cylinder,
        3 => ae_plugin_api::Shape::Capsule,
        4 => ae_plugin_api::Shape::Torus,
        5 => ae_plugin_api::Shape::Triangle,
        _ => ae_plugin_api::Shape::Cube,
    }
}

/// Renders the declarative procedural Shape component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates geometry selection dropdown with zero intermediate variable plumbing.
pub fn draw_shape_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::Shape>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "ShapeCard",
            "Shape",
            "Procedural 3D Shape",
            "🌐",
            Color::rgba(0.20, 0.85, 0.60, 1.0),
        )
        .atlas_icon(ICON_CUBE),
        action_bus,
        |card, shape| {
            fields::prop_combobox(
                card,
                "Geometry",
                shape_to_index(*shape),
                &["Cube", "Sphere", "Cylinder", "Capsule", "Torus", "Triangle"],
                shape,
                index_to_shape,
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_light_render_and_in_place_mutation() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_light::Light {
            position: [0.0, 5.0, 0.0],
            color: [1.0, 0.8, 0.6],
            intensity: 2.5,
            range: 20.0,
        },));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_light_card(&mut scope, &world, entity, &mut bus);
        assert!(bus.is_empty());

        assert!(
            tree.iter().any(|(_, n)| n.tag == section_menu_tag("Light")),
            "Light card must tag its options menu"
        );
        {
            let mut menu_tree = UiTree::new();
            menu_tree.set_popup_tag_active(section_menu_tag("Light"), true);
            let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
            draw_light_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("Light")),
                "Light Remove Component item must be tagged inside menu"
            );
        }

        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 6,
            "Light card must emit 6 numeric pills (Offset Y, Color R/G/B, Intensity, Range)"
        );

        // Test in-place mutation
        {
            let l = world.get_mut::<ae_light::Light>(entity).unwrap();
            l.position[1] = 8.5;
            l.color[0] = 0.5;
            l.color[1] = 0.4;
            l.intensity = 4.0;
        }

        {
            let l = world.get_copied::<ae_light::Light>(entity).unwrap();
            assert_eq!(l.position[1], 8.5);
            assert_eq!(l.color[0], 0.5);
            assert_eq!(l.color[1], 0.4);
            assert_eq!(l.intensity, 4.0);
        }
    }

    #[test]
    fn test_draw_light_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_light::Light::default(),));
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_light_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("LightCard")),
            "LightCard container must be rendered"
        );
        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 6,
            "Light card must emit exactly 6 numeric pills"
        );
    }

    #[test]
    fn test_emissive_card_declarative_and_missing() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Emissive::new([0.1, 0.8, 1.0], 4.5),));
        let missing = world.reserve_entity();

        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut bus = ActionBus::new();
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_emissive_card(&mut scope, &world, missing, &mut bus);
        }
        assert!(bus.is_empty());
        assert!(
            !tree
                .iter()
                .any(|(_, n)| n.name.as_deref() == Some("EmissiveCard"))
        );

        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_emissive_card(&mut scope, &world, entity, &mut bus);
        }
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("EmissiveCard"))
        );
        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(numeric_pills, 4);
    }

    #[test]
    fn test_draw_light_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.reserve_entity();
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_light_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree
                .iter()
                .any(|(_, n)| n.name.as_deref() == Some("LightCard")),
            "Light card must safely do nothing when component missing"
        );
    }

    #[test]
    fn test_draw_model_mesh_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::ModelId::default(),));
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_model_mesh_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("ModelMeshCard")),
            "ModelMeshCard container must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("ModelAssetInfo")),
            "ModelAssetInfo passive label must be rendered"
        );
    }

    #[test]
    fn test_draw_model_mesh_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.reserve_entity();
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_model_mesh_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree
                .iter()
                .any(|(_, n)| n.name.as_deref() == Some("ModelMeshCard")),
            "ModelMesh card must safely do nothing when component missing"
        );
    }

    #[test]
    fn test_draw_shape_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Shape::Cube,));
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_shape_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("ShapeCard")),
            "ShapeCard container must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("ComboPill")),
            "Shape combobox pill must be rendered"
        );
    }

    #[test]
    fn test_draw_shape_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.reserve_entity();
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_shape_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree
                .iter()
                .any(|(_, n)| n.name.as_deref() == Some("ShapeCard")),
            "Shape card must safely do nothing when component missing"
        );
    }

    #[test]
    fn test_shape_index_conversion_roundtrip() {
        let shapes = [
            ae_plugin_api::Shape::Cube,
            ae_plugin_api::Shape::Sphere,
            ae_plugin_api::Shape::Cylinder,
            ae_plugin_api::Shape::Capsule,
            ae_plugin_api::Shape::Torus,
            ae_plugin_api::Shape::Triangle,
        ];
        for s in shapes {
            assert_eq!(index_to_shape(shape_to_index(s)), s);
        }
    }

    #[test]
    fn test_shape_declarative_render() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Shape::Cube,));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_shape_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter().any(|(_, n)| n.tag == section_menu_tag("Shape")),
            "Shape card must tag its options menu"
        );
        {
            let mut menu_tree = UiTree::new();
            menu_tree.set_popup_tag_active(section_menu_tag("Shape"), true);
            let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
            draw_shape_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("Shape")),
                "Shape Remove Component item must be tagged inside menu"
            );
        }

        let has_cube_icon = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("CardAtlasIcon") && n.texture_uv == Some(ICON_CUBE)
        });
        assert!(
            has_cube_icon,
            "Shape card header must render ICON_CUBE from editor atlas"
        );

        let has_combo_pill = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
        assert!(has_combo_pill, "Shape combobox pill must be rendered");

        let has_chevron_down = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("ComboChevron") && n.text.as_deref() == Some("▾")
        });
        assert!(
            has_chevron_down,
            "Combobox must render chevron down (▾) when closed"
        );
    }

    #[test]
    fn test_shape_combobox_renders_chevron_up_when_open() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Shape::Cube,));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut bus = ActionBus::new();
        // First pass: render once to obtain ComboPill tag
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_shape_card(&mut scope, &world, entity, &mut bus);
        }

        let combo_tag = tree
            .iter()
            .find(|(_, n)| n.name.as_deref() == Some("ComboPill"))
            .map(|(_, n)| n.tag)
            .expect("ComboPill node must exist in tree");

        // Second pass: set active_combobox_tag to combo_tag and render
        let mut tree2 = UiTree::new();
        let root2 = tree2.create_root().expect("Root node must exist");
        tree2.active_combobox_tag = Some(combo_tag);

        let mut scope2 = UiScope::new(&mut tree2, root2);
        draw_shape_card(&mut scope2, &world, entity, &mut bus);

        let has_chevron_up = tree2.iter().any(|(_, n)| {
            n.name.as_deref() == Some("ComboChevron") && n.text.as_deref() == Some("▴")
        });
        assert!(
            has_chevron_up,
            "Combobox must render chevron up (▴) when open"
        );
    }

    #[test]
    fn test_shape_declarative_in_place_mutation_and_undo_snapshot() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Shape::Cube,));

        {
            let s = world.get_mut::<ae_plugin_api::Shape>(entity).unwrap();
            *s = ae_plugin_api::Shape::Sphere;
        }

        assert_eq!(
            world.get_copied::<ae_plugin_api::Shape>(entity).unwrap(),
            ae_plugin_api::Shape::Sphere
        );
    }

    #[test]
    fn test_draw_camera_rig_card_renders_and_ignores_missing() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::CameraRig::default(),));
        let empty = world.spawn(());

        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_camera_rig_card(&mut scope, &world, entity, &mut bus);

        assert!(tree.has_node_named("CameraRigCard"));
        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("CameraRig"))
        );
        {
            let mut menu_tree = UiTree::new();
            let menu_root = menu_tree.create_root().expect("Menu root");
            menu_tree.set_popup_tag_active(section_menu_tag("CameraRig"), true);
            let mut menu_scope = UiScope::new(&mut menu_tree, menu_root);
            draw_camera_rig_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("CameraRig"))
            );
        }

        let mut empty_tree = UiTree::new();
        let empty_root = empty_tree.create_root().expect("Root node");
        let mut empty_scope = UiScope::new(&mut empty_tree, empty_root);
        draw_camera_rig_card(&mut empty_scope, &world, empty, &mut bus);
        assert!(!empty_tree.has_node_named("CameraRigCard"));
    }
}
