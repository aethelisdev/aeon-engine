// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Designer productivity helpers: `Hug`/`Fill`/`Fixed` sizing, forced pseudo-state locks,
//! piecewise-linear DPI scale curves, CPU overdraw heatmaps, Locale/RTL overflow badges,
//! and checksummed framed Live Device Push transport contracts.

use ae_plugin_api::UiRect;
use ae_ui_reactive::localization::{UiTextDirection, detect_base_direction};
use serde::{Deserialize, Serialize};

/// Magic prefix identifying framed Live Device Push packets (`AETP`).
pub const LIVE_PUSH_MAGIC: [u8; 4] = *b"AETP";

/// Current wire version for [`encode_live_push_frame`].
pub const LIVE_PUSH_VERSION: u32 = 1;

const LIVE_PUSH_HEADER_BYTES: usize = 16;

/// Single-axis responsive sizing constraint matching authoring inspectors (`Fixed`/`Hug`/`Fill`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiSizingMode {
    /// Explicit constant extent in logical pixels.
    Fixed(f32),
    /// Shrink-wraps intrinsic content extent.
    Hug,
    /// Expands to occupy available container space proportionally by `weight`.
    Fill {
        /// Positive expansion weight (`>= 0.0`).
        weight: f32,
    },
}

/// Resolves an element's extent along one axis under [`UiSizingMode`], clamping invalid values.
#[must_use]
pub fn resolve_axis_extent(mode: UiSizingMode, content_extent: f32, available_extent: f32) -> f32 {
    let content = if content_extent.is_finite() {
        content_extent.max(0.0)
    } else {
        0.0
    };
    let avail = if available_extent.is_finite() {
        available_extent.max(0.0)
    } else {
        0.0
    };
    match mode {
        UiSizingMode::Fixed(px) => {
            if px.is_finite() {
                px.max(0.0)
            } else {
                0.0
            }
        }
        UiSizingMode::Hug => content,
        UiSizingMode::Fill { weight } => {
            if weight.is_finite() && weight > 0.0 {
                avail
            } else {
                0.0
            }
        }
    }
}

/// Forces a widget pseudo-state inside Designer preview without mutating live pointer state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub enum UiPseudoStateLock {
    /// Follow natural live pointer/focus state.
    #[default]
    None,
    /// Lock widget preview in `:hover`.
    Hover,
    /// Lock widget preview in `:pressed`.
    Pressed,
    /// Lock widget preview in `:focused`.
    Focused,
    /// Lock widget preview in `:disabled`.
    Disabled,
}

/// Control point `(reference_width_px, scale_factor)` on a [`UiDpiScaleCurve`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiDpiScalePoint {
    /// Reference logical viewport width in pixels (`> 0.0`).
    pub width_px: f32,
    /// Scale multiplier applied at `width_px` (`> 0.0`).
    pub scale: f32,
}

/// Piecewise-linear DPI/viewport scale curve mapping display width to UI scale multiplier.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiDpiScaleCurve {
    points: Vec<UiDpiScalePoint>,
}

impl UiDpiScaleCurve {
    /// Creates a curve from unsorted control points, stripping non-finite or non-positive entries.
    #[must_use]
    pub fn from_points(raw: &[UiDpiScalePoint]) -> Self {
        let mut points: Vec<UiDpiScalePoint> = raw
            .iter()
            .copied()
            .filter(|p| {
                p.width_px.is_finite() && p.width_px > 0.0 && p.scale.is_finite() && p.scale > 0.0
            })
            .collect();
        points.sort_by(|a, b| a.width_px.total_cmp(&b.width_px));
        Self { points }
    }

    /// Evaluates scale multiplier at `width_px`, clamping cleanly at endpoints (`1.0` when empty).
    #[must_use]
    pub fn evaluate(&self, width_px: f32) -> f32 {
        if self.points.is_empty() || !width_px.is_finite() || width_px <= 0.0 {
            return 1.0;
        }
        if width_px <= self.points[0].width_px {
            return self.points[0].scale;
        }
        for pair in self.points.windows(2) {
            let p0 = pair[0];
            let p1 = pair[1];
            if width_px <= p1.width_px {
                let span = (p1.width_px - p0.width_px).max(1e-6);
                let t = ((width_px - p0.width_px) / span).clamp(0.0, 1.0);
                return p0.scale + (p1.scale - p0.scale) * t;
            }
        }
        self.points.last().map_or(1.0, |p| p.scale)
    }
}

/// Qualitative overdraw heat bucket used by Designer overdraw overlay coloring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverdrawHeatBucket {
    /// Zero layers touched.
    Empty,
    /// Single clean layer (`1`).
    Single,
    /// Moderate overlap (`2..=3`).
    Moderate,
    /// Heavy overlap (`4..=7`).
    Heavy,
    /// Critical overdraw (`>= 8`).
    Critical,
}

impl OverdrawHeatBucket {
    /// Classifies an integer layer count into a heat bucket.
    #[must_use]
    pub const fn from_depth(depth: u16) -> Self {
        match depth {
            0 => Self::Empty,
            1 => Self::Single,
            2..=3 => Self::Moderate,
            4..=7 => Self::Heavy,
            _ => Self::Critical,
        }
    }

    /// Returns straight RGBA heatmap visualization tint for this bucket.
    #[must_use]
    pub const fn color_rgba(self) -> [f32; 4] {
        match self {
            Self::Empty => [0.0, 0.0, 0.0, 0.0],
            Self::Single => [0.12, 0.45, 0.85, 0.25],
            Self::Moderate => [0.20, 0.78, 0.35, 0.35],
            Self::Heavy => [0.95, 0.65, 0.12, 0.50],
            Self::Critical => [0.92, 0.15, 0.15, 0.68],
        }
    }
}

/// CPU grid overdraw summary computed across rendered widget rectangles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverdrawHeatmap {
    /// Horizontal sample cell count.
    pub cols: usize,
    /// Vertical sample cell count.
    pub rows: usize,
    /// Row-major layer overlap count per cell.
    pub counts: Vec<u16>,
    /// Maximum overlap count observed in any cell.
    pub max_depth: u16,
}

/// Computes a deterministic coarse CPU overdraw grid over `canvas_size` for `rects`.
///
/// Returns `None` if `cols == 0`, `rows == 0`, or `canvas_size` is non-positive/non-finite.
#[must_use]
pub fn compute_overdraw_heatmap(
    canvas_size: [f32; 2],
    cols: usize,
    rows: usize,
    rects: &[UiRect],
) -> Option<OverdrawHeatmap> {
    if cols == 0
        || rows == 0
        || !canvas_size[0].is_finite()
        || !canvas_size[1].is_finite()
        || canvas_size[0] <= 0.0
        || canvas_size[1] <= 0.0
    {
        return None;
    }
    let total = cols.checked_mul(rows)?;
    let mut counts = vec![0u16; total];
    let cell_w = canvas_size[0] / cols as f32;
    let cell_h = canvas_size[1] / rows as f32;
    let mut max_depth = 0u16;

    for rect in rects {
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            continue;
        }
        let x0 = ((rect.min_x / cell_w).floor() as isize).clamp(0, cols as isize - 1) as usize;
        let x1 = ((rect.max_x / cell_w).ceil() as isize).clamp(0, cols as isize) as usize;
        let y0 = ((rect.min_y / cell_h).floor() as isize).clamp(0, rows as isize - 1) as usize;
        let y1 = ((rect.max_y / cell_h).ceil() as isize).clamp(0, rows as isize) as usize;
        for row in y0..y1 {
            for col in x0..x1 {
                let cell = &mut counts[row * cols + col];
                *cell = cell.saturating_add(1);
                max_depth = max_depth.max(*cell);
            }
        }
    }
    Some(OverdrawHeatmap {
        cols,
        rows,
        counts,
        max_depth,
    })
}

/// Diagnostic badge flagging localized text overflow or RTL script polarity inside Designer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiLocaleOverflowBadge {
    /// Detected base BiDi direction (`Ltr` or `Rtl`).
    pub direction: UiTextDirection,
    /// `true` when `measured_width_px > container_width_px`.
    pub overflows: bool,
    /// Horizontal overflow excess in logical pixels (`0.0` when fitting cleanly).
    pub overflow_px: f32,
}

/// Evaluates overflow status and BiDi polarity (reusing [`detect_base_direction`]).
#[must_use]
pub fn evaluate_locale_overflow(
    text: &str,
    measured_width_px: f32,
    container_width_px: f32,
) -> UiLocaleOverflowBadge {
    let direction = detect_base_direction(text);
    let measured = if measured_width_px.is_finite() {
        measured_width_px.max(0.0)
    } else {
        0.0
    };
    let container = if container_width_px.is_finite() {
        container_width_px.max(0.0)
    } else {
        0.0
    };
    let excess = (measured - container).max(0.0);
    UiLocaleOverflowBadge {
        direction,
        overflows: excess > 0.0,
        overflow_px: excess,
    }
}

/// Framed Live Device Push packet sent over host-provided USB or TCP/LAN transports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiLivePushPayload {
    /// Monotonic hot-reload revision number.
    pub revision: u64,
    /// Target virtual UI asset path (e.g. `"Content/ui/hud.aeuitree"`).
    pub virtual_path: String,
    /// UTF-8 JSON/text asset payload body.
    pub body_json: String,
}

/// Encodes `payload` into a checksummed `AETP` binary wire frame (`16B` header + UTF-8 JSON).
pub fn encode_live_push_frame(payload: &UiLivePushPayload) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    let len = u32::try_from(json.len()).map_err(|_| "Live push payload exceeds u32 max")?;
    let hash = fnv1a_32(&json);
    let mut out = Vec::with_capacity(LIVE_PUSH_HEADER_BYTES + json.len());
    out.extend_from_slice(&LIVE_PUSH_MAGIC);
    out.extend_from_slice(&LIVE_PUSH_VERSION.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&hash.to_le_bytes());
    out.extend_from_slice(&json);
    Ok(out)
}

/// Validates and decodes an `AETP` binary wire frame back into [`UiLivePushPayload`].
pub fn decode_live_push_frame(bytes: &[u8]) -> Result<UiLivePushPayload, String> {
    if bytes.len() < LIVE_PUSH_HEADER_BYTES {
        return Err("Live push frame shorter than 16-byte header".to_string());
    }
    if bytes[0..4] != LIVE_PUSH_MAGIC {
        return Err("Invalid live push frame magic".to_string());
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if version != LIVE_PUSH_VERSION {
        return Err(format!("Unsupported live push frame version {version}"));
    }
    let len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let expected_hash = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let body = bytes
        .get(LIVE_PUSH_HEADER_BYTES..LIVE_PUSH_HEADER_BYTES + len)
        .ok_or_else(|| "Truncated live push frame payload".to_string())?;
    if bytes.len() != LIVE_PUSH_HEADER_BYTES + len {
        return Err("Trailing bytes in live push frame".to_string());
    }
    if fnv1a_32(body) != expected_hash {
        return Err("Live push frame checksum mismatch".to_string());
    }
    serde_json::from_slice(body).map_err(|e| e.to_string())
}

/// Transport-agnostic sink injected by `ae_editor_app` for LAN/USB live UI preview pushes.
pub trait LivePushTransport {
    /// Sends one encoded `AETP` frame to the connected device target.
    fn send_frame(&mut self, frame: &[u8]) -> Result<(), String>;
}

/// In-memory loopback [`LivePushTransport`] for deterministic verification without sockets.
#[derive(Debug, Default, Clone)]
pub struct LoopbackLivePushTransport {
    /// Received encoded `AETP` frames in FIFO send order.
    pub received_frames: Vec<Vec<u8>>,
}

impl LivePushTransport for LoopbackLivePushTransport {
    fn send_frame(&mut self, frame: &[u8]) -> Result<(), String> {
        let _ = decode_live_push_frame(frame)?;
        self.received_frames.push(frame.to_vec());
        Ok(())
    }
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for &b in bytes {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}
