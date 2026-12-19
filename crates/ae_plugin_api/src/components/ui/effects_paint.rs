// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Gradient fills, outer/inner box shadows & glows, 2D Bezier/SVG vector canvases, and
//! parametric UI shader effect descriptors (`U4.2b`).

use serde::{Deserialize, Serialize};

use super::element::sanitize_finite;

/// Maximum number of color stops retained by GPU analytical gradient shaders.
pub const MAX_GRADIENT_STOPS: usize = 8;

/// Geometric mapping law used to evaluate a [`UiGradient`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiGradientKind {
    /// Directional linear ramp angled clockwise in degrees (`0.0` = left-to-right, `90.0` = top-to-bottom).
    Linear {
        /// Gradient axis direction in degrees.
        angle_deg: f32,
    },
    /// Elliptical/circular ramp radiating outward from normalized `center` (`[0..1]`).
    Radial {
        /// Normalized center `[u, v]` inside target bounds (`[0.5, 0.5]` = middle).
        center: [f32; 2],
        /// Normalized outer radius relative to half the smaller extent (`1.0` touches nearest edge).
        radius: f32,
    },
    /// Angular sweep ramp wrapping clockwise around normalized `center` (`[0..1]`).
    Conic {
        /// Normalized center `[u, v]` inside target bounds.
        center: [f32; 2],
        /// Starting angle offset in degrees (`0.0` = right/+X axis).
        start_angle_deg: f32,
    },
}

impl Default for UiGradientKind {
    fn default() -> Self {
        Self::Linear { angle_deg: 0.0 }
    }
}

/// Single color stop along a normalized `[0.0..=1.0]` [`UiGradient`] axis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiGradientStop {
    /// Normalized stop position clamped to `[0.0, 1.0]`.
    pub offset: f32,
    /// Linear RGBA color at this stop.
    pub color: [f32; 4],
}

impl Default for UiGradientStop {
    fn default() -> Self {
        Self {
            offset: 0.0,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

/// Analytical multi-stop gradient component applied to panels or text glyphs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiGradient {
    /// Linear, radial, or conic coordinate mapping law.
    pub kind: UiGradientKind,
    /// Ordered color stops (sanitized and sorted up to [`MAX_GRADIENT_STOPS`] during emission).
    pub stops: Vec<UiGradientStop>,
}

impl Default for UiGradient {
    fn default() -> Self {
        Self {
            kind: UiGradientKind::default(),
            stops: vec![
                UiGradientStop {
                    offset: 0.0,
                    color: [1.0, 1.0, 1.0, 1.0],
                },
                UiGradientStop {
                    offset: 1.0,
                    color: [0.0, 0.0, 0.0, 1.0],
                },
            ],
        }
    }
}

impl UiGradient {
    /// Returns a normalized gradient copy with finite clamped stops sorted ascending by offset.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let kind = match self.kind {
            UiGradientKind::Linear { angle_deg } => UiGradientKind::Linear {
                angle_deg: sanitize_finite(angle_deg, 0.0),
            },
            UiGradientKind::Radial { center, radius } => UiGradientKind::Radial {
                center: [
                    sanitize_finite(center[0], 0.5),
                    sanitize_finite(center[1], 0.5),
                ],
                radius: sanitize_finite(radius, 1.0).max(0.001),
            },
            UiGradientKind::Conic {
                center,
                start_angle_deg,
            } => UiGradientKind::Conic {
                center: [
                    sanitize_finite(center[0], 0.5),
                    sanitize_finite(center[1], 0.5),
                ],
                start_angle_deg: sanitize_finite(start_angle_deg, 0.0),
            },
        };
        let mut stops: Vec<UiGradientStop> = self
            .stops
            .iter()
            .map(|s| UiGradientStop {
                offset: sanitize_finite(s.offset, 0.0).clamp(0.0, 1.0),
                color: [
                    sanitize_finite(s.color[0], 0.0).clamp(0.0, 1.0),
                    sanitize_finite(s.color[1], 0.0).clamp(0.0, 1.0),
                    sanitize_finite(s.color[2], 0.0).clamp(0.0, 1.0),
                    sanitize_finite(s.color[3], 1.0).clamp(0.0, 1.0),
                ],
            })
            .collect();
        stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        stops.truncate(MAX_GRADIENT_STOPS);
        Self { kind, stops }
    }
}

/// Single outer box shadow, glow, or inner inset shadow layer.
///
/// Setting `offset = [0.0, 0.0]`, `inset = false`, and a bright tint models an analytical glow.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiShadowLayer {
    /// Logical offset `[dx, dy]` relative to the host element bounds.
    pub offset: [f32; 2],
    /// Soft Gaussian falloff radius in logical pixels (`>= 0.0`).
    pub blur_radius: f32,
    /// Size expansion (outer) or contraction (inner) in logical pixels.
    pub spread: f32,
    /// Linear RGBA shadow or glow tint.
    pub color: [f32; 4],
    /// When `true`, renders an inward inset shadow clipped inside the host rounded rect.
    pub inset: bool,
}

impl Default for UiShadowLayer {
    fn default() -> Self {
        Self {
            offset: [0.0, 4.0],
            blur_radius: 8.0,
            spread: 0.0,
            color: [0.0, 0.0, 0.0, 0.5],
            inset: false,
        }
    }
}

impl UiShadowLayer {
    /// Constructs a centered outer glow layer with zero offset.
    #[must_use]
    pub const fn glow(color: [f32; 4], blur_radius: f32, spread: f32) -> Self {
        Self {
            offset: [0.0, 0.0],
            blur_radius,
            spread,
            color,
            inset: false,
        }
    }

    /// Returns a finite, bounds-clamped copy of this shadow descriptor.
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            offset: [
                sanitize_finite(self.offset[0], 0.0),
                sanitize_finite(self.offset[1], 0.0),
            ],
            blur_radius: sanitize_finite(self.blur_radius, 0.0).max(0.0),
            spread: sanitize_finite(self.spread, 0.0),
            color: [
                sanitize_finite(self.color[0], 0.0).clamp(0.0, 1.0),
                sanitize_finite(self.color[1], 0.0).clamp(0.0, 1.0),
                sanitize_finite(self.color[2], 0.0).clamp(0.0, 1.0),
                sanitize_finite(self.color[3], 0.0).clamp(0.0, 1.0),
            ],
            inset: self.inset,
        }
    }
}

/// Ordered stack of analytical SDF outer shadows, glows, and inner inset shadows.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiBoxShadow {
    /// Shadow layers drawn sequentially (outer behind host, inset atop host fill).
    pub shadows: Vec<UiShadowLayer>,
}

/// Single 2D vector path instruction using coordinates local to the owning element bounds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiVectorPathCmd {
    /// Starts a new subpath at `[x, y]`.
    MoveTo([f32; 2]),
    /// Appends a straight segment to `[x, y]`.
    LineTo([f32; 2]),
    /// Appends a quadratic Bezier segment with control point `ctrl` ending at `to`.
    QuadTo {
        /// Quadratic Bezier control point.
        ctrl: [f32; 2],
        /// Ending anchor point.
        to: [f32; 2],
    },
    /// Appends a cubic Bezier segment with control points `ctrl1`/`ctrl2` ending at `to`.
    CubicTo {
        /// First cubic handle point.
        ctrl1: [f32; 2],
        /// Second cubic handle point.
        ctrl2: [f32; 2],
        /// Ending anchor point.
        to: [f32; 2],
    },
    /// Closes the active subpath back to its initial `MoveTo` point.
    Close,
}

/// Styled closed or open 2D Bezier vector contour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiVectorShape {
    /// Ordered Bezier path commands in element-local logical coordinates.
    pub commands: Vec<UiVectorPathCmd>,
    /// Optional solid fill color applied to closed subpaths via ear-clipping triangulation.
    pub fill_color: Option<[f32; 4]>,
    /// Optional polyline stroke color extruded along flattened contour segments.
    pub stroke_color: Option<[f32; 4]>,
    /// Stroke thickness in logical pixels when [`Self::stroke_color`] is `Some`.
    pub stroke_width: f32,
}

impl Default for UiVectorShape {
    fn default() -> Self {
        Self {
            commands: Vec::new(),
            fill_color: Some([1.0, 1.0, 1.0, 1.0]),
            stroke_color: None,
            stroke_width: 1.0,
        }
    }
}

/// ECS component supplying structured 2D Bezier paths and/or an inline SVG path string (`d`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiVectorCanvas {
    /// Explicit typed vector shapes tessellated directly on CPU.
    pub shapes: Vec<UiVectorShape>,
    /// Optional SVG path `d` attribute string (`M/m/L/l/H/h/V/v/Q/q/C/c/Z/z`).
    pub svg_path: Option<String>,
    /// Optional fill RGBA color applied when [`Self::svg_path`] is provided.
    pub svg_fill: Option<[f32; 4]>,
    /// Optional stroke RGBA color applied when [`Self::svg_path`] is provided.
    pub svg_stroke: Option<[f32; 4]>,
    /// Stroke width in logical pixels for [`Self::svg_path`].
    pub svg_stroke_width: f32,
    /// Maximum curve flatness deviation in logical pixels during Bezier subdivision (`>= 0.1`).
    pub tolerance_px: f32,
}

impl Default for UiVectorCanvas {
    fn default() -> Self {
        Self {
            shapes: Vec::new(),
            svg_path: None,
            svg_fill: Some([1.0, 1.0, 1.0, 1.0]),
            svg_stroke: None,
            svg_stroke_width: 1.0,
            tolerance_px: 0.5,
        }
    }
}

/// Parametric GPU UI post-process shader effect kind evaluated over an isolated element surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiShaderEffectKind {
    /// Rec.709 desaturation blended by `amount` (`0.0` = original, `1.0` = monochrome).
    #[default]
    Grayscale,
    /// Procedural hash-threshold alpha dissolve tinted by `color` along the burn edge (`amount`).
    Dissolve,
    /// Sinusoidal emissive glow boost driven by `time`, `speed`, `amount`, and `color`.
    GlowPulse,
    /// Horizontal/vertical UV sinusoidal displacement driven by `time`, `speed`, `scale`, `amount`.
    WaveDistort,
    /// RGB horizontal channel separation offset proportional to `amount`.
    ChromaticAberration,
    /// Silhouette alpha edge outline pulse tinted by `color`.
    OutlinePulse,
    /// Luminance remap interpolating from `color` (dark) to `params` RGBA (bright) by `amount`.
    ColorRamp,
}

/// Data-driven GPU shader effect component applied cleanly over any isolated UI subtree.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiShaderEffect {
    /// Active parametric effect kernel.
    pub kind: UiShaderEffectKind,
    /// Normalized intensity, dissolve threshold, or blend amount.
    pub amount: f32,
    /// Animation angular frequency multiplier for time-driven effects.
    pub speed: f32,
    /// Explicit virtual elapsed time in seconds (caller-supplied for determinism).
    pub time: f32,
    /// Pattern or wave spatial frequency multiplier.
    pub scale: f32,
    /// Primary tint RGBA (dissolve edge, glow pulse, outline color, or dark color ramp stop).
    pub color: [f32; 4],
    /// Secondary RGBA parameter vector (e.g. bright color ramp stop or per-axis wave weights).
    pub params: [f32; 4],
}

impl Default for UiShaderEffect {
    fn default() -> Self {
        Self {
            kind: UiShaderEffectKind::Grayscale,
            amount: 0.0,
            speed: 1.0,
            time: 0.0,
            scale: 1.0,
            color: [1.0, 1.0, 1.0, 1.0],
            params: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

impl UiShaderEffect {
    /// Returns a finite sanitized copy with clamped intensity/scale fields.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let params = if self.kind == UiShaderEffectKind::ColorRamp {
            [
                sanitize_finite(self.params[0], 1.0).clamp(0.0, 1.0),
                sanitize_finite(self.params[1], 1.0).clamp(0.0, 1.0),
                sanitize_finite(self.params[2], 1.0).clamp(0.0, 1.0),
                sanitize_finite(self.params[3], 1.0).clamp(0.0, 1.0),
            ]
        } else {
            [
                sanitize_finite(self.params[0], 1.0),
                sanitize_finite(self.params[1], 1.0),
                sanitize_finite(self.params[2], 1.0),
                sanitize_finite(self.params[3], 1.0),
            ]
        };
        Self {
            kind: self.kind,
            amount: sanitize_finite(self.amount, 0.0).max(0.0),
            speed: sanitize_finite(self.speed, 1.0),
            time: sanitize_finite(self.time, 0.0),
            scale: sanitize_finite(self.scale, 1.0).max(0.01),
            color: [
                sanitize_finite(self.color[0], 1.0).clamp(0.0, 1.0),
                sanitize_finite(self.color[1], 1.0).clamp(0.0, 1.0),
                sanitize_finite(self.color[2], 1.0).clamp(0.0, 1.0),
                sanitize_finite(self.color[3], 1.0).clamp(0.0, 1.0),
            ],
            params,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_sanitization_sorts_clamps_and_rejects_nan() {
        let g = UiGradient {
            kind: UiGradientKind::Radial {
                center: [f32::NAN, 0.25],
                radius: -2.0,
            },
            stops: vec![
                UiGradientStop {
                    offset: 1.8,
                    color: [2.0, f32::NAN, -0.5, 1.0],
                },
                UiGradientStop {
                    offset: f32::NEG_INFINITY,
                    color: [0.2, 0.4, 0.6, 0.8],
                },
            ],
        };
        let s = g.sanitized();
        assert_eq!(
            s.kind,
            UiGradientKind::Radial {
                center: [0.5, 0.25],
                radius: 0.001
            }
        );
        assert_eq!(s.stops[0].offset, 0.0);
        assert_eq!(s.stops[1].offset, 1.0);
        assert_eq!(s.stops[1].color, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn gradient_sanitization_sorts_before_truncating_and_clamps_color_ramp_params() {
        let stops: Vec<UiGradientStop> = (0..10)
            .rev()
            .map(|i| UiGradientStop {
                offset: i as f32 / 9.0,
                color: [0.1, 0.2, 0.3, 1.0],
            })
            .collect();
        let g = UiGradient {
            kind: UiGradientKind::Linear { angle_deg: 0.0 },
            stops,
        }
        .sanitized();
        assert_eq!(g.stops.len(), MAX_GRADIENT_STOPS);
        assert_eq!(g.stops[0].offset, 0.0);

        let fx = UiShaderEffect {
            kind: UiShaderEffectKind::ColorRamp,
            params: [-0.5, 2.5, f32::NAN, -1.0],
            ..Default::default()
        }
        .sanitized();
        assert_eq!(fx.params, [0.0, 1.0, 1.0, 0.0]);
    }
}
