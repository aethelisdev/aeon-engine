// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! glTF 2.0 skeletal armature, hierarchical node bind pose, `.aeanim` rich animation clip,
//! morph target curve, `CubicSpline` unpacking, and `extras` metadata extraction.

use super::animation_extras::{parse_animation_extras, parse_mesh_morph_target_names};
use ae_animation::{
    AnimationClipAsset, JointTransformTracks, MorphWeightTrack, RootMotionClipConfig,
    safe_normalize_quat,
};
use ae_animator::{RootMotionMode, StableClipId, stable_guid_from_bytes};
use std::collections::{BTreeMap, HashMap};

/// Single extracted glTF animation clip alongside explicit authored overrides parsed from
/// glTF `animation.extras` JSON metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedGltfClipEntry {
    /// Populated uncompressed [`AnimationClipAsset`] ready for import post-processing.
    pub clip: AnimationClipAsset,
    /// Explicit loop override when authored inside glTF `extras` (`None` lets auto-detect decide).
    pub explicit_loop_override: Option<bool>,
    /// Explicit root motion axes override when authored inside glTF `extras`.
    pub explicit_root_motion_override: Option<RootMotionMode>,
}

/// Complete skeletal and rich clip extraction output returned by [`parse_gltf_animations_from_doc`].
#[derive(Debug, Clone, Default)]
pub struct ParsedGltfAnimations {
    /// Extracted hierarchical joint skeleton (from `skin` or animated node tree), if present.
    pub skeleton: Option<ae_animation::Skeleton>,
    /// All rich 3D skeletal, morph-target, event, curve, and marker clips found in the document.
    pub clips: Vec<ParsedGltfClipEntry>,
}

/// Extracts an optional skeletal [`ae_animation::Skeleton`] and legacy
/// [`ae_animation::AnimationClip`] list from a parsed glTF document using the shared extractor.
#[must_use]
pub fn parse_gltf_skin_and_animations(
    document: &gltf::Document,
    buffers: &[gltf::buffer::Data],
) -> (
    Option<ae_animation::Skeleton>,
    Vec<ae_animation::AnimationClip>,
) {
    let parsed = parse_gltf_animations_from_doc(document, buffers, 0);
    let legacy_clips = parsed
        .clips
        .into_iter()
        .map(|entry| entry.clip.to_legacy_clip())
        .collect();
    (parsed.skeleton, legacy_clips)
}

/// Extracts [`ae_animation::Skeleton`] and rich [`ParsedGltfClipEntry`] clips (including
/// `MorphTargetWeights`, `CubicSpline` values, and glTF `extras` events/curves/markers/overrides).
#[must_use]
pub fn parse_gltf_animations_from_doc(
    document: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base_seed_guid: u64,
) -> ParsedGltfAnimations {
    let (skeleton, node_indices) = build_skeleton_and_node_map(document, buffers);
    let mut clips = Vec::new();

    for (anim_idx, anim) in document.animations().enumerate() {
        if let Some(entry) = extract_single_animation(
            &anim,
            anim_idx,
            skeleton.as_ref(),
            &node_indices,
            buffers,
            base_seed_guid,
        ) {
            clips.push(entry);
        }
    }

    ParsedGltfAnimations { skeleton, clips }
}

fn build_skeleton_and_node_map(
    document: &gltf::Document,
    buffers: &[gltf::buffer::Data],
) -> (Option<ae_animation::Skeleton>, HashMap<usize, usize>) {
    if let Some(skin) = document.skins().next() {
        let reader = skin.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
        let ibms: Vec<glam::Mat4> = reader
            .read_inverse_bind_matrices()
            .map(|iter| iter.map(|m| glam::Mat4::from_cols_array_2d(&m)).collect())
            .unwrap_or_default();

        let joint_nodes: Vec<gltf::Node> = skin.joints().collect();
        let node_indices = joint_nodes
            .iter()
            .enumerate()
            .map(|(idx, node)| (node.index(), idx))
            .collect();
        let child_to_parent = build_child_parent_map(&joint_nodes);

        let joints: Vec<ae_animation::Joint> = joint_nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                let name = node
                    .name()
                    .map_or_else(|| format!("Joint_{i}"), str::to_owned);
                let parent_index = child_to_parent.get(&node.index()).copied();
                let local_bind_pose = glam::Mat4::from_cols_array_2d(&node.transform().matrix());
                let ibm = ibms.get(i).copied().unwrap_or(glam::Mat4::IDENTITY);
                ae_animation::Joint::new(name, parent_index, local_bind_pose, ibm)
            })
            .collect();

        let skel = (!joints.is_empty()).then(|| ae_animation::Skeleton::from_joints(joints));
        return (skel, node_indices);
    }

    if document.animations().next().is_some() {
        let all_nodes: Vec<gltf::Node> = document.nodes().collect();
        let node_indices = all_nodes
            .iter()
            .enumerate()
            .map(|(idx, node)| (node.index(), idx))
            .collect();
        let child_to_parent = build_child_parent_map(&all_nodes);
        let count = all_nodes.len();
        let mut world_bind_matrices = vec![glam::Mat4::IDENTITY; count];
        let mut evaluated = vec![false; count];
        for i in 0..count {
            eval_world_bind(
                i,
                &all_nodes,
                &child_to_parent,
                &mut world_bind_matrices,
                &mut evaluated,
            );
        }
        let joints: Vec<ae_animation::Joint> = all_nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                let name = node
                    .name()
                    .map_or_else(|| format!("Node_{i}"), str::to_owned);
                let parent_index = child_to_parent.get(&node.index()).copied();
                let local_bind_pose = glam::Mat4::from_cols_array_2d(&node.transform().matrix());
                let ibm = world_bind_matrices[i].inverse();
                ae_animation::Joint::new(name, parent_index, local_bind_pose, ibm)
            })
            .collect();
        let skel = (!joints.is_empty()).then(|| ae_animation::Skeleton::from_joints(joints));
        return (skel, node_indices);
    }

    (None, HashMap::new())
}

fn extract_single_animation(
    anim: &gltf::Animation<'_>,
    anim_idx: usize,
    skeleton: Option<&ae_animation::Skeleton>,
    node_indices: &HashMap<usize, usize>,
    buffers: &[gltf::buffer::Data],
    base_seed_guid: u64,
) -> Option<ParsedGltfClipEntry> {
    let anim_name = anim
        .name()
        .map_or_else(|| format!("Animation_{anim_idx}"), str::to_owned);
    let mut max_duration = 0.0f32;
    let mut by_joint: BTreeMap<usize, JointTransformTracks> = BTreeMap::new();
    let mut morph_tracks: Vec<MorphWeightTrack> = Vec::new();

    for channel in anim.channels() {
        let reader = channel.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
        let Some(timestamps) = reader.read_inputs().map(Iterator::collect::<Vec<f32>>) else {
            continue;
        };
        if timestamps.is_empty() {
            continue;
        }
        if let Some(&last_t) = timestamps.last()
            && last_t.is_finite()
            && last_t > max_duration
        {
            max_duration = last_t;
        }

        let interp = match channel.sampler().interpolation() {
            gltf::animation::Interpolation::Step => ae_animation::Interpolation::Step,
            gltf::animation::Interpolation::Linear => ae_animation::Interpolation::Linear,
            gltf::animation::Interpolation::CubicSpline => ae_animation::Interpolation::CubicSpline,
        };
        let Some(outputs) = reader.read_outputs() else {
            continue;
        };

        let target_node = channel.target().node();
        if channel.target().property() == gltf::animation::Property::MorphTargetWeights {
            let target_names = target_node
                .mesh()
                .map(|m| parse_mesh_morph_target_names(&m))
                .unwrap_or_default();
            if let gltf::animation::util::ReadOutputs::MorphTargetWeights(iter) = outputs {
                let raw_vals: Vec<f32> = iter.into_f32().collect();
                append_morph_tracks(
                    &timestamps,
                    &raw_vals,
                    interp,
                    &target_names,
                    &mut morph_tracks,
                );
            }
            continue;
        }

        let Some(&joint_index) = node_indices.get(&target_node.index()) else {
            continue;
        };
        let entry = by_joint.entry(joint_index).or_insert_with(|| {
            let j_name = skeleton
                .and_then(|s| s.joints.get(joint_index))
                .map_or_else(|| format!("Joint_{joint_index}"), |j| j.name.clone());
            JointTransformTracks::new(joint_index, j_name)
        });
        apply_joint_channel_outputs(&timestamps, outputs, interp, entry);
    }

    if by_joint.is_empty() && morph_tracks.is_empty() {
        return None;
    }

    let seed_key = format!("{base_seed_guid}:{anim_idx}:{anim_name}");
    let guid = StableClipId(stable_guid_from_bytes(seed_key.as_bytes()));
    let mut clip = AnimationClipAsset::new(guid, anim_name, max_duration);
    clip.joint_tracks = by_joint.into_values().collect();
    clip.morph_tracks = morph_tracks;

    let extras = anim
        .extras()
        .as_ref()
        .map(|raw| parse_animation_extras(raw.get(), max_duration))
        .unwrap_or_default();

    clip.float_curves = extras.float_curves;
    clip.events = extras.events;
    clip.event_windows = extras.event_windows;
    clip.warp_windows = extras.warp_windows;
    clip.sync_markers = extras.sync_markers;
    if let Some(hz) = extras.sample_rate_hz {
        clip.sample_rate_hz = hz;
    }
    if let Some(lp) = extras.looping {
        clip.looping = lp;
    }
    clip.root_motion = RootMotionClipConfig {
        mode: extras.root_motion.unwrap_or_default(),
        root_joint_index: extras.root_joint_index.unwrap_or(0),
    };

    Some(ParsedGltfClipEntry {
        clip,
        explicit_loop_override: extras.looping,
        explicit_root_motion_override: extras.root_motion,
    })
}

fn apply_joint_channel_outputs(
    timestamps: &[f32],
    outputs: gltf::animation::util::ReadOutputs<'_>,
    interp: ae_animation::Interpolation,
    dst: &mut JointTransformTracks,
) {
    match outputs {
        gltf::animation::util::ReadOutputs::Translations(iter) => {
            let raw: Vec<glam::Vec3> = iter.map(glam::Vec3::from_array).collect();
            let kfs = pair_keyframes(timestamps, &raw, interp);
            dst.translation = Some(ae_animation::VectorTrack {
                keyframes: kfs,
                interpolation: interp,
            });
        }
        gltf::animation::util::ReadOutputs::Scales(iter) => {
            let raw: Vec<glam::Vec3> = iter.map(glam::Vec3::from_array).collect();
            let kfs = pair_keyframes(timestamps, &raw, interp);
            dst.scale = Some(ae_animation::VectorTrack {
                keyframes: kfs,
                interpolation: interp,
            });
        }
        gltf::animation::util::ReadOutputs::Rotations(iter) => {
            let raw: Vec<glam::Quat> = iter
                .into_f32()
                .map(|arr| safe_normalize_quat(glam::Quat::from_array(arr)))
                .collect();
            let kfs = pair_keyframes(timestamps, &raw, interp);
            dst.rotation = Some(ae_animation::RotationTrack {
                keyframes: kfs,
                interpolation: interp,
            });
        }
        gltf::animation::util::ReadOutputs::MorphTargetWeights(_) => {}
    }
}

/// Unpacks glTF outputs cleanly, selecting the center `[in_tan, val, out_tan]` vertex value
/// when `interp == CubicSpline` and the sampler supplies 3x outputs per timestamp.
fn pair_keyframes<T: Copy>(
    timestamps: &[f32],
    outputs: &[T],
    interp: ae_animation::Interpolation,
) -> Vec<ae_animation::Keyframe<T>> {
    if interp == ae_animation::Interpolation::CubicSpline
        && !timestamps.is_empty()
        && outputs.len() >= timestamps.len() * 3
    {
        return timestamps
            .iter()
            .zip(outputs.as_chunks::<3>().0)
            .map(|(&time, triplet)| ae_animation::Keyframe {
                time,
                value: triplet[1],
            })
            .collect();
    }
    timestamps
        .iter()
        .zip(outputs.iter())
        .map(|(&time, &value)| ae_animation::Keyframe { time, value })
        .collect()
}

fn append_morph_tracks(
    timestamps: &[f32],
    raw_values: &[f32],
    interp: ae_animation::Interpolation,
    target_names: &[String],
    out: &mut Vec<MorphWeightTrack>,
) {
    let key_count = timestamps.len();
    if key_count == 0 || raw_values.is_empty() {
        return;
    }
    let cubic_stride =
        interp == ae_animation::Interpolation::CubicSpline && raw_values.len() >= key_count * 3;
    let stride = if cubic_stride {
        raw_values.len() / (key_count * 3)
    } else {
        raw_values.len() / key_count
    };
    if stride == 0 {
        return;
    }

    for target_idx in 0..stride {
        let mut keyframes = Vec::with_capacity(key_count);
        for (frame_idx, &time) in timestamps.iter().enumerate() {
            let val_idx = if cubic_stride {
                (frame_idx * 3 + 1) * stride + target_idx
            } else {
                frame_idx * stride + target_idx
            };
            if let Some(&w) = raw_values.get(val_idx) {
                keyframes.push(ae_animation::Keyframe {
                    time,
                    value: if w.is_finite() { w } else { 0.0 },
                });
            }
        }
        let name = target_names
            .get(target_idx)
            .cloned()
            .unwrap_or_else(|| format!("Morph_{target_idx}"));
        out.push(MorphWeightTrack {
            target_index: target_idx,
            name,
            keyframes,
            interpolation: interp,
        });
    }
}

fn build_child_parent_map(nodes: &[gltf::Node]) -> HashMap<usize, usize> {
    let mut child_to_parent = HashMap::new();
    for (parent_joint_idx, node) in nodes.iter().enumerate() {
        for child in node.children() {
            child_to_parent.insert(child.index(), parent_joint_idx);
        }
    }
    child_to_parent
}

fn eval_world_bind(
    idx: usize,
    all_nodes: &[gltf::Node],
    child_to_parent: &HashMap<usize, usize>,
    world_matrices: &mut [glam::Mat4],
    evaluated: &mut [bool],
) -> glam::Mat4 {
    if evaluated[idx] {
        return world_matrices[idx];
    }
    let local_pose = glam::Mat4::from_cols_array_2d(&all_nodes[idx].transform().matrix());
    let world = if let Some(&parent_idx) = child_to_parent.get(&all_nodes[idx].index())
        && parent_idx < all_nodes.len()
        && parent_idx != idx
    {
        eval_world_bind(
            parent_idx,
            all_nodes,
            child_to_parent,
            world_matrices,
            evaluated,
        ) * local_pose
    } else {
        local_pose
    };
    world_matrices[idx] = world;
    evaluated[idx] = true;
    world
}
