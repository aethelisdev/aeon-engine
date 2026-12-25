// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Universal UI transform geometry, constraints, post-layout render transform, relayout
//! isolation boundary, and granular dirty-flag components.

use serde::{Deserialize, Serialize};

const fn default_true() -> bool {
    true
}

const fn default_alpha_one() -> f32 {
    1.0
}

const fn default_pivot_center() -> [f32; 2] {
    [0.5, 0.5]
}

const fn default_size_delta() -> [f32; 2] {
    [100.0, 30.0]
}

#[inline]
pub(crate) const fn sanitize_finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

/// Screen-space anchor presets defining normalized origin coordinates `[0.0..1.0]` inside parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiAnchor {
    /// Top-left corner `(0.0, 0.0)`.
    #[default]
    TopLeft,
    /// Top horizontal center `(0.5, 0.0)`.
    TopCenter,
    /// Top-right corner `(1.0, 0.0)`.
    TopRight,
    /// Left vertical center `(0.0, 0.5)`.
    CenterLeft,
    /// Center of parent `(0.5, 0.5)`.
    Center,
    /// Right vertical center `(1.0, 0.5)`.
    CenterRight,
    /// Bottom-left corner `(0.0, 1.0)`.
    BottomLeft,
    /// Bottom horizontal center `(0.5, 1.0)`.
    BottomCenter,
    /// Bottom-right corner `(1.0, 1.0)`.
    BottomRight,
}

impl UiAnchor {
    /// Returns normalized parent anchor coordinates `[x, y]` in `[0.0, 1.0]`.
    #[inline]
    #[must_use]
    pub const fn normalized(self) -> [f32; 2] {
        match self {
            Self::TopLeft => [0.0, 0.0],
            Self::TopCenter => [0.5, 0.0],
            Self::TopRight => [1.0, 0.0],
            Self::CenterLeft => [0.0, 0.5],
            Self::Center => [0.5, 0.5],
            Self::CenterRight => [1.0, 0.5],
            Self::BottomLeft => [0.0, 1.0],
            Self::BottomCenter => [0.5, 1.0],
            Self::BottomRight => [1.0, 1.0],
        }
    }

    /// Recognizes an exact 9-point anchor preset when `anchor_min == anchor_max` matches one
    /// within floating-point epsilon (`1e-4`), returning `None` for custom or stretched anchors.
    #[must_use]
    pub fn from_normalized(anchor_min: [f32; 2], anchor_max: [f32; 2]) -> Option<Self> {
        const EPS: f32 = 1e-4;
        if (anchor_min[0] - anchor_max[0]).abs() > EPS
            || (anchor_min[1] - anchor_max[1]).abs() > EPS
        {
            return None;
        }
        let candidates = [
            Self::TopLeft,
            Self::TopCenter,
            Self::TopRight,
            Self::CenterLeft,
            Self::Center,
            Self::CenterRight,
            Self::BottomLeft,
            Self::BottomCenter,
            Self::BottomRight,
        ];
        candidates.into_iter().find(|preset| {
            let n = preset.normalized();
            (anchor_min[0] - n[0]).abs() <= EPS && (anchor_min[1] - n[1]).abs() <= EPS
        })
    }

    /// Computes the absolute pixel origin `[x, y]` inside a `(screen_w, screen_h)` container.
    #[inline]
    #[must_use]
    pub fn compute_origin(self, screen_w: f32, screen_h: f32) -> [f32; 2] {
        let [nx, ny] = self.normalized();
        [screen_w * nx, screen_h * ny]
    }
}

/// Screen-space 2D axis-aligned bounding rectangle (`min_x..max_x`, `min_y..max_y`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct UiRect {
    /// Minimum horizontal coordinate in logical pixels.
    pub min_x: f32,
    /// Minimum vertical coordinate in logical pixels.
    pub min_y: f32,
    /// Maximum horizontal coordinate in logical pixels.
    pub max_x: f32,
    /// Maximum vertical coordinate in logical pixels.
    pub max_y: f32,
}

impl UiRect {
    /// Constructs a new rectangle from min and max coordinates.
    #[must_use]
    pub const fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    /// Computes non-negative width of the rectangle.
    #[must_use]
    pub fn width(self) -> f32 {
        (self.max_x - self.min_x).max(0.0)
    }

    /// Computes non-negative height of the rectangle.
    #[must_use]
    pub fn height(self) -> f32 {
        (self.max_y - self.min_y).max(0.0)
    }

    /// Computes the geometric midpoint `[cx, cy]` of the rectangle bounds.
    #[inline]
    #[must_use]
    pub const fn center(self) -> [f32; 2] {
        [
            (self.min_x + self.max_x) * 0.5,
            (self.min_y + self.max_y) * 0.5,
        ]
    }

    /// Checks whether a 2D point lies inclusively inside the rectangle bounds.
    #[must_use]
    pub fn contains(self, point: [f32; 2]) -> bool {
        point[0].is_finite()
            && point[1].is_finite()
            && point[0] >= self.min_x
            && point[0] <= self.max_x
            && point[1] >= self.min_y
            && point[1] <= self.max_y
    }

    /// Expands rectangle bounds outward by `[left, top, right, bottom]` while keeping `max >= min`.
    #[must_use]
    pub fn expanded_by(self, padding: [f32; 4]) -> Self {
        let min_x = self.min_x - sanitize_finite(padding[0], 0.0);
        let min_y = self.min_y - sanitize_finite(padding[1], 0.0);
        let max_x = (self.max_x + sanitize_finite(padding[2], 0.0)).max(min_x);
        let max_y = (self.max_y + sanitize_finite(padding[3], 0.0)).max(min_y);
        Self {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }
}

/// Legacy v1 UI layout component preserved strictly for lossless `v1 -> v2` deserialization
/// migration inside `ComponentRegistry` and [`UiAssetMigrator`](crate).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiElementV1 {
    /// Legacy discrete 9-point anchor preset.
    pub anchor: UiAnchor,
    /// Legacy `[x, y]` offset relative to anchor origin.
    pub offset: [f32; 2],
    /// Legacy element dimensions `[width, height]`.
    pub size: [f32; 2],
    /// Legacy normalized pivot `[0.0..1.0]`.
    pub pivot: [f32; 2],
    /// Legacy painter depth layer index.
    pub z_index: i32,
    /// Legacy opacity multiplier.
    pub alpha: f32,
    /// Legacy visibility toggle.
    pub visible: bool,
}

/// Universal 2D `RectTransform` layout, z-ordering, pointer hit-testing, and focus-order component.
///
/// Children inside a `UiLayoutGroup` participate in flex/grid flow unless [`Self::ignore_layout`]
/// is `true`, in which case they position via `anchor_min`/`anchor_max`, `anchored_position`,
/// `size_delta`, and `pivot` inside the resolved parent box.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiElement {
    /// Normalized bottom-left / top-left minimum anchor corner in `[0.0, 1.0]`.
    pub anchor_min: [f32; 2],
    /// Normalized maximum anchor corner in `[0.0, 1.0]`. Equals `anchor_min` for point anchors.
    pub anchor_max: [f32; 2],
    /// Offset of the element pivot relative to the anchor box reference point (in logical pixels).
    pub anchored_position: [f32; 2],
    /// Width/height delta added atop the stretched anchor span (equals full `[w, h]` when `anchor_min == anchor_max`).
    #[serde(default = "default_size_delta")]
    pub size_delta: [f32; 2],
    /// Normalized element pivot `[0.0..1.0]` used for positioning and `UiRenderTransform` origin.
    #[serde(default = "default_pivot_center")]
    pub pivot: [f32; 2],
    /// Explicit local painter depth layer override within sibling order.
    #[serde(default)]
    pub z_index: i32,
    /// Local normalized opacity multiplier `[0.0..1.0]` combined with ancestor `UiCanvasGroup` alpha.
    #[serde(default = "default_alpha_one")]
    pub alpha: f32,
    /// Toggles layout participation and rendering (`false` hides this node and its subtree).
    #[serde(default = "default_true")]
    pub visible: bool,
    /// Enables pointer hit testing on this element.
    #[serde(default = "default_true")]
    pub raycast_target: bool,
    /// Invisible hit-test expansion margins `[left, top, right, bottom]` in logical pixels (touch slop).
    #[serde(default)]
    pub hit_test_padding: [f32; 4],
    /// Optional alpha hit-test cutoff `[0.0..1.0]` sampled from a CPU pre-baked 1-bit hit mask
    /// (requires `generate_alpha_hit_mask: true` in texture `.aemeta`; never reads back from GPU).
    #[serde(default)]
    pub alpha_hit_test_threshold: Option<f32>,
    /// Optional explicit tab/keyboard traversal order index.
    #[serde(default)]
    pub tab_index: Option<i32>,
    /// Opts this child out of parent `UiLayoutGroup` auto-flow, positioning via RectTransform instead.
    #[serde(default)]
    pub ignore_layout: bool,
}

impl Default for UiElement {
    fn default() -> Self {
        let anchor = UiAnchor::TopLeft.normalized();
        Self {
            anchor_min: anchor,
            anchor_max: anchor,
            anchored_position: [0.0, 0.0],
            size_delta: [100.0, 30.0],
            pivot: [0.5, 0.5],
            z_index: 0,
            alpha: 1.0,
            visible: true,
            raycast_target: true,
            hit_test_padding: [0.0; 4],
            alpha_hit_test_threshold: None,
            tab_index: None,
            ignore_layout: false,
        }
    }
}

impl From<UiElementV1> for UiElement {
    fn from(v1: UiElementV1) -> Self {
        let anchor = v1.anchor.normalized();
        Self {
            anchor_min: anchor,
            anchor_max: anchor,
            anchored_position: v1.offset,
            size_delta: v1.size,
            pivot: v1.pivot,
            z_index: v1.z_index,
            alpha: v1.alpha,
            visible: v1.visible,
            ..Default::default()
        }
    }
}

impl UiElement {
    /// Creates a new fixed-anchor UI element compatible with discrete [`UiAnchor`] presets.
    #[must_use]
    pub fn new(anchor: UiAnchor, anchored_position: [f32; 2], size: [f32; 2]) -> Self {
        Self::from_anchor(anchor, anchored_position, size)
    }

    /// Creates a fixed-anchor [`UiElement`] from a discrete [`UiAnchor`] preset, pivot offset, and size.
    #[must_use]
    pub fn from_anchor(anchor: UiAnchor, anchored_position: [f32; 2], size: [f32; 2]) -> Self {
        let norm = anchor.normalized();
        Self {
            anchor_min: norm,
            anchor_max: norm,
            anchored_position,
            size_delta: size,
            ..Default::default()
        }
    }

    /// Creates a stretched [`UiElement`] spanning `[anchor_min..anchor_max]` with symmetric inset
    /// margins `margin_min = [left, top]` and `margin_max = [right, bottom]`.
    #[must_use]
    pub fn stretched(
        anchor_min: [f32; 2],
        anchor_max: [f32; 2],
        margin_min: [f32; 2],
        margin_max: [f32; 2],
    ) -> Self {
        let size_delta = [
            -(margin_min[0] + margin_max[0]),
            -(margin_min[1] + margin_max[1]),
        ];
        let pivot = [0.5, 0.5];
        let anchored_position = [
            margin_min[0] + size_delta[0] * pivot[0],
            margin_min[1] + size_delta[1] * pivot[1],
        ];
        Self {
            anchor_min,
            anchor_max,
            anchored_position,
            size_delta,
            pivot,
            ..Default::default()
        }
    }

    /// Returns the matching discrete [`UiAnchor`] preset when `anchor_min == anchor_max`, or `None`.
    #[must_use]
    pub fn anchor_preset_exact(&self) -> Option<UiAnchor> {
        UiAnchor::from_normalized(self.anchor_min, self.anchor_max)
    }

    /// Returns the matching [`UiAnchor`] preset or falls back to [`UiAnchor::TopLeft`].
    #[must_use]
    pub fn anchor_preset(&self) -> UiAnchor {
        self.anchor_preset_exact().unwrap_or(UiAnchor::TopLeft)
    }

    /// Assigns both `anchor_min` and `anchor_max` from a discrete [`UiAnchor`] preset.
    pub fn set_anchor_preset(&mut self, anchor: UiAnchor) {
        let norm = anchor.normalized();
        self.anchor_min = norm;
        self.anchor_max = norm;
    }

    /// Builder method setting painter depth layer `z_index`.
    #[must_use]
    pub const fn with_z_index(mut self, z_index: i32) -> Self {
        self.z_index = z_index;
        self
    }

    /// Builder method setting local element opacity multiplier `alpha`.
    #[must_use]
    pub const fn with_alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }

    /// Resolves the screen-space bounding rectangle inside a root `(screen_w, screen_h)` viewport.
    #[must_use]
    pub fn compute_rect(&self, screen_w: f32, screen_h: f32) -> UiRect {
        let w = sanitize_finite(screen_w, 0.0).max(0.0);
        let h = sanitize_finite(screen_h, 0.0).max(0.0);
        self.compute_rect_in_parent(UiRect::new(0.0, 0.0, w, h))
    }

    /// Resolves the bounding rectangle relative to `parent` using full RectTransform math
    /// (unified for both point anchors and stretched `anchor_min != anchor_max`).
    #[must_use]
    pub fn compute_rect_in_parent(&self, parent: UiRect) -> UiRect {
        let pw = parent.width();
        let ph = parent.height();

        let ax0 = sanitize_finite(self.anchor_min[0], 0.0);
        let ay0 = sanitize_finite(self.anchor_min[1], 0.0);
        let ax1 = sanitize_finite(self.anchor_max[0], ax0);
        let ay1 = sanitize_finite(self.anchor_max[1], ay0);

        let pos_x = sanitize_finite(self.anchored_position[0], 0.0);
        let pos_y = sanitize_finite(self.anchored_position[1], 0.0);
        let sx = sanitize_finite(self.size_delta[0], 0.0);
        let sy = sanitize_finite(self.size_delta[1], 0.0);
        let px = sanitize_finite(self.pivot[0], 0.5);
        let py = sanitize_finite(self.pivot[1], 0.5);

        let anchor_box_x0 = parent.min_x + ax0 * pw;
        let anchor_box_y0 = parent.min_y + ay0 * ph;
        let anchor_box_x1 = parent.min_x + ax1 * pw;
        let anchor_box_y1 = parent.min_y + ay1 * ph;

        let min_x = anchor_box_x0 + pos_x - sx * px;
        let min_y = anchor_box_y0 + pos_y - sy * py;
        let max_x = (anchor_box_x1 + pos_x + sx * (1.0 - px)).max(min_x);
        let max_y = (anchor_box_y1 + pos_y + sy * (1.0 - py)).max(min_y);

        UiRect::new(min_x, min_y, max_x, max_y)
    }

    /// Computes the pointer hit-test rectangle expanded by [`Self::hit_test_padding`] inside `parent`.
    #[must_use]
    pub fn hit_test_rect(&self, parent: UiRect) -> UiRect {
        self.compute_rect_in_parent(parent)
            .expanded_by(self.hit_test_padding)
    }
}

/// Edge padding insets `[left, top, right, bottom]` in logical UI pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct UiPadding {
    /// Left inner margin in pixels.
    pub left: f32,
    /// Top inner margin in pixels.
    pub top: f32,
    /// Right inner margin in pixels.
    pub right: f32,
    /// Bottom inner margin in pixels.
    pub bottom: f32,
}

impl UiPadding {
    /// Creates uniform padding on all four edges.
    #[must_use]
    pub const fn uniform(value: f32) -> Self {
        Self {
            left: value,
            top: value,
            right: value,
            bottom: value,
        }
    }

    /// Creates symmetric horizontal (`left`/`right`) and vertical (`top`/`bottom`) padding.
    #[must_use]
    pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            left: horizontal,
            top: vertical,
            right: horizontal,
            bottom: vertical,
        }
    }
}

/// Flex/grid size constraint component replacing redundant wrapper nodes (`SizeBox`-free ECS data).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiSizeConstraint {
    /// Optional minimum resolved width in logical pixels.
    pub min_width: Option<f32>,
    /// Optional minimum resolved height in logical pixels.
    pub min_height: Option<f32>,
    /// Optional maximum resolved width in logical pixels.
    pub max_width: Option<f32>,
    /// Optional maximum resolved height in logical pixels.
    pub max_height: Option<f32>,
    /// Flex grow weight inside a horizontal/vertical layout group (`0.0` = fixed).
    pub flex_grow: f32,
    /// Flex shrink weight when parent container overflows (`1.0` default).
    pub flex_shrink: f32,
    /// Optional initial main-axis size before grow/shrink distribution.
    pub flex_basis: Option<f32>,
}

impl Default for UiSizeConstraint {
    fn default() -> Self {
        Self {
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: None,
        }
    }
}

/// Aspect ratio constraint resolution mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiAspectMode {
    /// Scales bounds to fit completely inside the parent box while preserving [`UiAspectRatio::ratio`].
    #[default]
    FitParent,
    /// Expands bounds to cover the entire parent box while preserving [`UiAspectRatio::ratio`].
    EnvelopeParent,
    /// Computes height from resolved width (`height = width / ratio`).
    WidthControlsHeight,
    /// Computes width from resolved height (`width = height * ratio`).
    HeightControlsWidth,
}

/// Enforces a target `width / height` ratio on an element without extra hierarchy wrapper nodes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiAspectRatio {
    /// Target aspect ratio (`width / height`, e.g., `16.0 / 9.0`).
    pub ratio: f32,
    /// Strategy determining which axis drives layout dimensions.
    pub mode: UiAspectMode,
}

impl Default for UiAspectRatio {
    fn default() -> Self {
        Self {
            ratio: 1.0,
            mode: UiAspectMode::FitParent,
        }
    }
}

/// Marks a subtree root as an incremental relayout isolation boundary.
///
/// Descendant `LayoutDirty` invalidations stop propagating above this boundary when its
/// own outer box remains fixed, preventing whole-screen `taffy` rebuilds during HUD updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiRelayoutBoundary {
    /// Enables isolation barrier during incremental layout invalidation passes.
    pub isolate_layout: bool,
}

impl Default for UiRelayoutBoundary {
    fn default() -> Self {
        Self {
            isolate_layout: true,
        }
    }
}

/// Post-layout sub-pixel render transform for 120 FPS animations, hover pops, and camera shake
/// without invalidating `taffy` layout geometry.
///
/// When `UiCanvas::pixel_perfect` is enabled, base layout stays integer-snapped while
/// `UiRenderTransform` keeps smooth sub-pixel floating-point interpolation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiRenderTransform {
    /// Sub-pixel screen-space offset `[x, y]` applied after layout.
    pub translation: [f32; 2],
    /// Non-uniform local render scale `[x, y]` around [`Self::pivot`].
    pub scale: [f32; 2],
    /// Counter-clockwise render rotation in degrees around [`Self::pivot`].
    pub rotation_deg: f32,
    /// Shear angle/tangent `[x, y]` in degrees applied in local space.
    pub shear: [f32; 2],
    /// Normalized transform origin `[0.0..1.0]` inside the solved layout box.
    pub pivot: [f32; 2],
}

impl Default for UiRenderTransform {
    fn default() -> Self {
        Self {
            translation: [0.0, 0.0],
            scale: [1.0, 1.0],
            rotation_deg: 0.0,
            shear: [0.0, 0.0],
            pivot: [0.5, 0.5],
        }
    }
}

/// Granular per-entity UI invalidation flags separating layout, paint, transform, style,
/// and accessibility rebuild domains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiDirtyFlags {
    /// Layout box or subtree flex metrics require re-solving.
    pub layout_dirty: bool,
    /// GPU quad/text draw stream emission needs regeneration without necessarily re-running layout.
    pub paint_dirty: bool,
    /// Post-layout affine transform matrix changed without touching layout geometry.
    pub render_transform_dirty: bool,
    /// Resolved stylesheet token cascade requires re-evaluation.
    pub style_dirty: bool,
    /// Accessibility tree properties (`semantics()`) need updating.
    pub semantics_dirty: bool,
}

impl Default for UiDirtyFlags {
    fn default() -> Self {
        Self::all()
    }
}

impl UiDirtyFlags {
    /// Returns dirty flags with every domain marked dirty (initial spawn state).
    #[must_use]
    pub const fn all() -> Self {
        Self {
            layout_dirty: true,
            paint_dirty: true,
            render_transform_dirty: true,
            style_dirty: true,
            semantics_dirty: true,
        }
    }

    /// Returns completely clean flags (`false` everywhere).
    #[must_use]
    pub const fn clean() -> Self {
        Self {
            layout_dirty: false,
            paint_dirty: false,
            render_transform_dirty: false,
            style_dirty: false,
            semantics_dirty: false,
        }
    }

    /// Returns `true` if any invalidation bit is raised.
    #[must_use]
    pub const fn is_any_dirty(self) -> bool {
        self.layout_dirty
            || self.paint_dirty
            || self.render_transform_dirty
            || self.style_dirty
            || self.semantics_dirty
    }
}
