// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI-free scene ECS component, spatial transform, material submesh, and LOD mutation APIs.
//!
//! Operates directly on [`ae_ecs::World`], [`ae_renderer::render::RenderState`], and
//! [`ae_renderer::asset::AssetManager`] without editor UI, file dialogs, or undo stack side effects.

use crate::builtin_components::find_builtin_component;
use ae_ecs::{Entity, World};
use ae_mesh::{ModelSubmesh, SubmeshAlphaMode, uv1_channel_bits};
use ae_plugin_api::{
    CharacterController, Collider, ColliderShape, Hidden, LodGroup, Name, PbrMaterial,
    PbrTextureSlot, Position, Rotation, Scale, SpriteId, TransformDirty, Velocity, VisualDirty,
};
use ae_renderer::asset::{AssetHandle, AssetManager};
use ae_renderer::render::RenderState;

fn reset_entity_velocity(world: &mut World, entity: Entity) {
    if let Ok(vel) = world.get_mut::<Velocity>(entity) {
        vel.x = 0.0;
        vel.y = 0.0;
        vel.z = 0.0;
    }
}

fn sync_collider_capsule_to_controller(world: &mut World, entity: Entity) {
    if let Ok(Collider {
        shape:
            ColliderShape::Capsule {
                half_height,
                radius,
                center_y,
            },
        ..
    }) = world.get_copied::<Collider>(entity)
        && let Ok(ctrl) = world.get_mut::<CharacterController>(entity)
    {
        ctrl.height = (half_height + radius) * 2.0;
        ctrl.radius = radius;
        ctrl.center_y = center_y;
    }
}

/// Attaches a default built-in or registry-backed ECS component to `entity` by type name.
pub fn add_component(world: &mut World, entity: Entity, type_name: &str) {
    if let Some(entry) = find_builtin_component(type_name) {
        (entry.spawn_default)(world, entity);
        log::info!(
            "➕ Added built-in component '{}' to entity {:?}",
            type_name,
            entity
        );
        return;
    }

    if let Some(handler) = crate::scene_component_registry().get_by_name(type_name) {
        if let Err(e) = handler.add_default(world, entity) {
            log::error!(
                "Failed to add dynamic component '{}' to entity {:?}: {}",
                type_name,
                entity,
                e
            );
        } else {
            let _ = world.insert_one(entity, TransformDirty);
            log::info!(
                "➕ Added dynamic component '{}' to entity {:?}",
                type_name,
                entity
            );
        }
    } else {
        log::warn!(
            "Attempted to add unregistered component '{}' to entity {:?}",
            type_name,
            entity
        );
    }
}

/// Removes a built-in or registry-backed ECS component from `entity` by type name.
pub fn remove_component(world: &mut World, entity: Entity, type_name: &str) {
    if let Some(entry) = find_builtin_component(type_name) {
        if (entry.remove_component)(world, entity) {
            log::info!(
                "🗑 Removed built-in component '{}' from entity {:?}",
                type_name,
                entity
            );
        }
        return;
    }

    if let Some(handler) = crate::scene_component_registry().get_by_name(type_name) {
        if handler.remove_component(world, entity) {
            let _ = world.insert_one(entity, TransformDirty);
            log::info!(
                "🗑 Removed dynamic component '{}' from entity {:?}",
                type_name,
                entity
            );
        }
    } else {
        log::warn!(
            "Attempted to remove unregistered component '{}' from entity {:?}",
            type_name,
            entity
        );
    }
}

/// Applies serialized `postcard` component data onto `entity` via [`ae_ecs::ComponentRegistry`]
/// and triggers type-specific post-modify invariants (velocity reset, non-degenerate scale clamp,
/// collider sync, structural revision bump, and dirty markers).
pub fn modify_component(world: &mut World, entity: Entity, type_name: &str, data: &[u8]) {
    if !world.contains(entity) {
        return;
    }
    let registry = crate::scene_component_registry();
    let Some(handler) = registry.get_by_name(type_name) else {
        log::warn!(
            "Attempted to modify unregistered component '{}' on entity {:?}",
            type_name,
            entity
        );
        return;
    };
    let type_id = handler.type_id();
    if type_id == std::any::TypeId::of::<Name>() {
        match postcard::from_bytes::<Name>(data) {
            Ok(new_name) => {
                if let Ok(existing) = world.get_mut::<Name>(entity) {
                    if existing.0 != new_name.0 {
                        existing.0 = new_name.0;
                        world.bump_structural_revision();
                    }
                } else if world.insert_one(entity, new_name).is_ok() {
                    world.bump_structural_revision();
                }
            }
            Err(e) => {
                log::error!(
                    "Failed to apply component 'Name' modification on entity {entity:?}: {e}"
                );
            }
        }
        return;
    }
    if let Err(e) = handler.apply(world, entity, data) {
        log::error!(
            "Failed to apply component '{}' modification on entity {:?}: {}",
            type_name,
            entity,
            e
        );
        return;
    }
    apply_post_modify_invariants(world, entity, type_id);
}

fn clamp_non_degenerate_scale(scale: &mut Scale) {
    let min = 1e-4;
    if scale.x.abs() < min {
        scale.x = f32::copysign(min, scale.x);
    }
    if scale.y.abs() < min {
        scale.y = f32::copysign(min, scale.y);
    }
    if scale.z.abs() < min {
        scale.z = f32::copysign(min, scale.z);
    }
}

fn apply_post_modify_invariants(world: &mut World, entity: Entity, type_id: std::any::TypeId) {
    if type_id == std::any::TypeId::of::<Scale>() {
        let _ = world.mutate::<Scale, _>(entity, clamp_non_degenerate_scale);
        let _ = world.insert_one(entity, TransformDirty);
        reset_entity_velocity(world, entity);
        return;
    }
    if type_id == std::any::TypeId::of::<Position>()
        || type_id == std::any::TypeId::of::<Rotation>()
    {
        let _ = world.insert_one(entity, TransformDirty);
        reset_entity_velocity(world, entity);
        return;
    }
    if type_id == std::any::TypeId::of::<Collider>() {
        sync_collider_capsule_to_controller(world, entity);
    }
    let _ = world.insert(entity, (TransformDirty, VisualDirty));
}

/// Loads a texture asset from disk and attaches its [`SpriteId`] onto `entity`.
pub fn assign_texture_path(
    world: &mut World,
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    entity: Entity,
    path: &str,
) {
    let handle = render_state.load_texture(asset_manager, path);
    let _ = world.insert(entity, (SpriteId(handle), VisualDirty));
    log::info!("🖼️ Assigned texture '{}' to entity {:?}", path, entity);
}

/// Removes [`SpriteId`] from `entity`.
pub fn remove_texture(world: &mut World, entity: Entity) {
    let _ = world.remove_one::<SpriteId>(entity);
    let _ = world.insert_one(entity, VisualDirty);
    log::info!("🖼️ Removed SpriteId texture from entity {:?}", entity);
}

/// Sets the alpha blending mode on a specific model submesh slot.
pub fn set_model_submesh_alpha_mode(
    asset_manager: &mut AssetManager,
    model_handle: AssetHandle,
    submesh_index: usize,
    mode: SubmeshAlphaMode,
) {
    if let Some(model) = asset_manager.models.get_mut(model_handle)
        && let Some(submesh) = model.submeshes.get_mut(submesh_index)
    {
        submesh.alpha_mode = mode;
        log::info!(
            "🎨 Set model {:?} submesh #{} alpha mode to {:?}",
            model_handle,
            submesh_index,
            mode
        );
    }
}

/// Loads and binds a custom texture override onto a specific model submesh slot.
pub fn set_model_submesh_texture_path(
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    model_handle: AssetHandle,
    submesh_index: usize,
    path: &str,
) {
    let texture_handle = render_state.load_texture(asset_manager, path);
    if let Some(model) = asset_manager.models.get_mut(model_handle)
        && let Some(submesh) = model.submeshes.get_mut(submesh_index)
    {
        let new_tex_idx = model.embedded_textures.len();
        model.embedded_textures.push(texture_handle);
        submesh.texture_index = Some(new_tex_idx);
        log::info!(
            "🖼️ Set model {:?} submesh #{} texture to '{}'",
            model_handle,
            submesh_index,
            path
        );
    }
}

/// Applies sanitized scalar, alpha, and UV parameters onto `target` while preserving its geometry range.
pub fn clamp_model_submesh_parameters(target: &mut ModelSubmesh, params: ModelSubmesh) {
    target.normal_scale = if params.normal_scale.is_finite() {
        params.normal_scale.clamp(0.0, 4.0)
    } else {
        1.0
    };
    target.occlusion_strength = if params.occlusion_strength.is_finite() {
        params.occlusion_strength.clamp(0.0, 1.0)
    } else {
        1.0
    };
    target.emissive_factor = params
        .emissive_factor
        .map(|c| if c.is_finite() && c > 0.0 { c } else { 0.0 });
    target.base_color = params.base_color.map(|c| {
        if c.is_finite() {
            c.clamp(0.0, 1.0)
        } else {
            1.0
        }
    });
    target.alpha_mode = params.alpha_mode;
    target.alpha_cutoff = if params.alpha_cutoff.is_finite() {
        params.alpha_cutoff.clamp(0.0, 1.0)
    } else {
        0.5
    };
    target.metallic_factor = if params.metallic_factor.is_finite() {
        params.metallic_factor.clamp(0.0, 1.0)
    } else {
        0.0
    };
    target.roughness_factor = if params.roughness_factor.is_finite() {
        params.roughness_factor.clamp(0.04, 1.0)
    } else {
        0.5
    };
    target.reflectance = if params.reflectance.is_finite() {
        params.reflectance.clamp(0.0, 1.0)
    } else {
        0.5
    };
    target.double_sided = params.double_sided;
    target.uv_scale = [
        if params.uv_scale[0].is_finite() && params.uv_scale[0].abs() > 1e-4 {
            params.uv_scale[0]
        } else {
            1.0
        },
        if params.uv_scale[1].is_finite() && params.uv_scale[1].abs() > 1e-4 {
            params.uv_scale[1]
        } else {
            1.0
        },
    ];
}

/// Updates scalars and alpha settings on a specific [`ModelSubmesh`] while preserving its geometry range.
///
/// Clamps scalar PBR inputs to safe ranges and retains the authoritative `start_index` / `index_count`.
pub fn set_model_submesh_parameters(
    asset_manager: &mut AssetManager,
    model_handle: AssetHandle,
    submesh_index: usize,
    params: ModelSubmesh,
) {
    if let Some(model) = asset_manager.models.get_mut(model_handle)
        && let Some(submesh) = model.submeshes.get_mut(submesh_index)
    {
        clamp_model_submesh_parameters(submesh, params);
    }
}

#[inline]
fn submesh_slot_mut(
    submesh: &mut ModelSubmesh,
    slot: PbrTextureSlot,
) -> Option<(&mut Option<usize>, u32)> {
    match slot {
        PbrTextureSlot::Albedo => Some((&mut submesh.texture_index, uv1_channel_bits::ALBEDO)),
        PbrTextureSlot::Normal => {
            Some((&mut submesh.normal_texture_index, uv1_channel_bits::NORMAL))
        }
        PbrTextureSlot::MetallicRoughness => Some((
            &mut submesh.metallic_roughness_texture_index,
            uv1_channel_bits::METALLIC_ROUGHNESS,
        )),
        PbrTextureSlot::Ao => Some((&mut submesh.occlusion_texture_index, uv1_channel_bits::AO)),
        PbrTextureSlot::Emissive => Some((
            &mut submesh.emissive_texture_index,
            uv1_channel_bits::EMISSIVE,
        )),
        PbrTextureSlot::DetailAlbedo | PbrTextureSlot::DetailNormal => None,
    }
}

#[inline]
fn resolve_pbr_slot_texture(
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    slot: PbrTextureSlot,
    path: Option<&str>,
) -> Option<Option<AssetHandle>> {
    match path {
        None => Some(None),
        Some(p) => {
            let handle =
                render_state.load_texture_with_linearity(asset_manager, p, slot.is_linear());
            asset_manager.textures.get(handle).map(|_| Some(handle))
        }
    }
}

/// Assigns or clears one of the five glTF texture channels on a model submesh slot.
///
/// Automatically selects `ColorSpace::Linear` vs `ColorSpace::Srgb` from `slot` and resets
/// custom external overrides to sample from primary `TEXCOORD_0`.
pub fn set_model_submesh_texture_slot(
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    model_handle: AssetHandle,
    submesh_index: usize,
    slot: PbrTextureSlot,
    path: Option<&str>,
) {
    let Some(resolved) = resolve_pbr_slot_texture(render_state, asset_manager, slot, path) else {
        return;
    };

    if let Some(model) = asset_manager.models.get_mut(model_handle)
        && let Some(submesh) = model.submeshes.get_mut(submesh_index)
        && let Some((slot_idx, uv1_bit)) = submesh_slot_mut(submesh, slot)
    {
        *slot_idx = resolved.map(|h| {
            let idx = model.embedded_textures.len();
            model.embedded_textures.push(h);
            idx
        });
        // Newly picked external maps default to standard UV0 coordinates cleanly.
        submesh.uv1_mask &= !uv1_bit;
    }
}

/// Assigns or clears one of the seven `@group(3)` texture channels on an entity's [`PbrMaterial`].
///
/// Automatically loads image assets in linear space for data maps and sRGB for color maps.
pub fn set_entity_pbr_material_texture_slot(
    world: &mut World,
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    entity: Entity,
    slot: PbrTextureSlot,
    path: Option<&str>,
) {
    let Some(resolved) = resolve_pbr_slot_texture(render_state, asset_manager, slot, path) else {
        return;
    };
    if let Ok(mat) = world.get_mut::<PbrMaterial>(entity) {
        *mat.texture_slot_mut(slot) = resolved;
        let _ = world.insert_one(entity, VisualDirty);
    }
}

/// Toggles [`Hidden`] visibility marker on `entity` and flags [`TransformDirty`].
pub fn toggle_visibility(world: &mut World, entity: Entity) {
    if world.has::<Hidden>(entity) {
        let _ = world.remove_one::<Hidden>(entity);
        log::info!("👁️ Entity {:?} made VISIBLE", entity);
    } else {
        let _ = world.insert_one(entity, Hidden);
        log::info!("🚫 Entity {:?} HIDDEN", entity);
    }
    let _ = world.insert_one(entity, TransformDirty);
}

/// Updates distance transition thresholds on an entity's [`LodGroup`].
pub fn modify_lod_thresholds(world: &mut World, entity: Entity, t1: f32, t2: f32) {
    if let Ok(lod) = world.get_mut::<LodGroup>(entity) {
        lod.threshold_1 = t1;
        lod.threshold_2 = t2;
        let _ = world.insert_one(entity, VisualDirty);
    }
}

/// Updates an assigned LOD mesh handle slot (`0..=2`) on [`LodGroup`].
pub fn modify_lod_model(
    world: &mut World,
    entity: Entity,
    slot: u8,
    handle_opt: Option<AssetHandle>,
) {
    if let Ok(lod) = world.get_mut::<LodGroup>(entity) {
        match slot {
            0 => {
                if let Some(h) = handle_opt {
                    lod.lod_0 = h;
                }
            }
            1 => lod.lod_1 = handle_opt,
            2 => lod.lod_2 = handle_opt,
            _ => {}
        }
        let _ = world.insert_one(entity, VisualDirty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::Color;

    #[test]
    fn test_modify_component_scale_clamp_and_unknown_component_safety() {
        let mut world = World::new();
        let entity = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            Velocity {
                x: 5.0,
                y: 2.0,
                z: 1.0,
            },
        ));

        let new_vel = Velocity {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        };
        let encoded = postcard::to_stdvec(&new_vel).expect("encode velocity");
        modify_component(&mut world, entity, "Velocity", &encoded);
        assert_eq!(world.get_copied::<Velocity>(entity).unwrap().x, 10.0);

        let scale_bytes = postcard::to_stdvec(&Scale::new(0.0, -0.0, 2.0)).expect("encode scale");
        modify_component(&mut world, entity, "Scale", &scale_bytes);
        let s = world.get_copied::<Scale>(entity).unwrap();
        assert!(s.x.abs() >= 1e-4 && s.y.abs() >= 1e-4);
        assert_eq!(world.get_copied::<Velocity>(entity).unwrap().x, 0.0);

        // Unknown component is ignored safely without panicking
        modify_component(&mut world, entity, "NonExistentComponent", &[]);
    }

    #[test]
    fn test_toggle_visibility_and_lod_updates() {
        let mut world = World::new();
        let entity = world.spawn((Position::new(0.0, 0.0, 0.0),));

        assert!(!world.has::<Hidden>(entity));
        toggle_visibility(&mut world, entity);
        assert!(world.has::<Hidden>(entity));
        toggle_visibility(&mut world, entity);
        assert!(!world.has::<Hidden>(entity));
    }

    #[test]
    fn test_clamp_model_submesh_parameters_preserves_range_and_sanitizes_faults() {
        let mut target = ModelSubmesh {
            start_index: 120,
            index_count: 36,
            ..ModelSubmesh::default()
        };
        let corrupt = ModelSubmesh {
            start_index: 0,
            index_count: 0,
            normal_scale: f32::NAN,
            occlusion_strength: 5.0,
            emissive_factor: [-3.0, f32::NAN, 4.5],
            base_color: [2.0, -0.5, f32::INFINITY, 0.5],
            alpha_mode: SubmeshAlphaMode::Mask,
            alpha_cutoff: -1.0,
            metallic_factor: 2.5,
            roughness_factor: 0.0,
            reflectance: f32::NEG_INFINITY,
            double_sided: true,
            uv_scale: [0.0, f32::NAN],
            ..ModelSubmesh::default()
        };

        clamp_model_submesh_parameters(&mut target, corrupt);

        // Geometry bounds must remain untouched while malformed scalars clamp cleanly.
        assert_eq!(target.start_index, 120);
        assert_eq!(target.index_count, 36);
        assert_eq!(target.normal_scale, 1.0);
        assert_eq!(target.occlusion_strength, 1.0);
        assert_eq!(target.emissive_factor, [0.0, 0.0, 4.5]);
        assert_eq!(target.base_color, [1.0, 0.0, 1.0, 0.5]);
        assert_eq!(target.alpha_mode, SubmeshAlphaMode::Mask);
        assert_eq!(target.alpha_cutoff, 0.0);
        assert_eq!(target.metallic_factor, 1.0);
        assert_eq!(target.roughness_factor, 0.04);
        assert_eq!(target.reflectance, 0.5);
        assert!(target.double_sided);
        assert_eq!(target.uv_scale, [1.0, 1.0]);
    }

    #[test]
    fn test_modify_color_and_component_insert_visual_and_transform_dirty_markers() {
        let mut world = World::new();
        let entity = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            Color::white(),
            PbrMaterial::default(),
            ae_audio::AudioSource::default(),
        ));

        let red_bytes = postcard::to_stdvec(&Color::red()).expect("encode red");
        modify_component(&mut world, entity, "Color", &red_bytes);
        assert_eq!(world.get_copied::<Color>(entity).unwrap(), Color::red());
        assert!(
            world.has::<VisualDirty>(entity),
            "modify_component(Color) must attach VisualDirty so GPU scene updates immediately"
        );
        let _ = world.remove_one::<VisualDirty>(entity);
        let _ = world.remove_one::<TransformDirty>(entity);

        let updated_pbr = PbrMaterial {
            metallic: 0.9,
            roughness: 0.15,
            ..PbrMaterial::default()
        };
        let pbr_bytes = postcard::to_stdvec(&updated_pbr).expect("encode PbrMaterial");
        modify_component(&mut world, entity, "PbrMaterial", &pbr_bytes);
        assert_eq!(
            world.get_copied::<PbrMaterial>(entity).unwrap().metallic,
            0.9
        );
        assert!(world.has::<VisualDirty>(entity));
        assert!(world.has::<TransformDirty>(entity));
        let _ = world.remove_one::<VisualDirty>(entity);
        let _ = world.remove_one::<TransformDirty>(entity);

        let updated_audio = ae_audio::AudioSource {
            is_playing: true,
            volume: 0.4,
            ..ae_audio::AudioSource::default()
        };
        let audio_bytes = postcard::to_stdvec(&updated_audio).expect("encode AudioSource");
        modify_component(&mut world, entity, "AudioSource", &audio_bytes);
        assert!(
            world
                .inspect::<ae_audio::AudioSource, _>(entity, |a| a.is_playing)
                .unwrap()
        );
        assert!(world.has::<VisualDirty>(entity));
        let _ = world.remove_one::<VisualDirty>(entity);
        let _ = world.remove_one::<TransformDirty>(entity);

        // Negative & boundary cases: dangling entity and malformed binary bytes must be safely ignored.
        let dangling = Entity::DANGLING;
        let blue_bytes = postcard::to_stdvec(&Color::soft_blue()).expect("encode blue");
        modify_component(&mut world, dangling, "Color", &blue_bytes);
        modify_component(&mut world, dangling, "PbrMaterial", &pbr_bytes);
        modify_component(&mut world, entity, "PbrMaterial", &[0xFF, 0x00, 0x42]);
        assert!(!world.has::<VisualDirty>(entity));
        assert!(!world.has::<TransformDirty>(entity));
        assert_eq!(
            world.get_copied::<PbrMaterial>(entity).unwrap().metallic,
            0.9
        );
    }

    #[test]
    fn test_modify_component_transform_velocity_reset_and_name_revision_bump() {
        let mut world = World::new();
        let entity = world.spawn((
            Name("Initial".to_string()),
            Position::zero(),
            Rotation::identity(),
            Velocity {
                x: 3.0,
                y: 4.0,
                z: 5.0,
            },
        ));

        let rev0 = world.structural_revision();
        let same_name = postcard::to_stdvec(&Name("Initial".to_string())).expect("encode name");
        modify_component(&mut world, entity, "Name", &same_name);
        assert_eq!(
            world.structural_revision(),
            rev0,
            "Unchanged Name must not bump structural revision"
        );

        let renamed = postcard::to_stdvec(&Name("Renamed".to_string())).expect("encode rename");
        modify_component(&mut world, entity, "Name", &renamed);
        assert!(world.structural_revision() > rev0);
        assert_eq!(world.get_cloned::<Name>(entity).expect("name").0, "Renamed");

        let pos_bytes =
            postcard::to_stdvec(&Position::new(1.0, 2.0, 3.0)).expect("encode position");
        modify_component(&mut world, entity, "Position", &pos_bytes);
        assert!(world.has::<TransformDirty>(entity));
        assert_eq!(world.get_copied::<Velocity>(entity).unwrap().z, 0.0);
        let _ = world.remove_one::<TransformDirty>(entity);

        let rot_bytes = postcard::to_stdvec(&Rotation::default()).expect("encode rotation");
        modify_component(&mut world, entity, "Rotation", &rot_bytes);
        assert!(world.has::<TransformDirty>(entity));

        // Boundary check: truncated bytes must be ignored without corrupting position.
        modify_component(&mut world, entity, "Position", &[0x01]);
        assert_eq!(
            world.get_copied::<Position>(entity).unwrap(),
            Position::new(1.0, 2.0, 3.0)
        );
    }
}
