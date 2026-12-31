// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for pure ECS entity spawning helpers and asset handle collection.

use super::*;
use ae_renderer::asset::AssetStorage;

#[test]
fn test_collect_used_asset_handles_covers_models_sprites_and_lods() {
    let mut handle_pool = AssetStorage::<()>::new();
    let m_primary = handle_pool.insert(());
    let m_lod0 = handle_pool.insert(());
    let m_lod1 = handle_pool.insert(());
    let m_unused = handle_pool.insert(());
    let tex_live = handle_pool.insert(());

    let mut world = World::new();
    assert_eq!(
        garbage_collect_unused_assets(&world, &mut AssetManager::new()),
        (0, 0)
    );

    world.spawn((ModelId(m_primary), SpriteId(tex_live)));
    world.spawn((LodGroup {
        lod_0: m_lod0,
        lod_1: Some(m_lod1),
        lod_2: None,
        threshold_1: 15.0,
        threshold_2: 45.0,
    },));

    let (used_models, used_textures) = collect_used_asset_handles(&world);
    assert!(used_models.contains(&m_primary));
    assert!(used_models.contains(&m_lod0));
    assert!(used_models.contains(&m_lod1));
    assert!(!used_models.contains(&m_unused));
    assert!(used_textures.contains(&tex_live));
    assert_eq!(used_models.len(), 3);
    assert_eq!(used_textures.len(), 1);
}

#[test]
fn test_resolve_asset_display_name_handles_scene_folder_and_empty_path() {
    assert_eq!(
        resolve_asset_display_name(Path::new("assets/Mech/scene.gltf"), "Model"),
        "Mech"
    );
    assert_eq!(
        resolve_asset_display_name(Path::new("assets/Crate.glb"), "Model"),
        "Crate"
    );
    assert_eq!(
        resolve_asset_display_name(Path::new(""), "Fallback"),
        "Fallback"
    );
}

#[test]
fn test_spawn_sandbox_and_stress_test_zero_boundary() {
    let mut world = World::new();
    assert_eq!(spawn_stress_test_cubes(&mut world, 0), 0);
    assert_eq!(world.len(), 0);

    let player = spawn_phase1_sandbox(&mut world);
    assert!(world.contains(player));
    assert!(world.has::<PlayerTag>(player));
    assert!(world.len() >= 10);
}

#[test]
fn test_resolve_unique_entity_name_deduplicates_and_handles_empty_base() {
    let mut world = World::new();
    assert_eq!(resolve_unique_entity_name(&world, ""), "Asset");
    assert_eq!(resolve_unique_entity_name(&world, "Crate"), "Crate");

    world.spawn((Name("Crate".to_string()),));
    assert_eq!(resolve_unique_entity_name(&world, "Crate"), "Crate 1");

    world.spawn((Name("Crate 1".to_string()),));
    assert_eq!(resolve_unique_entity_name(&world, "Crate"), "Crate 2");
}

#[test]
fn test_collect_used_asset_handles_preserves_pbr_material_slots() {
    let mut handle_pool = AssetStorage::<()>::new();
    let tex_albedo = handle_pool.insert(());
    let tex_normal = handle_pool.insert(());
    let tex_mr = handle_pool.insert(());
    let tex_ao = handle_pool.insert(());
    let tex_emissive = handle_pool.insert(());
    let tex_detail_albedo = handle_pool.insert(());
    let tex_detail_normal = handle_pool.insert(());

    let mut world = World::new();
    world.spawn((ae_plugin_api::PbrMaterial {
        albedo_texture: Some(tex_albedo),
        normal_texture: Some(tex_normal),
        metallic_roughness_texture: Some(tex_mr),
        ao_texture: Some(tex_ao),
        emissive_texture: Some(tex_emissive),
        detail_albedo_texture: Some(tex_detail_albedo),
        detail_normal_texture: Some(tex_detail_normal),
        ..Default::default()
    },));

    let (_used_models, used_textures) = collect_used_asset_handles(&world);
    for tex in [
        tex_albedo,
        tex_normal,
        tex_mr,
        tex_ao,
        tex_emissive,
        tex_detail_albedo,
        tex_detail_normal,
    ] {
        assert!(
            used_textures.contains(&tex),
            "Active PbrMaterial texture handle must be retained by GC"
        );
    }
    assert_eq!(used_textures.len(), 7);
}

#[test]
fn test_collect_used_asset_handles_retains_line_renderer_texture() {
    let mut handle_pool = AssetStorage::<()>::new();
    let tex_line = handle_pool.insert(());

    let mut world = World::new();
    world.spawn((ae_plugin_api::LineRenderer {
        texture: Some(tex_line),
        ..Default::default()
    },));

    let (_used_models, used_textures) = collect_used_asset_handles(&world);
    assert!(
        used_textures.contains(&tex_line),
        "Active LineRenderer texture handle must be retained by GC"
    );
    assert_eq!(used_textures.len(), 1);
}

#[test]
fn test_collect_used_shader_handles_retains_line_custom_shader() {
    let mut handle_pool = AssetStorage::<()>::new();
    let custom_sh = handle_pool.insert(());
    let unused_sh = handle_pool.insert(());
    let mut world = World::new();
    world.spawn((ae_plugin_api::LineRenderer {
        custom_shader: Some(custom_sh),
        ..Default::default()
    },));
    let used = collect_used_shader_handles(&world);
    assert!(used.contains(&custom_sh));
    assert!(!used.contains(&unused_sh));
    assert_eq!(used.len(), 1);
}

#[test]
fn test_asset_manager_shader_ref_count_and_sweep() {
    let mut handle_pool = AssetStorage::<()>::new();
    let live = handle_pool.insert(());
    let mut mgr = AssetManager::new();
    assert_eq!(mgr.shader_ref_count(live), 0);
    assert!(!mgr.release_shader(live));
    assert_eq!(
        mgr.sweep_unused_shaders(&std::collections::HashSet::new()),
        0
    );
    assert_eq!(garbage_collect_unused_shaders(&World::new(), &mut mgr), 0);
}

#[test]
fn test_release_entity_assets_releases_line_texture_and_shader_safely() {
    let mut world = World::new();
    let mut pool = AssetStorage::<()>::new();
    let tex = pool.insert(());
    let shader = pool.insert(());
    let mut mgr = AssetManager::new();
    let ent = world.spawn((ae_plugin_api::LineRenderer {
        texture: Some(tex),
        custom_shader: Some(shader),
        ..Default::default()
    },));
    // Must not panic or leave ref counts positive on missing/unretained handles.
    crate::streaming::release_entity_assets(&world, &mut mgr, ent);
    assert_eq!(mgr.texture_ref_count(tex), 0);
    assert_eq!(mgr.shader_ref_count(shader), 0);
}

#[test]
fn test_garbage_collect_prunes_stale_path_maps() {
    let mut pool = AssetStorage::<()>::new();
    let dead_model = pool.insert(());
    let dead_tex = pool.insert(());

    let mut manager = AssetManager::new();
    manager
        .model_path_map
        .insert(std::path::PathBuf::from("assets/dead.glb"), dead_model);
    manager
        .texture_path_map
        .insert(std::path::PathBuf::from("assets/dead.png"), dead_tex);

    let world = World::new();
    let _ = garbage_collect_unused_assets(&world, &mut manager);

    assert!(
        manager.model_path_map.is_empty(),
        "GC must remove stale model_path_map entries pointing to missing handles"
    );
    assert!(
        manager.texture_path_map.is_empty(),
        "GC must remove stale texture_path_map entries pointing to missing handles"
    );
}

#[test]
fn test_spawn_sprite_entity_attaches_sprite_id_and_sprite_renderer() {
    let mut textures = AssetStorage::<()>::new();
    let tex = textures.insert(());
    let mut world = World::new();
    let mut assets = AssetManager::new();

    let ent = spawn_sprite_entity(
        &mut world,
        &mut assets,
        SpriteSpawnDesc {
            texture_id: tex,
            name_override: Some("Citadel_Emblem".to_string()),
            position: [1.0, 2.0, 3.0],
        },
    );

    assert_eq!(world.get_copied::<SpriteId>(ent).ok(), Some(SpriteId(tex)));
    let sr = world
        .get_cloned::<ae_2d::components::SpriteRenderer>(ent)
        .expect("spawn_sprite_entity must attach SpriteRenderer for 2D/3D parity");
    assert_eq!(sr.texture, Some(tex));

    // Negative boundary: unbacked fallback handle still uses safe finite unit scale and is not retained.
    let scale = world.get_copied::<Scale>(ent).expect("Scale attached");
    assert_eq!([scale.x, scale.y, scale.z], [1.0, 1.0, 1.0]);
    assert_eq!(assets.texture_ref_count(tex), 0);
}

fn block_immediate<F: std::future::Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    match fut.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(out) => out,
        std::task::Poll::Pending => panic!("wgpu synchronous future stayed pending"),
    }
}

fn try_create_test_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_immediate(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .ok()?;
    block_immediate(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("ae_scene spawning regression test device"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .ok()
}

fn make_test_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source_path: &str,
) -> ae_renderer::render::TextureAsset {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test_sprite_tex"),
        size: wgpu::Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        tex.as_image_copy(),
        &[255, 0, 0, 255, 0, 255, 0, 255],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test_sprite_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    multisampled: false,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test_sprite_bg"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });
    ae_renderer::render::TextureAsset {
        view,
        sampler,
        bind_group,
        revision: 1,
        source_path: source_path.to_string(),
        width: 2,
        height: 1,
    }
}

fn make_test_model(
    device: &wgpu::Device,
    source_path: &str,
    default_texture: Option<AssetHandle>,
) -> ae_renderer::render::ModelAsset {
    let empty_buf = |label: &str| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: 16,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX,
            mapped_at_creation: false,
        })
    };
    ae_renderer::render::ModelAsset {
        vertex_buffer: empty_buf("test_vb"),
        index_buffer: empty_buf("test_ib"),
        num_indices: 0,
        source_path: source_path.to_string(),
        min: [-1.0, -1.0, -1.0],
        max: [1.0, 1.0, 1.0],
        raw_vertices: Vec::new(),
        raw_indices: Vec::new(),
        raw_skin_vertices: Vec::new(),
        morph_targets: Default::default(),
        gpu_deform: None,
        gpu_vertices: Vec::new(),
        skeleton: None,
        animations: Vec::new(),
        default_texture,
        embedded_textures: Vec::new(),
        submeshes: Vec::new(),
    }
}

#[test]
fn test_play_edit_exit_cycle_preserves_spawned_sprite_and_model_refcounts() {
    let Some((device, queue)) = try_create_test_device() else {
        return;
    };
    let mut assets = AssetManager::new();
    let tex_path = std::path::PathBuf::from("Content/Sprites/assassin_rig.png");
    let model_path = std::path::PathBuf::from("Content/Models/prop.glb");
    let tex = assets
        .textures
        .insert(make_test_texture(&device, &queue, "assassin_rig.png"));
    assets.texture_path_map.insert(tex_path.clone(), tex);
    let model_tex = assets
        .textures
        .insert(make_test_texture(&device, &queue, "prop_albedo.png"));
    let model = assets
        .models
        .insert(make_test_model(&device, "prop.glb", Some(model_tex)));
    assets.model_path_map.insert(model_path.clone(), model);

    let mut world = World::new();
    let sprite_ent = spawn_sprite_entity(
        &mut world,
        &mut assets,
        SpriteSpawnDesc {
            texture_id: tex,
            name_override: Some("AssassinRigPreview".to_string()),
            position: [0.0, 0.0, 0.0],
        },
    );
    let _model_ent = spawn_model_entity(
        &mut world,
        &mut assets,
        ModelSpawnDesc {
            model_id: model,
            name_override: Some("Prop".to_string()),
            position: [2.0, 0.0, 0.0],
            source_path_override: None,
            apply_fbx_axis_fix: false,
        },
    );

    // Golden aspect ratio (2x1 texture -> scale.x == 2.0) and retained refcounts on spawn.
    let scale = world
        .get_copied::<Scale>(sprite_ent)
        .expect("Scale attached");
    assert!((scale.x - 2.0).abs() < 1e-6);
    assert_eq!(assets.texture_ref_count(tex), 1);
    assert_eq!(assets.model_ref_count(model), 1);
    assert_eq!(assets.texture_ref_count(model_tex), 1);

    let mut pins = crate::StagingAssetPins::new();
    for _cycle in 0..2 {
        assert_eq!(pins.pin_world_entities(&world, &mut assets), 3);
        assert_eq!(assets.texture_ref_count(tex), 2);
        assert_eq!(assets.model_ref_count(model), 2);
        assert_eq!(assets.texture_ref_count(model_tex), 2);

        assets.begin_preload_guard();
        let despawned = crate::scene_scope::despawn_scene_entities(
            &mut world,
            &mut assets,
            crate::scene_scope::SceneDespawnTarget::All,
        );
        assert_eq!(despawned.len(), 2);
        assert_eq!(assets.texture_ref_count(tex), 1);
        assert_eq!(assets.model_ref_count(model), 1);
        assert_eq!(assets.texture_ref_count(model_tex), 1);

        // Simulate `EditorState::restore_scene` re-spawning raw handles before `retain_world_entities`.
        world.spawn((SpriteId(tex),));
        world.spawn((ModelId(model), SpriteId(model_tex)));
        crate::streaming::retain_world_entities(&world, &mut assets);
        pins.release_all(&mut assets);
        assert_eq!(assets.end_preload_guard(), (0, 0, 0));

        assert_eq!(assets.texture_ref_count(tex), 1);
        assert_eq!(assets.model_ref_count(model), 1);
        assert_eq!(assets.texture_ref_count(model_tex), 1);
        assert!(assets.textures.get(tex).is_some());
        assert!(assets.models.get(model).is_some());
        assert!(assets.texture_path_map.contains_key(&tex_path));
        assert!(assets.model_path_map.contains_key(&model_path));
    }

    // Negative boundary: dropping last entity reference evicts unpinned assets only once guard ends.
    assets.begin_preload_guard();
    let _ = crate::scene_scope::despawn_scene_entities(
        &mut world,
        &mut assets,
        crate::scene_scope::SceneDespawnTarget::All,
    );
    assert!(assets.textures.get(tex).is_some());
    assert!(assets.models.get(model).is_some());
    assert_eq!(assets.end_preload_guard(), (1, 2, 0));
    assert!(assets.textures.get(tex).is_none());
    assert!(assets.models.get(model).is_none());
    assert!(!assets.texture_path_map.contains_key(&tex_path));
    assert!(!assets.model_path_map.contains_key(&model_path));
}
