// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Node-Graph Edges, Wireframes & Rubber-Band Box Selection for `PanZoomScope`
//!
//! Extends [`PanZoomScope`] cleanly with directed transition arrows (featuring automatic
//! perpendicular separation for bidirectional edges, midpoint directional chevrons, optional
//! diagnostic/condition pill badges, and click hit-testing), immediate wireframe primitives
//! (`draw_line_virtual`, `draw_triangle_virtual`, `draw_canvas_virtual`), and virtual-space
//! rubber-band marquee selection (`box_select`).

use super::math::PanZoomTransform;
use super::scope::PanZoomScope;
use crate::canvas::ImmediateCanvas;
use crate::declarative::scope::display::ImmediateCanvasSpec;
use irisui_core::{
    CanvasOrigin, Color, JustifyContent, Point, Rect, Style, TextAlign, Theme, UiTag,
    WidgetResponse, WidgetRole,
};

/// Computed local-pixel geometry for a directed graph transition arrow.
///
/// Separates bidirectional edge pairs via signed perpendicular offsets and synthesizes
/// compact chevron wings at the segment midpoint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionEdgeGeometry {
    /// Adjusted segment start in local canvas pixels.
    pub start: Point,
    /// Adjusted segment end in local canvas pixels.
    pub end: Point,
    /// Midpoint center of the offset segment in local canvas pixels.
    pub midpoint: Point,
    /// Left chevron arrowhead wing outer point in local canvas pixels.
    pub wing_left: Point,
    /// Right chevron arrowhead wing outer point in local canvas pixels.
    pub wing_right: Point,
    /// Forward arrowhead tip positioned around the midpoint in local canvas pixels.
    pub tip: Point,
    /// `true` when `from` and `to` coincide within epsilon (`self-transition`).
    pub is_self_loop: bool,
}

/// Computes segment endpoints, perpendicular bidirectional offset, midpoint hitbox anchor,
/// and directional arrowhead coordinates in local canvas pixels.
///
/// Guards against zero-length self-loops and non-finite coordinates without producing `NaN`.
#[must_use]
pub fn compute_transition_edge_geometry(
    transform: &PanZoomTransform,
    from_virtual: [f32; 2],
    to_virtual: [f32; 2],
    parallel_offset_virtual: f32,
    arrow_size_px: f32,
) -> TransitionEdgeGeometry {
    let fx = if from_virtual[0].is_finite() {
        from_virtual[0]
    } else {
        0.0
    };
    let fy = if from_virtual[1].is_finite() {
        from_virtual[1]
    } else {
        0.0
    };
    let tx = if to_virtual[0].is_finite() {
        to_virtual[0]
    } else {
        fx
    };
    let ty = if to_virtual[1].is_finite() {
        to_virtual[1]
    } else {
        fy
    };

    let p0 = transform.virtual_to_local(Point::new(fx, fy));
    let p1 = transform.virtual_to_local(Point::new(tx, ty));
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    let len = (dx * dx + dy * dy).sqrt();
    let safe_arrow = if arrow_size_px.is_finite() {
        arrow_size_px.clamp(3.0, 24.0)
    } else {
        7.0
    };

    if len < 1.0 {
        let loop_h = (28.0 * transform.zoom).clamp(16.0, 44.0);
        let offset = if parallel_offset_virtual.is_finite() {
            parallel_offset_virtual * transform.base_scale
        } else {
            0.0
        };
        let cx = p0.x + offset;
        let top_y = p0.y - loop_h;
        return TransitionEdgeGeometry {
            start: Point::new(cx - 12.0, p0.y),
            end: Point::new(cx + 12.0, p0.y),
            midpoint: Point::new(cx, top_y),
            tip: Point::new(cx + safe_arrow * 0.6, top_y),
            wing_left: Point::new(cx - safe_arrow * 0.6, top_y - safe_arrow * 0.55),
            wing_right: Point::new(cx - safe_arrow * 0.6, top_y + safe_arrow * 0.55),
            is_self_loop: true,
        };
    }

    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy;
    let ny = ux;
    let offset_px = if parallel_offset_virtual.is_finite() {
        parallel_offset_virtual * transform.base_scale
    } else {
        0.0
    };

    let start = Point::new(p0.x + nx * offset_px, p0.y + ny * offset_px);
    let end = Point::new(p1.x + nx * offset_px, p1.y + ny * offset_px);
    let midpoint = Point::new((start.x + end.x) * 0.5, (start.y + end.y) * 0.5);
    let tip = Point::new(
        midpoint.x + ux * (safe_arrow * 0.5),
        midpoint.y + uy * (safe_arrow * 0.5),
    );
    let back = Point::new(tip.x - ux * safe_arrow, tip.y - uy * safe_arrow);
    let wing_span = safe_arrow * 0.58;

    TransitionEdgeGeometry {
        start,
        end,
        midpoint,
        tip,
        wing_left: Point::new(back.x + nx * wing_span, back.y + ny * wing_span),
        wing_right: Point::new(back.x - nx * wing_span, back.y - ny * wing_span),
        is_self_loop: false,
    }
}

/// Normalizes any corner pair `(a, b)` into `[min_x, min_y, max_x, max_y]`, substituting zeros for non-finite values.
#[inline]
#[must_use]
pub fn canonicalize_virtual_rect(a: Point, b: Point) -> [f32; 4] {
    let ax = if a.x.is_finite() { a.x } else { 0.0 };
    let ay = if a.y.is_finite() { a.y } else { 0.0 };
    let bx = if b.x.is_finite() { b.x } else { 0.0 };
    let by = if b.y.is_finite() { b.y } else { 0.0 };
    [ax.min(bx), ay.min(by), ax.max(bx), ay.max(by)]
}

/// Returns `true` when two axis-aligned `[min_x, min_y, max_x, max_y]` virtual boxes intersect.
#[inline]
#[must_use]
pub fn rects_overlap_virtual(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

/// Configuration descriptor for [`PanZoomScope::draw_transition_arrow`].
pub struct TransitionArrowSpec<'a> {
    /// Diagnostic node name prefix for this transition arrow.
    pub name: &'static str,
    /// Persistent 64-bit tag for hover and click detection at the midpoint hitbox.
    pub tag: u64,
    /// Origin anchor point in virtual canvas coordinates.
    pub from_virtual: [f32; 2],
    /// Destination anchor point in virtual canvas coordinates.
    pub to_virtual: [f32; 2],
    /// Signed perpendicular offset in virtual units separating opposing `A->B` and `B->A` edges.
    pub parallel_offset_virtual: f32,
    /// Primary stroke color when idle.
    pub color: Color,
    /// Highlight stroke color when hovered or selected.
    pub highlight_color: Color,
    /// Whether this transition edge is currently selected.
    pub selected: bool,
    /// Line stroke width in logical pixels.
    pub thickness: f32,
    /// Directional chevron wing length in logical pixels.
    pub arrow_size: f32,
    /// Optional compact condition/status badge displayed near the midpoint.
    pub badge_text: Option<&'a str>,
    /// Optional background fill color for the midpoint badge pill.
    pub badge_color: Option<Color>,
}

impl<'a> TransitionArrowSpec<'a> {
    /// Creates a new [`TransitionArrowSpec`] connecting two virtual canvas anchors.
    #[must_use]
    pub const fn new(tag: u64, from_virtual: [f32; 2], to_virtual: [f32; 2]) -> Self {
        Self {
            name: "TransitionArrow",
            tag,
            from_virtual,
            to_virtual,
            parallel_offset_virtual: 0.0,
            color: Color::rgba(0.68, 0.74, 0.84, 0.85),
            highlight_color: Color::rgba(0.24, 0.82, 1.0, 1.0),
            selected: false,
            thickness: 2.0,
            arrow_size: 8.0,
            badge_text: None,
            badge_color: None,
        }
    }

    /// Sets the signed perpendicular offset (in virtual units) separating parallel bidirectional edges.
    #[inline]
    #[must_use]
    pub const fn parallel_offset(mut self, offset_virtual: f32) -> Self {
        self.parallel_offset_virtual = offset_virtual;
        self
    }

    /// Sets idle and highlighted stroke colors alongside active selection status.
    #[inline]
    #[must_use]
    pub const fn colors(mut self, color: Color, highlight_color: Color, selected: bool) -> Self {
        self.color = color;
        self.highlight_color = highlight_color;
        self.selected = selected;
        self
    }

    /// Configures stroke thickness and directional chevron size in logical pixels.
    #[inline]
    #[must_use]
    pub const fn stroke(mut self, thickness: f32, arrow_size: f32) -> Self {
        self.thickness = thickness;
        self.arrow_size = arrow_size;
        self
    }

    /// Attaches an optional pill badge rendered on the arrow midpoint hitbox.
    #[inline]
    #[must_use]
    pub const fn badge(mut self, text: &'a str, bg: Color) -> Self {
        self.badge_text = Some(text);
        self.badge_color = Some(bg);
        self
    }
}

/// Interaction result emitted by [`PanZoomScope::draw_transition_arrow`].
#[derive(Debug, Clone, Copy)]
pub struct TransitionArrowResponse {
    /// Underlying widget interaction response for the midpoint hitbox.
    pub response: WidgetResponse,
}

impl TransitionArrowResponse {
    /// Returns `true` if the transition arrow midpoint hitbox was clicked this frame.
    #[inline]
    #[must_use]
    pub const fn clicked(&self) -> bool {
        self.response.clicked()
    }

    /// Returns `true` if the pointer is hovering over the arrow midpoint hitbox.
    #[inline]
    #[must_use]
    pub const fn hovered(&self) -> bool {
        self.response.hovered()
    }

    /// Runs `f` if the transition arrow midpoint hitbox was clicked during this frame.
    #[inline]
    pub fn on_click(self, f: impl FnOnce()) -> Self {
        if self.response.clicked() {
            f();
        }
        self
    }
}

/// Configuration specification for [`PanZoomScope::box_select`].
///
/// Binds an `Option<[f32; 2]>` drag anchor so start coordinates survive pointer-release
/// cleanup and yield exact committed bounds on release.
pub struct BoxSelectSpec<'a> {
    /// Semantic 64-bit tag for the background rubber-band capture area.
    pub tag: u64,
    /// Caller-owned anchor recording the virtual start coordinate while dragging.
    pub anchor_virtual: &'a mut Option<[f32; 2]>,
    /// Translucent interior fill color of the active marquee rectangle.
    pub fill_color: Color,
    /// Border outline color of the active marquee rectangle.
    pub border_color: Color,
}

impl<'a> BoxSelectSpec<'a> {
    /// Creates a new [`BoxSelectSpec`] with default cyan marquee styling.
    #[must_use]
    pub const fn new(tag: u64, anchor_virtual: &'a mut Option<[f32; 2]>) -> Self {
        Self {
            tag,
            anchor_virtual,
            fill_color: Color::rgba(0.18, 0.72, 0.98, 0.16),
            border_color: Color::rgba(0.24, 0.82, 1.0, 0.92),
        }
    }

    /// Overrides the marquee interior fill and outline colors.
    #[inline]
    #[must_use]
    pub const fn colors(mut self, fill_color: Color, border_color: Color) -> Self {
        self.fill_color = fill_color;
        self.border_color = border_color;
        self
    }

    /// Derives marquee fill and border colors directly from the active [`Theme`] accent.
    #[inline]
    #[must_use]
    pub const fn themed(mut self, theme: &Theme) -> Self {
        self.fill_color = Color::rgba(theme.accent.r, theme.accent.g, theme.accent.b, 0.14);
        self.border_color = theme.accent;
        self
    }
}

/// Result emitted by [`PanZoomScope::box_select`] supporting fluent closure callbacks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxSelectResponse {
    /// Current rubber-band virtual rectangle `[min_x, min_y, max_x, max_y]` while actively dragging.
    pub active_virtual_rect: Option<[f32; 4]>,
    /// Final committed virtual rectangle `[min_x, min_y, max_x, max_y]` on release frame.
    pub committed_virtual_rect: Option<[f32; 4]>,
    /// `true` when the empty canvas background received a non-drag click.
    pub clicked_empty: bool,
}

impl BoxSelectResponse {
    /// Runs `f` continuously with `[min_x, min_y, max_x, max_y]` while dragging the rubber-band.
    #[inline]
    pub fn on_drag_rect(self, f: impl FnOnce([f32; 4])) -> Self {
        if let Some(rect) = self.active_virtual_rect {
            f(rect);
        }
        self
    }

    /// Runs `f` once on drag release with the final normalized virtual selection box.
    #[inline]
    pub fn on_selection_end(self, f: impl FnOnce([f32; 4])) -> Self {
        if let Some(rect) = self.committed_virtual_rect {
            f(rect);
        }
        self
    }

    /// Runs `f` when empty canvas background was clicked without initiating a drag box.
    #[inline]
    pub fn on_empty_click(self, f: impl FnOnce()) -> Self {
        if self.clicked_empty {
            f();
        }
        self
    }
}

impl<'a, 's> PanZoomScope<'a, 's> {
    /// Emits a passive immediate-mode drawing surface covering the scaled virtual canvas with
    /// access to the active [`PanZoomTransform`].
    pub fn draw_canvas_virtual<F>(&mut self, name: &'static str, tag: u64, draw_fn: F)
    where
        F: FnOnce(&mut ImmediateCanvas, &PanZoomTransform),
    {
        let tf = *self.transform();
        let canvas_w = tf.canvas_local_rect.width;
        let canvas_h = tf.canvas_local_rect.height;
        if canvas_w <= 1.0 || canvas_h <= 1.0 {
            return;
        }
        let spec = ImmediateCanvasSpec::new(
            name,
            tag,
            Style::new()
                .position_absolute()
                .left(0.0)
                .top(0.0)
                .width(canvas_w)
                .height(canvas_h),
        )
        .origin(CanvasOrigin::NodeTopLeft)
        .interactive(false);
        self.ui_mut()
            .immediate_canvas_with(spec, |canvas| draw_fn(canvas, &tf));
    }

    /// Draws a single virtual-space line segment clamped to valid finite coordinates.
    pub fn draw_line_virtual(
        &mut self,
        start_virtual: [f32; 2],
        end_virtual: [f32; 2],
        color: Color,
        thickness: f32,
    ) {
        self.draw_canvas_virtual("PanZoomLine", 0, |canvas, tf| {
            let p0 = tf.virtual_to_local(Point::new(start_virtual[0], start_virtual[1]));
            let p1 = tf.virtual_to_local(Point::new(end_virtual[0], end_virtual[1]));
            canvas.draw_line(p0, p1, color, thickness.max(0.5));
        });
    }

    /// Draws a 3-vertex virtual-space triangle wireframe (useful for 2D blend-space triangulation).
    pub fn draw_triangle_virtual(&mut self, vertices: [[f32; 2]; 3], color: Color, thickness: f32) {
        self.draw_canvas_virtual("PanZoomTriangle", 0, |canvas, tf| {
            let p0 = tf.virtual_to_local(Point::new(vertices[0][0], vertices[0][1]));
            let p1 = tf.virtual_to_local(Point::new(vertices[1][0], vertices[1][1]));
            let p2 = tf.virtual_to_local(Point::new(vertices[2][0], vertices[2][1]));
            let stroke = thickness.max(0.5);
            canvas.draw_line(p0, p1, color, stroke);
            canvas.draw_line(p1, p2, color, stroke);
            canvas.draw_line(p2, p0, color, stroke);
        });
    }

    /// Renders a directed graph transition arrow with automatic parallel bidirectional offset,
    /// midpoint chevron arrowhead, optional badge pill, and clickable midpoint hitbox.
    pub fn draw_transition_arrow(
        &mut self,
        spec: TransitionArrowSpec<'_>,
    ) -> TransitionArrowResponse {
        let tf = *self.transform();
        let geom = compute_transition_edge_geometry(
            &tf,
            spec.from_virtual,
            spec.to_virtual,
            spec.parallel_offset_virtual,
            spec.arrow_size,
        );
        let arrow_tag = spec.tag;
        let stroke_color = if spec.selected {
            spec.highlight_color
        } else {
            spec.color
        };
        let stroke_w = if spec.selected {
            (spec.thickness + 1.0).max(1.5)
        } else {
            spec.thickness.max(1.0)
        };

        let line_tag = if arrow_tag != 0 {
            UiTag(arrow_tag).child("edge").raw()
        } else {
            0
        };
        self.draw_canvas_virtual("TransitionArrowEdge", line_tag, |canvas, _tf| {
            if geom.is_self_loop {
                let top_left = Point::new(geom.start.x, geom.midpoint.y);
                let top_right = Point::new(geom.end.x, geom.midpoint.y);
                canvas.draw_line(geom.start, top_left, stroke_color, stroke_w);
                canvas.draw_line(top_left, top_right, stroke_color, stroke_w);
                canvas.draw_line(top_right, geom.end, stroke_color, stroke_w);
            } else {
                canvas.draw_line(geom.start, geom.end, stroke_color, stroke_w);
            }
            canvas.draw_line(geom.wing_left, geom.tip, stroke_color, stroke_w);
            canvas.draw_line(geom.wing_right, geom.tip, stroke_color, stroke_w);
        });

        let has_badge = spec.badge_text.is_some();
        let hit_w = if has_badge { 44.0 } else { 22.0 };
        let hit_h = if has_badge { 20.0 } else { 22.0 };
        let hit_style = Style::new()
            .position_absolute()
            .left(geom.midpoint.x - hit_w * 0.5)
            .top(geom.midpoint.y - hit_h * 0.5)
            .width(hit_w)
            .height(hit_h)
            .border_radius(6.0)
            .justify_content(JustifyContent::Center)
            .align_items(irisui_core::AlignItems::Center)
            .background(spec.badge_color.unwrap_or_else(|| {
                if spec.selected {
                    Color::rgba(
                        spec.highlight_color.r,
                        spec.highlight_color.g,
                        spec.highlight_color.b,
                        0.25,
                    )
                } else {
                    Color::TRANSPARENT
                }
            }))
            .border(
                if spec.selected || has_badge { 1.0 } else { 0.0 },
                if spec.selected {
                    spec.highlight_color
                } else if has_badge {
                    Color::rgba(stroke_color.r, stroke_color.g, stroke_color.b, 0.55)
                } else {
                    Color::TRANSPARENT
                },
            );

        let badge_text = spec.badge_text;
        let hit_resp = self
            .ui_mut()
            .container_tagged(
                spec.name,
                hit_style,
                WidgetRole::Button,
                arrow_tag,
                |box_scope| {
                    if let Some(label) = badge_text {
                        box_scope.label_styled_passive(
                            "TransitionArrowBadge",
                            label,
                            10.0,
                            Color::WHITE,
                            TextAlign::Center,
                            Style::new(),
                        );
                    }
                },
            )
            .response;

        TransitionArrowResponse { response: hit_resp }
    }

    /// Emits a full-canvas background hit/drag layer enabling rubber-band box selection without
    /// interfering with middle-mouse viewport panning or foreground node drag boxes.
    ///
    /// Call before foreground [`PanZoomScope::draggable_box`] / [`PanZoomScope::draw_transition_arrow`]
    /// calls so nodes and arrows take top z-order hit priority while empty space initiates box select.
    pub fn box_select(&mut self, spec: BoxSelectSpec<'_>) -> BoxSelectResponse {
        let tf = *self.transform();
        let canvas_w = tf.canvas_local_rect.width;
        let canvas_h = tf.canvas_local_rect.height;
        if canvas_w <= 1.0 || canvas_h <= 1.0 {
            *spec.anchor_virtual = None;
            return BoxSelectResponse {
                active_virtual_rect: None,
                committed_virtual_rect: None,
                clicked_empty: false,
            };
        }

        let is_dragging = self.ui_mut().is_tag_dragging(spec.tag);
        let is_released = self.ui_mut().is_tag_drag_released(spec.tag);

        let active_virtual_rect = if is_dragging {
            let origin_screen = self
                .ui_mut()
                .press_origin()
                .or_else(|| self.ui_mut().cursor_pos());
            let cursor_screen = self.ui_mut().cursor_pos().or(origin_screen);
            if let (Some(orig), Some(cur)) = (origin_screen, cursor_screen) {
                let anchor = *spec.anchor_virtual.get_or_insert_with(|| {
                    let v = tf.screen_to_virtual(orig);
                    [v.x, v.y]
                });
                let cur_v = tf.screen_to_virtual(cur);
                Some(canonicalize_virtual_rect(
                    Point::new(anchor[0], anchor[1]),
                    cur_v,
                ))
            } else {
                None
            }
        } else {
            None
        };

        let area_spec = ImmediateCanvasSpec::new(
            "PanZoomBoxSelectArea",
            spec.tag,
            Style::new()
                .position_absolute()
                .left(0.0)
                .top(0.0)
                .width(canvas_w)
                .height(canvas_h),
        )
        .origin(CanvasOrigin::NodeTopLeft)
        .interactive(true);
        let area_resp = self.ui_mut().immediate_canvas_with(area_spec, |canvas| {
            if let Some(v_rect) = active_virtual_rect {
                let local_rect = tf.virtual_bounds_to_local(v_rect);
                if local_rect.width > 1.0 || local_rect.height > 1.0 {
                    canvas.fill_styled_rect(
                        Rect::new(
                            local_rect.x,
                            local_rect.y,
                            local_rect.width,
                            local_rect.height,
                        ),
                        spec.fill_color,
                        spec.border_color,
                        1.5,
                        2.0,
                    );
                }
            }
        });
        let clicked_empty = area_resp.clicked() || self.ui_mut().tag_clicked(spec.tag);

        let committed_virtual_rect = if is_released {
            if let Some(anchor) = spec.anchor_virtual.take() {
                let end_screen = self
                    .ui_mut()
                    .cursor_pos()
                    .or_else(|| self.ui_mut().last_pointer_pos());
                let cur_v = end_screen.map_or(Point::new(anchor[0], anchor[1]), |p| {
                    tf.screen_to_virtual(p)
                });
                Some(canonicalize_virtual_rect(
                    Point::new(anchor[0], anchor[1]),
                    cur_v,
                ))
            } else {
                None
            }
        } else {
            if !is_dragging {
                *spec.anchor_virtual = None;
            }
            None
        };

        BoxSelectResponse {
            active_virtual_rect,
            committed_virtual_rect,
            clicked_empty,
        }
    }
}
