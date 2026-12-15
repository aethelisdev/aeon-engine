// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! glTF 2.0 CPU geometry, skeletal animation, embedded texture, and path safety loaders.

/// glTF skeletal armature, node hierarchy, and animation clip extraction.
pub mod animation;
/// Typed glTF `extras` metadata parser for events, curves, sync markers, and root-motion overrides.
pub mod animation_extras;
/// glTF scene graph and primitive mesh geometry extraction.
pub mod geometry;
/// High-level file and byte-slice glTF 2.0 parsers and path security validation.
pub mod parser;
/// glTF embedded image extraction and sampler wrap-mode mapping.
pub mod textures;

pub use animation::{
    ParsedGltfAnimations, ParsedGltfClipEntry, parse_gltf_animations_from_doc,
    parse_gltf_skin_and_animations,
};
pub use animation_extras::{GltfAnimationExtras, parse_animation_extras};
pub use geometry::{
    ParsedGltfGeometry, RawMeshGeometry, parse_gltf_raw_geometry, parse_gltf_scene_geometry,
};
pub use parser::{
    GltfExternalUris, collect_gltf_external_uris, is_safe_path, parse_gltf_animations_bytes,
    parse_gltf_animations_file, parse_gltf_bytes, parse_gltf_file,
};
pub use textures::{
    classify_gltf_image_color_spaces, extract_gltf_all_embedded_textures,
    extract_gltf_embedded_texture,
};
