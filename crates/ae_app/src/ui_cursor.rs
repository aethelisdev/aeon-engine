// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared OS cursor mapping and validated `winit` custom RGBA cursor construction reused by
//! `ae_runtime` and `ae_editor_app`.

use ae_ui::core::{UiCursorShape, UiCustomCursorSpec};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, CustomCursor, Window};

/// Validated RGBA8 bitmap payload used to construct an OS [`CustomCursor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomCursorRgba {
    /// Cursor image width in pixels (`> 0`).
    pub width: u16,
    /// Cursor image height in pixels (`> 0`).
    pub height: u16,
    /// Horizontal hotspot coordinate in pixels (clamped to `0..width`).
    pub hotspot_x: u16,
    /// Vertical hotspot coordinate in pixels (clamped to `0..height`).
    pub hotspot_y: u16,
    /// Row-major RGBA8 pixel buffer (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// Maps a `winit::event::Touch` event onto sanitized [`ae_ui::core::StylusInputState`],
/// deriving tilt magnitude from calibrated `altitude_angle` when reported by the platform.
#[must_use]
pub fn to_stylus_input_state(touch: &winit::event::Touch) -> ae_ui::core::StylusInputState {
    use ae_ui::core::{StylusInputState, StylusPointerKind};
    let (kind, pressure, tilt_x) = match touch.force {
        Some(winit::event::Force::Normalized(v)) => (StylusPointerKind::PenTip, v as f32, 0.0),
        Some(winit::event::Force::Calibrated {
            force,
            max_possible_force,
            altitude_angle,
        }) if max_possible_force.is_finite() && max_possible_force > 0.0 => {
            let tilt = altitude_angle.filter(|a| a.is_finite()).map_or(0.0, |a| {
                (std::f64::consts::FRAC_PI_2 - a)
                    .to_degrees()
                    .clamp(-90.0, 90.0) as f32
            });
            (
                StylusPointerKind::PenTip,
                (force / max_possible_force) as f32,
                tilt,
            )
        }
        _ => {
            let p = match touch.phase {
                winit::event::TouchPhase::Started | winit::event::TouchPhase::Moved => 1.0,
                winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => 0.0,
            };
            (StylusPointerKind::Touch, p, 0.0)
        }
    };
    StylusInputState::sanitized(kind, pressure, tilt_x, 0.0, 0.0)
}

/// Maps a [`UiCursorShape`] descriptor onto a native `winit::window::CursorIcon`.
///
/// [`UiCursorShape::Custom`] maps to [`CursorIcon::Default`] so callers fall back safely when
/// no custom bitmap cursor is registered for that slot.
#[inline]
#[must_use]
pub const fn map_ui_cursor_icon(shape: UiCursorShape) -> CursorIcon {
    match shape {
        UiCursorShape::Default | UiCursorShape::Custom(_) => CursorIcon::Default,
        UiCursorShape::Pointer => CursorIcon::Pointer,
        UiCursorShape::Text => CursorIcon::Text,
        UiCursorShape::ResizeHorizontal => CursorIcon::EwResize,
        UiCursorShape::ResizeVertical => CursorIcon::NsResize,
        UiCursorShape::ResizeDiagonal => CursorIcon::NwseResize,
        UiCursorShape::Grab => CursorIcon::Grab,
        UiCursorShape::Grabbing => CursorIcon::Grabbing,
        UiCursorShape::Crosshair => CursorIcon::Crosshair,
        UiCursorShape::NotAllowed => CursorIcon::NotAllowed,
    }
}

/// Resolves a [`UiCustomCursorSpec`] into a fallback OS [`CursorIcon`] plus an optional custom
/// cursor texture slot ID when `shape` is [`UiCursorShape::Custom`].
#[must_use]
pub const fn resolve_runtime_cursor_icon(spec: &UiCustomCursorSpec) -> (CursorIcon, Option<u64>) {
    let icon = map_ui_cursor_icon(spec.shape);
    let custom_slot = match spec.shape {
        UiCursorShape::Custom(slot_id) => Some(slot_id),
        _ => None,
    };
    (icon, custom_slot)
}

/// Validates RGBA8 cursor dimensions/length and clamps hotspots into `0..width` / `0..height`.
#[must_use]
pub fn validate_custom_cursor_rgba(data: &CustomCursorRgba) -> Option<(u16, u16)> {
    if data.width == 0 || data.height == 0 {
        return None;
    }
    let expected = usize::from(data.width)
        .checked_mul(usize::from(data.height))?
        .checked_mul(4)?;
    if data.rgba.len() != expected {
        return None;
    }
    Some((
        data.hotspot_x.min(data.width - 1),
        data.hotspot_y.min(data.height - 1),
    ))
}

/// Validates RGBA8 bitmap dimensions/length and builds a native [`CustomCursor`] via `event_loop`.
///
/// Returns `None` on zero dimensions, mismatched byte counts, or platform rejection.
#[must_use]
pub fn build_winit_custom_cursor(
    event_loop: &ActiveEventLoop,
    data: &CustomCursorRgba,
) -> Option<CustomCursor> {
    let (hx, hy) = validate_custom_cursor_rgba(data)?;
    let source =
        CustomCursor::from_rgba(data.rgba.clone(), data.width, data.height, hx, hy).ok()?;
    Some(event_loop.create_custom_cursor(source))
}

/// Applies `custom_cursor` to `window` when present, otherwise resets safely to [`CursorIcon::Default`].
///
/// Returns `true` when the custom bitmap cursor was applied.
pub fn set_custom_cursor(window: &Window, custom_cursor: Option<&CustomCursor>) -> bool {
    if let Some(cursor) = custom_cursor {
        window.set_cursor(cursor.clone());
        true
    } else {
        window.set_cursor(CursorIcon::Default);
        false
    }
}

/// Discovers PNG cursor images under `Content/ui/cursors/` in `vfs`, validates RGBA8 dimensions,
/// builds native [`CustomCursor`] handles via `event_loop`, and inserts them keyed by
/// `asset_guid_from_virtual_path(path).as_u128() as u64`.
#[cfg(feature = "rendering")]
pub fn register_custom_cursors_from_vfs(
    vfs: &dyn ae_world::VfsProvider,
    event_loop: &ActiveEventLoop,
    out: &mut std::collections::HashMap<u64, CustomCursor>,
) -> usize {
    let mut loaded = 0usize;
    for entry in vfs.list_entries() {
        let lower = entry.to_ascii_lowercase();
        if !lower.contains("content/ui/cursors/") || !lower.ends_with(".png") {
            continue;
        }
        let Ok(bytes) = vfs.read_bytes(&entry) else {
            continue;
        };
        let Ok(cpu) = ae_renderer::ae_texture::parse_texture_bytes(
            &bytes,
            &entry,
            ae_renderer::ae_texture::ColorSpace::Srgb,
        ) else {
            log::warn!("Skipping invalid custom cursor image '{entry}'");
            continue;
        };
        let (Ok(w), Ok(h)) = (u16::try_from(cpu.width), u16::try_from(cpu.height)) else {
            log::warn!(
                "Skipping oversized custom cursor '{entry}' ({}x{})",
                cpu.width,
                cpu.height
            );
            continue;
        };
        let data = CustomCursorRgba {
            width: w,
            height: h,
            hotspot_x: 0,
            hotspot_y: 0,
            rgba: cpu.bytes,
        };
        if let Some(cursor) = build_winit_custom_cursor(event_loop, &data) {
            let guid = vfs
                .entry_guid(&entry)
                .unwrap_or_else(|| ae_world::asset_guid_from_virtual_path(&entry));
            out.insert(guid.as_u128() as u64, cursor);
            loaded += 1;
        }
    }
    loaded
}

/// Resolves and applies `spec` onto `window`, using `custom_cursor` when available for
/// [`UiCursorShape::Custom`] and falling back cleanly to [`CursorIcon::Default`] otherwise.
pub fn apply_window_cursor(
    window: &Window,
    spec: &UiCustomCursorSpec,
    custom_cursor: Option<&CustomCursor>,
) -> (CursorIcon, Option<u64>) {
    let (icon, slot) = resolve_runtime_cursor_icon(spec);
    if matches!(slot, Some(s) if s != 0) && set_custom_cursor(window, custom_cursor) {
        return (icon, slot);
    }
    window.set_cursor(icon);
    (icon, slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_mapping_falls_back_to_default_for_custom_and_maps_standard_shapes() {
        assert_eq!(
            map_ui_cursor_icon(UiCursorShape::Custom(77)),
            CursorIcon::Default
        );
        assert_eq!(
            map_ui_cursor_icon(UiCursorShape::Pointer),
            CursorIcon::Pointer
        );
        assert_eq!(
            resolve_runtime_cursor_icon(&UiCustomCursorSpec::new(
                UiCursorShape::Custom(77),
                [2.0, 2.0]
            )),
            (CursorIcon::Default, Some(77))
        );
        assert_eq!(
            resolve_runtime_cursor_icon(&UiCustomCursorSpec::new(UiCursorShape::Text, [0.0, 0.0])),
            (CursorIcon::Text, None)
        );

        // Negative / boundary cases for RGBA cursor validation.
        assert_eq!(
            validate_custom_cursor_rgba(&CustomCursorRgba {
                width: 0,
                height: 4,
                hotspot_x: 0,
                hotspot_y: 0,
                rgba: Vec::new(),
            }),
            None
        );
        assert_eq!(
            validate_custom_cursor_rgba(&CustomCursorRgba {
                width: 2,
                height: 2,
                hotspot_x: 0,
                hotspot_y: 0,
                rgba: vec![0; 12],
            }),
            None
        );
        assert_eq!(
            validate_custom_cursor_rgba(&CustomCursorRgba {
                width: 2,
                height: 2,
                hotspot_x: 9,
                hotspot_y: 5,
                rgba: vec![255; 16],
            }),
            Some((1, 1))
        );
    }
}
