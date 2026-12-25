// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Minimal 2D affine matrix (`translate`, `scale`, `rotate`, `matrix`) and `<g>` stack support
//! for the pure-Rust SVG importer.

use ae_plugin_api::UiVectorPathCmd;

/// Column-major 2D SVG affine transform `[a, b, c, d, e, f]`:
/// `x' = a*x + c*y + e`, `y' = b*x + d*y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SvgAffine(pub(super) [f32; 6]);

impl SvgAffine {
    pub(super) const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    #[must_use]
    pub(super) fn mul(self, rhs: Self) -> Self {
        let [a1, b1, c1, d1, e1, f1] = self.0;
        let [a2, b2, c2, d2, e2, f2] = rhs.0;
        Self([
            a1 * a2 + c1 * b2,
            b1 * a2 + d1 * b2,
            a1 * c2 + c1 * d2,
            b1 * c2 + d1 * d2,
            a1 * e2 + c1 * f2 + e1,
            b1 * e2 + d1 * f2 + f1,
        ])
    }

    #[must_use]
    pub(super) fn apply_point(self, p: [f32; 2]) -> [f32; 2] {
        let [a, b, c, d, e, f] = self.0;
        [a * p[0] + c * p[1] + e, b * p[0] + d * p[1] + f]
    }

    pub(super) fn apply_to_commands(self, cmds: &mut [UiVectorPathCmd]) {
        if self == Self::IDENTITY {
            return;
        }
        for cmd in cmds {
            match cmd {
                UiVectorPathCmd::MoveTo(p) | UiVectorPathCmd::LineTo(p) => {
                    *p = self.apply_point(*p);
                }
                UiVectorPathCmd::QuadTo { ctrl, to } => {
                    *ctrl = self.apply_point(*ctrl);
                    *to = self.apply_point(*to);
                }
                UiVectorPathCmd::CubicTo { ctrl1, ctrl2, to } => {
                    *ctrl1 = self.apply_point(*ctrl1);
                    *ctrl2 = self.apply_point(*ctrl2);
                    *to = self.apply_point(*to);
                }
                UiVectorPathCmd::Close => {}
            }
        }
    }
}

/// Parses an SVG `transform="..."` attribute supporting `translate`, `scale`, `rotate`, `matrix`.
pub(super) fn parse_svg_transform(raw: &str) -> SvgAffine {
    let mut acc = SvgAffine::IDENTITY;
    let mut rest = raw.trim();
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open + 1..].find(')') else {
            break;
        };
        let fn_name = rest[..open].trim().to_ascii_lowercase();
        let args: Vec<f32> = rest[open + 1..open + 1 + close]
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok().filter(|v| v.is_finite()))
            .collect();
        let step = match fn_name.as_str() {
            "translate" if !args.is_empty() => SvgAffine([
                1.0,
                0.0,
                0.0,
                1.0,
                args[0],
                args.get(1).copied().unwrap_or(0.0),
            ]),
            "scale" if !args.is_empty() => {
                let sy = args.get(1).copied().unwrap_or(args[0]);
                SvgAffine([args[0], 0.0, 0.0, sy, 0.0, 0.0])
            }
            "rotate" if !args.is_empty() => {
                let rad = args[0].to_radians();
                let (sin, cos) = rad.sin_cos();
                let rot = SvgAffine([cos, sin, -sin, cos, 0.0, 0.0]);
                if let (Some(&cx), Some(&cy)) = (args.get(1), args.get(2)) {
                    let t1 = SvgAffine([1.0, 0.0, 0.0, 1.0, cx, cy]);
                    let t2 = SvgAffine([1.0, 0.0, 0.0, 1.0, -cx, -cy]);
                    t1.mul(rot).mul(t2)
                } else {
                    rot
                }
            }
            "skewx" if !args.is_empty() => {
                SvgAffine([1.0, 0.0, args[0].to_radians().tan(), 1.0, 0.0, 0.0])
            }
            "skewy" if !args.is_empty() => {
                SvgAffine([1.0, args[0].to_radians().tan(), 0.0, 1.0, 0.0, 0.0])
            }
            "matrix" if args.len() == 6 => {
                SvgAffine([args[0], args[1], args[2], args[3], args[4], args[5]])
            }
            _ => SvgAffine::IDENTITY,
        };
        acc = acc.mul(step);
        rest = rest[open + 1 + close + 1..].trim_start();
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_assets::svg_import::import_svg_to_vector_canvas;

    #[test]
    fn nested_group_translate_and_child_scale_compose_cleanly() {
        let svg = r##"<svg width="100" height="100">
            <g transform="translate(10, 20)">
                <rect x="2" y="3" width="5" height="4" fill="#ff0000" transform="scale(2)"/>
            </g>
        </svg>"##;
        let out = import_svg_to_vector_canvas(svg).expect("svg should parse");
        assert_eq!(out.canvas.shapes.len(), 1);
        match out.canvas.shapes[0].commands[0] {
            UiVectorPathCmd::MoveTo(p) => {
                assert!((p[0] - 14.0).abs() < 1e-4, "expected x=14, got {}", p[0]);
                assert!((p[1] - 26.0).abs() < 1e-4, "expected y=26, got {}", p[1]);
            }
            other => panic!("expected MoveTo, got {other:?}"),
        }
        // Negative / malformed transform falls back cleanly to identity without panicking.
        assert_eq!(
            parse_svg_transform("translate(NaN) broken("),
            SvgAffine::IDENTITY
        );

        let root_skew = r##"<svg width="100" height="100" transform="translate(5, 0) skewX(45)">
            <rect x="0" y="10" width="2" height="2" fill="#00ff00"/>
        </svg>"##;
        let out_skew = import_svg_to_vector_canvas(root_skew).expect("root skew svg parses");
        match out_skew.canvas.shapes[0].commands[0] {
            UiVectorPathCmd::MoveTo(p) => {
                // x' = 0 + tan(45°)*10 + 5 = 15, y' = 10
                assert!((p[0] - 15.0).abs() < 1e-3, "expected x=15, got {}", p[0]);
                assert!((p[1] - 10.0).abs() < 1e-3, "expected y=10, got {}", p[1]);
            }
            other => panic!("expected MoveTo, got {other:?}"),
        }
    }
}
