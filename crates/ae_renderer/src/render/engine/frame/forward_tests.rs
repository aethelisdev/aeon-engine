// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for forward pass shading mode selection and draw statistics accumulation.

use super::{
    ForwardShadingMode, PrimitiveBatchSpec, record_draw_stats, resolve_forward_shading_mode,
    resolve_material_override,
};
use crate::render::engine::frame::forward_types::{
    is_primitive_palette_eligible, primitive_instance_material_index,
};
use crate::render::types::FrameRenderStats;
use ae_pbr::{Instance, InstanceMaterialIndex, RenderInstanceItem};

#[test]
fn test_wireframe_mode_replaces_solid_lit_pass_when_pipeline_supported() {
    assert_eq!(
        resolve_forward_shading_mode(true, true),
        ForwardShadingMode::Wireframe
    );
    assert_eq!(
        resolve_forward_shading_mode(false, true),
        ForwardShadingMode::Lit
    );
}

#[test]
fn test_wireframe_falls_back_to_lit_when_polygon_mode_line_unsupported() {
    assert_eq!(
        resolve_forward_shading_mode(true, false),
        ForwardShadingMode::Lit
    );
    assert_eq!(
        resolve_forward_shading_mode(false, false),
        ForwardShadingMode::Lit
    );
}

#[test]
fn test_record_draw_stats_tracks_batched_instanced_and_zero_count_boundaries() {
    let mut stats = FrameRenderStats::default();

    // Negative / empty boundary: zero-instance draw must not inflate counters.
    record_draw_stats(&mut stats, 0, 12, 36);
    assert_eq!(stats.draw_calls, 0);
    assert_eq!(stats.triangles, 0);

    record_draw_stats(&mut stats, 1, 12, 36);
    assert_eq!(stats.draw_calls, 1);
    assert_eq!(stats.batched_draw_calls, 1);
    assert_eq!(stats.instanced_draw_calls, 0);
    assert_eq!(stats.triangles, 12);
    assert_eq!(stats.vertices, 36);
    assert_eq!(stats.entities_rendered, 1);

    record_draw_stats(&mut stats, 4, 12, 36);
    assert_eq!(stats.draw_calls, 2);
    assert_eq!(stats.batched_draw_calls, 1);
    assert_eq!(stats.instanced_draw_calls, 1);
    assert_eq!(stats.triangles, 60);
    assert_eq!(stats.vertices, 180);
    assert_eq!(stats.entities_rendered, 5);
}

#[test]
fn test_resolve_material_override_maps_one_based_ids_and_guards_bounds() {
    let mat0 = ae_plugin_api::PbrMaterial::metallic([1.0, 0.0, 0.0], 1.0, 0.2);
    let overrides = [mat0];
    assert!(resolve_material_override(&overrides, 0).is_none());
    assert_eq!(resolve_material_override(&overrides, 1), Some(&mat0));
    assert!(resolve_material_override(&overrides, 2).is_none());
    assert!(resolve_material_override(&[], 1).is_none());
}

#[test]
fn test_primitive_palette_coalescing_and_boundary_safety() {
    let custom_tex = ae_plugin_api::AssetHandle::default();
    let mat_red = ae_plugin_api::PbrMaterial::metallic([1.0, 0.1, 0.1], 0.9, 0.2);
    let mat_blue = ae_plugin_api::PbrMaterial::metallic([0.1, 0.2, 1.0], 0.0, 0.7);
    let mat_double = ae_plugin_api::PbrMaterial {
        double_sided: true,
        ..mat_red
    };
    let mat_tex = ae_plugin_api::PbrMaterial {
        normal_texture: Some(custom_tex),
        ..mat_red
    };
    let overrides = [mat_red, mat_blue, mat_double, mat_tex];

    // Negative / out-of-bounds and texture boundaries must resolve safely to FALLBACK (`0`).
    assert_eq!(
        primitive_instance_material_index(&overrides, 0, None),
        InstanceMaterialIndex::FALLBACK
    );
    assert_eq!(
        primitive_instance_material_index(&overrides, 99, None),
        InstanceMaterialIndex::FALLBACK
    );
    assert!(!is_primitive_palette_eligible(
        &overrides,
        1,
        Some(custom_tex)
    ));
    assert_eq!(
        primitive_instance_material_index(&overrides, 1, Some(custom_tex)),
        InstanceMaterialIndex::FALLBACK
    );
    assert!(!is_primitive_palette_eligible(&overrides, 4, None));
    assert_eq!(
        primitive_instance_material_index(&overrides, 4, None),
        InstanceMaterialIndex::FALLBACK
    );

    // Untextured overrides resolve directly to 1-based palette indices.
    assert!(is_primitive_palette_eligible(&overrides, 1, None));
    assert_eq!(
        primitive_instance_material_index(&overrides, 1, None),
        InstanceMaterialIndex { material_idx: 1 }
    );
    assert_eq!(
        primitive_instance_material_index(&overrides, 2, None),
        InstanceMaterialIndex { material_idx: 2 }
    );

    let make_item =
        |material_id: u32, probe_id: u32, texture: Option<ae_plugin_api::AssetHandle>| {
            RenderInstanceItem {
                instance: Instance::default(),
                world_position: [0.0; 3],
                texture,
                is_mirrored: false,
                material_id,
                probe_id,
            }
        };

    let red = make_item(1, 0, None);
    let blue = make_item(2, 0, None);
    let double = make_item(3, 0, None);
    let textured = make_item(4, 0, None);
    let red_probe = make_item(1, 1, None);
    let red_tex_ov = make_item(1, 0, Some(custom_tex));

    let spec = PrimitiveBatchSpec::from_item(&red, &overrides);
    assert!(spec.same_draw_batch(&blue, &overrides, true));
    assert!(!spec.same_draw_batch(&double, &overrides, true));
    assert!(!spec.same_draw_batch(&textured, &overrides, true));
    assert!(!spec.same_draw_batch(&red_tex_ov, &overrides, true));
    // Forward compares probe_id (splits), while Z-prepass / probe capture ignores probe_id (merges).
    assert!(!spec.same_draw_batch(&red_probe, &overrides, true));
    assert!(spec.same_draw_batch(&red_probe, &overrides, false));

    let mut scratch = crate::render::engine::state::RenderFrameScratch::default();
    scratch.populate_material_palette(&overrides);
    assert_eq!(scratch.material_palette.len(), 5);
    assert_eq!(
        scratch.material_palette[0],
        ae_pbr::PbrMaterialUniform::default()
    );
    assert_eq!(
        scratch.material_palette[1],
        ae_pbr::PbrMaterialUniform::from_component(&mat_red, 0)
    );
    let offset = scratch.push_primitives(&[red, blue, textured], &overrides);
    assert_eq!(offset, 0);
    assert_eq!(
        scratch.all_instance_materials,
        vec![
            InstanceMaterialIndex { material_idx: 1 },
            InstanceMaterialIndex { material_idx: 2 },
            InstanceMaterialIndex::FALLBACK,
        ]
    );
}

#[test]
fn test_indirect_eligibility_command_offsets_and_canonical_remapping() {
    use crate::render::engine::frame::forward_types::{
        indirect_cmd_byte_offset, is_item_indirect_eligible,
    };

    let custom_tex = ae_plugin_api::AssetHandle::default();
    let plain = ae_plugin_api::PbrMaterial::metallic([0.2, 0.8, 0.3], 0.0, 0.5);
    let double = ae_plugin_api::PbrMaterial {
        double_sided: true,
        ..plain
    };
    let textured = ae_plugin_api::PbrMaterial {
        albedo_texture: Some(custom_tex),
        ..plain
    };
    let overrides = [plain, double, textured];

    let mk = |is_mirrored, probe_id, material_id, texture| RenderInstanceItem {
        instance: Instance::default(),
        world_position: [0.0; 3],
        texture,
        is_mirrored,
        material_id,
        probe_id,
    };

    // Eligible: CCW, global probe (0), zero custom textures, back-culled.
    assert!(is_item_indirect_eligible(
        &mk(false, 0, 0, None),
        &overrides
    ));
    assert!(is_item_indirect_eligible(
        &mk(false, 0, 1, None),
        &overrides
    ));
    // Negative / boundary cases rejected into direct fallback path.
    assert!(!is_item_indirect_eligible(
        &mk(true, 0, 1, None),
        &overrides
    ));
    assert!(!is_item_indirect_eligible(
        &mk(false, 2, 1, None),
        &overrides
    ));
    assert!(!is_item_indirect_eligible(
        &mk(false, 0, 2, None),
        &overrides
    ));
    assert!(!is_item_indirect_eligible(
        &mk(false, 0, 3, None),
        &overrides
    ));
    assert!(!is_item_indirect_eligible(
        &mk(false, 0, 1, Some(custom_tex)),
        &overrides
    ));
    // Out-of-bounds material_id resolves cleanly as untextured default override -> eligible.
    assert!(is_item_indirect_eligible(
        &mk(false, 0, 99, None),
        &overrides
    ));

    // Verify 16-byte primitive and 20-byte model indirect byte offsets for Main & Cascade 3.
    assert_eq!(indirect_cmd_byte_offset(0, 6, 1, 16), 16);
    assert_eq!(indirect_cmd_byte_offset(4, 6, 1, 16), 400);
    assert_eq!(indirect_cmd_byte_offset(2, 3, 2, 20), 160);

    // Canonical remapping translates valid untextured overrides and keeps textures/empty at 0.
    let mut scratch = crate::render::engine::state::RenderFrameScratch::default();
    scratch.push_primitives_mapped(
        &[mk(false, 0, 1, None), mk(false, 0, 3, None)],
        &overrides,
        |id, _| id + 10,
    );
    assert_eq!(
        scratch.all_instance_materials,
        vec![
            InstanceMaterialIndex { material_idx: 11 },
            InstanceMaterialIndex::FALLBACK,
        ]
    );
}
