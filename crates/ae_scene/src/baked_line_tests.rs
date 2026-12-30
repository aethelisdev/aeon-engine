// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::*;
use ae_line::bake_to_model_data;
use ae_plugin_api::{LineRenderMode, LineSpace, Position};

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn test_baked_line_target_local_tangents_alpha_mode_and_raii_round_trip() {
    let line = LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0]],
        space: LineSpace::Local,
        width_multiplier: 0.4,
        render_mode: LineRenderMode::Alpha,
        closed_loop: false,
        ..Default::default()
    };
    let view = LineViewParams::default();
    let src_world = Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0));
    let dst_world = Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0));

    // Baking into target-local space eliminates double-transform (stays centered near x=[0..2]).
    let baked_local = bake_to_model_data_in_space(&line, src_world, dst_world, &view);
    assert!(!baked_local.positions.is_empty());
    assert_eq!(baked_local.tangents.len(), baked_local.positions.len());
    assert!(baked_local.aabb.min.x >= -0.5 && baked_local.aabb.max.x <= 2.5);
    assert!((baked_local.tangents[0][0] - 1.0).abs() < 0.05);

    let (alpha_mode, cutoff) = line_cooked_alpha_mode(&line);
    assert_eq!(alpha_mode, CookedAlphaMode::Blend);
    let cooked = baked_line_to_cooked_mesh_with_mode(&baked_local, alpha_mode, cutoff)
        .expect("cooked alpha mesh");
    assert_eq!(cooked.submeshes[0].alpha_mode, CookedAlphaMode::Blend);

    let guid = EntityGuid::from_raw(0xABCD_1234_5678_90EF_1122_3344_5566_7788);
    let tmp = TempDirGuard(std::env::temp_dir().join(format!("aeon_baked_line_{:x}", guid.0)));
    let (rel, full) = write_cooked_line_to_disk(&tmp.0, guid, &cooked).expect("write cooked line");
    assert!(rel.starts_with(BAKED_LINES_DIR) && rel.ends_with(".aemesh"));
    assert!(full.exists());

    let raw = std::fs::read(&full).expect("read baked file");
    assert!(raw.starts_with(&ae_world::COOKED_MESH_MAGIC));
    let decoded = CookedMesh::decode(&raw).expect("decode CookedMesh");
    let verts = decoded.vertices_as::<Vertex>().expect("cast vertices");
    let idxs = decoded.indices_as_u32().expect("cast indices");
    assert_eq!(verts.len(), baked_local.positions.len());
    assert_eq!(idxs.len(), (baked_local.indices.len() / 3) * 3);
    assert_eq!(decoded.submeshes[0].alpha_mode, CookedAlphaMode::Blend);

    // Negative boundary checks: empty/single-point line produces no mesh and no collider.
    let empty_line = LineRenderer {
        points: vec![[0.0, 0.0, 0.0]],
        ..Default::default()
    };
    let empty_baked = bake_to_model_data(&empty_line, Mat4::IDENTITY, &view);
    assert!(baked_line_to_cooked_mesh(&empty_baked).is_none());
    assert!(save_baked_line_to_disk(&tmp.0, guid, &empty_baked).is_err());
    assert!(bake_line_to_collider_2d_component(&empty_line, Mat4::IDENTITY, 0.1).is_none());

    // Collider2D Polyline honors NaN tolerance safely.
    let col = bake_line_to_collider_2d_component(&line, Mat4::IDENTITY, f32::NAN)
        .expect("bake collider 2d");
    match col.shape {
        ColliderShape2D::Polyline {
            vertices,
            closed,
            edge_radius,
        } => {
            assert_eq!(vertices.len(), 3);
            assert!(!closed);
            assert_eq!(edge_radius, 0.0);
        }
        other => panic!("expected Polyline, got {other:?}"),
    }
}

#[test]
fn test_baked_line_aeworld_document_round_trip_and_refcounted_replace() {
    let guid = EntityGuid::from_raw(0x0102_0304_0506_0708_090A_0B0C_0D0E_0F10);
    let tmp = TempDirGuard(std::env::temp_dir().join(format!("aeon_baked_rt_{:x}", guid.0)));
    let line = LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]],
        space: LineSpace::Local,
        width_multiplier: 0.5,
        ..Default::default()
    };
    let view = LineViewParams::default();
    let baked = bake_to_model_data_in_space(&line, Mat4::IDENTITY, Mat4::IDENTITY, &view);
    let (rel_path, full_path) = save_baked_line_to_disk(&tmp.0, guid, &baked).expect("save baked");
    assert!(full_path.is_file());

    // Encode SceneAssetBinding pointing at Assets/BakedLines/<guid>.aemesh into an .aeworld file.
    let mut world = World::new();
    let mut handle_pool = ae_renderer::asset::AssetStorage::<()>::new();
    let h_a = handle_pool.insert(());
    let h_b = handle_pool.insert(());
    let mut assets = AssetManager::new();
    let entity = world.spawn((guid, Position::new(4.0, 1.0, 0.0)));
    replace_entity_model_refcounted(
        &mut world,
        &mut assets,
        entity,
        h_a,
        ([0.0, -0.25, 0.0], [3.0, 0.25, 0.0]),
    );
    assert_eq!(world.get_copied::<ModelId>(entity).ok(), Some(ModelId(h_a)));
    assert!(world.has::<BoundingRadius>(entity));
    replace_entity_model_refcounted(
        &mut world,
        &mut assets,
        entity,
        h_b,
        ([0.0, -0.5, 0.0], [3.0, 0.5, 0.0]),
    );
    assert_eq!(world.get_copied::<ModelId>(entity).ok(), Some(ModelId(h_b)));

    let binding = ae_world::SceneAssetBinding {
        model_path: Some(rel_path.clone()),
        ..Default::default()
    };
    let mut world_doc = ae_world::WorldDocument::new(guid, false, 64.0);
    let rec = ae_world::EntityRecord {
        guid,
        parent_guid: None,
        components: vec![
            ae_world::ComponentRecord::from_value(
                ae_world::SCENE_ASSET_BINDING_TYPE,
                ae_world::SCENE_ASSET_BINDING_SCHEMA_VERSION,
                &binding,
            )
            .expect("encode binding"),
        ],
    };
    world_doc.persistent_entities.push(rec);
    world_doc
        .register_asset_ref(
            ae_plugin_api::AssetGuid::from_raw(guid.0),
            ae_world::AssetKind::Model,
            &rel_path,
        )
        .expect("register asset ref");
    let archive = world_doc.encode_full().expect("encode WorldDocument");
    let decoded_doc =
        ae_world::WorldDocument::decode_full(&archive, None).expect("decode WorldDocument");
    assert_eq!(decoded_doc.persistent_entities.len(), 1);
    let roundtrip_binding: ae_world::SceneAssetBinding =
        postcard::from_bytes(&decoded_doc.persistent_entities[0].components[0].payload)
            .expect("decode SceneAssetBinding");
    assert_eq!(
        roundtrip_binding.model_path.as_deref(),
        Some(rel_path.as_str())
    );

    let vfs = ae_world::DiskVfsProvider::new(&tmp.0);
    let cooked_bytes =
        ae_world::VfsProvider::read_bytes(&vfs, &rel_path).expect("read baked mesh from VFS");
    assert!(cooked_bytes.starts_with(&ae_world::COOKED_MESH_MAGIC));
    let decoded_mesh = CookedMesh::decode(&cooked_bytes).expect("decode cooked mesh");
    assert_eq!(decoded_mesh.submeshes.len(), 1);
    assert!(decoded_mesh.vertex_count > 0 && decoded_mesh.index_count > 0);
}
