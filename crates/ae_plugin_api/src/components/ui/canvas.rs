// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Universal canvas root, opacity/raycast group, platform safe-area, and world-space anchor
//! ECS components.
//!
//! Kept strictly free of rendering or windowing dependencies so headless simulations,
//! `ae_ui_core`, `ae_scene`, and `ae_export` can serialize and evaluate UI topologies uniformly.

use super::element::UiPadding;
use crate::identity::EntityGuid;
use serde::{Deserialize, Serialize};

/// Billboard orientation strategy used by [`UiCanvasRenderMode::WorldSpace`] canvases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiWorldSpaceBillboardMode {
    /// Canvas orientation follows its entity world transform rotation verbatim.
    #[default]
    None,
    /// Rotates around the world Y axis to face the active camera horizontally.
    Cylindrical,
    /// Orients the canvas plane orthogonally toward the active camera view direction.
    Spherical,
}

/// Projection space and coordinate mapping mode for a [`UiCanvas`].
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum UiCanvasRenderMode {
    /// Screen-aligned overlay drawn directly in logical viewport pixels above scene geometry.
    #[default]
    ScreenSpaceOverlay,
    /// Screen-aligned canvas projected at a fixed plane distance relative to a scene camera.
    ScreenSpaceCamera {
        /// Optional target camera entity GUID (falls back to active main camera when `None`).
        camera_entity: Option<EntityGuid>,
        /// Distance along the camera view axis in world meters.
        plane_distance: f32,
    },
    /// Embedded 3D quad plane positioned via the entity transform inside the world scene.
    WorldSpace {
        /// UI logical pixels mapped per 1.0 world meter.
        pixels_per_unit: f32,
        /// Optional automatic camera-facing billboard constraint.
        billboard_mode: UiWorldSpaceBillboardMode,
        /// Enables depth testing against scene geometry before compositing canvas fragments.
        depth_test: bool,
    },
}

/// DPI and resolution scaling policy evaluated at the canvas root.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiCanvasScaleMode {
    /// Preserves raw logical pixel units multiplied by a constant scale factor.
    ConstantPixelSize {
        /// Explicit UI pixel multiplier (default `1.0`).
        scale_factor: f32,
    },
    /// Scales uniformly relative to a virtual reference resolution `[width, height]`.
    ScaleWithScreenSize {
        /// Authoring baseline `[width, height]` in logical pixels (default `[1920.0, 1080.0]`).
        reference_resolution: [f32; 2],
        /// Blend factor between width matching (`0.0`) and height matching (`1.0`).
        match_width_or_height: f32,
    },
    /// Targets constant physical millimeter sizes across devices using OS DPI metrics.
    ConstantPhysicalSize {
        /// Fallback DPI assumed when the platform reports no physical screen density (default `96.0`).
        fallback_dpi: f32,
    },
}

impl Default for UiCanvasScaleMode {
    fn default() -> Self {
        Self::ScaleWithScreenSize {
            reference_resolution: [1920.0, 1080.0],
            match_width_or_height: 0.5,
        }
    }
}

/// Text and flex layout writing direction applied to a canvas or subtree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiLayoutDirection {
    /// Left-to-right horizontal progression.
    #[default]
    Ltr,
    /// Right-to-left horizontal mirroring (layout + bidirectional text base direction).
    Rtl,
    /// Inherits direction from ancestor canvas or active locale configuration.
    Inherit,
}

/// Root canvas container defining coordinate space, DPI scaling, sorting order, direction,
/// and local multiplayer ownership for its UI subtree.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiCanvas {
    /// Render space mapping strategy (`Overlay`, `ScreenSpaceCamera`, or `WorldSpace`).
    pub render_mode: UiCanvasRenderMode,
    /// Resolution/DPI scaling strategy applied to layout units under this canvas.
    pub scale_mode: UiCanvasScaleMode,
    /// Relative draw sorting layer across sibling canvases (higher draws later / on top).
    pub sorting_order: i32,
    /// Snaps static resolved layout rectangles to physical integer pixels for sharp 1px edges;
    /// post-layout [`UiRenderTransform`](super::element::UiRenderTransform) remains sub-pixel.
    pub pixel_perfect: bool,
    /// Default flex/RTL mirroring direction for this canvas tree.
    pub direction: UiLayoutDirection,
    /// Optional local player viewport owner index for split-screen routing (`None` = shared).
    pub player_index: Option<u8>,
}

impl Default for UiCanvas {
    fn default() -> Self {
        Self {
            render_mode: UiCanvasRenderMode::ScreenSpaceOverlay,
            scale_mode: UiCanvasScaleMode::default(),
            sorting_order: 0,
            pixel_perfect: true,
            direction: UiLayoutDirection::Ltr,
            player_index: None,
        }
    }
}

/// Hierarchical opacity, input blocking, and isolated composite-layer controls for a UI subtree.
///
/// When [`Self::isolated_layer`] is `true`, descendants composite into an intermediate surface
/// at full opacity before multiplying by [`Self::alpha`], eliminating sibling overlap bleed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiCanvasGroup {
    /// Normalized subtree opacity multiplier in range `[0.0, 1.0]`.
    pub alpha: f32,
    /// Enables pointer/gamepad interaction on descendants inside this group.
    pub interactable: bool,
    /// Causes descendants with `raycast_target: true` to block pointer hits beneath them.
    pub blocks_raycasts: bool,
    /// Prevents ancestor [`UiCanvasGroup`] values from overriding this group.
    pub ignore_parent_groups: bool,
    /// Composites the subtree into an offscreen surface before applying `alpha` once.
    pub isolated_layer: bool,
}

impl Default for UiCanvasGroup {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            interactable: true,
            blocks_raycasts: true,
            ignore_parent_groups: false,
            isolated_layer: false,
        }
    }
}

/// Insets its UI element rectangle by runtime platform safe-area bounds (notches, rounded corners,
/// dynamic bars, virtual keyboard occlusion).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiSafeArea {
    /// Apply left screen safe-area margin.
    pub apply_left: bool,
    /// Apply top screen safe-area margin (status bar / notch).
    pub apply_top: bool,
    /// Apply right screen safe-area margin.
    pub apply_right: bool,
    /// Apply bottom screen safe-area margin (gesture bar / IME occlusion).
    pub apply_bottom: bool,
    /// Additional constant designer margin added on top of OS safe-area insets.
    pub extra_insets: UiPadding,
}

impl Default for UiSafeArea {
    fn default() -> Self {
        Self {
            apply_left: true,
            apply_top: true,
            apply_right: true,
            apply_bottom: true,
            extra_insets: UiPadding::default(),
        }
    }
}

/// Projects a 3D world position or tracked entity [`EntityGuid`] onto screen-space canvas
/// coordinates each frame without writing game-specific UI logic inside engine crates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiWorldAnchor {
    /// Optional persistent world entity GUID whose world position anchors this element.
    pub target_entity: Option<EntityGuid>,
    /// Offset in world space (meters) relative to `target_entity` (or world origin when `None`).
    pub world_offset: [f32; 3],
    /// Offset in logical UI pixels added after screen-space projection.
    pub screen_offset: [f32; 2],
    /// Clamps the projected anchor coordinates inside visible screen bounds when `true`.
    pub clamp_to_screen: bool,
    /// Suppresses visibility when the anchored world point lies behind the camera near plane.
    pub hide_when_behind_camera: bool,
}

impl Default for UiWorldAnchor {
    fn default() -> Self {
        Self {
            target_entity: None,
            world_offset: [0.0, 0.0, 0.0],
            screen_offset: [0.0, 0.0],
            clamp_to_screen: false,
            hide_when_behind_camera: true,
        }
    }
}
