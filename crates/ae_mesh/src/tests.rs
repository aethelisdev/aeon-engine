// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use crate::{
    CUBE_VERTICES, GRID_QUAD_VERTICES, PYRAMID_VERTICES, QUAD_VERTICES, SkinVertex,
    SubmeshAlphaMode, Vertex, apply_skinning_palette, collect_gltf_external_uris,
    compute_aabb_bounding_radius, compute_indexed_tangents, compute_model_auto_scale,
    compute_triangle_list_tangents, fallback_tangent_for_normal, generate_capsule,
    generate_cylinder, generate_sphere, generate_torus, is_fbx_model_path, is_safe_path,
    orthonormalize_tangent, parse_gltf_bytes, parse_gltf_file, parse_gltf_raw_geometry,
};
use std::path::{Path, PathBuf};

#[test]
fn test_primitive_constants_and_generators_bounds() {
    assert_eq!(PYRAMID_VERTICES.len(), 18);
    assert_eq!(CUBE_VERTICES.len(), 36);
    assert_eq!(QUAD_VERTICES.len(), 6);
    assert_eq!(GRID_QUAD_VERTICES.len(), 6);

    let sphere = generate_sphere(12, 16);
    assert_eq!(sphere.len(), 12 * 16 * 6);
    for v in &sphere {
        let r = (v.position[0].powi(2) + v.position[1].powi(2) + v.position[2].powi(2)).sqrt();
        assert!((r - 0.5).abs() < 1e-4, "sphere vertex off radius: {r}");
        assert!(v.normal.iter().all(|c| c.is_finite()));
    }

    let cylinder = generate_cylinder(12);
    assert_eq!(cylinder.len(), 12 * 12);

    let capsule = generate_capsule(8, 6);
    assert!(!capsule.is_empty());

    let torus = generate_torus(8, 6);
    assert_eq!(torus.len(), 8 * 6 * 6);
}

#[test]
fn test_primitive_triangle_winding_matches_outward_normals() {
    let assert_ccw_mesh = |verts: &[Vertex], label: &str| {
        let (tris, rem) = verts.as_chunks::<3>();
        assert!(rem.is_empty(), "{label} must be a triangle list");
        for (tri_idx, tri) in tris.iter().enumerate() {
            let p0 = glam::Vec3::from_array(tri[0].position);
            let p1 = glam::Vec3::from_array(tri[1].position);
            let p2 = glam::Vec3::from_array(tri[2].position);
            let cross = (p1 - p0).cross(p2 - p0);
            let n = glam::Vec3::from_array(tri[0].normal);
            if cross.length_squared() > 1e-10 {
                assert!(
                    cross.dot(n) > 0.0,
                    "{label} triangle {tri_idx} has inverted winding (cross={cross:?}, normal={n:?})"
                );
            }
        }
    };

    assert_ccw_mesh(PYRAMID_VERTICES, "PYRAMID_VERTICES");
    assert_ccw_mesh(CUBE_VERTICES, "CUBE_VERTICES");
    assert_ccw_mesh(GRID_QUAD_VERTICES, "GRID_QUAD_VERTICES");
    assert_ccw_mesh(&generate_sphere(8, 12), "sphere");
    assert_ccw_mesh(&generate_cylinder(12), "cylinder");
    assert_ccw_mesh(&generate_capsule(8, 6), "capsule");
    assert_ccw_mesh(&generate_torus(8, 6), "torus");

    let (quad_tris, quad_rem) = QUAD_VERTICES.as_chunks::<3>();
    assert!(quad_rem.is_empty(), "QUAD_VERTICES must be a triangle list");
    for (tri_idx, tri) in quad_tris.iter().enumerate() {
        let p0 = glam::Vec3::from_array(tri[0].position);
        let p1 = glam::Vec3::from_array(tri[1].position);
        let p2 = glam::Vec3::from_array(tri[2].position);
        let cross = (p1 - p0).cross(p2 - p0);
        let n = glam::Vec3::from_array(tri[0].normal);
        assert!(
            cross.dot(n) > 0.0,
            "QUAD_VERTICES triangle {tri_idx} has inverted winding"
        );
    }
}

#[test]
fn test_degenerate_zero_segment_generators_return_empty_without_nan() {
    assert!(generate_sphere(0, 10).is_empty());
    assert!(generate_sphere(10, 0).is_empty());
    assert!(generate_cylinder(0).is_empty());
    assert!(generate_capsule(0, 6).is_empty());
    assert!(generate_capsule(6, 0).is_empty());
    assert!(generate_torus(0, 6).is_empty());
    assert!(generate_torus(6, 0).is_empty());
}

#[test]
fn test_compute_aabb_bounding_radius_golden_and_faults() {
    // Centered unit cube [-0.5, 0.5]^3: center=origin, half_diag=sqrt(0.75) ~= 0.866 -> clamped to 1.0
    assert_eq!(compute_aabb_bounding_radius([-0.5; 3], [0.5; 3]), 1.0);

    // Shifted box [3..5, 0..0, 0..0]: center=(4,0,0) dist=4.0, half_diag=1.0 -> 5.0
    let radius = compute_aabb_bounding_radius([3.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
    assert!((radius - 5.0).abs() < 1e-5, "got {radius}");

    // Non-finite inputs safely clamp to 1.0
    assert_eq!(compute_aabb_bounding_radius([f32::NAN; 3], [1.0; 3]), 1.0);
    assert_eq!(
        compute_aabb_bounding_radius([0.0; 3], [f32::INFINITY; 3]),
        1.0
    );
}

#[test]
fn test_apply_skinning_palette_transforms_and_ignores_invalid_weights() {
    let skin_verts = [
        SkinVertex {
            bind_position: [1.0, 2.0, 3.0],
            bind_normal: [0.0, 1.0, 0.0],
            bind_tangent: [1.0, 0.0, 0.0, -1.0],
            joint_indices: [0, 99, 0, 0],
            joint_weights: [1.0, 0.0, 0.0, 0.0],
        },
        SkinVertex {
            bind_position: [5.0, 5.0, 5.0],
            bind_normal: [0.0, 0.0, 1.0],
            bind_tangent: [1.0, 0.0, 0.0, 1.0],
            joint_indices: [0, 0, 0, 0],
            joint_weights: [0.0, 0.0, 0.0, 0.0],
        },
    ];
    let mut out = [
        Vertex {
            position: [0.0; 3],
            color: [1.0; 3],
            normal: [0.0; 3],
            uv: [0.0; 2],
            uv1: [0.0; 2],
            tangent: [0.0; 4],
        },
        Vertex {
            position: [9.0, 9.0, 9.0],
            color: [1.0; 3],
            normal: [1.0, 0.0, 0.0],
            uv: [0.0; 2],
            uv1: [0.0; 2],
            tangent: [0.0, 1.0, 0.0, 1.0],
        },
    ];

    let rot_z_90 = glam::Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let translation = glam::Mat4::from_translation(glam::Vec3::new(10.0, -2.0, 0.5));
    let palette = ae_animation::SkinningPalette {
        matrices: vec![ae_animation::JointMatrix::from_mat4(translation * rot_z_90)],
    };

    apply_skinning_palette(&skin_verts, &palette, &mut out);

    // bind_position [1, 2, 3] rotated +90 deg around Z -> [-2, 1, 3], then translated -> [8, -1, 3.5]
    assert!((out[0].position[0] - 8.0).abs() < 1e-5);
    assert!((out[0].position[1] + 1.0).abs() < 1e-5);
    assert!((out[0].position[2] - 3.5).abs() < 1e-5);
    // bind_normal [0, 1, 0] -> [-1, 0, 0]; bind_tangent [1, 0, 0, -1] -> [0, 1, 0, -1]
    assert!((out[0].normal[0] + 1.0).abs() < 1e-5);
    assert!((out[0].tangent[1] - 1.0).abs() < 1e-5);
    assert_eq!(out[0].tangent[3], -1.0);

    // Vertex 1 has zero weight -> left untouched
    assert_eq!(out[1].position, [9.0, 9.0, 9.0]);
    assert_eq!(out[1].tangent, [0.0, 1.0, 0.0, 1.0]);
}

#[test]
fn test_path_security_and_invalid_gltf_inputs() {
    assert!(is_safe_path("models/robot.glb"));
    assert!(is_safe_path("Content/Meshes/crate.gltf"));
    assert!(!is_safe_path(""));
    assert!(!is_safe_path("../secret.glb"));
    assert!(!is_safe_path("models/../../etc/passwd"));
    assert!(!is_safe_path("\\\\remote\\share\\mesh.glb"));
    assert!(!is_safe_path("http://example.com/mesh.glb"));
    assert!(!is_safe_path("models/\0bad.glb"));

    assert!(parse_gltf_file("../blocked.glb", "blocked".into()).is_err());
    assert!(
        parse_gltf_bytes(
            b"not-a-gltf",
            PathBuf::from("bad.glb"),
            "bad.glb",
            String::new()
        )
        .is_err()
    );
    assert!(parse_gltf_raw_geometry(Path::new("nonexistent.txt")).is_none());
}

#[test]
fn test_parse_gltf_bytes_embedded_triangle() {
    // 1-triangle embedded GLTF 2.0 JSON with base64 data URI buffer
    // Positions: (0,0,0), (1,0,0), (0,1,0) -> 36 bytes + 6 bytes u16 indices [0, 1, 2] -> 42 bytes
    let mut bin = Vec::new();
    for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for f in p {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    for i in [0u16, 1, 2] {
        bin.extend_from_slice(&i.to_le_bytes());
    }

    const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::new();
    for chunk in bin.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        b64.push(B64[((n >> 18) & 63) as usize] as char);
        b64.push(B64[((n >> 12) & 63) as usize] as char);
        b64.push(if chunk.len() > 1 {
            B64[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        b64.push(if chunk.len() > 2 {
            B64[(n & 63) as usize] as char
        } else {
            '='
        });
    }

    let gltf_json = format!(
        r#"{{
          "asset": {{ "version": "2.0" }},
          "buffers": [{{ "uri": "data:application/octet-stream;base64,{b64}", "byteLength": 42 }}],
          "bufferViews": [
            {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
            {{ "buffer": 0, "byteOffset": 36, "byteLength": 6 }}
          ],
          "accessors": [
            {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] }},
            {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }}
          ],
          "meshes": [{{
            "primitives": [{{
              "attributes": {{ "POSITION": 0 }},
              "indices": 1
            }}]
          }}],
          "nodes": [{{ "mesh": 0 }}],
          "scenes": [{{ "nodes": [0] }}],
          "scene": 0
        }}"#
    );

    let parsed = parse_gltf_bytes(
        gltf_json.as_bytes(),
        PathBuf::from("tri.gltf"),
        "tri.gltf",
        "Tri".to_string(),
    )
    .expect("valid glTF triangle should parse");

    assert_eq!(parsed.all_vertices.len(), 3);
    assert_eq!(parsed.all_indices, vec![0, 1, 2]);
    assert_eq!(parsed.submeshes.len(), 1);
    assert_eq!(parsed.submeshes[0].alpha_mode, SubmeshAlphaMode::Opaque);
    assert_eq!(parsed.min, [0.0, 0.0, 0.0]);
    assert_eq!(parsed.max, [1.0, 1.0, 0.0]);
}

#[test]
fn test_model_auto_scale_fbx_helper_and_external_uri_collection() {
    assert_eq!(
        compute_model_auto_scale([0.0; 3], [0.001, 0.002, 0.001]),
        1000.0
    );
    assert_eq!(
        compute_model_auto_scale([0.0; 3], [0.02, 0.01, 0.01]),
        100.0
    );
    assert_eq!(compute_model_auto_scale([-1.0; 3], [1.0; 3]), 1.0);
    assert_eq!(compute_model_auto_scale([f32::NAN; 3], [1.0; 3]), 1.0);
    assert_eq!(compute_model_auto_scale([2.0; 3], [1.0; 3]), 1.0);

    assert!(is_fbx_model_path("assets/models/character.fbx"));
    assert!(is_fbx_model_path("MODEL.FBX"));
    assert!(!is_fbx_model_path("assets/models/character.glb"));

    assert!(collect_gltf_external_uris(Path::new("/nonexistent/scene.gltf")).is_none());

    let dir = std::env::temp_dir().join(format!("ae_mesh_uris_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let gltf_path = dir.join("scene.gltf");
    let manifest = r#"{
      "asset": { "version": "2.0" },
      "buffers": [{ "uri": "scene.bin", "byteLength": 12 }],
      "images": [{ "uri": "textures/albedo.png" }]
    }"#;
    std::fs::write(&gltf_path, manifest).expect("write manifest");

    let uris = collect_gltf_external_uris(&gltf_path).expect("collect uris");
    assert_eq!(uris.buffers, vec!["scene.bin".to_string()]);
    assert_eq!(uris.images, vec!["textures/albedo.png".to_string()]);

    let _ = std::fs::remove_dir_all(&dir);
}

fn assert_orthonormal_tangents(verts: &[Vertex], label: &str) {
    for (i, v) in verts.iter().enumerate() {
        let n = glam::Vec3::from_array(v.normal).normalize();
        let t = glam::Vec3::new(v.tangent[0], v.tangent[1], v.tangent[2]);
        assert!(
            t.is_finite(),
            "{label}[{i}] tangent non-finite: {:?}",
            v.tangent
        );
        assert!(
            (t.length() - 1.0).abs() < 1e-4,
            "{label}[{i}] tangent not unit length: {}",
            t.length()
        );
        assert!(
            n.dot(t).abs() < 1e-4,
            "{label}[{i}] tangent not orthogonal to normal (dot={})",
            n.dot(t)
        );
        assert!(
            (v.tangent[3].abs() - 1.0).abs() < 1e-6,
            "{label}[{i}] tangent.w must be +-1, got {}",
            v.tangent[3]
        );
    }
}

#[test]
fn test_vertex_stride_and_mikktspace_primitives_orthonormality() {
    assert_eq!(std::mem::size_of::<Vertex>(), 68);

    for (name, slice) in [
        ("PYRAMID_VERTICES", PYRAMID_VERTICES),
        ("CUBE_VERTICES", CUBE_VERTICES),
        ("GRID_QUAD_VERTICES", GRID_QUAD_VERTICES),
    ] {
        assert_orthonormal_tangents(slice, name);
        let mut recomputed = slice.to_vec();
        compute_triangle_list_tangents(&mut recomputed);
        for (i, (orig, calc)) in slice.iter().zip(recomputed.iter()).enumerate() {
            let dot = orig.tangent[0] * calc.tangent[0]
                + orig.tangent[1] * calc.tangent[1]
                + orig.tangent[2] * calc.tangent[2];
            assert!(
                dot > 0.999 && (orig.tangent[3] - calc.tangent[3]).abs() < 1e-5,
                "{name}[{i}] constant tangent {:?} diverged from MikkTSpace {:?}",
                orig.tangent,
                calc.tangent
            );
        }
    }

    assert_orthonormal_tangents(&generate_sphere(10, 16), "sphere");
    assert_orthonormal_tangents(&generate_cylinder(12), "cylinder");
    assert_orthonormal_tangents(&generate_capsule(10, 6), "capsule");
    assert_orthonormal_tangents(&generate_torus(10, 8), "torus");
}

#[test]
fn test_mikktspace_mirrored_seam_isolation_and_malformed_uv_fallbacks() {
    let mk_vert = |pos: [f32; 3], uv: [f32; 2]| Vertex {
        position: pos,
        color: [1.0; 3],
        normal: [0.0, 0.0, 1.0],
        uv,
        uv1: uv,
        tangent: [0.0; 4],
    };

    // Mirrored UV quad sharing seam vertices (x=0): right triangle (+X tangent), left triangle (-X tangent).
    let mut seam_verts = vec![
        mk_vert([0.0, 0.0, 0.0], [0.5, 1.0]),  // 0: right seam bottom
        mk_vert([1.0, 0.0, 0.0], [1.0, 1.0]),  // 1: right outer bottom
        mk_vert([0.0, 1.0, 0.0], [0.5, 0.0]),  // 2: right seam top
        mk_vert([0.0, 0.0, 0.0], [0.5, 1.0]), // 3: mirrored left seam bottom (same pos/uv, opposite W)
        mk_vert([0.0, 1.0, 0.0], [0.5, 0.0]), // 4: mirrored left seam top
        mk_vert([-1.0, 0.0, 0.0], [1.0, 1.0]), // 5: mirrored left outer bottom (+U goes left!)
    ];
    let seam_indices = [0, 1, 2, 3, 4, 5];
    compute_indexed_tangents(&mut seam_verts, &seam_indices);
    assert_orthonormal_tangents(&seam_verts, "mirrored_seam");
    assert!((seam_verts[0].tangent[0] - 1.0).abs() < 1e-4);
    assert!((seam_verts[3].tangent[0] + 1.0).abs() < 1e-4);
    assert_eq!(seam_verts[0].tangent[3], -1.0);
    assert_eq!(seam_verts[3].tangent[3], 1.0);

    // Degenerate zero-area UVs & out-of-bounds indices must not panic or emit NaNs.
    let mut bad_verts = vec![
        mk_vert([0.0, 0.0, 0.0], [0.5, 0.5]),
        mk_vert([1.0, 0.0, 0.0], [0.5, 0.5]),
        mk_vert([0.0, 1.0, 0.0], [0.5, 0.5]),
    ];
    compute_indexed_tangents(&mut bad_verts, &[0, 1, 2, 0, 1, 999]);
    assert_orthonormal_tangents(&bad_verts, "degenerate_uvs");

    let fb = fallback_tangent_for_normal([f32::NAN, 0.0, 0.0]);
    assert!(fb.iter().all(|c| c.is_finite()));
    let ortho = orthonormalize_tangent([0.0, 1.0, 0.0], [0.0, f32::NAN, 0.0, -1.0]);
    assert!(ortho.iter().all(|c| c.is_finite()));
    assert!((ortho[0] * 0.0 + ortho[1] * 1.0 + ortho[2] * 0.0).abs() < 1e-5);
}

#[test]
fn test_gltf_pbr_channels_and_linear_color_space_classification() {
    // Minimal 1x1 PNG byte slice (68 bytes) packed inside a glTF bufferView so import_slice resolves it.
    let png_1x1_bytes: [u8; 68] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00, 0x00, 0xB5,
        0x1C, 0x0C, 0x02, 0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xFC,
        0xFF, 0x1F, 0x00, 0x03, 0x03, 0x02, 0x00, 0xEF, 0xA2, 0xA7, 0x5B, 0x00, 0x00, 0x00, 0x00,
        0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let mut bin_data = Vec::new();
    for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bin_data.extend_from_slice(&v.to_le_bytes());
    }
    for i in [0u16, 1, 2] {
        bin_data.extend_from_slice(&i.to_le_bytes());
    }
    while bin_data.len() % 4 != 0 {
        bin_data.push(0);
    }
    let png_offset = bin_data.len();
    bin_data.extend_from_slice(&png_1x1_bytes);
    while bin_data.len() % 4 != 0 {
        bin_data.push(0);
    }

    const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded_bin = String::new();
    for chunk in bin_data.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = *chunk.get(1).unwrap_or(&0) as usize;
        let b2 = *chunk.get(2).unwrap_or(&0) as usize;
        let n = (b0 << 16) | (b1 << 8) | b2;
        encoded_bin.push(B64[(n >> 18) & 63] as char);
        encoded_bin.push(B64[(n >> 12) & 63] as char);
        encoded_bin.push(if chunk.len() > 1 {
            B64[(n >> 6) & 63] as char
        } else {
            '='
        });
        encoded_bin.push(if chunk.len() > 2 {
            B64[n & 63] as char
        } else {
            '='
        });
    }

    let gltf_json = format!(
        r#"{{
          "asset": {{ "version": "2.0" }},
          "buffers": [{{
            "uri": "data:application/octet-stream;base64,{encoded_bin}",
            "byteLength": {len}
          }}],
          "bufferViews": [
            {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
            {{ "buffer": 0, "byteOffset": 36, "byteLength": 6 }},
            {{ "buffer": 0, "byteOffset": {png_offset}, "byteLength": {png_len} }}
          ],
          "accessors": [
            {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] }},
            {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }}
          ],
          "images": [
            {{ "bufferView": 2, "mimeType": "image/png" }},
            {{ "bufferView": 2, "mimeType": "image/png" }},
            {{ "bufferView": 2, "mimeType": "image/png" }},
            {{ "bufferView": 2, "mimeType": "image/png" }},
            {{ "bufferView": 2, "mimeType": "image/png" }}
          ],
          "textures": [
            {{ "source": 0 }},
            {{ "source": 1 }},
            {{ "source": 2 }},
            {{ "source": 3 }},
            {{ "source": 4 }}
          ],
          "materials": [{{
            "doubleSided": true,
            "emissiveFactor": [0.2, 0.4, 0.8],
            "emissiveTexture": {{ "index": 4 }},
            "normalTexture": {{ "index": 1, "scale": 0.65 }},
            "occlusionTexture": {{ "index": 3, "strength": 0.4 }},
            "pbrMetallicRoughness": {{
              "baseColorFactor": [0.8, 0.6, 0.4, 1.0],
              "baseColorTexture": {{ "index": 0 }},
              "metallicFactor": 0.9,
              "roughnessFactor": 0.25,
              "metallicRoughnessTexture": {{ "index": 2 }}
            }}
          }}],
          "meshes": [{{
            "primitives": [{{
              "attributes": {{ "POSITION": 0 }},
              "indices": 1,
              "material": 0
            }}]
          }}],
          "nodes": [{{ "mesh": 0 }}],
          "scenes": [{{ "nodes": [0] }}],
          "scene": 0
        }}"#,
        len = bin_data.len(),
        png_offset = png_offset,
        png_len = png_1x1_bytes.len(),
    );

    let parsed = parse_gltf_bytes(
        gltf_json.as_bytes(),
        PathBuf::from("pbr_channels.gltf"),
        "pbr_channels.gltf",
        "PbrChannels".to_string(),
    )
    .expect("valid glTF with PBR textures should parse");

    assert_eq!(parsed.embedded_textures.len(), 5);
    assert_eq!(
        parsed.embedded_textures[0].color_space,
        ae_texture::ColorSpace::Srgb
    );
    assert_eq!(
        parsed.embedded_textures[1].color_space,
        ae_texture::ColorSpace::Linear
    );
    assert_eq!(
        parsed.embedded_textures[2].color_space,
        ae_texture::ColorSpace::Linear
    );
    assert_eq!(
        parsed.embedded_textures[3].color_space,
        ae_texture::ColorSpace::Linear
    );
    assert_eq!(
        parsed.embedded_textures[4].color_space,
        ae_texture::ColorSpace::Srgb
    );

    let sub = &parsed.submeshes[0];
    assert_eq!(sub.texture_index, Some(0));
    assert_eq!(sub.normal_texture_index, Some(1));
    assert!((sub.normal_scale - 0.65).abs() < 1e-6);
    assert_eq!(sub.metallic_roughness_texture_index, Some(2));
    assert_eq!(sub.occlusion_texture_index, Some(3));
    assert!((sub.occlusion_strength - 0.4).abs() < 1e-6);
    assert_eq!(sub.emissive_texture_index, Some(4));
    assert_eq!(sub.emissive_factor, [0.2, 0.4, 0.8]);
    assert!(sub.double_sided);

    // Negative boundary check: 0-image documents must yield empty classification slice cleanly.
    let doc = ::gltf::Document::from_json(::gltf::json::Root::default()).expect("empty root");
    assert!(crate::gltf::classify_gltf_image_color_spaces(&doc, 0).is_empty());
}

#[test]
fn test_gltf_texcoord1_uv1_mask_and_strict_alpha_mode() {
    let encode_b64 = |bytes: &[u8]| -> String {
        const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as usize;
            let b1 = *chunk.get(1).unwrap_or(&0) as usize;
            let b2 = *chunk.get(2).unwrap_or(&0) as usize;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(B64[(n >> 18) & 63] as char);
            out.push(B64[(n >> 12) & 63] as char);
            out.push(if chunk.len() > 1 {
                B64[(n >> 6) & 63] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                B64[n & 63] as char
            } else {
                '='
            });
        }
        out
    };

    let png_1x1_bytes: [u8; 68] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00, 0x00, 0xB5,
        0x1C, 0x0C, 0x02, 0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xFC,
        0xFF, 0x1F, 0x00, 0x03, 0x03, 0x02, 0x00, 0xEF, 0xA2, 0xA7, 0x5B, 0x00, 0x00, 0x00, 0x00,
        0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let mut bin_data = Vec::new();
    for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bin_data.extend_from_slice(&v.to_le_bytes());
    }
    let uv0_offset = bin_data.len();
    for uv in [0.1f32, 0.2, 0.3, 0.4, 0.5, 0.6] {
        bin_data.extend_from_slice(&uv.to_le_bytes());
    }
    let uv1_offset = bin_data.len();
    for uv in [0.9f32, 0.8, 0.7, 0.6, 0.5, 0.4] {
        bin_data.extend_from_slice(&uv.to_le_bytes());
    }
    let idx_offset = bin_data.len();
    for i in [0u16, 1, 2] {
        bin_data.extend_from_slice(&i.to_le_bytes());
    }
    while bin_data.len() % 4 != 0 {
        bin_data.push(0);
    }
    let png_offset = bin_data.len();
    bin_data.extend_from_slice(&png_1x1_bytes);
    while bin_data.len() % 4 != 0 {
        bin_data.push(0);
    }
    let encoded_bin = encode_b64(&bin_data);

    let gltf_json = format!(
        r#"{{
          "asset": {{ "version": "2.0" }},
          "buffers": [{{
            "uri": "data:application/octet-stream;base64,{encoded_bin}",
            "byteLength": {len}
          }}],
          "bufferViews": [
            {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
            {{ "buffer": 0, "byteOffset": {uv0_offset}, "byteLength": 24 }},
            {{ "buffer": 0, "byteOffset": {uv1_offset}, "byteLength": 24 }},
            {{ "buffer": 0, "byteOffset": {idx_offset}, "byteLength": 6 }},
            {{ "buffer": 0, "byteOffset": {png_offset}, "byteLength": {png_len} }}
          ],
          "accessors": [
            {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] }},
            {{ "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2" }},
            {{ "bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2" }},
            {{ "bufferView": 3, "componentType": 5123, "count": 3, "type": "SCALAR" }}
          ],
          "images": [{{ "bufferView": 4, "mimeType": "image/png" }}],
          "textures": [{{ "source": 0 }}],
          "materials": [
            {{
              "alphaMode": "OPAQUE",
              "emissiveTexture": {{ "index": 0, "texCoord": 1 }},
              "occlusionTexture": {{ "index": 0, "texCoord": 1 }},
              "pbrMetallicRoughness": {{
                "baseColorTexture": {{ "index": 0, "texCoord": 0 }},
                "metallicRoughnessTexture": {{ "index": 0, "texCoord": 1 }}
              }}
            }},
            {{
              "alphaMode": "BLEND",
              "pbrMetallicRoughness": {{
                "baseColorTexture": {{ "index": 0, "texCoord": 0 }}
              }}
            }}
          ],
          "meshes": [{{
            "primitives": [
              {{ "attributes": {{ "POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_1": 2 }}, "indices": 3, "material": 0 }},
              {{ "attributes": {{ "POSITION": 0, "TEXCOORD_0": 1 }}, "indices": 3, "material": 1 }}
            ]
          }}],
          "nodes": [{{ "mesh": 0 }}],
          "scenes": [{{ "nodes": [0] }}],
          "scene": 0
        }}"#,
        len = bin_data.len(),
        uv0_offset = uv0_offset,
        uv1_offset = uv1_offset,
        idx_offset = idx_offset,
        png_offset = png_offset,
        png_len = png_1x1_bytes.len(),
    );

    let parsed = parse_gltf_bytes(
        gltf_json.as_bytes(),
        PathBuf::from("uv1_alpha.gltf"),
        "uv1_alpha.gltf",
        "Uv1Alpha".to_string(),
    )
    .expect("valid glTF with TEXCOORD_1 and Blend/Opaque materials should parse");

    assert_eq!(parsed.submeshes.len(), 2);
    let sub0 = &parsed.submeshes[0];
    assert_eq!(sub0.alpha_mode, crate::SubmeshAlphaMode::Opaque);
    assert_eq!(
        sub0.uv1_mask,
        crate::uv1_channel_bits::METALLIC_ROUGHNESS
            | crate::uv1_channel_bits::AO
            | crate::uv1_channel_bits::EMISSIVE
    );
    assert!((parsed.all_vertices[0].uv[0] - 0.1).abs() < 1e-6);
    assert!((parsed.all_vertices[0].uv1[0] - 0.9).abs() < 1e-6);

    // Primitive 1 omits TEXCOORD_1: uv1 must fall back to TEXCOORD_0 cleanly and Blend stays Blend.
    let sub1 = &parsed.submeshes[1];
    assert_eq!(sub1.alpha_mode, crate::SubmeshAlphaMode::Blend);
    assert_eq!(sub1.uv1_mask, 0);
    assert!((parsed.all_vertices[3].uv[0] - 0.1).abs() < 1e-6);
    assert!((parsed.all_vertices[3].uv1[0] - 0.1).abs() < 1e-6);
}

#[test]
fn test_morph_targets_and_skinning_cpu_combined_deformation() {
    let bind_v = [crate::GpuSkinVertex {
        bind_position: [1.0, 0.0, 0.0, 1.0],
        bind_normal: [0.0, 1.0, 0.0, 0.0],
        bind_tangent: [1.0, 0.0, 0.0, 1.0],
        joint_indices: [0, 0, 0, 0],
        joint_weights: [1.0, 0.0, 0.0, 0.0],
    }];
    let morphs = crate::MorphTargetSet {
        target_count: 1,
        vertex_count: 1,
        target_names: vec!["StretchY".to_owned()],
        deltas: vec![crate::GpuMorphDelta {
            pos_delta: [0.0, 2.0, 0.0, 0.0],
            normal_delta: [0.0, 0.0, 0.0, 0.0],
        }],
    };
    let palette = ae_animation::SkinningPalette {
        matrices: vec![ae_animation::JointMatrix::from_mat4(
            glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.0, 5.0)),
        )],
    };
    let mut out = [Vertex {
        position: [0.0; 3],
        color: [1.0; 3],
        normal: [0.0; 3],
        uv: [0.0; 2],
        tangent: [0.0; 4],
        uv1: [0.0; 2],
    }];
    crate::apply_morphs_and_skinning_cpu(&bind_v, Some(&morphs), &[0.5], Some(&palette), &mut out);
    assert!((out[0].position[0] - 1.0).abs() < 1e-5);
    assert!((out[0].position[1] - 1.0).abs() < 1e-5);
    assert!((out[0].position[2] - 5.0).abs() < 1e-5);
    assert!((out[0].normal[1] - 1.0).abs() < 1e-5);
}
