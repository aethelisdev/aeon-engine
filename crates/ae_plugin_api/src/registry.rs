// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standard engine component registrations into [`ae_ecs::ComponentRegistry`].
//!
//! Binds all shared engine POD components (transform, physics, rendering, gameplay, and UI)
//! into a single process-wide [`ae_ecs::ComponentRegistry`] instance without duplicating ECS
//! serialization or reflection machinery outside `ae_ecs`.

use ae_ecs::{ComponentRegistry, TypedComponentHandler};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct CameraRigV1 {
    is_active: bool,
    mode: crate::CameraFollowMode,
    projection: crate::CameraProjectionMode,
    fov_y: f32,
    ortho_scale: f32,
    z_near: f32,
    z_far: f32,
    arm_distance: f32,
    target_offset: [f32; 3],
    follow_offset: [f32; 3],
    sensitivity_scale: f32,
    max_pitch_deg: f32,
    smooth_speed: f32,
    follow_player: bool,
    lock_cursor: bool,
}

#[derive(Deserialize)]
struct SpriteRendererV1 {
    texture: Option<crate::AssetHandle>,
    uv_rect: [f32; 4],
    tint: [f32; 4],
    flip_x: bool,
    flip_y: bool,
    sorting_layer: i32,
    order_in_layer: i32,
    pivot: [f32; 2],
}

/// Registers all core built-in engine components into `registry`.
pub fn register_engine_components(registry: &mut ComponentRegistry) {
    use crate::{components::*, identity::EntityGuid};
    use ae_light::Light;

    registry.register_with_default::<EntityGuid>("EntityGuid", EntityGuid::default);
    registry.register_with_default::<Position>("Position", Position::default);
    registry.register_with_default::<Rotation>("Rotation", Rotation::default);
    registry.register_with_default::<Scale>("Scale", Scale::default);
    registry.register_with_default::<Velocity>("Velocity", Velocity::default);
    registry.register_with_default::<Name>("Name", Name::default);
    registry.register_with_default::<Shape>("Shape", Shape::default);
    registry.register_with_default::<Color>("Color", Color::default);
    registry.register_with_default::<Emissive>("Emissive", Emissive::default);
    registry.register_with_default::<PbrMaterial>("PbrMaterial", PbrMaterial::default);
    registry.register_with_default::<ReflectionProbe>("ReflectionProbe", ReflectionProbe::default);
    registry.register_with_default::<Light>("Light", Light::default);
    registry.register_with_default::<SpriteId>("SpriteId", SpriteId::default);
    registry.register_with_default::<ModelId>("ModelId", ModelId::default);
    registry.register_with_default::<RigidBody>("RigidBody", RigidBody::default);
    registry.register_with_default::<Collider>("Collider", Collider::default);
    registry.register_with_default::<RigidBody2D>("RigidBody2D", RigidBody2D::default);
    registry.register_with_default::<Collider2D>("Collider2D", Collider2D::default);
    registry.register_with_default::<Velocity2D>("Velocity2D", Velocity2D::default);
    registry.register_with_default::<ConstantForce2D>("ConstantForce2D", ConstantForce2D::default);
    registry.register_with_default::<Joint2D>("Joint2D", Joint2D::default);
    registry.register_with_default::<Effector2D>("Effector2D", Effector2D::default);
    registry.register_with_default::<CharacterController2D>(
        "CharacterController2D",
        CharacterController2D::default,
    );
    registry.register_with_default::<Rotator>("Rotator", Rotator::default);
    registry.register_with_default::<MovingPlatform>("MovingPlatform", MovingPlatform::default);
    registry.register_with_default::<TriggerZone>("TriggerZone", TriggerZone::default);
    registry.register_with_default::<DestructibleTarget>(
        "DestructibleTarget",
        DestructibleTarget::default,
    );
    registry.register_with_default::<CharacterAction>("CharacterAction", CharacterAction::default);
    registry.register_with_default::<EphemeralProjectile>(
        "EphemeralProjectile",
        EphemeralProjectile::default,
    );
    registry.register_with_default::<CharacterController>(
        "CharacterController",
        CharacterController::default,
    );
    registry.register_handler(
        TypedComponentHandler::<CameraRig>::with_default("CameraRig", CameraRig::default)
            .with_schema_version(2)
            .with_migration::<CameraRigV1>(1, |v1| CameraRig {
                is_active: v1.is_active,
                mode: v1.mode,
                projection: v1.projection,
                fov_y: v1.fov_y,
                ortho_scale: v1.ortho_scale,
                z_near: v1.z_near,
                z_far: v1.z_far,
                arm_distance: v1.arm_distance,
                target_offset: v1.target_offset,
                follow_offset: v1.follow_offset,
                sensitivity_scale: v1.sensitivity_scale,
                max_pitch_deg: v1.max_pitch_deg,
                smooth_speed: v1.smooth_speed,
                follow_player: v1.follow_player,
                lock_cursor: v1.lock_cursor,
                ..Default::default()
            }),
    );
    registry.register_with_default::<PlayerTag>("PlayerTag", PlayerTag::default);
    registry.register_with_default::<BoundingRadius>("BoundingRadius", BoundingRadius::default);
    registry.register_with_default::<BoundingBox>("BoundingBox", BoundingBox::default);
    registry.register_with_default::<Hidden>("Hidden", Hidden::default);
    registry.register_with_default::<Parent>("Parent", Parent::default);
    registry.register_with_default::<Children>("Children", Children::default);
    registry.register_with_default::<LodGroup>("LodGroup", LodGroup::default);
    registry.register_with_default::<PhysicsMaterialHandle>(
        "PhysicsMaterialHandle",
        PhysicsMaterialHandle::default,
    );
    registry.register_with_default::<PhysicsMaterial>("PhysicsMaterial", PhysicsMaterial::default);
    registry.register_with_default::<TransformDirty>("TransformDirty", TransformDirty::default);
    registry.register_handler(
        TypedComponentHandler::<UiElement>::with_default("UiElement", UiElement::default)
            .with_schema_version(2)
            .with_migration::<UiElementV1>(1, UiElement::from),
    );
    registry.register_with_default::<UiCanvas>("UiCanvas", UiCanvas::default);
    registry.register_with_default::<UiPadding>("UiPadding", UiPadding::default);
    registry
        .register_with_default::<UiSizeConstraint>("UiSizeConstraint", UiSizeConstraint::default);
    registry.register_with_default::<UiAspectRatio>("UiAspectRatio", UiAspectRatio::default);
    registry.register_with_default::<UiRelayoutBoundary>(
        "UiRelayoutBoundary",
        UiRelayoutBoundary::default,
    );
    registry.register_with_default::<UiRenderTransform>(
        "UiRenderTransform",
        UiRenderTransform::default,
    );
    registry.register_with_default::<UiCanvasGroup>("UiCanvasGroup", UiCanvasGroup::default);
    registry.register_with_default::<UiMask>("UiMask", UiMask::default);
    registry.register_with_default::<UiFilterStack>("UiFilterStack", UiFilterStack::default);
    registry.register_with_default::<UiGradient>("UiGradient", UiGradient::default);
    registry.register_with_default::<UiBoxShadow>("UiBoxShadow", UiBoxShadow::default);
    registry.register_with_default::<UiVectorCanvas>("UiVectorCanvas", UiVectorCanvas::default);
    registry.register_with_default::<UiShaderEffect>("UiShaderEffect", UiShaderEffect::default);
    registry.register_with_default::<UiRenderTargetSurface>(
        "UiRenderTargetSurface",
        UiRenderTargetSurface::default,
    );
    registry.register_with_default::<UiRetainedLayer>("UiRetainedLayer", UiRetainedLayer::default);
    registry.register_with_default::<UiParticleEmitter>(
        "UiParticleEmitter",
        UiParticleEmitter::default,
    );
    registry.register_with_default::<UiSafeArea>("UiSafeArea", UiSafeArea::default);
    registry.register_with_default::<UiWorldAnchor>("UiWorldAnchor", UiWorldAnchor::default);
    registry.register_with_default::<UiDirtyFlags>("UiDirtyFlags", UiDirtyFlags::default);
    registry.register_with_default::<UiPrefabInstanceLink>(
        "UiPrefabInstanceLink",
        UiPrefabInstanceLink::default,
    );
    registry.register_with_default::<UiSlot>("UiSlot", UiSlot::default);
    registry.register_with_default::<UiPanel>("UiPanel", UiPanel::default);
    registry.register_with_default::<UiText>("UiText", UiText::default);
    registry.register_with_default::<UiProgressBar>("UiProgressBar", UiProgressBar::default);
    registry.register_with_default::<UiButton>("UiButton", UiButton::default);
    registry.register_with_default::<UiImage>("UiImage", UiImage::default);
    registry.register_with_default::<UiSlider>("UiSlider", UiSlider::default);
    registry.register_with_default::<UiCheckbox>("UiCheckbox", UiCheckbox::default);
    registry.register_with_default::<UiTextInput>("UiTextInput", UiTextInput::default);
    registry.register_with_default::<UiLayoutGroup>("UiLayoutGroup", UiLayoutGroup::default);
    registry.register_with_default::<UiToggleGroup>("UiToggleGroup", UiToggleGroup::default);
    registry.register_with_default::<UiRadioOption>("UiRadioOption", UiRadioOption::default);
    registry.register_with_default::<UiSpinBox>("UiSpinBox", UiSpinBox::default);
    registry.register_with_default::<UiColorPicker>("UiColorPicker", UiColorPicker::default);
    registry.register_with_default::<UiDropdown>("UiDropdown", UiDropdown::default);
    registry.register_with_default::<UiTabs>("UiTabs", UiTabs::default);
    registry.register_with_default::<UiTooltip>("UiTooltip", UiTooltip::default);
    registry.register_with_default::<UiContextMenu>("UiContextMenu", UiContextMenu::default);
    registry.register_with_default::<UiRadialMenu>("UiRadialMenu", UiRadialMenu::default);
    registry.register_with_default::<UiScrollBar>("UiScrollBar", UiScrollBar::default);
    registry.register_with_default::<UiScrollView>("UiScrollView", UiScrollView::default);
    registry.register_with_default::<UiSplitter>("UiSplitter", UiSplitter::default);
    registry.register_with_default::<UiToast>("UiToast", UiToast::default);
    registry.register_with_default::<UiVirtualList>("UiVirtualList", UiVirtualList::default);
    registry.register_with_default::<UiTreeView>("UiTreeView", UiTreeView::default);
    registry.register_with_default::<UiTable>("UiTable", UiTable::default);
    registry.register_with_default::<UiVirtualJoystick>(
        "UiVirtualJoystick",
        UiVirtualJoystick::default,
    );
    registry.register_with_default::<UiActionBar>("UiActionBar", UiActionBar::default);
    registry.register_with_default::<UiKeybindWidget>("UiKeybindWidget", UiKeybindWidget::default);
    registry.register_handler(
        TypedComponentHandler::<SpriteRenderer>::with_default(
            "SpriteRenderer",
            SpriteRenderer::default,
        )
        .with_schema_version(2)
        .with_migration::<SpriteRendererV1>(1, |v1| SpriteRenderer {
            texture: v1.texture,
            uv_rect: v1.uv_rect,
            tint: v1.tint,
            flip_x: v1.flip_x,
            flip_y: v1.flip_y,
            sorting_layer: v1.sorting_layer,
            order_in_layer: v1.order_in_layer,
            pivot: v1.pivot,
            ..Default::default()
        }),
    );
    registry.register_handler(
        TypedComponentHandler::<LineRenderer>::with_default("LineRenderer", LineRenderer::default)
            .with_schema_version(LINE_RENDERER_SCHEMA_VERSION)
            .with_migration::<crate::components::line_renderer::LineRendererV1>(
                1,
                crate::components::line_renderer::LineRendererV1::into_current,
            )
            .with_on_apply(LineRenderer::sync_revision_on_apply),
    );
    registry.register_with_default::<Animator>("Animator", Animator::default);
    registry.register_with_default::<ScriptStack>("ScriptStack", ScriptStack::default);
    registry.register_with_default::<ScriptTag>("ScriptTag", ScriptTag::default);
    registry.register_handler(
        TypedComponentHandler::<PersistAcrossScenes>::with_default(
            "PersistAcrossScenes",
            PersistAcrossScenes::default,
        )
        .with_on_apply(PersistAcrossScenes::preserve_source_guid_on_apply),
    );
}

/// Returns the shared process-wide [`ComponentRegistry`] populated with all core engine components.
pub fn engine_component_registry() -> &'static ComponentRegistry {
    static REGISTRY: OnceLock<ComponentRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = ComponentRegistry::new();
        register_engine_components(&mut registry);
        registry
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntityGuid, PersistAcrossScenes, PersistPolicy};
    use ae_ecs::World;
    use std::collections::HashSet;

    #[test]
    fn test_persist_across_scenes_on_apply_preserves_runtime_source_guid() {
        let registry = engine_component_registry();
        let handler = registry
            .get_by_name("PersistAcrossScenes")
            .expect("PersistAcrossScenes must be registered");
        let mut world = World::new();
        let guid = EntityGuid::from_raw(0x1234_5678_9ABC_DEF0);
        let entity = world.spawn((PersistAcrossScenes {
            policy: PersistPolicy::UniqueBySourceGuid,
            source_guid: Some(guid),
        },));

        // Simulate Inspector/Undo postcard payload where #[serde(skip)] drops `source_guid`.
        let edited = PersistAcrossScenes::allow_duplicate();
        let bytes = postcard::to_stdvec(&edited).expect("serialize");
        handler
            .apply(&mut world, entity, &bytes)
            .expect("apply should succeed");

        let updated = world
            .get_copied::<PersistAcrossScenes>(entity)
            .expect("component must remain present");
        assert_eq!(updated.policy, PersistPolicy::AllowDuplicateRemap);
        assert_eq!(updated.source_guid, Some(guid));
    }

    #[test]
    fn test_component_registry_add_default_and_remove() {
        let registry = engine_component_registry();
        let mut world = World::new();
        let entity = world.spawn(());

        let rotator_handler = registry
            .get_by_name("Rotator")
            .expect("Rotator must be registered");
        assert!(!rotator_handler.has_component(&world, entity));

        rotator_handler
            .add_default(&mut world, entity)
            .expect("add_default must succeed");
        assert!(rotator_handler.has_component(&world, entity));

        assert!(rotator_handler.remove_component(&mut world, entity));
        assert!(!rotator_handler.has_component(&world, entity));
    }

    #[test]
    fn test_component_registry_all_registered_components_support_add_default() {
        let registry = engine_component_registry();
        for handler in registry.handlers() {
            let mut world = World::new();
            let entity = world.spawn(());
            let res = handler.add_default(&mut world, entity);
            assert!(
                res.is_ok(),
                "Component '{}' must support add_default: {:?}",
                handler.type_name(),
                res.err()
            );
            assert!(handler.has_component(&world, entity));
        }
    }

    #[test]
    fn test_component_registry_sprite_renderer_roundtrip() {
        let registry = engine_component_registry();
        let mut world = World::new();
        let entity = world.spawn(());

        let handler = registry
            .get_by_name("SpriteRenderer")
            .expect("SpriteRenderer must be registered in engine registry");

        let sprite = crate::SpriteRenderer {
            enabled: false,
            size: [3.5, 2.0],
            draw_mode: crate::SpriteDrawMode::sliced(0.25, 0.25, 0.25, 0.25),
            tint: [0.2, 0.4, 0.8, 1.0],
            sorting_layer: 10,
            order_in_layer: 5,
            flip_x: true,
            flip_y: false,
            uv_rect: [0.1, 0.2, 0.8, 0.9],
            ..Default::default()
        };
        world
            .insert_one(entity, sprite.clone())
            .expect("insert_one sprite must succeed in test");

        let data = handler
            .capture(&world, entity)
            .expect("capture must succeed for SpriteRenderer");

        let mut target_world = World::new();
        let target_entity = target_world.spawn(());
        handler
            .apply_versioned(
                &mut target_world,
                target_entity,
                handler.schema_version(),
                &data,
            )
            .expect("apply_versioned must succeed for SpriteRenderer");

        let restored = target_world
            .get_cloned::<crate::SpriteRenderer>(target_entity)
            .expect("restored SpriteRenderer must exist");

        assert_eq!(restored, sprite);
    }

    #[test]
    fn test_sprite_renderer_v1_binary_upcasts_to_v2_without_hiding_sprites() {
        #[derive(serde::Serialize)]
        struct LegacyV1Payload {
            texture: Option<crate::AssetHandle>,
            uv_rect: [f32; 4],
            tint: [f32; 4],
            flip_x: bool,
            flip_y: bool,
            sorting_layer: i32,
            order_in_layer: i32,
            pivot: [f32; 2],
        }

        let registry = engine_component_registry();
        let handler = registry
            .get_by_name("SpriteRenderer")
            .expect("SpriteRenderer handler");
        assert_eq!(handler.schema_version(), 2);

        let v1_bytes = postcard::to_stdvec(&LegacyV1Payload {
            texture: None,
            uv_rect: [0.1, 0.2, 0.9, 0.8],
            tint: [0.3, 0.6, 0.9, 1.0],
            flip_x: true,
            flip_y: false,
            sorting_layer: 7,
            order_in_layer: -3,
            pivot: [0.25, 0.75],
        })
        .expect("encode legacy v1 payload");

        let mut world = World::new();
        let ent = world.spawn(());
        handler
            .apply_versioned(&mut world, ent, 1, &v1_bytes)
            .expect("v1 payload must upcast cleanly to v2");

        let restored = world
            .get_cloned::<crate::SpriteRenderer>(ent)
            .expect("upcasted SpriteRenderer");
        assert!(restored.enabled);
        assert_eq!(restored.size, [1.0, 1.0]);
        assert_eq!(restored.draw_mode, crate::SpriteDrawMode::Simple);
        assert_eq!(restored.uv_rect, [0.1, 0.2, 0.9, 0.8]);
        assert_eq!(restored.tint, [0.3, 0.6, 0.9, 1.0]);
        assert!(restored.flip_x);
        assert_eq!(restored.sorting_layer, 7);
        assert_eq!(restored.order_in_layer, -3);
        assert_eq!(restored.pivot, [0.25, 0.75]);

        // Negative boundary: malformed truncated v1 payload must fail cleanly without inserting.
        let bad_ent = world.spawn(());
        assert!(
            handler
                .apply_versioned(&mut world, bad_ent, 1, &[0xFF, 0x00])
                .is_err()
        );
        assert!(!world.has::<crate::SpriteRenderer>(bad_ent));
    }

    #[test]
    fn test_component_registry_type_hashes_are_collision_free() {
        let registry = engine_component_registry();
        let mut seen = HashSet::with_capacity(registry.len());
        for handler in registry.handlers() {
            let hash = ae_ecs::component_type_hash(handler.type_name());
            assert!(
                seen.insert(hash),
                "Duplicate component_type_hash detected for '{}'",
                handler.type_name()
            );
        }
        assert!(registry.get_by_name("EntityGuid").is_some());
        assert!(registry.get_by_name("LodGroup").is_some());
        assert!(registry.get_by_name("PbrMaterial").is_some());

        let mat_handler = registry
            .get_by_name("PbrMaterial")
            .expect("PbrMaterial registered");
        let mut world = World::new();
        let ent = world.spawn((crate::PbrMaterial::metallic([0.9, 0.2, 0.1], 0.85, 0.2),));
        let payload = mat_handler
            .capture(&world, ent)
            .expect("capture PbrMaterial");
        let mut world_dst = World::new();
        let dst = world_dst.spawn(());
        mat_handler
            .apply(&mut world_dst, dst, &payload)
            .expect("apply PbrMaterial");
        assert_eq!(
            world_dst.get_copied::<crate::PbrMaterial>(dst).ok(),
            Some(crate::PbrMaterial::metallic([0.9, 0.2, 0.1], 0.85, 0.2))
        );
    }

    #[test]
    fn test_animator_component_registry_snapshot_postcard_json_and_negative_bounds() {
        use ae_animator::{
            ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, AnimatorEvalOutput,
            BlendCurve, ClipSlotAsset, ConditionMode, InterruptionSource, LayerAsset,
            LayerBlendMode, ParameterAsset, ParameterDefault, RootMotionMode, StableClipId,
            StableLayerId, StableMachineId, StableNodeId, StableParamId, StateAsset,
            StateMachineAsset, StateMotionAsset, TransitionAsset, TransitionBlendMode,
            TransitionConditionAsset, TransitionDestination, TransitionOrigin, compile_controller,
        };

        let registry = engine_component_registry();
        let handler = registry
            .get_by_name("Animator")
            .expect("Animator must be registered in engine_component_registry");

        let p_speed = StableParamId(1);
        let state_with = |guid: StableNodeId, name: &str, clip: StableClipId| StateAsset {
            guid,
            name: name.to_string(),
            motion: StateMotionAsset::Clip(clip),
            speed: 1.0,
            speed_param_guid: None,
            motion_time_param_guid: None,
            cycle_offset: 0.0,
            cycle_offset_param_guid: None,
            mirror: false,
            mirror_param_guid: None,
            looping: true,
            sync_group: None,
            root_motion_mode: RootMotionMode::default(),
            warp_target: None,
            events: Vec::new(),
            event_windows: Vec::new(),
            curves: Vec::new(),
            warp_windows: Vec::new(),
            editor_pos: [0.0, 0.0],
        };

        let ctrl_asset = AnimatorControllerAsset {
            format_version: ANIMATOR_FORMAT_VERSION,
            codec_id: AnimationCodecId::UncompressedF32,
            guid: 4242,
            name: "RegCtrl".to_string(),
            clip_slots: vec![
                ClipSlotAsset {
                    guid: StableClipId(10),
                    name: "Idle".to_string(),
                    default_clip_asset_guid: 1,
                    duration_secs: 1.0,
                },
                ClipSlotAsset {
                    guid: StableClipId(11),
                    name: "Run".to_string(),
                    default_clip_asset_guid: 2,
                    duration_secs: 1.0,
                },
            ],
            parameters: vec![ParameterAsset {
                guid: p_speed,
                name: "Speed".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.0,
                    damp_time: 0.1,
                },
            }],
            curve_names: Vec::new(),
            state_machines: vec![StateMachineAsset {
                guid: StableMachineId(1),
                name: "Root".to_string(),
                entry_state_guid: Some(StableNodeId(1)),
                states: vec![
                    state_with(StableNodeId(1), "Idle", StableClipId(10)),
                    state_with(StableNodeId(2), "Run", StableClipId(11)),
                ],
                transitions: vec![TransitionAsset {
                    origin: TransitionOrigin::State(StableNodeId(1)),
                    destination: TransitionDestination::State(StableNodeId(2)),
                    has_exit_time: false,
                    exit_time: 0.0,
                    duration: 0.2,
                    can_transition_to_self: false,
                    priority: 0,
                    mute: false,
                    solo: false,
                    interruption_source: InterruptionSource::None,
                    ordered_interruption: false,
                    blend_mode: TransitionBlendMode::Crossfade,
                    blend_curve: BlendCurve::Linear,
                    blend_profile: None,
                    conditions: vec![TransitionConditionAsset {
                        param_guid: p_speed,
                        mode: ConditionMode::Greater,
                        threshold: 0.5,
                    }],
                }],
            }],
            layers: vec![LayerAsset {
                guid: StableLayerId(1),
                name: "Base".to_string(),
                root_machine_guid: StableMachineId(1),
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            }],
        };

        let (compiled, diags) = compile_controller(&ctrl_asset);
        assert!(diags.is_empty(), "{diags:?}");
        let overrides = compiled.default_clip_table();
        let pid = compiled.find_param_by_guid(p_speed).expect("param");

        let mut anim = crate::Animator::with_controller(crate::AssetGuid::from_raw(4242))
            .with_override(crate::AssetGuid::from_raw(9999));
        anim.apply_root_motion = true;
        anim.update_interval = 2;
        anim.speed = 1.5;

        let mut out_a = AnimatorEvalOutput::default();
        {
            let rt = anim.ensure_runtime(&compiled);
            rt.set_float(pid, 1.0);
            let dt = 0.05 * 1.5;
            rt.evaluate(&compiled, &overrides, &[], dt, &mut out_a);
            rt.evaluate(&compiled, &overrides, &[], dt, &mut out_a);
        }
        assert!(anim.sync_snapshot(Some(vec![1, 2, 3, 4])));

        // Roundtrip through ECS ComponentRegistry (postcard binary + debug JSON transcode)
        let mut src_world = World::new();
        let src_ent = src_world.spawn((anim.clone(),));
        let bin_bytes = handler
            .capture(&src_world, src_ent)
            .expect("capture Animator binary");
        let debug_json = handler
            .capture_debug_json(&src_world, src_ent)
            .expect("capture Animator json");
        let transcoded_bin = handler
            .transcode_json_to_binary(&debug_json)
            .expect("transcode Animator json -> postcard");

        let mut dst_world = World::new();
        let dst_ent = dst_world.spawn(());
        handler
            .apply_versioned(
                &mut dst_world,
                dst_ent,
                handler.schema_version(),
                &transcoded_bin,
            )
            .expect("apply versioned Animator");

        let mut restored = dst_world
            .get_cloned::<crate::Animator>(dst_ent)
            .expect("restored Animator");
        assert_eq!(restored, anim);
        assert_eq!(
            restored
                .snapshot
                .as_ref()
                .and_then(|s| s.pose_runtime_bytes.as_deref()),
            Some([1u8, 2, 3, 4].as_slice())
        );

        // Next evaluation after restore must match live branch bit-for-bit.
        let mut out_expected = AnimatorEvalOutput::default();
        let mut out_restored = AnimatorEvalOutput::default();
        let dt = anim.effective_dt(0.05);
        anim.ensure_runtime(&compiled)
            .evaluate(&compiled, &overrides, &[], dt, &mut out_expected);
        restored.ensure_runtime(&compiled).evaluate(
            &compiled,
            &overrides,
            &[],
            dt,
            &mut out_restored,
        );
        assert_eq!(out_restored, out_expected);

        // Negative boundary cases: corrupt payload, future snapshot format_version, NaN speed.
        assert!(
            handler
                .apply(&mut dst_world, dst_ent, &[0xFF, 0x00])
                .is_err()
        );
        let mut future_snap = restored.capture_snapshot(None).expect("snap");
        future_snap.format_version = ANIMATOR_FORMAT_VERSION + 10;
        assert!(!restored.restore_snapshot(&future_snap, &compiled));
        restored.speed = f32::NAN;
        assert!((restored.effective_dt(0.1) - 0.1).abs() < 1e-6);
        assert_eq!(restored.effective_dt(f32::NAN), 0.0);
        assert!(!bin_bytes.is_empty());
    }

    #[test]
    fn test_physics_2d_components_registered_and_roundtrip() {
        let registry = engine_component_registry();
        for name in [
            "RigidBody2D",
            "Collider2D",
            "Velocity2D",
            "ConstantForce2D",
            "Joint2D",
            "Effector2D",
            "CharacterController2D",
        ] {
            let handler = registry
                .get_by_name(name)
                .expect("2D physics component must be registered");
            let mut world = World::new();
            let ent = world.spawn(());
            handler.add_default(&mut world, ent).expect("add default");
            assert!(handler.has_component(&world, ent));

            let bytes = handler.capture(&world, ent).expect("capture binary");
            let mut dst = World::new();
            let dst_ent = dst.spawn(());
            handler
                .apply(&mut dst, dst_ent, &bytes)
                .expect("apply binary");
            assert!(handler.has_component(&dst, dst_ent));
            assert!(handler.remove_component(&mut dst, dst_ent));
            assert!(!handler.has_component(&dst, dst_ent));
        }
    }

    #[test]
    fn test_camera_rig_v1_migrates_to_v2_cleanly() {
        #[derive(serde::Serialize)]
        struct LegacyRigV1 {
            is_active: bool,
            mode: crate::CameraFollowMode,
            projection: crate::CameraProjectionMode,
            fov_y: f32,
            ortho_scale: f32,
            z_near: f32,
            z_far: f32,
            arm_distance: f32,
            target_offset: [f32; 3],
            follow_offset: [f32; 3],
            sensitivity_scale: f32,
            max_pitch_deg: f32,
            smooth_speed: f32,
            follow_player: bool,
            lock_cursor: bool,
        }
        let legacy = LegacyRigV1 {
            is_active: true,
            mode: crate::CameraFollowMode::PlanarFollow,
            projection: crate::CameraProjectionMode::Orthographic,
            fov_y: 45.0,
            ortho_scale: 14.0,
            z_near: 0.1,
            z_far: 500.0,
            arm_distance: 6.0,
            target_offset: [0.0, 0.0, 0.0],
            follow_offset: [0.0, 1.0, 10.0],
            sensitivity_scale: 1.0,
            max_pitch_deg: 75.0,
            smooth_speed: 6.0,
            follow_player: true,
            lock_cursor: false,
        };
        let bytes = postcard::to_allocvec(&legacy).expect("serialize legacy v1 CameraRig");
        let handler = engine_component_registry()
            .get_by_name("CameraRig")
            .expect("CameraRig registered");
        let mut world = World::new();
        let ent = world.spawn(());
        handler
            .apply_versioned(&mut world, ent, 1, &bytes)
            .expect("migrate v1 -> v2");
        let rig = world
            .get_copied::<crate::CameraRig>(ent)
            .expect("CameraRig present");
        assert_eq!(rig.mode, crate::CameraFollowMode::PlanarFollow);
        assert_eq!(rig.ortho_scale, 14.0);
        assert!(!rig.bounds_enabled);
        assert_eq!(rig.deadzone_half_extents, [0.0, 0.0]);
        assert!(
            handler
                .apply_versioned(&mut world, ent, 1, &[0xFF])
                .is_err()
        );
    }

    #[test]
    fn test_ui_element_v1_migrates_to_v2_cleanly() {
        let legacy = crate::UiElementV1 {
            anchor: crate::UiAnchor::BottomCenter,
            offset: [12.0, -48.0],
            size: [320.0, 64.0],
            pivot: [0.5, 1.0],
            z_index: 9,
            alpha: 0.8,
            visible: true,
        };
        let bytes = postcard::to_allocvec(&legacy).expect("serialize legacy v1 UiElement");
        let handler = engine_component_registry()
            .get_by_name("UiElement")
            .expect("UiElement registered");
        let mut world = World::new();
        let ent = world.spawn(());
        handler
            .apply_versioned(&mut world, ent, 1, &bytes)
            .expect("migrate v1 -> v2");
        let elem = world
            .get_copied::<crate::UiElement>(ent)
            .expect("UiElement present");
        assert_eq!(
            elem.anchor_preset_exact(),
            Some(crate::UiAnchor::BottomCenter)
        );
        assert_eq!(elem.anchored_position, [12.0, -48.0]);
        assert_eq!(elem.size_delta, [320.0, 64.0]);
        assert_eq!(elem.pivot, [0.5, 1.0]);
        assert_eq!(elem.z_index, 9);
        assert_eq!(elem.alpha, 0.8);
        assert!(elem.visible);
        assert!(elem.raycast_target);
        assert_eq!(elem.hit_test_padding, [0.0; 4]);
        assert!(!elem.ignore_layout);
        assert!(
            handler
                .apply_versioned(&mut world, ent, 1, &[0xFF])
                .is_err()
        );
    }
}
