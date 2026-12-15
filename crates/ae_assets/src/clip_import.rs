// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! First-class engine-side glTF 2.0 → `.aeanim` animation clip import pipeline.
//!
//! Executes automatic loop continuity detection, axis-level [`RootMotionMode`] baking/extraction,
//! `extras` event/window/curve/marker ingestion, [`AdditiveReference`] delta generation,
//! [`ConstantStripped`] compression, and background `rayon` task dispatch.
//! (FBX files continue to rely on external `FBX2glTF` pre-conversion in [`crate::pipeline`].)

use ae_animation::{
    AdditiveReference, AnimationClipAsset, CLIP_ASSET_EXTENSION, ClipDiagnostic, CompressionConfig,
    LoopDetectionConfig, RootMotionClipConfig, Skeleton, bake_root_motion_into_pose,
    convert_clip_to_additive, detect_clip_loop, encode_clip_asset_binary, encode_clip_asset_json,
    strip_constant_tracks, validate_clip_asset,
};
use ae_animator::RootMotionMode;
use ae_mesh::{
    ParsedGltfAnimations, is_safe_path, parse_gltf_animations_bytes, parse_gltf_animations_file,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

/// Configuration applied uniformly across every clip extracted from a glTF source asset.
#[derive(Debug, Clone)]
pub struct GltfClipImportOptions {
    /// Automatically detects start-to-end loop continuity when glTF `extras` omits `looping`.
    pub detect_loop: bool,
    /// Pose continuity thresholds passed to [`ae_animation::detect_clip_loop`].
    pub loop_config: LoopDetectionConfig,
    /// Fallback root motion baking configuration when glTF `extras` omits `root_motion`.
    pub default_root_motion: RootMotionMode,
    /// Fallback root joint index (`0` by default) when glTF `extras` omits `root_joint`.
    pub root_joint_index: usize,
    /// Target additive delta basis (`None` produces a standard full-pose clip).
    pub additive_reference: AdditiveReference,
    /// Optional external base clip used when `additive_reference` is [`AdditiveReference::ClipFrame`].
    pub additive_reference_clip: Option<AnimationClipAsset>,
    /// Keyframe stripping tolerances and target storage codec (`ConstantStripped` default).
    pub compression: CompressionConfig,
}

impl Default for GltfClipImportOptions {
    fn default() -> Self {
        Self {
            detect_loop: true,
            loop_config: LoopDetectionConfig::default(),
            default_root_motion: RootMotionMode::default(),
            root_joint_index: 0,
            additive_reference: AdditiveReference::None,
            additive_reference_clip: None,
            compression: CompressionConfig::default(),
        }
    }
}

/// Processed `.aeanim` clip together with import telemetry and validation diagnostics.
#[derive(Debug, Clone)]
pub struct ImportedClipResult {
    /// Final processed [`AnimationClipAsset`] ready for serialization or runtime registration.
    pub clip: AnimationClipAsset,
    /// Non-panicking validation diagnostics reported by [`ae_animation::validate_clip_asset`].
    pub diagnostics: Vec<ClipDiagnostic>,
    /// Total redundant static keyframes stripped by compression.
    pub stripped_keyframes: usize,
    /// `true` when loop continuity was inferred automatically (not explicitly set in `extras`).
    pub auto_loop_detected: bool,
}

/// Complete processed bundle returned by glTF animation import pipelines.
#[derive(Debug, Clone, Default)]
pub struct ImportedGltfAnimationBundle {
    /// Skeleton hierarchy extracted from the source glTF document, if present.
    pub skeleton: Option<Skeleton>,
    /// Ordered list of processed `.aeanim` clips ready for writing to disk or registry.
    pub clips: Vec<ImportedClipResult>,
}

/// Applies Faz 5 import processing passes (loop detection, `RootMotionMode` baking,
/// `AdditiveReference` delta baking, and `ConstantStripped` compression) onto parsed glTF clips.
///
/// # Errors
/// Returns an error if [`AdditiveReference::ClipFrame`] is requested without a base clip.
pub fn process_parsed_gltf_clips(
    parsed: ParsedGltfAnimations,
    opts: &GltfClipImportOptions,
) -> Result<ImportedGltfAnimationBundle, String> {
    let skeleton = parsed.skeleton;
    let skel_ref = skeleton.as_ref();
    let mut results = Vec::with_capacity(parsed.clips.len());

    for entry in parsed.clips {
        let mut clip = entry.clip;
        if entry.explicit_root_motion_override.is_none() {
            clip.root_motion = RootMotionClipConfig {
                mode: opts.default_root_motion,
                root_joint_index: opts.root_joint_index,
            };
        }

        let mut auto_loop_detected = false;
        if entry.explicit_loop_override.is_none() && opts.detect_loop {
            let is_loop = detect_clip_loop(&clip, skel_ref, &opts.loop_config);
            clip.looping = is_loop;
            auto_loop_detected = is_loop;
        }

        bake_root_motion_into_pose(&mut clip, skel_ref);
        convert_clip_to_additive(
            &mut clip,
            skel_ref,
            opts.additive_reference,
            opts.additive_reference_clip.as_ref(),
        )?;
        let stripped_keyframes = strip_constant_tracks(&mut clip, &opts.compression);
        let diagnostics = validate_clip_asset(&clip);

        results.push(ImportedClipResult {
            clip,
            diagnostics,
            stripped_keyframes,
            auto_loop_detected,
        });
    }

    Ok(ImportedGltfAnimationBundle {
        skeleton,
        clips: results,
    })
}

/// Imports and processes all animations from in-memory `.glb` or self-contained `.gltf` bytes.
///
/// # Errors
/// Returns an error if glTF parsing or additive conversion fails.
pub fn import_gltf_clips_from_bytes(
    bytes: &[u8],
    source_label: &str,
    opts: &GltfClipImportOptions,
) -> Result<ImportedGltfAnimationBundle, String> {
    let parsed = parse_gltf_animations_bytes(bytes, source_label)?;
    process_parsed_gltf_clips(parsed, opts)
}

/// Imports and processes all animations from a `.gltf`/`.glb` file on disk.
///
/// Rejects unsafe traversal/scheme paths via [`ae_mesh::is_safe_path`].
///
/// # Errors
/// Returns an error if path validation, file reading, glTF decoding, or baking fails.
pub fn import_gltf_clips_from_file(
    path: &Path,
    opts: &GltfClipImportOptions,
) -> Result<ImportedGltfAnimationBundle, String> {
    let path_str = path.to_string_lossy();
    if !is_safe_path(&path_str) {
        return Err(format!(
            "Security Error: Blocked unsafe glTF clip import path: {path_str}"
        ));
    }
    let parsed = parse_gltf_animations_file(path_str.as_ref())?;
    process_parsed_gltf_clips(parsed, opts)
}

/// Persists every imported clip in `bundle` as `<sanitized_name>.aeanim` under `output_dir`,
/// returning all written file paths in deterministic order.
///
/// Selects binary CRC32 `AEANIM01` encoding when `binary == true` or formatted JSON otherwise.
///
/// # Errors
/// Returns an error if directory creation, serialization, or file write fails.
pub fn write_imported_aeanim_clips(
    bundle: &ImportedGltfAnimationBundle,
    output_dir: &Path,
    binary: bool,
) -> Result<Vec<PathBuf>, String> {
    let out_str = output_dir.to_string_lossy();
    if !is_safe_path(&out_str) {
        return Err(format!("Unsafe .aeanim output directory: {out_str}"));
    }
    std::fs::create_dir_all(output_dir)
        .map_err(|e| format!("Failed to create '{}': {e}", output_dir.display()))?;

    let mut used_names = HashSet::with_capacity(bundle.clips.len());
    let mut written = Vec::with_capacity(bundle.clips.len());

    for (idx, item) in bundle.clips.iter().enumerate() {
        let base = sanitize_clip_stem(&item.clip.name, idx);
        let stem = deduplicate_stem(&base, &mut used_names);
        let file_path = output_dir.join(format!("{stem}.{CLIP_ASSET_EXTENSION}"));

        let bytes = if binary {
            encode_clip_asset_binary(&item.clip)?
        } else {
            encode_clip_asset_json(&item.clip)?.into_bytes()
        };
        std::fs::write(&file_path, bytes)
            .map_err(|e| format!("Failed to write '{}': {e}", file_path.display()))?;
        written.push(file_path);
    }
    Ok(written)
}

/// Spawns a background `rayon` task importing `.gltf`/`.glb` clips into
/// [`ImportedGltfAnimationBundle`], optionally writing `.aeanim` assets into `output_dir`.
#[must_use]
pub fn spawn_gltf_clip_import(
    path: PathBuf,
    output_dir: Option<PathBuf>,
    opts: GltfClipImportOptions,
    binary: bool,
) -> Receiver<Result<ImportedGltfAnimationBundle, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    rayon::spawn(move || {
        let res = import_gltf_clips_from_file(&path, &opts).and_then(|bundle| {
            if let Some(ref dir) = output_dir {
                let _ = write_imported_aeanim_clips(&bundle, dir, binary)?;
            }
            Ok(bundle)
        });
        let _ = tx.send(res);
    });
    rx
}

fn sanitize_clip_stem(raw: &str, fallback_idx: usize) -> String {
    let filtered: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = filtered.trim_matches('_');
    if trimmed.is_empty() {
        format!("Clip_{fallback_idx}")
    } else {
        trimmed.to_owned()
    }
}

fn deduplicate_stem(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_owned()) {
        return base.to_owned();
    }
    let mut suffix = 1usize;
    loop {
        let candidate = format!("{base}_{suffix}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_animation::{
        AnimationClipAsset, decode_clip_asset_auto, sample_clip_stateless, sample_root_motion_track,
    };
    use ae_animator::AnimationCodecId;

    fn encode_base64(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = chunk.get(1).copied().map_or(0, u32::from);
            let b2 = chunk.get(2).copied().map_or(0, u32::from);
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((triple >> 6) & 0x3F) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(triple & 0x3F) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    fn build_minimal_gltf_animation_bytes(include_extras: bool) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        // Accessor 0: times [0.0, 1.0] (2 floats = 8B)
        for t in [0.0f32, 1.0f32] {
            bin.extend_from_slice(&t.to_le_bytes());
        }
        // Accessor 1: Root translations [0,0,0] -> [0,0,3] (6 floats = 24B)
        for v in [0.0f32, 0.0, 0.0, 0.0, 0.0, 3.0] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        // Accessor 2: Spine CubicSpline rotations: 2 keys * 3 vec4 = 24 floats (96B)
        // [in_tan(0), val0(identity), out_tan(0), in_tan(0), val1(y 90deg), out_tan(0)]
        let q_id = [0.0f32, 0.0, 0.0, 1.0];
        let sin_45 = core::f32::consts::FRAC_PI_4.sin();
        let cos_45 = core::f32::consts::FRAC_PI_4.cos();
        let q_rot = [0.0f32, sin_45, 0.0, cos_45];
        let zero4 = [0.0f32; 4];
        for arr in [zero4, q_id, zero4, zero4, q_rot, zero4] {
            for f in arr {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }
        // Accessor 3: Constant static scale [1,1,1] -> [1,1,1] (6 floats = 24B)
        for v in [1.0f32, 1.0, 1.0, 1.0, 1.0, 1.0] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        // Accessor 4: MorphTargetWeights (1 target, 2 keys = 2 floats = 8B)
        for w in [0.0f32, 0.75f32] {
            bin.extend_from_slice(&w.to_le_bytes());
        }

        let total_len = bin.len();
        let b64 = encode_base64(&bin);
        let extras_json = if include_extras {
            r#","extras":{"aeon":{"root_motion":{"bake_rotation_y":true,"bake_position_xz":false,"bake_position_y":true},"events":[{"name":"Footstep","normalized_time":0.5,"float_val":1.0,"int_val":2}],"event_windows":[{"name":"Hitbox","start_norm":0.2,"end_norm":0.8,"float_val":2.5,"int_val":7}],"float_curves":[{"name":"ik_weight","keys":[{"time_norm":0.0,"value":0.0,"tangent_mode":"linear"},{"time_norm":1.0,"value":1.0,"tangent_mode":"linear"}]}],"warp_windows":[{"target_name":"Enemy","start_norm":0.1,"end_norm":0.6}],"sync_markers":[{"name":"LeftFoot","time_norm":0.5,"marker_tag":1}]}}"#
        } else {
            ""
        };

        let gltf_json = format!(
            r#"{{
              "asset": {{ "version": "2.0" }},
              "buffers": [{{ "byteLength": {total_len}, "uri": "data:application/octet-stream;base64,{b64}" }}],
              "bufferViews": [
                {{ "buffer": 0, "byteOffset": 0, "byteLength": 8 }},
                {{ "buffer": 0, "byteOffset": 8, "byteLength": 24 }},
                {{ "buffer": 0, "byteOffset": 32, "byteLength": 96 }},
                {{ "buffer": 0, "byteOffset": 128, "byteLength": 24 }},
                {{ "buffer": 0, "byteOffset": 152, "byteLength": 8 }}
              ],
              "accessors": [
                {{ "bufferView": 0, "componentType": 5126, "count": 2, "type": "SCALAR", "min": [0.0], "max": [1.0] }},
                {{ "bufferView": 1, "componentType": 5126, "count": 2, "type": "VEC3" }},
                {{ "bufferView": 2, "componentType": 5126, "count": 6, "type": "VEC4" }},
                {{ "bufferView": 3, "componentType": 5126, "count": 2, "type": "VEC3" }},
                {{ "bufferView": 4, "componentType": 5126, "count": 2, "type": "SCALAR" }}
              ],
              "nodes": [
                {{ "name": "Root", "children": [1] }},
                {{ "name": "Spine" }}
              ],
              "animations": [{{
                "name": "Walk_Test",
                "samplers": [
                  {{ "input": 0, "interpolation": "LINEAR", "output": 1 }},
                  {{ "input": 0, "interpolation": "CUBICSPLINE", "output": 2 }},
                  {{ "input": 0, "interpolation": "LINEAR", "output": 3 }},
                  {{ "input": 0, "interpolation": "LINEAR", "output": 4 }}
                ],
                "channels": [
                  {{ "sampler": 0, "target": {{ "node": 0, "path": "translation" }} }},
                  {{ "sampler": 1, "target": {{ "node": 1, "path": "rotation" }} }},
                  {{ "sampler": 2, "target": {{ "node": 1, "path": "scale" }} }},
                  {{ "sampler": 3, "target": {{ "node": 1, "path": "weights" }} }}
                ]{extras_json}
              }}]
            }}"#
        );
        gltf_json.into_bytes()
    }

    #[test]
    fn test_gltf_to_aeanim_end_to_end_extras_root_motion_morphs_and_disk_roundtrip() {
        let bytes = build_minimal_gltf_animation_bytes(true);
        let opts = GltfClipImportOptions::default();
        let bundle = import_gltf_clips_from_bytes(&bytes, "hero_anim.gltf", &opts)
            .expect("import gltf clips");

        assert!(bundle.skeleton.is_some());
        assert_eq!(bundle.clips.len(), 1);

        let res = &bundle.clips[0];
        let clip: &AnimationClipAsset = &res.clip;
        assert_eq!(clip.name, "Walk_Test");
        assert!(res.diagnostics.is_empty(), "diags={:?}", res.diagnostics);
        assert_eq!(clip.codec_id, AnimationCodecId::ConstantStripped);
        assert!(
            res.stripped_keyframes >= 1,
            "Static Spine scale must be stripped"
        );

        // Spine rotation CubicSpline must have extracted midpoint 45deg cleanly (not zero tangent!).
        let sample_mid = sample_clip_stateless(clip, bundle.skeleton.as_ref(), 0.5);
        let sin_225 = core::f32::consts::FRAC_PI_8.sin();
        let cos_225 = core::f32::consts::FRAC_PI_8.cos();
        let r = sample_mid.joints[1].rotation;
        let dot_expected = (r.y * sin_225 + r.w * cos_225).abs();
        assert!(dot_expected > 0.999, "rot={r:?}, dot={dot_expected}");

        // Morph target and glTF extras float_curve/events/windows/markers must be imported cleanly.
        assert_eq!(sample_mid.morphs.len(), 1);
        assert!((sample_mid.morphs[0].1 - 0.375).abs() < 1e-4);
        assert_eq!(clip.events.len(), 1);
        assert_eq!(clip.events[0].name, "Footstep");
        assert_eq!(clip.event_windows.len(), 1);
        assert_eq!(clip.warp_windows.len(), 1);
        assert_eq!(clip.sync_markers.len(), 1);
        assert_eq!(sample_mid.curves, vec![("ik_weight".to_owned(), 0.5)]);

        // XZ Root Motion extracted (bake_position_xz=false): visual root bone stays at 0, delta is +1.5m Z at t=0.5.
        assert!(sample_mid.joints[0].translation.length() < 1e-5);
        let (rm_t, _) = sample_root_motion_track(clip, 0.5);
        assert!((rm_t.z - 1.5).abs() < 1e-4);

        // Write .aeanim to temp dir & decode back cleanly via CRC32 auto decoder.
        let tmp = std::env::temp_dir().join("ae_faz5_clip_import_test");
        let _ = std::fs::remove_dir_all(&tmp);
        let paths = write_imported_aeanim_clips(&bundle, &tmp, true).expect("write .aeanim");
        assert_eq!(paths.len(), 1);
        let disk_bytes = std::fs::read(&paths[0]).expect("read .aeanim");
        let decoded = decode_clip_asset_auto(&disk_bytes).expect("decode .aeanim");
        assert_eq!(decoded, *clip);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_gltf_import_additive_and_negative_fault_guards() {
        let bytes = build_minimal_gltf_animation_bytes(false);
        let opts = GltfClipImportOptions {
            additive_reference: AdditiveReference::FirstFrame,
            ..Default::default()
        };
        let bundle = import_gltf_clips_from_bytes(&bytes, "aim.gltf", &opts).expect("additive");
        assert_eq!(bundle.clips.len(), 1);
        let pose0 = sample_clip_stateless(&bundle.clips[0].clip, bundle.skeleton.as_ref(), 0.0);
        // Frame 0 relative to FirstFrame must equal exact zero-delta identity!
        assert!(pose0.joints[1].translation.length() < 1e-5);
        let r0 = pose0.joints[1].rotation;
        assert!(r0.w.abs() > 0.9999 && r0.x.abs() < 1e-4 && r0.y.abs() < 1e-4 && r0.z.abs() < 1e-4);

        // Negative checks: traversal path, garbage bytes, and missing ClipFrame reference.
        assert!(import_gltf_clips_from_file(Path::new("../escape.gltf"), &opts).is_err());
        assert!(import_gltf_clips_from_bytes(b"not a gltf!", "bad.gltf", &opts).is_err());
        let missing_ref = GltfClipImportOptions {
            additive_reference: AdditiveReference::ClipFrame {
                reference_clip_guid: ae_animator::StableClipId(123),
                time_secs: 0.0,
            },
            additive_reference_clip: None,
            ..Default::default()
        };
        assert!(import_gltf_clips_from_bytes(&bytes, "fail.gltf", &missing_ref).is_err());
    }
}
