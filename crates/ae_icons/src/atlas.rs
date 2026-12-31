// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical editor icon layer indices, thumbnail array metadata, and UV slot constants.
//!
//! Static icon geometry lives exclusively in normalized `16×16` SVG files under
//! `assets/icons/src/` and is registered by [`crate::icon_id::IconId`]. This module retains the
//! shared numeric layer constants consumed across UI panels, viewport gizmos, and the separate
//! asset browser thumbnail `Texture2DArray`.

/// Square pixel resolution of each layer in the dynamic asset thumbnail texture array.
pub const EDITOR_ATLAS_TILE_SIZE: u32 = 64;

/// Total static + dynamic array capacity reserved on the editor thumbnail GPU texture array.
/// Provides `EDITOR_ATLAS_LAYERS - FIRST_THUMBNAIL_LAYER` (352) dynamic thumbnail slots above
/// the static SVG icon index threshold (`0..160`).
pub const EDITOR_ATLAS_LAYERS: u32 = 512;

/// Legacy static icon count constant; runtime SVG slots span `0..FIRST_THUMBNAIL_LAYER` (`0..160`).
pub const EDITOR_ATLAS_STATIC_ICON_COUNT: u32 = 64;

/// Numeric slot index carrying the primary Aeon brand mark (`aeon_logo.svg`).
pub const EDITOR_LOGO_LAYER: u32 = 20;

/// Starting layer index above static icon slots (`0..160`) reserved for dynamic thumbnails.
pub const FIRST_THUMBNAIL_LAYER: u32 = 160;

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

/// Engine branding mark icon (`aeon_logo.svg`) - Slot 20.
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

// ── Row 6: Playback Transport Controls (Layers 24..27) ────────────────────────

/// Layer index for forward play transport icon.
pub const ICON_PLAY_LAYER: u32 = 24;
/// Right-pointing triangle icon for starting playback or simulation - Layer 24.
pub const ICON_PLAY: [f32; 4] = layer_uv(ICON_PLAY_LAYER);

/// Layer index for reverse play transport icon.
pub const ICON_PLAY_REVERSE_LAYER: u32 = 25;
/// Left-pointing triangle icon for reverse playback or step-back actions - Layer 25.
pub const ICON_PLAY_REVERSE: [f32; 4] = layer_uv(ICON_PLAY_REVERSE_LAYER);

/// Layer index for pause transport icon.
pub const ICON_PAUSE_LAYER: u32 = 26;
/// Double vertical bar icon for pausing active playback or simulation - Layer 26.
pub const ICON_PAUSE: [f32; 4] = layer_uv(ICON_PAUSE_LAYER);

/// Layer index for stop transport icon.
pub const ICON_STOP_LAYER: u32 = 27;
/// Solid square icon for stopping active playback or simulation - Layer 27.
pub const ICON_STOP: [f32; 4] = layer_uv(ICON_STOP_LAYER);

// ── Row 7: Pan, Undo & Lock Controls (Layers 28..31) ──────────────────────────

/// Layer index for hand pan tool icon.
pub const ICON_HAND_LAYER: u32 = 28;
/// Open palm icon representing viewport pan and grab navigation - Layer 28.
pub const ICON_HAND: [f32; 4] = layer_uv(ICON_HAND_LAYER);

/// Layer index for undo history action icon.
pub const ICON_UNDO_LAYER: u32 = 29;
/// Curved left arrow icon representing undo and revert operations - Layer 29.
pub const ICON_UNDO: [f32; 4] = layer_uv(ICON_UNDO_LAYER);

/// Layer index for closed padlock icon.
pub const ICON_LOCK_LAYER: u32 = 30;
/// Closed padlock icon representing locked entities, axes, or panels - Layer 30.
pub const ICON_LOCK: [f32; 4] = layer_uv(ICON_LOCK_LAYER);

/// Layer index for open padlock icon.
pub const ICON_UNLOCK_LAYER: u32 = 31;
/// Open padlock icon representing unlocked editable entities, axes, or panels - Layer 31.
pub const ICON_UNLOCK: [f32; 4] = layer_uv(ICON_UNLOCK_LAYER);

// ── Row 8: Overflow, Capture, Terminal & Favorite (Layers 32..35) ─────────────

/// Layer index for vertical overflow menu icon.
pub const ICON_MORE_VERT_LAYER: u32 = 32;
/// Three vertically stacked squares representing secondary menus and options - Layer 32.
pub const ICON_MORE_VERT: [f32; 4] = layer_uv(ICON_MORE_VERT_LAYER);

/// Layer index for video camera icon.
pub const ICON_VIDEO_CAMERA_LAYER: u32 = 33;
/// Compact video camera icon representing capture, recording, or cinematic tracks - Layer 33.
pub const ICON_VIDEO_CAMERA: [f32; 4] = layer_uv(ICON_VIDEO_CAMERA_LAYER);

/// Layer index for terminal console icon.
pub const ICON_TERMINAL_LAYER: u32 = 34;
/// Framed prompt window (`>_`) representing developer console and script output - Layer 34.
pub const ICON_TERMINAL: [f32; 4] = layer_uv(ICON_TERMINAL_LAYER);

/// Layer index for star favorite icon.
pub const ICON_STAR_LAYER: u32 = 35;
/// Five-pointed star icon representing favorites, bookmarks, or featured items - Layer 35.
pub const ICON_STAR: [f32; 4] = layer_uv(ICON_STAR_LAYER);

// ── Row 9: Editor Panels & Diagnostics (Layers 36..39) ────────────────────────

/// Layer index for UI designer panel icon.
pub const ICON_UI_PANEL_LAYER: u32 = 36;
/// Framed window labeled `UI` representing interface design views and HUD tools - Layer 36.
pub const ICON_UI_PANEL: [f32; 4] = layer_uv(ICON_UI_PANEL_LAYER);

/// Layer index for scene hierarchy tree icon.
pub const ICON_HIERARCHY_LAYER: u32 = 37;
/// Branching node diagram representing scene hierarchy and outliner trees - Layer 37.
pub const ICON_HIERARCHY: [f32; 4] = layer_uv(ICON_HIERARCHY_LAYER);

/// Layer index for statistics bar chart icon.
pub const ICON_STATS_LAYER: u32 = 38;
/// Framed bar chart icon representing profiler metrics and telemetry panels - Layer 38.
pub const ICON_STATS: [f32; 4] = layer_uv(ICON_STATS_LAYER);

/// Layer index for info inspector panel icon.
pub const ICON_INFO_PANEL_LAYER: u32 = 39;
/// Framed window displaying `i` representing inspector details and documentation - Layer 39.
pub const ICON_INFO_PANEL: [f32; 4] = layer_uv(ICON_INFO_PANEL_LAYER);

// ── Row 10: Focus, Profile, Time & Layout (Layers 40..43) ─────────────────────

/// Layer index for fullscreen focus frame icon.
pub const ICON_FULLSCREEN_LAYER: u32 = 40;
/// Four corner bracket frame representing fullscreen, focus, or bounds framing - Layer 40.
pub const ICON_FULLSCREEN: [f32; 4] = layer_uv(ICON_FULLSCREEN_LAYER);

/// Layer index for user profile icon.
pub const ICON_USER_LAYER: u32 = 41;
/// Circular person silhouette representing player profiles, owners, or accounts - Layer 41.
pub const ICON_USER: [f32; 4] = layer_uv(ICON_USER_LAYER);

/// Layer index for clock history icon.
pub const ICON_CLOCK_LAYER: u32 = 42;
/// Clock face with hands representing recent history, timestamps, or timelines - Layer 42.
pub const ICON_CLOCK: [f32; 4] = layer_uv(ICON_CLOCK_LAYER);

/// Layer index for split view layout icon.
pub const ICON_SPLIT_VIEW_LAYER: u32 = 43;
/// Vertically split window icon representing dual-pane and split-screen layouts - Layer 43.
pub const ICON_SPLIT_VIEW: [f32; 4] = layer_uv(ICON_SPLIT_VIEW_LAYER);

// ── Row 11: Add Grid, Delete, Warning & Help (Layers 44..47) ──────────────────

/// Layer index for add-item grid icon.
pub const ICON_APPS_ADD_LAYER: u32 = 44;
/// Two-by-two grid with plus sign representing adding widgets, modules, or assets - Layer 44.
pub const ICON_APPS_ADD: [f32; 4] = layer_uv(ICON_APPS_ADD_LAYER);

/// Layer index for trash delete icon.
pub const ICON_TRASH_LAYER: u32 = 45;
/// Trash bin icon representing delete, remove, and clear actions - Layer 45.
pub const ICON_TRASH: [f32; 4] = layer_uv(ICON_TRASH_LAYER);

/// Layer index for warning triangle icon.
pub const ICON_WARNING_LAYER: u32 = 46;
/// Exclamation triangle icon representing warnings, cautions, and validation alerts - Layer 46.
pub const ICON_WARNING: [f32; 4] = layer_uv(ICON_WARNING_LAYER);

/// Layer index for help question mark icon.
pub const ICON_HELP_LAYER: u32 = 47;
/// Question mark icon representing help overlays, tooltips, and unknown entries - Layer 47.
pub const ICON_HELP: [f32; 4] = layer_uv(ICON_HELP_LAYER);

// ── Row 12: List, Redo, Animation & Material (Layers 48..51) ──────────────────

/// Layer index for list view toggle icon.
pub const ICON_LIST_LAYER: u32 = 48;
/// Three-row horizontal list icon representing tabular or list view modes - Layer 48.
pub const ICON_LIST: [f32; 4] = layer_uv(ICON_LIST_LAYER);

/// Layer index for redo history action icon.
pub const ICON_REDO_LAYER: u32 = 49;
/// Curved right arrow icon mirroring [`ICON_UNDO`] for redo operations - Layer 49.
pub const ICON_REDO: [f32; 4] = layer_uv(ICON_REDO_LAYER);

/// Layer index for animation clapperboard icon.
pub const ICON_ANIMATION_LAYER: u32 = 50;
/// Clapperboard icon with play cutout representing timelines and animation assets - Layer 50.
pub const ICON_ANIMATION: [f32; 4] = layer_uv(ICON_ANIMATION_LAYER);

/// Layer index for material shader sphere icon.
pub const ICON_MATERIAL_LAYER: u32 = 51;
/// Monochrome quadrant-shaded sphere representing materials and shader authoring - Layer 51.
pub const ICON_MATERIAL: [f32; 4] = layer_uv(ICON_MATERIAL_LAYER);

// ── Row 13: Animator, Image, Script & Lightning (Layers 52..55) ───────────────

/// Layer index for animator state-graph icon.
pub const ICON_ANIMATOR_LAYER: u32 = 52;
/// Connected state nodes representing animation graphs and state machines - Layer 52.
pub const ICON_ANIMATOR: [f32; 4] = layer_uv(ICON_ANIMATOR_LAYER);

/// Layer index for framed image/sprite icon.
pub const ICON_IMAGE_LAYER: u32 = 53;
/// Framed landscape picture representing images, textures, and 2D sprites - Layer 53.
pub const ICON_IMAGE: [f32; 4] = layer_uv(ICON_IMAGE_LAYER);

/// Layer index for script code document icon.
pub const ICON_SCRIPT_LAYER: u32 = 54;
/// Folded document with punched angle brackets representing scripts and source files - Layer 54.
pub const ICON_SCRIPT: [f32; 4] = layer_uv(ICON_SCRIPT_LAYER);

/// Layer index for lightning bolt icon.
pub const ICON_LIGHTNING_LAYER: u32 = 55;
/// Bold lightning bolt representing velocity, forces, triggers, and runtime bursts - Layer 55.
pub const ICON_LIGHTNING: [f32; 4] = layer_uv(ICON_LIGHTNING_LAYER);

// ── Row 14: Sliders, Text, Checkbox & Package (Layers 56..59) ─────────────────

/// Layer index for horizontal sliders icon.
pub const ICON_SLIDERS_LAYER: u32 = 56;
/// Three horizontal range sliders representing numeric tuning and UI sliders - Layer 56.
pub const ICON_SLIDERS: [f32; 4] = layer_uv(ICON_SLIDERS_LAYER);

/// Layer index for typography `T` icon.
pub const ICON_TEXT_LAYER: u32 = 57;
/// Bold `T` glyph representing text labels, headings, and typography controls - Layer 57.
pub const ICON_TEXT: [f32; 4] = layer_uv(ICON_TEXT_LAYER);

/// Layer index for checked box icon.
pub const ICON_CHECKBOX_LAYER: u32 = 58;
/// Solid rounded square with punched checkmark representing boolean toggles and checkboxes - Layer 58.
pub const ICON_CHECKBOX: [f32; 4] = layer_uv(ICON_CHECKBOX_LAYER);

/// Layer index for isometric package box icon.
pub const ICON_PACKAGE_LAYER: u32 = 59;
/// Isometric shipping box representing exports, bundles, slots, and packaged prefabs - Layer 59.
pub const ICON_PACKAGE: [f32; 4] = layer_uv(ICON_PACKAGE_LAYER);

// ── Row 15: Palette, Button, Text Input & Plugin (Layers 60..63) ──────────────

/// Layer index for painter's palette icon.
pub const ICON_PALETTE_LAYER: u32 = 60;
/// Solid palette with paint wells representing styling, themes, and UI canvas controls - Layer 60.
pub const ICON_PALETTE: [f32; 4] = layer_uv(ICON_PALETTE_LAYER);

/// Layer index for interactive UI button icon.
pub const ICON_BUTTON_LAYER: u32 = 61;
/// Rounded pill frame with centered bar representing interactive UI buttons - Layer 61.
pub const ICON_BUTTON: [f32; 4] = layer_uv(ICON_BUTTON_LAYER);

/// Layer index for text input field icon.
pub const ICON_TEXT_INPUT_LAYER: u32 = 62;
/// Input box containing a vertical I-beam caret representing editable text fields - Layer 62.
pub const ICON_TEXT_INPUT: [f32; 4] = layer_uv(ICON_TEXT_INPUT_LAYER);

/// Layer index for plugin/custom component puzzle icon.
pub const ICON_PLUGIN_LAYER: u32 = 63;
/// Outlined jigsaw puzzle piece representing plugins, extensions, and custom dynamic components - Layer 63.
pub const ICON_PLUGIN: [f32; 4] = layer_uv(ICON_PLUGIN_LAYER);

// ── Extended SVG Icon Slots (Slots 64..76) ────────────────────────────────────

/// Slot index for the nested isometric cube emblem (`logo_cube.svg`).
pub const ICON_LOGO_CUBE_LAYER: u32 = 64;
/// Nested isometric cube emblem icon - Slot 64.
pub const ICON_LOGO_CUBE: [f32; 4] = layer_uv(ICON_LOGO_CUBE_LAYER);

/// Slot index for the navigation compass icon (`compass.svg`).
pub const ICON_COMPASS_LAYER: u32 = 65;
/// Navigation compass icon - Slot 65.
pub const ICON_COMPASS: [f32; 4] = layer_uv(ICON_COMPASS_LAYER);

/// Slot index for the keyboard shortcuts icon (`keyboard.svg`).
pub const ICON_KEYBOARD_LAYER: u32 = 66;
/// Keyboard shortcuts icon - Slot 66.
pub const ICON_KEYBOARD: [f32; 4] = layer_uv(ICON_KEYBOARD_LAYER);

/// Slot index for the computer mouse input icon (`mouse.svg`).
pub const ICON_MOUSE_LAYER: u32 = 67;
/// Computer mouse input controls icon - Slot 67.
pub const ICON_MOUSE: [f32; 4] = layer_uv(ICON_MOUSE_LAYER);

/// Slot index for the experimental flask icon (`flask.svg`).
pub const ICON_FLASK_LAYER: u32 = 68;
/// Experimental laboratory flask icon - Slot 68.
pub const ICON_FLASK: [f32; 4] = layer_uv(ICON_FLASK_LAYER);

/// Slot index for the search magnifying glass icon (`search.svg`).
pub const ICON_SEARCH_LAYER: u32 = 69;
/// Magnifying glass search icon - Slot 69.
pub const ICON_SEARCH: [f32; 4] = layer_uv(ICON_SEARCH_LAYER);

/// Slot index for the floppy disk save icon (`save.svg`).
pub const ICON_SAVE_LAYER: u32 = 70;
/// Floppy disk save action icon - Slot 70.
pub const ICON_SAVE: [f32; 4] = layer_uv(ICON_SAVE_LAYER);

/// Slot index for the circular refresh arrow icon (`refresh.svg`).
pub const ICON_REFRESH_LAYER: u32 = 71;
/// Circular reload/refresh arrow icon - Slot 71.
pub const ICON_REFRESH: [f32; 4] = layer_uv(ICON_REFRESH_LAYER);

/// Slot index for the stacked copy/duplicate icon (`copy.svg`).
pub const ICON_COPY_LAYER: u32 = 72;
/// Stacked document copy/duplicate icon - Slot 72.
pub const ICON_COPY: [f32; 4] = layer_uv(ICON_COPY_LAYER);

/// Slot index for the close cross icon (`close.svg`).
pub const ICON_CLOSE_LAYER: u32 = 73;
/// Diagonal cross close/dismiss icon - Slot 73.
pub const ICON_CLOSE: [f32; 4] = layer_uv(ICON_CLOSE_LAYER);

/// Slot index for the funnel filter icon (`filter.svg`).
pub const ICON_FILTER_LAYER: u32 = 74;
/// Funnel filter icon - Slot 74.
pub const ICON_FILTER: [f32; 4] = layer_uv(ICON_FILTER_LAYER);

/// Slot index for the snapping magnet icon (`magnet.svg`).
pub const ICON_MAGNET_LAYER: u32 = 75;
/// Horseshoe snapping magnet icon - Slot 75.
pub const ICON_MAGNET: [f32; 4] = layer_uv(ICON_MAGNET_LAYER);

/// Slot index for the meridian globe icon (`globe.svg`).
pub const ICON_GLOBE_LAYER: u32 = 76;
/// Meridian globe localization/web icon - Slot 76.
pub const ICON_GLOBE: [f32; 4] = layer_uv(ICON_GLOBE_LAYER);

// ── Extended SVG Icon Slots (Slots 77..88) ────────────────────────────────────

/// Slot index for the right-triangle set square icon (`set_square.svg`).
pub const ICON_SET_SQUARE_LAYER: u32 = 77;
/// Right-triangle drafting set square icon - Slot 77.
pub const ICON_SET_SQUARE: [f32; 4] = layer_uv(ICON_SET_SQUARE_LAYER);

/// Slot index for the split shield icon (`shield.svg`).
pub const ICON_SHIELD_LAYER: u32 = 78;
/// Split heraldic shield collider/security icon - Slot 78.
pub const ICON_SHIELD: [f32; 4] = layer_uv(ICON_SHIELD_LAYER);

/// Slot index for the horizontal ruler icon (`ruler.svg`).
pub const ICON_RULER_LAYER: u32 = 79;
/// Horizontal measurement ruler icon - Slot 79.
pub const ICON_RULER: [f32; 4] = layer_uv(ICON_RULER_LAYER);

/// Slot index for the gamepad controller icon (`gamepad.svg`).
pub const ICON_GAMEPAD_LAYER: u32 = 80;
/// Classic game controller input icon - Slot 80.
pub const ICON_GAMEPAD: [f32; 4] = layer_uv(ICON_GAMEPAD_LAYER);

/// Slot index for the running figure icon (`runner.svg`).
pub const ICON_RUNNER_LAYER: u32 = 81;
/// Running figure locomotion/character-controller icon - Slot 81.
pub const ICON_RUNNER: [f32; 4] = layer_uv(ICON_RUNNER_LAYER);

/// Slot index for the angled metadata tag icon (`tag.svg`).
pub const ICON_TAG_LAYER: u32 = 82;
/// Angled metadata/entity tag icon - Slot 82.
pub const ICON_TAG: [f32; 4] = layer_uv(ICON_TAG_LAYER);

/// Slot index for the desktop monitor icon (`monitor.svg`).
pub const ICON_MONITOR_LAYER: u32 = 83;
/// Desktop display monitor hardware icon - Slot 83.
pub const ICON_MONITOR: [f32; 4] = layer_uv(ICON_MONITOR_LAYER);

/// Slot index for the bare check mark icon (`check.svg`).
pub const ICON_CHECK_LAYER: u32 = 84;
/// Standalone check mark confirmation icon - Slot 84.
pub const ICON_CHECK: [f32; 4] = layer_uv(ICON_CHECK_LAYER);

/// Slot index for the concentric target icon (`target.svg`).
pub const ICON_TARGET_LAYER: u32 = 85;
/// Concentric bullseye target/anchor icon - Slot 85.
pub const ICON_TARGET: [f32; 4] = layer_uv(ICON_TARGET_LAYER);

/// Slot index for the arcade joystick icon (`joystick.svg`).
pub const ICON_JOYSTICK_LAYER: u32 = 86;
/// Arcade/virtual joystick analog control icon - Slot 86.
pub const ICON_JOYSTICK: [f32; 4] = layer_uv(ICON_JOYSTICK_LAYER);

/// Slot index for the solid droplet icon (`droplet.svg`).
pub const ICON_DROPLET_LAYER: u32 = 87;
/// Solid droplet opacity/alpha/fluid icon - Slot 87.
pub const ICON_DROPLET: [f32; 4] = layer_uv(ICON_DROPLET_LAYER);

/// Slot index for the stacked layers icon (`layers.svg`).
pub const ICON_LAYERS_LAYER: u32 = 88;
/// Stacked diamond layers/Z-order icon - Slot 88.
pub const ICON_LAYERS: [f32; 4] = layer_uv(ICON_LAYERS_LAYER);

/// Slot index for the interlocking chain link icon (`link.svg`).
pub const ICON_LINK_LAYER: u32 = 89;
/// Interlocking chain link parenting/joint icon - Slot 89.
pub const ICON_LINK: [f32; 4] = layer_uv(ICON_LINK_LAYER);

/// Slot index for the diagonal pencil edit icon (`edit.svg`).
pub const ICON_EDIT_LAYER: u32 = 90;
/// Diagonal pencil edit/notes icon - Slot 90.
pub const ICON_EDIT: [f32; 4] = layer_uv(ICON_EDIT_LAYER);

/// Slot index for the sweeping broom clear icon (`clear.svg`).
pub const ICON_CLEAR_LAYER: u32 = 91;
/// Sweeping broom clear/reset icon - Slot 91.
pub const ICON_CLEAR: [f32; 4] = layer_uv(ICON_CLEAR_LAYER);

/// Slot index for the step-forward transport icon (`step_forward.svg`).
pub const ICON_STEP_FORWARD_LAYER: u32 = 92;
/// Single-frame step forward transport icon - Slot 92.
pub const ICON_STEP_FORWARD: [f32; 4] = layer_uv(ICON_STEP_FORWARD_LAYER);

/// Slot index for the skip-to-start transport icon (`skip_start.svg`).
pub const ICON_SKIP_START_LAYER: u32 = 93;
/// Jump to timeline start transport icon - Slot 93.
pub const ICON_SKIP_START: [f32; 4] = layer_uv(ICON_SKIP_START_LAYER);

/// Slot index for the rocket launch/speed icon (`rocket.svg`).
pub const ICON_ROCKET_LAYER: u32 = 94;
/// Upright rocket speed/launch icon - Slot 94.
pub const ICON_ROCKET: [f32; 4] = layer_uv(ICON_ROCKET_LAYER);

/// Slot index for the power/exit icon (`power.svg`).
pub const ICON_POWER_LAYER: u32 = 95;
/// Open circle power/exit icon - Slot 95.
pub const ICON_POWER: [f32; 4] = layer_uv(ICON_POWER_LAYER);

/// Slot index for the new-file document icon (`file_new.svg`).
pub const ICON_FILE_NEW_LAYER: u32 = 96;
/// Folded document with plus sign new-file icon - Slot 96.
pub const ICON_FILE_NEW: [f32; 4] = layer_uv(ICON_FILE_NEW_LAYER);

/// Slot index for the desktop window icon (`window.svg`).
pub const ICON_WINDOW_LAYER: u32 = 97;
/// Desktop window frame icon - Slot 97.
pub const ICON_WINDOW: [f32; 4] = layer_uv(ICON_WINDOW_LAYER);

/// Slot index for the cloud/sky environment icon (`cloud.svg`).
pub const ICON_CLOUD_LAYER: u32 = 98;
/// Atmospheric cloud/sky environment icon - Slot 98.
pub const ICON_CLOUD: [f32; 4] = layer_uv(ICON_CLOUD_LAYER);

/// Slot index for the half-filled shadow/contrast icon (`shadow.svg`).
pub const ICON_SHADOW_LAYER: u32 = 99;
/// Half-filled contrast/shadow circle icon - Slot 99.
pub const ICON_SHADOW: [f32; 4] = layer_uv(ICON_SHADOW_LAYER);

/// Slot index for the nautical anchor constraint icon (`anchor.svg`).
pub const ICON_ANCHOR_LAYER: u32 = 100;
/// Nautical anchor layout constraint icon - Slot 100.
pub const ICON_ANCHOR: [f32; 4] = layer_uv(ICON_ANCHOR_LAYER);

/// Slot index for the map pin world-anchor icon (`pin.svg`).
pub const ICON_PIN_LAYER: u32 = 101;
/// Map pin world-anchor icon - Slot 101.
pub const ICON_PIN: [f32; 4] = layer_uv(ICON_PIN_LAYER);

/// Slot index for the pennant flag icon (`flag.svg`).
pub const ICON_FLAG_LAYER: u32 = 102;
/// Pennant flag marker icon - Slot 102.
pub const ICON_FLAG: [f32; 4] = layer_uv(ICON_FLAG_LAYER);

/// Slot index for the dual sine wave icon (`wave.svg`).
pub const ICON_WAVE_LAYER: u32 = 103;
/// Dual sine wave fluid/signal icon - Slot 103.
pub const ICON_WAVE: [f32; 4] = layer_uv(ICON_WAVE_LAYER);

/// Slot index for the horizontal fog/mist icon (`fog.svg`).
pub const ICON_FOG_LAYER: u32 = 104;
/// Horizontal mist/fog atmospheric icon - Slot 104.
pub const ICON_FOG: [f32; 4] = layer_uv(ICON_FOG_LAYER);

/// Slot index for the mobile phone viewport icon (`mobile.svg`).
pub const ICON_MOBILE_LAYER: u32 = 105;
/// Vertical mobile phone viewport icon - Slot 105.
pub const ICON_MOBILE: [f32; 4] = layer_uv(ICON_MOBILE_LAYER);

/// Slot index for the tablet viewport icon (`tablet.svg`).
pub const ICON_TABLET_LAYER: u32 = 106;
/// Wide tablet viewport icon - Slot 106.
pub const ICON_TABLET: [f32; 4] = layer_uv(ICON_TABLET_LAYER);

/// Slot index for the widescreen television viewport icon (`tv.svg`).
pub const ICON_TV_LAYER: u32 = 107;
/// Widescreen television viewport icon - Slot 107.
pub const ICON_TV: [f32; 4] = layer_uv(ICON_TV_LAYER);

/// Slot index for the faceted diamond gem icon (`gem.svg`).
pub const ICON_GEM_LAYER: u32 = 108;
/// Faceted diamond gem experimental/feature icon - Slot 108.
pub const ICON_GEM: [f32; 4] = layer_uv(ICON_GEM_LAYER);

/// Slot index for the crossed scissors cutout icon (`cut.svg`).
pub const ICON_CUT_LAYER: u32 = 109;
/// Crossed scissors cutout/mask icon - Slot 109.
pub const ICON_CUT: [f32; 4] = layer_uv(ICON_CUT_LAYER);

/// Slot index for the crystal sphere material icon (`crystal.svg`).
pub const ICON_CRYSTAL_LAYER: u32 = 110;
/// Crystal sphere material/shader icon - Slot 110.
pub const ICON_CRYSTAL: [f32; 4] = layer_uv(ICON_CRYSTAL_LAYER);

/// Slot index for the staggered brick roughness icon (`roughness.svg`).
pub const ICON_ROUGHNESS_LAYER: u32 = 111;
/// Staggered brick roughness/surface icon - Slot 111.
pub const ICON_ROUGHNESS: [f32; 4] = layer_uv(ICON_ROUGHNESS_LAYER);

/// Slot index for the right-pointing arrow icon (`arrow_right.svg`).
pub const ICON_ARROW_RIGHT_LAYER: u32 = 112;
/// Bold right-pointing arrow transition/velocity icon - Slot 112.
pub const ICON_ARROW_RIGHT: [f32; 4] = layer_uv(ICON_ARROW_RIGHT_LAYER);

/// Slot index for the wind force/action icon (`wind.svg`).
pub const ICON_WIND_LAYER: u32 = 113;
/// Stylized wind gusts force/action icon - Slot 113.
pub const ICON_WIND: [f32; 4] = layer_uv(ICON_WIND_LAYER);

/// Slot index for the notification bell icon (`bell.svg`).
pub const ICON_BELL_LAYER: u32 = 114;
/// Notification bell toast/alert icon - Slot 114.
pub const ICON_BELL: [f32; 4] = layer_uv(ICON_BELL_LAYER);

/// Slot index for the speech bubble tooltip icon (`tooltip.svg`).
pub const ICON_TOOLTIP_LAYER: u32 = 115;
/// Speech bubble tooltip/comment icon - Slot 115.
pub const ICON_TOOLTIP: [f32; 4] = layer_uv(ICON_TOOLTIP_LAYER);

/// Slot index for the multi-tab container icon (`tabs.svg`).
pub const ICON_TABS_LAYER: u32 = 116;
/// Multi-tab container UI widget icon - Slot 116.
pub const ICON_TABS: [f32; 4] = layer_uv(ICON_TABS_LAYER);

/// Slot index for the audio listener ear icon (`ear.svg`).
pub const ICON_EAR_LAYER: u32 = 117;
/// Ear audio listener icon - Slot 117.
pub const ICON_EAR: [f32; 4] = layer_uv(ICON_EAR_LAYER);

/// Slot index for the radiating beacon sensor icon (`sensor.svg`).
pub const ICON_SENSOR_LAYER: u32 = 118;
/// Radiating beacon sensor/trigger icon - Slot 118.
pub const ICON_SENSOR: [f32; 4] = layer_uv(ICON_SENSOR_LAYER);

/// Slot index for the hex nut metallic icon (`bolt.svg`).
pub const ICON_BOLT_LAYER: u32 = 119;
/// Hex nut metallic material/hardware icon - Slot 119.
pub const ICON_BOLT: [f32; 4] = layer_uv(ICON_BOLT_LAYER);

/// Slot index for the sun-behind-cloud IBL icon (`sun_cloud.svg`).
pub const ICON_SUN_CLOUD_LAYER: u32 = 120;
/// Sun behind cloud IBL environment icon - Slot 120.
pub const ICON_SUN_CLOUD: [f32; 4] = layer_uv(ICON_SUN_CLOUD_LAYER);

/// Slot index for the reflective mirror SSR icon (`mirror.svg`).
pub const ICON_MIRROR_LAYER: u32 = 121;
/// Reflective framed mirror SSR icon - Slot 121.
pub const ICON_MIRROR: [f32; 4] = layer_uv(ICON_MIRROR_LAYER);

/// Slot index for the dual-pane foldable display icon (`foldable.svg`).
pub const ICON_FOLDABLE_LAYER: u32 = 122;
/// Dual-pane foldable display icon - Slot 122.
pub const ICON_FOLDABLE: [f32; 4] = layer_uv(ICON_FOLDABLE_LAYER);

/// Slot index for the vertical capsule primitive icon (`capsule.svg`).
pub const ICON_CAPSULE_LAYER: u32 = 123;
/// Vertical pill capsule primitive icon - Slot 123.
pub const ICON_CAPSULE: [f32; 4] = layer_uv(ICON_CAPSULE_LAYER);

/// Slot index for the isometric torus primitive icon (`torus.svg`).
pub const ICON_TORUS_LAYER: u32 = 124;
/// Isometric ring torus primitive icon - Slot 124.
pub const ICON_TORUS: [f32; 4] = layer_uv(ICON_TORUS_LAYER);

/// Slot index for the moving platform icon (`platform.svg`).
pub const ICON_PLATFORM_LAYER: u32 = 125;
/// Moving platform with horizontal travel arrows icon - Slot 125.
pub const ICON_PLATFORM: [f32; 4] = layer_uv(ICON_PLATFORM_LAYER);

/// Slot index for the side-view weapon/blaster icon (`gun.svg`).
pub const ICON_GUN_LAYER: u32 = 126;
/// Side-view weapon/shoot action icon - Slot 126.
pub const ICON_GUN: [f32; 4] = layer_uv(ICON_GUN_LAYER);

/// Slot index for the explosion starburst icon (`explosion.svg`).
pub const ICON_EXPLOSION_LAYER: u32 = 127;
/// Multi-point explosion starburst icon - Slot 127.
pub const ICON_EXPLOSION: [f32; 4] = layer_uv(ICON_EXPLOSION_LAYER);

/// Slot index for the recessed cavity/AO icon (`cavity.svg`).
pub const ICON_CAVITY_LAYER: u32 = 128;
/// Recessed cavity ambient-occlusion icon - Slot 128.
pub const ICON_CAVITY: [f32; 4] = layer_uv(ICON_CAVITY_LAYER);

/// Slot index for the UI padding box icon (`padding.svg`).
pub const ICON_PADDING_LAYER: u32 = 129;
/// Dashed outer frame with inner box UI padding icon - Slot 129.
pub const ICON_PADDING: [f32; 4] = layer_uv(ICON_PADDING_LAYER);

/// Slot index for the solid opaque square icon (`opaque.svg`).
pub const ICON_OPAQUE_LAYER: u32 = 130;
/// Solid square opaque surface mode icon - Slot 130.
pub const ICON_OPAQUE: [f32; 4] = layer_uv(ICON_OPAQUE_LAYER);

/// Slot index for the inset block icon (`block.svg`).
pub const ICON_BLOCK_LAYER: u32 = 131;
/// Framed inset solid block icon - Slot 131.
pub const ICON_BLOCK: [f32; 4] = layer_uv(ICON_BLOCK_LAYER);

/// Slot index for the castle turret preset icon (`castle.svg`).
pub const ICON_CASTLE_LAYER: u32 = 132;
/// Castle battlements scene preset icon - Slot 132.
pub const ICON_CASTLE: [f32; 4] = layer_uv(ICON_CASTLE_LAYER);

/// Slot index for the window minimize line icon (`window_minimize.svg`).
pub const ICON_WINDOW_MINIMIZE_LAYER: u32 = 133;
/// Window minimize horizontal bar icon - Slot 133.
pub const ICON_WINDOW_MINIMIZE: [f32; 4] = layer_uv(ICON_WINDOW_MINIMIZE_LAYER);

/// Slot index for the window maximize square icon (`window_maximize.svg`).
pub const ICON_WINDOW_MAXIMIZE_LAYER: u32 = 134;
/// Window maximize square frame icon - Slot 134.
pub const ICON_WINDOW_MAXIMIZE: [f32; 4] = layer_uv(ICON_WINDOW_MAXIMIZE_LAYER);

/// Slot index for the window restore overlapping squares icon (`window_restore.svg`).
pub const ICON_WINDOW_RESTORE_LAYER: u32 = 135;
/// Window restore overlapping frames icon - Slot 135.
pub const ICON_WINDOW_RESTORE: [f32; 4] = layer_uv(ICON_WINDOW_RESTORE_LAYER);

/// Slot index for the broom cleanup / garbage-collection icon (`broom.svg`).
pub const ICON_BROOM_LAYER: u32 = 136;
/// Angled broom cleanup icon - Slot 136.
pub const ICON_BROOM: [f32; 4] = layer_uv(ICON_BROOM_LAYER);

/// Slot index for the `LineRenderer` ribbon spline icon (`line_renderer.svg`).
pub const ICON_LINE_RENDERER_LAYER: u32 = 137;
/// Curved ribbon spline with control-point dots - Slot 137.
pub const ICON_LINE_RENDERER: [f32; 4] = layer_uv(ICON_LINE_RENDERER_LAYER);

#[cfg(test)]
mod tests {
    use super::*;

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
            ICON_PLAY_LAYER,
            ICON_PLAY_REVERSE_LAYER,
            ICON_PAUSE_LAYER,
            ICON_STOP_LAYER,
            ICON_HAND_LAYER,
            ICON_UNDO_LAYER,
            ICON_LOCK_LAYER,
            ICON_UNLOCK_LAYER,
            ICON_MORE_VERT_LAYER,
            ICON_VIDEO_CAMERA_LAYER,
            ICON_TERMINAL_LAYER,
            ICON_STAR_LAYER,
            ICON_UI_PANEL_LAYER,
            ICON_HIERARCHY_LAYER,
            ICON_STATS_LAYER,
            ICON_INFO_PANEL_LAYER,
            ICON_FULLSCREEN_LAYER,
            ICON_USER_LAYER,
            ICON_CLOCK_LAYER,
            ICON_SPLIT_VIEW_LAYER,
            ICON_APPS_ADD_LAYER,
            ICON_TRASH_LAYER,
            ICON_WARNING_LAYER,
            ICON_HELP_LAYER,
            ICON_LIST_LAYER,
            ICON_REDO_LAYER,
            ICON_ANIMATION_LAYER,
            ICON_MATERIAL_LAYER,
            ICON_ANIMATOR_LAYER,
            ICON_IMAGE_LAYER,
            ICON_SCRIPT_LAYER,
            ICON_LIGHTNING_LAYER,
            ICON_SLIDERS_LAYER,
            ICON_TEXT_LAYER,
            ICON_CHECKBOX_LAYER,
            ICON_PACKAGE_LAYER,
            ICON_PALETTE_LAYER,
            ICON_BUTTON_LAYER,
            ICON_TEXT_INPUT_LAYER,
            ICON_PLUGIN_LAYER,
        ];
        assert_eq!(layers.len(), EDITOR_ATLAS_STATIC_ICON_COUNT as usize);

        for (i, &layer) in layers.iter().enumerate() {
            assert_eq!(layer, i as u32);
            assert!(layer < FIRST_THUMBNAIL_LAYER);
            assert_eq!(layer_uv(layer), [0.0, 0.0, 1.0, layer as f32]);
        }
    }

    #[test]
    fn test_layer_capacity_boundaries() {
        const {
            assert!(EDITOR_ATLAS_STATIC_ICON_COUNT <= FIRST_THUMBNAIL_LAYER);
            assert!(FIRST_THUMBNAIL_LAYER < EDITOR_ATLAS_LAYERS);
            assert!(EDITOR_LOGO_LAYER < FIRST_THUMBNAIL_LAYER);
        }
    }
}
