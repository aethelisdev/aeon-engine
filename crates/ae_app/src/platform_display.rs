// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Platform display metrics, Android `content_rect()` safe-area conversion, console overscan
//! title-safe zones, 10-foot TV readability scaling, foldable hinge splitting, fractional DPI
//! helpers, and multi-window HUD surface isolation (`U4.4b`).
//!
//! Intentionally free of `winit` and `android-activity` dependencies so runtime, editor, and
//! headless CI tests share a single deterministic source of truth.

use ae_plugin_api::UiRect;
use ae_ui_core::{SafeAreaInsets, compute_soft_keyboard_viewport_shift};
use std::collections::BTreeMap;

/// Minimum sanitized fractional DPI scale factor accepted by platform display calculations.
pub const MIN_DPI_SCALE: f32 = 0.5;
/// Maximum sanitized fractional DPI scale factor accepted by platform display calculations.
pub const MAX_DPI_SCALE: f32 = 4.0;
/// Default normalized title-safe overscan margin applied on console/10-foot TV profiles (`5%`).
pub const DEFAULT_CONSOLE_SAFE_ZONE_RATIO: f32 = 0.05;
/// Default readability scale multiplier applied for 10-foot TV viewing distance.
pub const DEFAULT_TV_UI_SCALE: f32 = 1.5;

/// Target device display category controlling safe-zone margins and readability scaling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum PlatformUiProfile {
    /// Standard desktop window with fractional DPI and no forced overscan margin.
    #[default]
    Desktop,
    /// Mobile handset/tablet driven by OS `content_rect()` insets and soft keyboard height.
    AndroidMobile,
    /// Living-room console display enforcing overscan title-safe margins.
    ConsoleSafeZone,
    /// 10-foot TV display combining overscan title-safe margins with increased UI scale.
    Tv10Foot,
    /// Spatial/XR headset rendering `WorldSpace` canvases intersected by 3D rays/hand contacts.
    XrSpatial,
    /// Dual-screen or foldable device reporting a physical hinge/crease avoidance region.
    Foldable,
}

/// Physical pixel rectangle describing usable OS window bounds (e.g. Android `content_rect()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlatformContentRect {
    /// Left edge of usable content area in physical pixels from display origin.
    pub left: i32,
    /// Top edge of usable content area in physical pixels from display origin.
    pub top: i32,
    /// Right edge (exclusive) of usable content area in physical pixels.
    pub right: i32,
    /// Bottom edge (exclusive) of usable content area in physical pixels.
    pub bottom: i32,
}

impl PlatformContentRect {
    /// Converts physical OS content bounds into logical [`SafeAreaInsets`] inside `physical_size`.
    ///
    /// Clamps negative, inverted, or out-of-bounds edges cleanly without panicking.
    #[must_use]
    pub fn to_safe_area_insets(self, physical_size: [u32; 2], scale_factor: f32) -> SafeAreaInsets {
        let scale = sanitize_dpi_scale(scale_factor);
        let max_w = physical_size[0] as f32;
        let max_h = physical_size[1] as f32;
        let left_px = (self.left.max(0) as f32).min(max_w);
        let top_px = (self.top.max(0) as f32).min(max_h);
        let right_px = (self.right.max(0) as f32).clamp(left_px, max_w);
        let bottom_px = (self.bottom.max(0) as f32).clamp(top_px, max_h);
        SafeAreaInsets {
            left: left_px / scale,
            top: top_px / scale,
            right: (max_w - right_px).max(0.0) / scale,
            bottom: (max_h - bottom_px).max(0.0) / scale,
        }
    }
}

/// Physical fold, hinge, or occluding bar dividing a foldable device display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoldableHingeRegion {
    /// Logical coordinates of the hinge/crease strip in full-screen space.
    pub rect: UiRect,
    /// `true` for a vertical left/right book-style fold; `false` for a horizontal top/bottom fold.
    pub vertical: bool,
    /// `true` when pixels behind the hinge are physically hidden by a bezel/bar.
    pub occluding: bool,
}

impl FoldableHingeRegion {
    /// Splits `viewport` into up to two non-occluded panes on either side of the hinge strip.
    ///
    /// Returns `[Some(viewport), None]` when hinge bounds are non-finite or collapsed outside
    /// `viewport`.
    #[must_use]
    pub fn split_viewport(self, viewport: UiRect) -> [Option<UiRect>; 2] {
        let valid_hinge = self.rect.min_x.is_finite()
            && self.rect.min_y.is_finite()
            && self.rect.max_x.is_finite()
            && self.rect.max_y.is_finite();
        if !valid_hinge || viewport.width() <= 0.0 || viewport.height() <= 0.0 {
            return [Some(viewport), None];
        }
        let (first, second) = if self.vertical {
            let split_l = self.rect.min_x.clamp(viewport.min_x, viewport.max_x);
            let split_r = self.rect.max_x.clamp(split_l, viewport.max_x);
            (
                UiRect::new(viewport.min_x, viewport.min_y, split_l, viewport.max_y),
                UiRect::new(split_r, viewport.min_y, viewport.max_x, viewport.max_y),
            )
        } else {
            let split_t = self.rect.min_y.clamp(viewport.min_y, viewport.max_y);
            let split_b = self.rect.max_y.clamp(split_t, viewport.max_y);
            (
                UiRect::new(viewport.min_x, viewport.min_y, viewport.max_x, split_t),
                UiRect::new(viewport.min_x, split_b, viewport.max_x, viewport.max_y),
            )
        };
        let p0 = (first.width() > 0.0 && first.height() > 0.0).then_some(first);
        let p1 = (second.width() > 0.0 && second.height() > 0.0).then_some(second);
        [p0, p1]
    }
}

/// Authoritative platform display configuration translating OS metrics into UI layout constraints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlatformDisplayState {
    /// Active platform UI profile controlling overscan and readability scaling.
    pub profile: PlatformUiProfile,
    /// Physical framebuffer/window dimensions `[width, height]`.
    pub physical_size: [u32; 2],
    /// Raw sanitized fractional DPI scale factor (`pixels_per_point`).
    pub scale_factor: f32,
    /// Normalized overscan margin applied per edge on `ConsoleSafeZone` and `Tv10Foot` profiles.
    pub console_safe_zone_ratio: f32,
    /// Additional readability multiplier used by [`PlatformUiProfile::Tv10Foot`].
    pub tv_ui_scale: f32,
    /// Latest physical usable bounds reported by the OS (e.g. Android `content_rect()`).
    pub os_content_rect_px: Option<PlatformContentRect>,
    /// Optional foldable hinge/crease region reported by dual-screen hardware.
    pub foldable_hinge: Option<FoldableHingeRegion>,
    /// Whether an on-screen soft keyboard is currently open.
    pub soft_keyboard_open: bool,
    /// Soft keyboard height in logical pixels covering the bottom viewport edge when open.
    pub soft_keyboard_height_px: f32,
}

impl Default for PlatformDisplayState {
    fn default() -> Self {
        Self {
            profile: PlatformUiProfile::Desktop,
            physical_size: [1280, 720],
            scale_factor: 1.0,
            console_safe_zone_ratio: DEFAULT_CONSOLE_SAFE_ZONE_RATIO,
            tv_ui_scale: DEFAULT_TV_UI_SCALE,
            os_content_rect_px: None,
            foldable_hinge: None,
            soft_keyboard_open: false,
            soft_keyboard_height_px: 0.0,
        }
    }
}

impl PlatformDisplayState {
    /// Creates a new display state for `profile` with sanitized physical size and DPI factor.
    #[must_use]
    pub fn new(profile: PlatformUiProfile, physical_size: [u32; 2], scale_factor: f32) -> Self {
        Self {
            profile,
            physical_size: [physical_size[0].max(1), physical_size[1].max(1)],
            scale_factor: sanitize_dpi_scale(scale_factor),
            ..Self::default()
        }
    }

    /// Updates physical surface size and fractional DPI ratio safely.
    pub fn update_metrics(&mut self, physical_size: [u32; 2], scale_factor: f32) {
        self.physical_size = [physical_size[0].max(1), physical_size[1].max(1)];
        self.scale_factor = sanitize_dpi_scale(scale_factor);
    }

    /// Updates the OS usable content bounds in physical pixels (e.g. Android `content_rect()`).
    pub fn set_os_content_rect(&mut self, rect: Option<PlatformContentRect>) {
        self.os_content_rect_px = rect;
    }

    /// Updates mobile soft-keyboard visibility and height in logical pixels.
    pub fn set_soft_keyboard(&mut self, open: bool, height_logical_px: f32) {
        let valid_h = if height_logical_px.is_finite() && height_logical_px > 0.0 {
            height_logical_px
        } else {
            0.0
        };
        self.soft_keyboard_open = open && valid_h > 0.0;
        self.soft_keyboard_height_px = if self.soft_keyboard_open {
            valid_h
        } else {
            0.0
        };
    }

    /// Clears soft-keyboard state when losing focus or exiting Play mode.
    pub fn clear_soft_keyboard(&mut self) {
        self.soft_keyboard_open = false;
        self.soft_keyboard_height_px = 0.0;
    }

    /// Returns logical viewport dimensions `[width, height]` under raw fractional DPI scaling.
    #[must_use]
    pub fn logical_size(&self) -> [f32; 2] {
        compute_logical_size(self.physical_size, self.scale_factor)
    }

    /// Returns effective UI scale factor incorporating `Tv10Foot` readability scaling.
    #[must_use]
    pub fn effective_scale_factor(&self) -> f32 {
        let base = sanitize_dpi_scale(self.scale_factor);
        match self.profile {
            PlatformUiProfile::Tv10Foot => {
                let tv_mult = if self.tv_ui_scale.is_finite() && self.tv_ui_scale >= 1.0 {
                    self.tv_ui_scale.min(2.5)
                } else {
                    DEFAULT_TV_UI_SCALE
                };
                (base * tv_mult).clamp(MIN_DPI_SCALE, MAX_DPI_SCALE)
            }
            _ => base,
        }
    }

    /// Snaps a logical coordinate to the nearest physical device pixel boundary for crisp edges
    /// under fractional DPI factors (e.g. `1.25`, `1.5`, `1.75`).
    #[must_use]
    pub fn snap_to_physical_px(&self, logical: f32) -> f32 {
        if !logical.is_finite() {
            return 0.0;
        }
        let s = sanitize_dpi_scale(self.scale_factor);
        (logical * s).round() / s
    }

    /// Resolves combined safe-area insets from OS `content_rect()`, console/TV overscan ratios,
    /// and the active bottom soft-keyboard height.
    #[must_use]
    pub fn effective_safe_area(&self) -> SafeAreaInsets {
        let [lw, lh] = self.logical_size();
        let mut insets = self
            .os_content_rect_px
            .map_or_else(SafeAreaInsets::default, |r| {
                r.to_safe_area_insets(self.physical_size, self.scale_factor)
            });

        if matches!(
            self.profile,
            PlatformUiProfile::ConsoleSafeZone | PlatformUiProfile::Tv10Foot
        ) {
            let ratio = if self.console_safe_zone_ratio.is_finite() {
                self.console_safe_zone_ratio.clamp(0.0, 0.25)
            } else {
                DEFAULT_CONSOLE_SAFE_ZONE_RATIO
            };
            insets.left = insets.left.max(lw * ratio);
            insets.right = insets.right.max(lw * ratio);
            insets.top = insets.top.max(lh * ratio);
            insets.bottom = insets.bottom.max(lh * ratio);
        }

        if self.soft_keyboard_open && self.soft_keyboard_height_px > 0.0 {
            insets.bottom = insets.bottom.max(self.soft_keyboard_height_px.min(lh));
        }
        insets
    }

    /// Computes vertical viewport shift needed to keep `focused_rect` visible above an open soft
    /// keyboard by delegating directly to [`compute_soft_keyboard_viewport_shift`].
    #[must_use]
    pub fn focused_input_viewport_shift(&self, focused_rect: UiRect, margin_px: f32) -> f32 {
        if !self.soft_keyboard_open {
            return 0.0;
        }
        let [_, lh] = self.logical_size();
        compute_soft_keyboard_viewport_shift(
            lh,
            focused_rect,
            self.soft_keyboard_height_px,
            margin_px,
        )
    }

    /// Returns up to two non-occluded logical panes when a foldable hinge region is present.
    #[must_use]
    pub fn safe_panes(&self) -> [Option<UiRect>; 2] {
        let [lw, lh] = self.logical_size();
        let full = UiRect::new(0.0, 0.0, lw, lh);
        match self.foldable_hinge {
            Some(hinge) => hinge.split_viewport(full),
            None => [Some(full), None],
        }
    }

    /// Maps an active [`PlatformUiProfile::Foldable`] hinge orientation onto the matching
    /// [`ae_ui_core::UiSplitScreenLayout`] (`Horizontal2` for vertical book folds, `Vertical2`
    /// for horizontal clamshell folds), returning `None` for non-foldable profiles.
    #[must_use]
    pub const fn recommended_foldable_split(&self) -> Option<ae_ui_core::UiSplitScreenLayout> {
        if !matches!(self.profile, PlatformUiProfile::Foldable) {
            return None;
        }
        match self.foldable_hinge {
            Some(hinge) if hinge.vertical => Some(ae_ui_core::UiSplitScreenLayout::Horizontal2),
            Some(_) => Some(ae_ui_core::UiSplitScreenLayout::Vertical2),
            None => None,
        }
    }
}

/// Per-window surface descriptor isolating multi-window HUD extents and fractional DPI factors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MultiWindowHudSurface {
    /// Stable host window identifier (`u64` key independent of `winit::WindowId`).
    pub window_id: u64,
    /// Physical surface dimensions `[width, height]`.
    pub physical_size: [u32; 2],
    /// Sanitized fractional DPI scale factor for this window's monitor.
    pub scale_factor: f32,
    /// Safe-area insets belonging specifically to this window surface.
    pub safe_area: SafeAreaInsets,
}

impl MultiWindowHudSurface {
    /// Logical surface dimensions `[width, height]` computed using this window's DPI factor.
    #[must_use]
    pub fn logical_size(&self) -> [f32; 2] {
        compute_logical_size(self.physical_size, self.scale_factor)
    }
}

/// Render pass descriptor emitted for each registered secondary HUD window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SecondaryHudPassPlan {
    /// Stable OS window identifier matching [`MultiWindowHudSurface::window_id`].
    pub window_id: u64,
    /// Physical target surface dimensions `[width, height]`.
    pub physical_size: [u32; 2],
    /// DPI-scaled logical HUD dimensions `[width, height]`.
    pub logical_size: [f32; 2],
    /// Sanitized fractional DPI scale factor for this window.
    pub scale_factor: f32,
    /// Safe-area insets belonging specifically to this window.
    pub safe_area: SafeAreaInsets,
}

/// Registry mapping distinct OS window IDs to isolated [`MultiWindowHudSurface`] records.
#[derive(Debug, Clone, Default)]
pub struct UiMultiWindowSurfaceRegistry {
    surfaces: BTreeMap<u64, MultiWindowHudSurface>,
}

impl UiMultiWindowSurfaceRegistry {
    /// Creates an empty multi-window HUD surface registry.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            surfaces: BTreeMap::new(),
        }
    }

    /// Inserts or updates the surface metrics for `window_id`.
    pub fn upsert(
        &mut self,
        window_id: u64,
        physical_size: [u32; 2],
        scale_factor: f32,
        safe_area: SafeAreaInsets,
    ) {
        self.surfaces.insert(
            window_id,
            MultiWindowHudSurface {
                window_id,
                physical_size: [physical_size[0].max(1), physical_size[1].max(1)],
                scale_factor: sanitize_dpi_scale(scale_factor),
                safe_area,
            },
        );
    }

    /// Removes `window_id` and returns its last recorded surface metrics if present.
    pub fn remove(&mut self, window_id: u64) -> Option<MultiWindowHudSurface> {
        self.surfaces.remove(&window_id)
    }

    /// Borrows the isolated surface metrics for `window_id`.
    #[must_use]
    pub fn get(&self, window_id: u64) -> Option<&MultiWindowHudSurface> {
        self.surfaces.get(&window_id)
    }

    /// Returns total registered HUD window surfaces.
    #[must_use]
    pub fn len(&self) -> usize {
        self.surfaces.len()
    }

    /// Returns `true` when zero HUD window surfaces are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.surfaces.is_empty()
    }

    /// Iterates over all registered HUD window surfaces in deterministic window-ID order.
    pub fn iter(&self) -> impl Iterator<Item = &MultiWindowHudSurface> {
        self.surfaces.values()
    }

    /// Populates `out` with render-pass plans for every registered window other than
    /// `primary_window_id` so secondary HUD windows render independently of the main window.
    pub fn plan_secondary_hud_passes(
        &self,
        primary_window_id: u64,
        out: &mut Vec<SecondaryHudPassPlan>,
    ) {
        out.clear();
        for surface in self.surfaces.values() {
            if surface.window_id == primary_window_id {
                continue;
            }
            out.push(SecondaryHudPassPlan {
                window_id: surface.window_id,
                physical_size: surface.physical_size,
                logical_size: surface.logical_size(),
                scale_factor: surface.scale_factor,
                safe_area: surface.safe_area,
            });
        }
    }
}

#[inline]
fn compute_logical_size(physical_size: [u32; 2], scale_factor: f32) -> [f32; 2] {
    let s = sanitize_dpi_scale(scale_factor);
    [
        (physical_size[0] as f32 / s).max(1.0),
        (physical_size[1] as f32 / s).max(1.0),
    ]
}

/// Sanitizes an arbitrary DPI scale factor into `[MIN_DPI_SCALE, MAX_DPI_SCALE]`.
#[inline]
#[must_use]
pub const fn sanitize_dpi_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        if scale < MIN_DPI_SCALE {
            MIN_DPI_SCALE
        } else if scale > MAX_DPI_SCALE {
            MAX_DPI_SCALE
        } else {
            scale
        }
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_content_rect_fractional_dpi_and_soft_keyboard_shift() {
        let mut display =
            PlatformDisplayState::new(PlatformUiProfile::AndroidMobile, [1080, 2400], 1.5);
        assert_eq!(display.logical_size(), [720.0, 1600.0]);
        assert!((display.snap_to_physical_px(10.3) - (15.0 / 1.5)).abs() < 1e-5);

        display.set_os_content_rect(Some(PlatformContentRect {
            left: 0,
            top: 90,
            right: 1080,
            bottom: 2340,
        }));
        let base_safe = display.effective_safe_area();
        assert!((base_safe.top - 60.0).abs() < 1e-4);
        assert!((base_safe.bottom - 40.0).abs() < 1e-4);

        // Soft keyboard opens at 600 logical px tall -> raises bottom inset and shifts focused box.
        display.set_soft_keyboard(true, 600.0);
        assert!((display.effective_safe_area().bottom - 600.0).abs() < 1e-4);
        let shift =
            display.focused_input_viewport_shift(UiRect::new(40.0, 1080.0, 680.0, 1140.0), 20.0);
        assert!((shift - 160.0).abs() < 1e-4);

        // Closing keyboard restores OS inset and zeroes viewport shift.
        display.clear_soft_keyboard();
        assert!((display.effective_safe_area().bottom - 40.0).abs() < 1e-4);
        assert_eq!(
            display.focused_input_viewport_shift(UiRect::new(40.0, 1080.0, 680.0, 1140.0), 20.0),
            0.0
        );
    }

    #[test]
    fn console_tv_foldable_hinge_multi_window_and_negative_guards() {
        let mut tv = PlatformDisplayState::new(PlatformUiProfile::Tv10Foot, [1920, 1080], 1.25);
        assert!((tv.effective_scale_factor() - 1.875).abs() < 1e-5);
        let safe = tv.effective_safe_area();
        assert!((safe.left - (1536.0 * 0.05)).abs() < 1e-3);
        assert!((safe.top - (864.0 * 0.05)).abs() < 1e-3);

        // Malformed NaN DPI, negative/inverted content rect, and out-of-bounds hinge stay safe.
        tv.update_metrics([0, 0], f32::NAN);
        assert_eq!(tv.scale_factor, 1.0);
        assert_eq!(tv.physical_size, [1, 1]);
        let bad_insets = PlatformContentRect {
            left: -50,
            top: 999,
            right: -10,
            bottom: 100,
        }
        .to_safe_area_insets([1000, 500], f32::INFINITY);
        assert_eq!(bad_insets.left, 0.0);
        assert_eq!(bad_insets.top, 500.0);
        assert_eq!(bad_insets.bottom, 0.0);

        let mut foldable =
            PlatformDisplayState::new(PlatformUiProfile::Foldable, [1800, 1200], 1.0);
        foldable.foldable_hinge = Some(FoldableHingeRegion {
            rect: UiRect::new(880.0, 0.0, 920.0, 1200.0),
            vertical: true,
            occluding: true,
        });
        let [left_pane, right_pane] = foldable.safe_panes();
        assert_eq!(left_pane, Some(UiRect::new(0.0, 0.0, 880.0, 1200.0)));
        assert_eq!(right_pane, Some(UiRect::new(920.0, 0.0, 1800.0, 1200.0)));

        let mut windows = UiMultiWindowSurfaceRegistry::new();
        windows.upsert(1, [1920, 1080], 1.5, SafeAreaInsets::default());
        windows.upsert(2, [2560, 1440], 2.0, SafeAreaInsets::default());
        assert_eq!(windows.len(), 2);
        assert_eq!(
            windows.get(1).map(MultiWindowHudSurface::logical_size),
            Some([1280.0, 720.0])
        );
        assert_eq!(
            windows.get(2).map(MultiWindowHudSurface::logical_size),
            Some([1280.0, 720.0])
        );
        let mut secondary_plans = Vec::new();
        windows.plan_secondary_hud_passes(1, &mut secondary_plans);
        assert_eq!(secondary_plans.len(), 1);
        assert_eq!(secondary_plans[0].window_id, 2);
        assert_eq!(secondary_plans[0].logical_size, [1280.0, 720.0]);
        assert!(windows.remove(1).is_some());
        assert_eq!(windows.len(), 1);
    }
}
