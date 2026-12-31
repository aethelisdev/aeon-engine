// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Disk and VFS-slice glTF 2.0 parsers alongside workspace path security validation.

use super::animation::{
    ParsedGltfAnimations, parse_gltf_animations_from_doc, parse_gltf_skin_and_animations,
};
use super::geometry::parse_gltf_scene_geometry;
use super::textures::extract_gltf_all_embedded_textures;
use crate::model::ParsedModelData;
use std::path::{Path, PathBuf};

/// External buffer and image URIs declared inside a `.gltf` JSON manifest.
///
/// Embedded data URIs are omitted automatically because they require no sidecar file copy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GltfExternalUris {
    /// Relative external buffer URIs referenced by `buffers[].uri`.
    pub buffers: Vec<String>,
    /// Relative external image URIs referenced by `images[].uri`.
    pub images: Vec<String>,
}

/// Inspects a `.gltf` manifest on disk and returns all external buffer and image URIs.
///
/// Returns `None` if opening or parsing the manifest fails.
#[must_use]
pub fn collect_gltf_external_uris(path: &Path) -> Option<GltfExternalUris> {
    let doc = gltf::Gltf::open(path).ok()?;
    let buffers = doc
        .buffers()
        .filter_map(|buffer| match buffer.source() {
            gltf::buffer::Source::Uri(uri) => Some(uri.to_owned()),
            gltf::buffer::Source::Bin => None,
        })
        .collect();
    let images = doc
        .images()
        .filter_map(|image| match image.source() {
            gltf::image::Source::Uri { uri, .. } => Some(uri.to_owned()),
            gltf::image::Source::View { .. } => None,
        })
        .collect();
    Some(GltfExternalUris { buffers, images })
}

/// Verifies whether `path` is safe for asset loading by rejecting parent directory
/// traversal (`..`), UNC network prefixes (`\\`), URI protocol schemes (`://`), and NUL bytes.
#[must_use]
pub fn is_safe_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("\\\\")
        || trimmed.contains("://")
        || trimmed.contains('\0')
    {
        return false;
    }
    let normalized = trimmed.replace('\\', "/");
    Path::new(&normalized)
        .components()
        .all(|component| component != std::path::Component::ParentDir)
}

/// Parses a `.gltf` or `.glb` file on disk into CPU [`ParsedModelData`].
///
/// # Errors
/// Returns an error string if `path` fails [`is_safe_path`], canonicalization fails,
/// or `gltf::import` fails to decode the asset.
pub fn parse_gltf_file(path: &str, final_name: String) -> Result<ParsedModelData, String> {
    if !is_safe_path(path) {
        core::hint::cold_path();
        return Err(format!("Security Error: Blocked unsafe GLTF path: {path}"));
    }

    let canonical_path = std::fs::canonicalize(path).map_err(|e| {
        core::hint::cold_path();
        format!("Failed to canonicalize model path '{path}': {e}")
    })?;

    let (document, buffers, images) = gltf::import(path).map_err(|e| {
        core::hint::cold_path();
        format!("Failed to load GLTF Model file {path}: {e:?}")
    })?;

    Ok(assemble_parsed_gltf_data(
        &document,
        &buffers,
        &images,
        canonical_path,
        path,
        final_name,
    ))
}

/// Parses an in-memory `.glb` or self-contained `.gltf` byte slice into CPU [`ParsedModelData`].
///
/// # Errors
/// Returns an error string if `gltf::import_slice` rejects the payload.
pub fn parse_gltf_bytes(
    bytes: &[u8],
    canonical_key: PathBuf,
    original_path: &str,
    final_name: String,
) -> Result<ParsedModelData, String> {
    let (document, buffers, images) = gltf::import_slice(bytes)
        .map_err(|e| format!("Failed to decode GLTF bytes for '{original_path}': {e:?}"))?;
    Ok(assemble_parsed_gltf_data(
        &document,
        &buffers,
        &images,
        canonical_key,
        original_path,
        final_name,
    ))
}

/// Parses ONLY the skeleton and rich [`ParsedGltfAnimations`] clips from a glTF file on disk
/// without allocating GPU mesh geometry or decoding embedded images.
///
/// # Errors
/// Returns an error string if `path` fails [`is_safe_path`] or glTF decoding fails.
pub fn parse_gltf_animations_file(path: &str) -> Result<ParsedGltfAnimations, String> {
    if !is_safe_path(path) {
        core::hint::cold_path();
        return Err(format!("Security Error: Blocked unsafe GLTF path: {path}"));
    }
    let (document, buffers, _images) = gltf::import(path)
        .map_err(|e| format!("Failed to load glTF animations from '{path}': {e:?}"))?;
    let seed = ae_animator::stable_guid_from_bytes(path.as_bytes());
    Ok(parse_gltf_animations_from_doc(&document, &buffers, seed))
}

/// Parses ONLY the skeleton and rich [`ParsedGltfAnimations`] clips from in-memory `.glb` / self-contained
/// `.gltf` bytes without allocating GPU mesh geometry or decoding images.
///
/// # Errors
/// Returns an error string if `gltf::import_slice` fails.
pub fn parse_gltf_animations_bytes(
    bytes: &[u8],
    source_label: &str,
) -> Result<ParsedGltfAnimations, String> {
    let (document, buffers, _images) = gltf::import_slice(bytes).map_err(|e| {
        format!("Failed to decode glTF animation bytes for '{source_label}': {e:?}")
    })?;
    let seed = ae_animator::stable_guid_from_bytes(source_label.as_bytes());
    Ok(parse_gltf_animations_from_doc(&document, &buffers, seed))
}

fn assemble_parsed_gltf_data(
    document: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    images: &[gltf::image::Data],
    canonical_path: PathBuf,
    original_path: &str,
    final_name: String,
) -> ParsedModelData {
    let (skeleton, animations) = parse_gltf_skin_and_animations(document, buffers);
    let embedded_textures = extract_gltf_all_embedded_textures(document, images);
    let default_texture = embedded_textures.first().cloned();
    let parsed_geom = parse_gltf_scene_geometry(document, buffers, images, skeleton.is_some());

    ParsedModelData {
        all_vertices: parsed_geom.all_vertices,
        all_indices: parsed_geom.all_indices,
        raw_positions: parsed_geom.raw_positions,
        raw_skin_vertices: parsed_geom.raw_skin_vertices,
        morph_targets: parsed_geom.morph_targets,
        min: parsed_geom.min,
        max: parsed_geom.max,
        canonical_path,
        original_path: original_path.to_owned(),
        final_name,
        skeleton,
        animations,
        default_texture,
        embedded_textures,
        submeshes: parsed_geom.submeshes,
    }
}
