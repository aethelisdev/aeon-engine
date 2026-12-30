// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Authoritative catalog and ECS attachment/removal handlers for built-in components.
//!
//! Serves as the single source of truth shared by editor component actions and UI menus
//! without coupling ECS reflection/spawning to UI crates.

/// High-level functional domain grouping for built-in and dynamic ECS components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltinComponentCategory {
    /// Skeletal and keyframe animation components.
    Animation,
    /// Positional and ambient audio source components.
    Audio,
    /// Gameplay logic, character controllers, actions, and tags.
    Gameplay,
    /// ECS Scene hierarchy, parenting, and transform components.
    Hierarchy,
    /// Rigidbodies, colliders, and physics materials.
    Physics,
    /// Lights, cameras, meshes, and material renderers.
    Rendering,
    /// In-game 2D UI and HUD designer components.
    UiHud,
    /// Dynamic scripting and custom reflected components.
    CustomDynamic,
}

/// Helper predicate checking if an entity currently owns component `T`.
#[inline]
pub fn has_comp<T: ae_ecs::Component>(world: &ae_ecs::World, entity: ae_ecs::Entity) -> bool {
    world.has::<T>(entity)
}

/// Attaches default component `T` to `entity` and flags `TransformDirty`.
#[inline]
pub fn spawn_comp<T: ae_ecs::Component + Default>(
    world: &mut ae_ecs::World,
    entity: ae_ecs::Entity,
) {
    world
        .insert(entity, (T::default(), ae_plugin_api::TransformDirty))
        .ok();
}

/// Removes component `T` from `entity` and flags `TransformDirty` if removed.
#[inline]
pub fn remove_comp<T: ae_ecs::Component>(
    world: &mut ae_ecs::World,
    entity: ae_ecs::Entity,
) -> bool {
    world
        .remove_one::<T>(entity)
        .is_ok()
        .then(|| {
            world.insert_one(entity, ae_plugin_api::TransformDirty).ok();
        })
        .is_some()
}

/// Attaches [`ae_plugin_api::RigidBody`], ensuring a paired [`ae_plugin_api::Collider`] fitted to
/// any existing [`ae_plugin_api::BoundingBox`] or [`ae_plugin_api::CharacterController`].
#[inline]
pub fn spawn_rigidbody(world: &mut ae_ecs::World, entity: ae_ecs::Entity) {
    world
        .insert_one(entity, ae_plugin_api::RigidBody::default())
        .ok();
    if !world.has::<ae_plugin_api::Collider>(entity) {
        spawn_collider_only(world, entity);
    }
    world.insert_one(entity, ae_plugin_api::TransformDirty).ok();
}

fn fitted_default_collider(
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
) -> ae_plugin_api::Collider {
    if let Ok(ctrl) = world.get_copied::<ae_plugin_api::CharacterController>(entity) {
        return ae_plugin_api::Collider {
            shape: ae_plugin_api::ColliderShape::Capsule {
                half_height: ctrl.capsule_half_height(),
                radius: ctrl.radius,
                center_y: ctrl.center_y,
            },
            ..Default::default()
        };
    }
    let shape = world
        .get_copied::<ae_plugin_api::BoundingBox>(entity)
        .map_or_else(
            |_| ae_plugin_api::Collider::default().shape,
            |b| ae_plugin_api::ColliderShape::fit_box_from_bounds(&b),
        );
    ae_plugin_api::Collider {
        shape,
        ..Default::default()
    }
}

fn spawn_collider_only(world: &mut ae_ecs::World, entity: ae_ecs::Entity) {
    let collider = fitted_default_collider(world, entity);
    world.insert_one(entity, collider).ok();
}

/// Attaches [`ae_plugin_api::Collider`] fitted to any [`ae_plugin_api::BoundingBox`], ensuring a
/// paired default [`ae_plugin_api::RigidBody`].
#[inline]
pub fn spawn_collider(world: &mut ae_ecs::World, entity: ae_ecs::Entity) {
    spawn_collider_only(world, entity);
    if !world.has::<ae_plugin_api::RigidBody>(entity) {
        world
            .insert_one(entity, ae_plugin_api::RigidBody::default())
            .ok();
    }
    world.insert_one(entity, ae_plugin_api::TransformDirty).ok();
}

/// Attaches [`ae_plugin_api::CharacterController`] auto-fitted to any existing
/// [`ae_plugin_api::BoundingBox`] and synchronizes a paired capsule collider if present.
#[inline]
pub fn spawn_character_controller(world: &mut ae_ecs::World, entity: ae_ecs::Entity) {
    let ctrl = world
        .get_copied::<ae_plugin_api::BoundingBox>(entity)
        .map_or_else(
            |_| ae_plugin_api::CharacterController::default(),
            |b| ae_plugin_api::CharacterController::from_bounds(&b),
        );
    world.insert_one(entity, ctrl).ok();
    if let Ok(col) = world.get_mut::<ae_plugin_api::Collider>(entity)
        && let ae_plugin_api::ColliderShape::Capsule {
            ref mut half_height,
            ref mut radius,
            ref mut center_y,
        } = col.shape
    {
        *half_height = ctrl.capsule_half_height();
        *radius = ctrl.radius;
        *center_y = ctrl.center_y;
    }
    world.insert_one(entity, ae_plugin_api::TransformDirty).ok();
}

/// Attaches [`ae_audio::AudioListener`] (unit struct without `Default`) and marks transform dirty.
#[inline]
pub fn spawn_audio_listener(world: &mut ae_ecs::World, entity: ae_ecs::Entity) {
    world
        .insert(
            entity,
            (ae_audio::AudioListener, ae_plugin_api::TransformDirty),
        )
        .ok();
}

/// Dimension visibility scope of a built-in component inside the Editor UI.
///
/// Used by Inspector cards and the `➕ Add Component` menu to hide 3D-only components in 2D mode
/// while keeping all components available in 3D mode (supporting hybrid 2D puzzles inside 3D scenes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComponentDimensionScope {
    /// Available in both 2D and 3D editor modes.
    Both,
    /// Strictly 3D feature; hidden in 2D mode.
    Only3D,
    /// 2D physics/rendering feature; visible in 2D mode and hidden in 3D mode.
    Only2D,
}

/// Static runtime descriptor for an attachable built-in ECS component.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinComponentSpec {
    /// Canonical component type name used for tag hashing and reflection lookup.
    pub component_name: &'static str,
    /// Human-readable display title shown in component menus.
    pub display_title: &'static str,
    /// Functional domain category.
    pub category: BuiltinComponentCategory,
    /// Dimension compatibility scope used when filtering 2D-only editor menus.
    pub dimension: ComponentDimensionScope,
    /// Function pointer testing whether `entity` already owns this component.
    pub has_component: fn(&ae_ecs::World, ae_ecs::Entity) -> bool,
    /// Function pointer attaching the default component onto `entity`.
    pub spawn_default: fn(&mut ae_ecs::World, ae_ecs::Entity),
    /// Function pointer removing this component from `entity`.
    pub remove_component: fn(&mut ae_ecs::World, ae_ecs::Entity) -> bool,
}

impl BuiltinComponentSpec {
    /// Returns `true` when this component should be displayed for the active editor dimension (`is_2d`).
    ///
    /// Hides [`ComponentDimensionScope::Only3D`] entries in 2D mode and
    /// [`ComponentDimensionScope::Only2D`] entries in 3D mode while preserving `Both` entries.
    #[inline]
    #[must_use]
    pub const fn is_visible_in_mode(self, is_2d: bool) -> bool {
        if is_2d {
            !matches!(self.dimension, ComponentDimensionScope::Only3D)
        } else {
            !matches!(self.dimension, ComponentDimensionScope::Only2D)
        }
    }
}

macro_rules! builtin_entry {
    ($name:literal, $title:literal, $cat:ident, $dim:ident, $ty:ty) => {
        BuiltinComponentSpec {
            component_name: $name,
            display_title: $title,
            category: BuiltinComponentCategory::$cat,
            dimension: ComponentDimensionScope::$dim,
            has_component: has_comp::<$ty>,
            spawn_default: spawn_comp::<$ty>,
            remove_component: remove_comp::<$ty>,
        }
    };
}

/// Canonical catalog of all 54 built-in attachable ECS components.
pub const BUILTIN_COMPONENTS: &[BuiltinComponentSpec] = &[
    // 1. Physics Components
    BuiltinComponentSpec {
        component_name: "RigidBody",
        display_title: "RigidBody",
        category: BuiltinComponentCategory::Physics,
        dimension: ComponentDimensionScope::Only3D,
        has_component: has_comp::<ae_plugin_api::RigidBody>,
        spawn_default: spawn_rigidbody,
        remove_component: remove_comp::<ae_plugin_api::RigidBody>,
    },
    BuiltinComponentSpec {
        component_name: "Collider",
        display_title: "3D Collider",
        category: BuiltinComponentCategory::Physics,
        dimension: ComponentDimensionScope::Only3D,
        has_component: has_comp::<ae_plugin_api::Collider>,
        spawn_default: spawn_collider,
        remove_component: remove_comp::<ae_plugin_api::Collider>,
    },
    builtin_entry!(
        "PhysicsMaterial",
        "Physics Material",
        Physics,
        Only3D,
        ae_plugin_api::PhysicsMaterial
    ),
    builtin_entry!(
        "RigidBody2D",
        "2D RigidBody",
        Physics,
        Only2D,
        ae_plugin_api::RigidBody2D
    ),
    builtin_entry!(
        "Collider2D",
        "2D Collider",
        Physics,
        Only2D,
        ae_plugin_api::Collider2D
    ),
    builtin_entry!(
        "Velocity2D",
        "2D Velocity",
        Physics,
        Only2D,
        ae_plugin_api::Velocity2D
    ),
    builtin_entry!(
        "ConstantForce2D",
        "2D Constant Force",
        Physics,
        Only2D,
        ae_plugin_api::ConstantForce2D
    ),
    builtin_entry!(
        "Joint2D",
        "2D Joint",
        Physics,
        Only2D,
        ae_plugin_api::Joint2D
    ),
    builtin_entry!(
        "Effector2D",
        "2D Effector",
        Physics,
        Only2D,
        ae_plugin_api::Effector2D
    ),
    builtin_entry!(
        "CharacterController2D",
        "2D Character Controller",
        Physics,
        Only2D,
        ae_plugin_api::CharacterController2D
    ),
    // 2. Character & Gameplay Components
    BuiltinComponentSpec {
        component_name: "CharacterController",
        display_title: "Character Controller",
        category: BuiltinComponentCategory::Gameplay,
        dimension: ComponentDimensionScope::Only3D,
        has_component: has_comp::<ae_plugin_api::CharacterController>,
        spawn_default: spawn_character_controller,
        remove_component: remove_comp::<ae_plugin_api::CharacterController>,
    },
    builtin_entry!(
        "CharacterAction",
        "CharacterAction",
        Gameplay,
        Only3D,
        ae_plugin_api::CharacterAction
    ),
    builtin_entry!(
        "PlayerTag",
        "Player Tag",
        Gameplay,
        Both,
        ae_plugin_api::PlayerTag
    ),
    builtin_entry!(
        "Velocity",
        "Velocity",
        Gameplay,
        Only3D,
        ae_plugin_api::Velocity
    ),
    builtin_entry!(
        "Rotator",
        "Rotator",
        Gameplay,
        Only3D,
        ae_plugin_api::Rotator
    ),
    builtin_entry!(
        "MovingPlatform",
        "Moving Platform",
        Gameplay,
        Only3D,
        ae_plugin_api::MovingPlatform
    ),
    builtin_entry!(
        "TriggerZone",
        "Trigger Zone",
        Gameplay,
        Only3D,
        ae_plugin_api::TriggerZone
    ),
    builtin_entry!(
        "DestructibleTarget",
        "Destructible Target",
        Gameplay,
        Both,
        ae_plugin_api::DestructibleTarget
    ),
    builtin_entry!(
        "ScriptStack",
        "Script Stack",
        Gameplay,
        Both,
        ae_plugin_api::ScriptStack
    ),
    builtin_entry!(
        "ScriptTag",
        "Script Tag",
        Gameplay,
        Both,
        ae_plugin_api::ScriptTag
    ),
    // 3. Rendering, LOD & Illumination Components
    builtin_entry!(
        "CameraRig",
        "Camera Rig",
        Rendering,
        Both,
        ae_plugin_api::CameraRig
    ),
    builtin_entry!("Light", "Light", Rendering, Only3D, ae_light::Light),
    builtin_entry!(
        "Emissive",
        "Emissive HDR Glow",
        Rendering,
        Only3D,
        ae_plugin_api::Emissive
    ),
    builtin_entry!(
        "PbrMaterial",
        "PBR Surface Material",
        Rendering,
        Only3D,
        ae_plugin_api::PbrMaterial
    ),
    builtin_entry!(
        "ReflectionProbe",
        "Reflection Probe",
        Rendering,
        Only3D,
        ae_plugin_api::ReflectionProbe
    ),
    builtin_entry!(
        "ModelId",
        "3D Model / Mesh",
        Rendering,
        Only3D,
        ae_plugin_api::ModelId
    ),
    builtin_entry!(
        "Shape",
        "3D Shape Primitive",
        Rendering,
        Only3D,
        ae_plugin_api::Shape
    ),
    builtin_entry!(
        "LodGroup",
        "LOD Group",
        Rendering,
        Only3D,
        ae_plugin_api::LodGroup
    ),
    builtin_entry!(
        "LineRenderer",
        "Line Renderer",
        Rendering,
        Both,
        ae_plugin_api::LineRenderer
    ),
    // 4. Skeletal Animation Components
    builtin_entry!(
        "AnimationPlayer",
        "Animation Player",
        Animation,
        Only3D,
        ae_animation::AnimationPlayer
    ),
    // 5. Audio Components
    builtin_entry!(
        "AudioSource",
        "Audio Source",
        Audio,
        Both,
        ae_audio::AudioSource
    ),
    BuiltinComponentSpec {
        component_name: "AudioListener",
        display_title: "Audio Listener",
        category: BuiltinComponentCategory::Audio,
        dimension: ComponentDimensionScope::Only3D,
        has_component: has_comp::<ae_audio::AudioListener>,
        spawn_default: spawn_audio_listener,
        remove_component: remove_comp::<ae_audio::AudioListener>,
    },
    // 6. In-Game 2D UI & HUD Components
    builtin_entry!(
        "UiElement",
        "2D Screen UI Element",
        UiHud,
        Both,
        ae_plugin_api::UiElement
    ),
    builtin_entry!(
        "UiPanel",
        "UI Background Panel",
        UiHud,
        Both,
        ae_plugin_api::UiPanel
    ),
    builtin_entry!(
        "UiText",
        "UI Text Label",
        UiHud,
        Both,
        ae_plugin_api::UiText
    ),
    builtin_entry!(
        "UiProgressBar",
        "UI Progress Bar",
        UiHud,
        Both,
        ae_plugin_api::UiProgressBar
    ),
    builtin_entry!(
        "UiButton",
        "Interactive Button",
        UiHud,
        Both,
        ae_plugin_api::UiButton
    ),
    builtin_entry!(
        "UiImage",
        "UI Sprite Image",
        UiHud,
        Both,
        ae_plugin_api::UiImage
    ),
    builtin_entry!(
        "UiSlider",
        "UI Numeric Slider",
        UiHud,
        Both,
        ae_plugin_api::UiSlider
    ),
    builtin_entry!(
        "UiCheckbox",
        "UI Checkbox",
        UiHud,
        Both,
        ae_plugin_api::UiCheckbox
    ),
    builtin_entry!(
        "UiTextInput",
        "UI Text Input Field",
        UiHud,
        Both,
        ae_plugin_api::UiTextInput
    ),
    builtin_entry!(
        "UiLayoutGroup",
        "UI Layout Group",
        UiHud,
        Both,
        ae_plugin_api::UiLayoutGroup
    ),
    builtin_entry!(
        "UiCanvas",
        "UI Canvas Root",
        UiHud,
        Both,
        ae_plugin_api::UiCanvas
    ),
    builtin_entry!(
        "UiCanvasGroup",
        "UI Canvas Group",
        UiHud,
        Both,
        ae_plugin_api::UiCanvasGroup
    ),
    builtin_entry!(
        "UiSafeArea",
        "UI Safe Area",
        UiHud,
        Both,
        ae_plugin_api::UiSafeArea
    ),
    builtin_entry!(
        "UiWorldAnchor",
        "UI World Anchor",
        UiHud,
        Both,
        ae_plugin_api::UiWorldAnchor
    ),
    builtin_entry!(
        "UiPadding",
        "UI Padding",
        UiHud,
        Both,
        ae_plugin_api::UiPadding
    ),
    builtin_entry!(
        "UiSizeConstraint",
        "UI Size Constraint",
        UiHud,
        Both,
        ae_plugin_api::UiSizeConstraint
    ),
    builtin_entry!(
        "UiAspectRatio",
        "UI Aspect Ratio",
        UiHud,
        Both,
        ae_plugin_api::UiAspectRatio
    ),
    builtin_entry!(
        "UiRelayoutBoundary",
        "UI Relayout Boundary",
        UiHud,
        Both,
        ae_plugin_api::UiRelayoutBoundary
    ),
    builtin_entry!(
        "UiRenderTransform",
        "UI Render Transform",
        UiHud,
        Both,
        ae_plugin_api::UiRenderTransform
    ),
    builtin_entry!(
        "UiDirtyFlags",
        "UI Dirty Flags",
        UiHud,
        Both,
        ae_plugin_api::UiDirtyFlags
    ),
    builtin_entry!(
        "UiPrefabInstanceLink",
        "UI Template Instance Link",
        UiHud,
        Both,
        ae_plugin_api::UiPrefabInstanceLink
    ),
    builtin_entry!(
        "UiSlot",
        "UI Template Slot",
        UiHud,
        Both,
        ae_plugin_api::UiSlot
    ),
];

/// Searches [`BUILTIN_COMPONENTS`] for an entry matching `type_name`.
#[inline]
#[must_use]
pub fn find_builtin_component(type_name: &str) -> Option<&'static BuiltinComponentSpec> {
    BUILTIN_COMPONENTS
        .iter()
        .find(|e| e.component_name == type_name)
}

/// Returns `true` if `type_name` should be displayed in 2D editor menus and inspector cards.
#[inline]
#[must_use]
pub fn is_component_visible_in_2d(type_name: &str) -> bool {
    match type_name {
        "ModelMesh" => false,
        other => find_builtin_component(other).is_none_or(|spec| spec.is_visible_in_mode(true)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_builtin_components_spawn_detect_and_remove() {
        assert_eq!(
            BUILTIN_COMPONENTS.len(),
            54,
            "Built-in catalog must contain exactly 54 attachable ECS components"
        );

        for entry in BUILTIN_COMPONENTS {
            let mut world = ae_ecs::World::new();
            let entity = world.spawn(());

            assert!(
                !(entry.has_component)(&world, entity),
                "Fresh entity must not have component '{}'",
                entry.component_name
            );

            (entry.spawn_default)(&mut world, entity);

            assert!(
                (entry.has_component)(&world, entity),
                "Component '{}' must be detected on entity after spawn_default",
                entry.component_name
            );

            assert!(
                world.has::<ae_plugin_api::TransformDirty>(entity),
                "Component '{}' must flag TransformDirty upon attachment",
                entry.component_name
            );

            let removed = (entry.remove_component)(&mut world, entity);
            assert!(
                removed,
                "Component '{}' must be successfully removed via remove_component",
                entry.component_name
            );

            assert!(
                !(entry.has_component)(&world, entity),
                "Component '{}' must no longer be present on entity after removal",
                entry.component_name
            );
        }
    }

    #[test]
    fn test_rigidbody_and_collider_paired_spawning() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn(());

        spawn_rigidbody(&mut world, entity);
        assert!(world.has::<ae_plugin_api::RigidBody>(entity));
        assert!(world.has::<ae_plugin_api::Collider>(entity));

        let entity2 = world.spawn(());
        spawn_collider(&mut world, entity2);
        assert!(world.has::<ae_plugin_api::Collider>(entity2));
        assert!(world.has::<ae_plugin_api::RigidBody>(entity2));
    }

    #[test]
    fn test_spawn_character_controller_and_collider_fit_bounding_box() {
        let mut world = ae_ecs::World::new();
        let ent = world.spawn((ae_plugin_api::BoundingBox {
            min: [-0.8, 0.0, -0.35],
            max: [0.8, 1.8, 0.35],
        },));

        spawn_character_controller(&mut world, ent);
        let ctrl = world
            .get_copied::<ae_plugin_api::CharacterController>(ent)
            .expect("CharacterController spawned");
        assert!((ctrl.center_y - 0.9).abs() < 1e-6);
        assert!((ctrl.height - 1.8).abs() < 1e-6);
        assert!((ctrl.radius - 0.35).abs() < 1e-6);

        spawn_collider(&mut world, ent);
        let col = world
            .get_copied::<ae_plugin_api::Collider>(ent)
            .expect("Collider spawned");
        match col.shape {
            ae_plugin_api::ColliderShape::Capsule {
                half_height,
                radius,
                center_y,
            } => {
                assert!((center_y - 0.9).abs() < 1e-6);
                assert!((radius - 0.35).abs() < 1e-6);
                assert!((half_height - 0.55).abs() < 1e-6);
            }
            _ => panic!("Expected Capsule fitted to CharacterController"),
        }
    }

    #[test]
    fn test_find_builtin_component_lookup_and_negative_cases() {
        assert_eq!(
            find_builtin_component("RigidBody").map(|e| e.category),
            Some(BuiltinComponentCategory::Physics)
        );
        assert!(find_builtin_component("").is_none());
        assert!(find_builtin_component("DoesNotExist").is_none());
    }

    #[test]
    fn test_component_dimension_visibility_2d_vs_3d() {
        for spec in BUILTIN_COMPONENTS {
            match spec.dimension {
                ComponentDimensionScope::Only2D => {
                    assert!(spec.is_visible_in_mode(true));
                    assert!(!spec.is_visible_in_mode(false));
                }
                ComponentDimensionScope::Only3D => {
                    assert!(!spec.is_visible_in_mode(true));
                    assert!(spec.is_visible_in_mode(false));
                }
                ComponentDimensionScope::Both => {
                    assert!(spec.is_visible_in_mode(true));
                    assert!(spec.is_visible_in_mode(false));
                }
            }
        }
        assert!(!is_component_visible_in_2d("RigidBody"));
        assert!(!is_component_visible_in_2d("Collider"));
        assert!(!is_component_visible_in_2d("CharacterController"));
        assert!(!is_component_visible_in_2d("Light"));
        assert!(!is_component_visible_in_2d("ModelId"));
        assert!(!is_component_visible_in_2d("Shape"));
        assert!(!is_component_visible_in_2d("AnimationPlayer"));

        assert!(is_component_visible_in_2d("Collider2D"));
        assert!(is_component_visible_in_2d("RigidBody2D"));
        assert!(is_component_visible_in_2d("CharacterController2D"));
        assert!(is_component_visible_in_2d("CameraRig"));
        assert!(is_component_visible_in_2d("AudioSource"));
        assert!(is_component_visible_in_2d("CustomScriptComponent"));
    }
}
