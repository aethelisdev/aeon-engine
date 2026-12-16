// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stateless `taffy 0.16` style conversion, RTL direction mirroring, `UiSafeArea`,
//! `UiAspectRatio`, and `pixel_perfect` snapping helpers.

use super::types::{
    SafeAreaInsets, UiLayoutAlign, UiLayoutFlow, UiLayoutFlowKind, UiLayoutJustify,
};
use ae_plugin_api::{
    UiAspectMode, UiAspectRatio, UiCanvasScaleMode, UiElement, UiLayoutDirection, UiPadding,
    UiRect, UiSafeArea, UiSizeConstraint,
};
use taffy::prelude as tf;

#[inline]
pub(crate) fn clean_finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

/// Computes canvas logical scale multiplier from `scale_mode`, `viewport`, and `dpi_scale`.
#[must_use]
pub fn compute_canvas_scale_factor(
    scale_mode: UiCanvasScaleMode,
    viewport_w: f32,
    viewport_h: f32,
    dpi_scale: f32,
) -> f32 {
    let safe_dpi = if dpi_scale.is_finite() && dpi_scale > 0.0 {
        dpi_scale
    } else {
        1.0
    };
    match scale_mode {
        UiCanvasScaleMode::ConstantPixelSize { scale_factor } => {
            let s = clean_finite(scale_factor, 1.0);
            if s > 0.0 { s } else { 1.0 }
        }
        UiCanvasScaleMode::ScaleWithScreenSize {
            reference_resolution,
            match_width_or_height,
        } => {
            let ref_w = clean_finite(reference_resolution[0], 1920.0).max(1.0);
            let ref_h = clean_finite(reference_resolution[1], 1080.0).max(1.0);
            let vw = clean_finite(viewport_w, ref_w).max(1.0);
            let vh = clean_finite(viewport_h, ref_h).max(1.0);
            let t = clean_finite(match_width_or_height, 0.5).clamp(0.0, 1.0);
            let log_w = (vw / ref_w).log2();
            let log_h = (vh / ref_h).log2();
            2.0_f32.powf(log_w * (1.0 - t) + log_h * t)
        }
        UiCanvasScaleMode::ConstantPhysicalSize { fallback_dpi } => {
            let base_dpi = if fallback_dpi.is_finite() && fallback_dpi > 0.0 {
                fallback_dpi
            } else {
                96.0
            };
            (safe_dpi * 96.0) / base_dpi
        }
    }
}

/// Resolves effective [`UiLayoutDirection`] given an optional local override and inherited direction.
#[inline]
#[must_use]
pub const fn resolve_direction(
    local: Option<UiLayoutDirection>,
    inherited: UiLayoutDirection,
) -> UiLayoutDirection {
    let base = match inherited {
        UiLayoutDirection::Inherit => UiLayoutDirection::Ltr,
        other => other,
    };
    match local {
        None | Some(UiLayoutDirection::Inherit) => base,
        Some(explicit) => explicit,
    }
}

/// Mirrors `left`/`right` padding insets when `is_rtl` is `true`.
#[inline]
#[must_use]
pub const fn mirror_padding_for_rtl(padding: UiPadding, is_rtl: bool) -> UiPadding {
    if is_rtl {
        UiPadding {
            left: padding.right,
            top: padding.top,
            right: padding.left,
            bottom: padding.bottom,
        }
    } else {
        padding
    }
}

/// Mirrors `[left, top, right, bottom]` hit-test padding horizontally when `is_rtl` is `true`.
#[inline]
#[must_use]
pub const fn mirror_hit_padding_for_rtl(pad: [f32; 4], is_rtl: bool) -> [f32; 4] {
    if is_rtl {
        [pad[2], pad[1], pad[0], pad[3]]
    } else {
        pad
    }
}

/// Mirrors a free [`UiElement`]'s horizontal anchor coordinates, offset, and pivot under RTL.
#[must_use]
pub fn mirror_element_for_rtl(elem: &UiElement, is_rtl: bool) -> UiElement {
    if !is_rtl {
        return *elem;
    }
    let mut mirrored = *elem;
    mirrored.anchor_min[0] = 1.0 - clean_finite(elem.anchor_max[0], 0.0);
    mirrored.anchor_max[0] = 1.0 - clean_finite(elem.anchor_min[0], 0.0);
    mirrored.anchored_position[0] = -clean_finite(elem.anchored_position[0], 0.0);
    mirrored.pivot[0] = 1.0 - clean_finite(elem.pivot[0], 0.5);
    mirrored.hit_test_padding = mirror_hit_padding_for_rtl(elem.hit_test_padding, true);
    mirrored
}

/// Applies runtime [`SafeAreaInsets`] filtered by [`UiSafeArea`] to `rect`, keeping `max >= min`.
#[must_use]
pub fn apply_safe_area_to_rect(
    rect: UiRect,
    safe_area: &SafeAreaInsets,
    cfg: &UiSafeArea,
) -> UiRect {
    let l = if cfg.apply_left {
        clean_finite(safe_area.left, 0.0).max(0.0)
    } else {
        0.0
    } + clean_finite(cfg.extra_insets.left, 0.0).max(0.0);
    let t = if cfg.apply_top {
        clean_finite(safe_area.top, 0.0).max(0.0)
    } else {
        0.0
    } + clean_finite(cfg.extra_insets.top, 0.0).max(0.0);
    let r = if cfg.apply_right {
        clean_finite(safe_area.right, 0.0).max(0.0)
    } else {
        0.0
    } + clean_finite(cfg.extra_insets.right, 0.0).max(0.0);
    let b = if cfg.apply_bottom {
        clean_finite(safe_area.bottom, 0.0).max(0.0)
    } else {
        0.0
    } + clean_finite(cfg.extra_insets.bottom, 0.0).max(0.0);

    let min_x = rect.min_x + l;
    let min_y = rect.min_y + t;
    let max_x = (rect.max_x - r).max(min_x);
    let max_y = (rect.max_y - b).max(min_y);
    UiRect::new(min_x, min_y, max_x, max_y)
}

/// Adjusts `rect` dimensions to satisfy [`UiAspectRatio`] anchored around `pivot`.
#[must_use]
pub fn apply_aspect_ratio_to_rect(rect: UiRect, aspect: &UiAspectRatio, pivot: [f32; 2]) -> UiRect {
    let ratio = clean_finite(aspect.ratio, 1.0);
    if ratio <= 1e-5 {
        return rect;
    }
    let w = rect.width();
    let h = rect.height();
    let (next_w, next_h) = match aspect.mode {
        UiAspectMode::FitParent => {
            if w <= 0.0 || h <= 0.0 {
                (0.0, 0.0)
            } else if w / h > ratio {
                (h * ratio, h)
            } else {
                (w, w / ratio)
            }
        }
        UiAspectMode::EnvelopeParent => {
            if w <= 0.0 || h <= 0.0 {
                (0.0, 0.0)
            } else if w / h > ratio {
                (w, w / ratio)
            } else {
                (h * ratio, h)
            }
        }
        UiAspectMode::WidthControlsHeight => (w, w / ratio),
        UiAspectMode::HeightControlsWidth => (h * ratio, h),
    };
    let px = clean_finite(pivot[0], 0.5).clamp(0.0, 1.0);
    let py = clean_finite(pivot[1], 0.5).clamp(0.0, 1.0);
    let dx = w - next_w;
    let dy = h - next_h;
    let min_x = rect.min_x + dx * px;
    let min_y = rect.min_y + dy * py;
    UiRect::new(
        min_x,
        min_y,
        (min_x + next_w).max(min_x),
        (min_y + next_h).max(min_y),
    )
}

/// Rounds a static layout rectangle to physical pixel boundaries while preserving non-collapsed extents.
#[must_use]
pub fn snap_rect_pixel_perfect(rect: UiRect, dpi_scale: f32) -> UiRect {
    let scale = if dpi_scale.is_finite() && dpi_scale > 0.0 {
        dpi_scale
    } else {
        1.0
    };
    let min_x = (rect.min_x * scale).round() / scale;
    let min_y = (rect.min_y * scale).round() / scale;
    let max_x = ((rect.max_x * scale).round() / scale).max(min_x);
    let max_y = ((rect.max_y * scale).round() / scale).max(min_y);
    UiRect::new(min_x, min_y, max_x, max_y)
}

/// Bundled immutable ECS inputs converted into a `taffy::Style`.
pub(crate) struct TaffyStyleInput<'a> {
    pub elem: Option<&'a UiElement>,
    pub flow: Option<&'a UiLayoutFlow>,
    pub padding: Option<UiPadding>,
    pub constraint: Option<&'a UiSizeConstraint>,
    pub aspect: Option<&'a UiAspectRatio>,
    pub in_overlay_parent: bool,
    pub is_rtl: bool,
    pub is_text_leaf: bool,
}

/// Constructs a `taffy::Style` from ECS UI components and active flow direction.
pub(crate) fn build_taffy_style(input: &TaffyStyleInput<'_>) -> tf::Style {
    let TaffyStyleInput {
        elem,
        flow,
        padding,
        constraint,
        aspect,
        in_overlay_parent,
        is_rtl,
        is_text_leaf,
    } = *input;
    let mut style = tf::Style::default();

    if in_overlay_parent {
        style.position = tf::Position::Absolute;
        style.inset = tf::Rect {
            left: tf::LengthPercentageAuto::length(0.0),
            top: tf::LengthPercentageAuto::length(0.0),
            right: tf::LengthPercentageAuto::auto(),
            bottom: tf::LengthPercentageAuto::auto(),
        };
    }

    if let Some(f) = flow {
        apply_flow_style(&mut style, f, is_rtl);
    }

    if let Some(pad) = padding {
        let m = mirror_padding_for_rtl(pad, is_rtl);
        style.padding = tf::Rect {
            left: tf::LengthPercentage::length(
                clean_finite(m.left, 0.0).max(0.0) + length_from_lp(style.padding.left),
            ),
            top: tf::LengthPercentage::length(
                clean_finite(m.top, 0.0).max(0.0) + length_from_lp(style.padding.top),
            ),
            right: tf::LengthPercentage::length(
                clean_finite(m.right, 0.0).max(0.0) + length_from_lp(style.padding.right),
            ),
            bottom: tf::LengthPercentage::length(
                clean_finite(m.bottom, 0.0).max(0.0) + length_from_lp(style.padding.bottom),
            ),
        };
    }

    if let Some(e) = elem {
        // Flow children ignore anchor_min/anchor_max and derive size from size_delta (or auto when <= 0).
        let w = clean_finite(e.size_delta[0], 0.0);
        let h = clean_finite(e.size_delta[1], 0.0);
        if w > 0.0 {
            style.size.width = tf::Dimension::length(w);
        }
        if h > 0.0 && (!is_text_leaf || w <= 0.0) {
            style.size.height = tf::Dimension::length(h);
        }
        if is_text_leaf && h > 0.0 && w > 0.0 {
            style.size.height = tf::Dimension::length(h);
        }
    }

    if let Some(c) = constraint {
        style.flex_grow = clean_finite(c.flex_grow, 0.0).max(0.0);
        style.flex_shrink = clean_finite(c.flex_shrink, 1.0).max(0.0);
        if let Some(basis) = c.flex_basis.filter(|v| v.is_finite() && *v >= 0.0) {
            style.flex_basis = tf::Dimension::length(basis);
        }
        if let Some(mw) = c.min_width.filter(|v| v.is_finite() && *v >= 0.0) {
            style.min_size.width = tf::LengthPercentageAuto::length(mw);
        }
        if let Some(mh) = c.min_height.filter(|v| v.is_finite() && *v >= 0.0) {
            style.min_size.height = tf::LengthPercentageAuto::length(mh);
        }
        if let Some(xw) = c.max_width.filter(|v| v.is_finite() && *v >= 0.0) {
            style.max_size.width = tf::LengthPercentageAuto::length(xw);
        }
        if let Some(xh) = c.max_height.filter(|v| v.is_finite() && *v >= 0.0) {
            style.max_size.height = tf::LengthPercentageAuto::length(xh);
        }
    }

    if let Some(a) = aspect
        && a.ratio.is_finite()
        && a.ratio > 1e-5
    {
        style.aspect_ratio = Some(a.ratio);
    }

    style
}

#[inline]
fn length_from_lp(lp: tf::LengthPercentage) -> f32 {
    lp.into_raw().value()
}

fn apply_flow_style(style: &mut tf::Style, flow: &UiLayoutFlow, is_rtl: bool) {
    let gap_x = clean_finite(flow.spacing, 0.0).max(0.0);
    let gap_y = clean_finite(flow.cross_spacing, 0.0).max(0.0);
    let m_pad = mirror_padding_for_rtl(flow.padding, is_rtl);
    style.padding = tf::Rect {
        left: tf::LengthPercentage::length(clean_finite(m_pad.left, 0.0).max(0.0)),
        top: tf::LengthPercentage::length(clean_finite(m_pad.top, 0.0).max(0.0)),
        right: tf::LengthPercentage::length(clean_finite(m_pad.right, 0.0).max(0.0)),
        bottom: tf::LengthPercentage::length(clean_finite(m_pad.bottom, 0.0).max(0.0)),
    };
    style.align_items = match flow.align_items {
        UiLayoutAlign::Start => tf::AlignItems::FLEX_START,
        UiLayoutAlign::Center => tf::AlignItems::CENTER,
        UiLayoutAlign::End => tf::AlignItems::FLEX_END,
        UiLayoutAlign::Stretch => tf::AlignItems::STRETCH,
    };
    style.justify_content = match flow.justify_content {
        UiLayoutJustify::Start => tf::JustifyContent::FLEX_START,
        UiLayoutJustify::Center => tf::JustifyContent::CENTER,
        UiLayoutJustify::End => tf::JustifyContent::FLEX_END,
        UiLayoutJustify::SpaceBetween => tf::JustifyContent::SPACE_BETWEEN,
        UiLayoutJustify::SpaceAround => tf::JustifyContent::SPACE_AROUND,
        UiLayoutJustify::SpaceEvenly => tf::JustifyContent::SPACE_EVENLY,
    };

    match flow.kind {
        UiLayoutFlowKind::Horizontal => {
            style.display = tf::Display::Flex;
            style.flex_direction = if is_rtl {
                tf::FlexDirection::RowReverse
            } else {
                tf::FlexDirection::Row
            };
            style.flex_wrap = tf::FlexWrap::NoWrap;
            style.gap = tf::Size {
                width: tf::LengthPercentage::length(gap_x),
                height: tf::LengthPercentage::length(gap_y),
            };
        }
        UiLayoutFlowKind::Vertical => {
            style.display = tf::Display::Flex;
            style.flex_direction = tf::FlexDirection::Column;
            style.flex_wrap = tf::FlexWrap::NoWrap;
            style.gap = tf::Size {
                width: tf::LengthPercentage::length(gap_y),
                height: tf::LengthPercentage::length(gap_x),
            };
        }
        UiLayoutFlowKind::WrapBox => {
            style.display = tf::Display::Flex;
            style.flex_direction = if is_rtl {
                tf::FlexDirection::RowReverse
            } else {
                tf::FlexDirection::Row
            };
            style.flex_wrap = tf::FlexWrap::Wrap;
            style.gap = tf::Size {
                width: tf::LengthPercentage::length(gap_x),
                height: tf::LengthPercentage::length(gap_y),
            };
        }
        UiLayoutFlowKind::Grid { columns } => {
            let cols = columns.max(1) as usize;
            style.display = tf::Display::Grid;
            style.grid_template_columns = vec![tf::fr(1.0); cols];
            style.gap = tf::Size {
                width: tf::LengthPercentage::length(gap_x),
                height: tf::LengthPercentage::length(gap_y),
            };
        }
        UiLayoutFlowKind::Overlay => {
            style.display = tf::Display::Flex;
            style.flex_direction = tf::FlexDirection::Column;
        }
    }
}
