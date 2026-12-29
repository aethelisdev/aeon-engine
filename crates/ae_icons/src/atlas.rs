// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical editor icon atlas bytes, texture-array layout metadata, and layer UV constants.
//!
//! Maps directly to the 256×384 (`4×6` grid of `64×64` tiles, 24 static layers `0..=23`)
//! sprite sheet at `assets/icons/editor_atlas.png` and the cropped branding mark at
//! `assets/icons/aeon_logo.png`.

/// Raw embedded PNG bytes for the canonical 64×64×24 icon sprite sheet (`editor_atlas.png`).
pub const EDITOR_ATLAS_BYTES: &[u8] = include_bytes!("../../../assets/icons/editor_atlas.png");

/// Raw embedded PNG bytes for the application branding mark (`aeon_logo.png`).
pub const AEON_LOGO_BYTES: &[u8] = include_bytes!("../../../assets/icons/aeon_logo.png");

/// Square pixel resolution of each layer in the icon 2D texture array atlas.
pub const EDITOR_ATLAS_TILE_SIZE: u32 = 64;

/// Total static + dynamic array capacity reserved on the editor GPU texture array.
pub const EDITOR_ATLAS_LAYERS: u32 = 256;

/// Number of static icon tiles currently packed in `editor_atlas.png` (`4×6` grid).
pub const EDITOR_ATLAS_STATIC_ICON_COUNT: u32 = 24;

/// Array layer index carrying the cropped application branding mark (`aeon_logo.png`).
pub const EDITOR_LOGO_LAYER: u32 = 20;

/// Source crop rectangle `[x, y, width, height]` extracted from `aeon_logo.png` into layer `20`.
pub const EDITOR_LOGO_CROP_RECT: [u32; 4] = [56, 52, 936, 936];

/// Starting layer index above static icon slots (`0..32`) reserved for dynamic thumbnails.
pub const FIRST_THUMBNAIL_LAYER: u32 = 32;

/// Encodes a full-tile `[u_min, v_min, u_max, layer]` UV descriptor for a texture array layer.
///
/// Matches the convention consumed by Iris UI icon quads without pulling `irisui-core` as a
/// dependency into headless crates such as `ae_gizmos`.
#[inline]
#[must_use]
pub const fn layer_uv(layer: u32) -> [f32; 4] {
    [0.0, 0.0, 1.0, layer as f32]
}

// ── Row 0: Viewport HUD & Gizmo Manipulation Tools (Layers 0..3) ──────────────

/// Layer index for entity selection pointer arrow icon.
pub const ICON_SELECT_LAYER: u32 = 0;
/// Viewport tool icon for entity selection (pointer arrow) - Layer 0.
pub const ICON_SELECT: [f32; 4] = layer_uv(ICON_SELECT_LAYER);

/// Layer index for 3D translation gizmo icon.
pub const ICON_TRANSLATE_LAYER: u32 = 1;
/// Viewport gizmo tool icon for 3D translation (orthogonal axis arrows) - Layer 1.
pub const ICON_TRANSLATE: [f32; 4] = layer_uv(ICON_TRANSLATE_LAYER);

/// Layer index for 3D rotation gizmo icon.
pub const ICON_ROTATE_LAYER: u32 = 2;
/// Viewport gizmo tool icon for 3D rotation (orbital arrows) - Layer 2.
pub const ICON_ROTATE: [f32; 4] = layer_uv(ICON_ROTATE_LAYER);

/// Layer index for 3D scaling gizmo icon.
pub const ICON_SCALE_LAYER: u32 = 3;
/// Viewport gizmo tool icon for 3D scaling (cube with scale arrows) - Layer 3.
pub const ICON_SCALE: [f32; 4] = layer_uv(ICON_SCALE_LAYER);

// ── Row 1: Core Primitives & Visibility Controls (Layers 4..7) ────────────────

/// Layer index for visible entity eye icon.
pub const ICON_EYE_OPEN_LAYER: u32 = 4;
/// Eye icon indicating visible entity state in the scene hierarchy - Layer 4.
pub const ICON_EYE_OPEN: [f32; 4] = layer_uv(ICON_EYE_OPEN_LAYER);

/// Layer index for hidden entity eye icon.
pub const ICON_EYE_CLOSED_LAYER: u32 = 5;
/// Eye icon indicating hidden entity state in the scene hierarchy - Layer 5.
pub const ICON_EYE_CLOSED: [f32; 4] = layer_uv(ICON_EYE_CLOSED_LAYER);

/// Layer index for closed folder icon.
pub const ICON_FOLDER_LAYER: u32 = 6;
/// Folder icon representing folder entities, grouping nodes, and browse buttons - Layer 6.
pub const ICON_FOLDER: [f32; 4] = layer_uv(ICON_FOLDER_LAYER);

/// Layer index for 3D cube icon.
pub const ICON_CUBE_LAYER: u32 = 7;
/// 3D box icon representing mesh geometries, cube shapes, and perspective projection - Layer 7.
pub const ICON_CUBE: [f32; 4] = layer_uv(ICON_CUBE_LAYER);

// ── Row 2: Scene Entities & Generic Actions (Layers 8..11) ─────────────────────

/// Layer index for light bulb icon.
pub const ICON_LIGHT_LAYER: u32 = 8;
/// Light bulb icon representing point, directional, or spot light sources - Layer 8.
pub const ICON_LIGHT: [f32; 4] = layer_uv(ICON_LIGHT_LAYER);

/// Layer index for camera icon.
pub const ICON_CAMERA_LAYER: u32 = 9;
/// Cinematic camera icon representing camera entities and viewport views - Layer 9.
pub const ICON_CAMERA: [f32; 4] = layer_uv(ICON_CAMERA_LAYER);

/// Layer index for wireframe sphere icon.
pub const ICON_SPHERE_LAYER: u32 = 10;
/// Wireframe sphere icon representing spherical meshes and colliders - Layer 10.
pub const ICON_SPHERE: [f32; 4] = layer_uv(ICON_SPHERE_LAYER);

/// Layer index for plus/add icon.
pub const ICON_PLUS_LAYER: u32 = 11;
/// Plus icon representing entity and component creation actions - Layer 11.
pub const ICON_PLUS: [f32; 4] = layer_uv(ICON_PLUS_LAYER);

// ── Row 3: Viewport Modes & Audio Subsystems (Layers 12..15) ───────────────────

/// Layer index for wireframe cube icon.
pub const ICON_WIREFRAME_LAYER: u32 = 12;
/// Wireframe cube icon representing unshaded wireframe viewport rendering - Layer 12.
pub const ICON_WIREFRAME: [f32; 4] = layer_uv(ICON_WIREFRAME_LAYER);

/// Layer index for world coordinate axes icon.
pub const ICON_WORLD_LAYER: u32 = 13;
/// Cartesian coordinate axes icon representing world coordinate space - Layer 13.
pub const ICON_WORLD: [f32; 4] = layer_uv(ICON_WORLD_LAYER);

/// Layer index for local coordinate axes icon.
pub const ICON_LOCAL_LAYER: u32 = 14;
/// Outward radiating axes icon representing local entity coordinate space - Layer 14.
pub const ICON_LOCAL: [f32; 4] = layer_uv(ICON_LOCAL_LAYER);

/// Layer index for speaker/audio icon.
pub const ICON_AUDIO_LAYER: u32 = 15;
/// Speaker icon representing audio sources and listeners - Layer 15.
pub const ICON_AUDIO: [f32; 4] = layer_uv(ICON_AUDIO_LAYER);

// ── Row 4: System, Shaders & Directional Controls (Layers 16..19) ──────────────

/// Layer index for settings gear icon.
pub const ICON_GEAR_LAYER: u32 = 16;
/// Gear icon representing engine content and system preferences - Layer 16.
pub const ICON_GEAR: [f32; 4] = layer_uv(ICON_GEAR_LAYER);

/// Layer index for shader/keyframe sparkle icon.
pub const ICON_SPARKLE_LAYER: u32 = 17;
/// Sparkle star icon representing shaders and keyframe accents - Layer 17.
pub const ICON_SPARKLE: [f32; 4] = layer_uv(ICON_SPARKLE_LAYER);

/// Layer index for down chevron icon.
pub const ICON_CHEVRON_DOWN_LAYER: u32 = 18;
/// Down-pointing chevron icon for dropdowns and expanded sections - Layer 18.
pub const ICON_CHEVRON_DOWN: [f32; 4] = layer_uv(ICON_CHEVRON_DOWN_LAYER);

/// Layer index for up chevron icon.
pub const ICON_CHEVRON_UP_LAYER: u32 = 19;
/// Up-pointing chevron icon for collapsed sections - Layer 19.
pub const ICON_CHEVRON_UP: [f32; 4] = layer_uv(ICON_CHEVRON_UP_LAYER);

// ── Row 5: Application Branding & Snap Toggles (Layers 20..23) ─────────────────

/// Engine branding cube logo icon (populated from `AEON_LOGO_BYTES`) - Layer 20.
pub const ICON_AEON_LOGO: [f32; 4] = layer_uv(EDITOR_LOGO_LAYER);

/// Layer index for grid snap toggle icon.
pub const ICON_SNAP_GRID_LAYER: u32 = 21;
/// Grid transform snapping toggle icon - Layer 21.
pub const ICON_SNAP_GRID: [f32; 4] = layer_uv(ICON_SNAP_GRID_LAYER);

/// Layer index for angle/rotation snap toggle icon.
pub const ICON_SNAP_ROTATE_LAYER: u32 = 22;
/// Angle/rotation transform snapping toggle icon - Layer 22.
pub const ICON_SNAP_ROTATE: [f32; 4] = layer_uv(ICON_SNAP_ROTATE_LAYER);

/// Layer index for open folder icon.
pub const ICON_FOLDER_OPEN_LAYER: u32 = 23;
/// Open folder icon representing expanded directory nodes - Layer 23.
pub const ICON_FOLDER_OPEN: [f32; 4] = layer_uv(ICON_FOLDER_OPEN_LAYER);

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

    #[test]
    fn test_embedded_assets_have_valid_png_signatures_and_expected_ihdr_dimensions() {
        assert!(EDITOR_ATLAS_BYTES.starts_with(&PNG_SIGNATURE));
        assert!(AEON_LOGO_BYTES.starts_with(&PNG_SIGNATURE));

        let width = u32::from_be_bytes([
            EDITOR_ATLAS_BYTES[16],
            EDITOR_ATLAS_BYTES[17],
            EDITOR_ATLAS_BYTES[18],
            EDITOR_ATLAS_BYTES[19],
        ]);
        let height = u32::from_be_bytes([
            EDITOR_ATLAS_BYTES[20],
            EDITOR_ATLAS_BYTES[21],
            EDITOR_ATLAS_BYTES[22],
            EDITOR_ATLAS_BYTES[23],
        ]);
        assert_eq!(width % EDITOR_ATLAS_TILE_SIZE, 0);
        assert_eq!(height % EDITOR_ATLAS_TILE_SIZE, 0);
        let tile_count = (width / EDITOR_ATLAS_TILE_SIZE) * (height / EDITOR_ATLAS_TILE_SIZE);
        assert_eq!(tile_count, EDITOR_ATLAS_STATIC_ICON_COUNT);
    }

    #[test]
    fn test_static_icon_layers_are_unique_and_below_thumbnail_range() {
        let layers = [
            ICON_SELECT_LAYER,
            ICON_TRANSLATE_LAYER,
            ICON_ROTATE_LAYER,
            ICON_SCALE_LAYER,
            ICON_EYE_OPEN_LAYER,
            ICON_EYE_CLOSED_LAYER,
            ICON_FOLDER_LAYER,
            ICON_CUBE_LAYER,
            ICON_LIGHT_LAYER,
            ICON_CAMERA_LAYER,
            ICON_SPHERE_LAYER,
            ICON_PLUS_LAYER,
            ICON_WIREFRAME_LAYER,
            ICON_WORLD_LAYER,
            ICON_LOCAL_LAYER,
            ICON_AUDIO_LAYER,
            ICON_GEAR_LAYER,
            ICON_SPARKLE_LAYER,
            ICON_CHEVRON_DOWN_LAYER,
            ICON_CHEVRON_UP_LAYER,
            EDITOR_LOGO_LAYER,
            ICON_SNAP_GRID_LAYER,
            ICON_SNAP_ROTATE_LAYER,
            ICON_FOLDER_OPEN_LAYER,
        ];
        assert_eq!(layers.len(), EDITOR_ATLAS_STATIC_ICON_COUNT as usize);

        for (i, &layer) in layers.iter().enumerate() {
            assert_eq!(layer, i as u32);
            assert!(layer < FIRST_THUMBNAIL_LAYER);
            assert_eq!(layer_uv(layer), [0.0, 0.0, 1.0, layer as f32]);
        }
    }

    #[test]
    fn test_logo_crop_rect_and_layer_capacity_boundaries() {
        const {
            assert!(EDITOR_LOGO_CROP_RECT[2] == EDITOR_LOGO_CROP_RECT[3]);
            assert!(EDITOR_LOGO_CROP_RECT[2] > 0);
            assert!(FIRST_THUMBNAIL_LAYER < EDITOR_ATLAS_LAYERS);
            assert!(EDITOR_LOGO_LAYER < FIRST_THUMBNAIL_LAYER);
        }
    }
}
