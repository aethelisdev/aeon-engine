// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical serialized `LayoutTreeSnapshot`, composite `UiGoldenSnapshot`, FNV-1a digest
//! verification, and structural diff comparator [`compare_golden_snapshots`].

use ae_ecs::World;
use ae_plugin_api::{EntityGuid, UiLayoutDirection, UiRect, UiRenderTransform};
use ae_ui_core::layout_solver::SolvedCanvasLayout;
use ae_ui_core::stats::UiFrameStats;
use ae_ui_reactive::draw_stream::types::{
    canonicalize_f32, canonicalize_rect, canonicalize_render_transform,
};
use ae_ui_reactive::draw_stream::{ResolvedUiDrawItem, ResolvedUiDrawStream};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Current schema version for [`LayoutTreeSnapshot`] and [`UiGoldenSnapshot`] envelopes.
pub const CURRENT_GOLDEN_SNAPSHOT_VERSION: u32 = 1;

const FNV1A_OFFSET_BASIS_64: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_PRIME_64: u64 = 0x0100_0000_01b3;

/// Error returned while encoding, decoding, validating, or comparing UI golden snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiGoldenError {
    /// Serialization or JSON deserialization failed.
    Serde(String),
    /// Snapshot `format_version == 0` is invalid across all schema boundaries.
    InvalidVersionZero,
    /// Snapshot `format_version` exceeds [`CURRENT_GOLDEN_SNAPSHOT_VERSION`].
    UnsupportedFutureVersion {
        /// Version encoded inside the payload.
        found: u32,
        /// Highest version supported by this build.
        max_supported: u32,
    },
    /// Embedded `digest_fnv1a` failed integrity verification against canonical payload bytes.
    DigestMismatch {
        /// Digest recorded inside the snapshot envelope.
        expected: u64,
        /// Digest freshly computed from canonical payload fields.
        actual: u64,
    },
    /// Comparator tolerance `float_epsilon` was non-finite or negative.
    InvalidEpsilon,
}

impl fmt::Display for UiGoldenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Serde(msg) => write!(f, "UI golden snapshot serialization error: {msg}"),
            Self::InvalidVersionZero => {
                write!(f, "UI golden snapshot has invalid format_version 0")
            }
            Self::UnsupportedFutureVersion {
                found,
                max_supported,
            } => write!(
                f,
                "UI golden snapshot format_version {found} exceeds max supported {max_supported}"
            ),
            Self::DigestMismatch { expected, actual } => write!(
                f,
                "UI golden snapshot digest mismatch: expected {expected:#018x}, computed {actual:#018x}"
            ),
            Self::InvalidEpsilon => {
                write!(
                    f,
                    "Golden comparison float_epsilon must be finite and >= 0.0"
                )
            }
        }
    }
}

impl std::error::Error for UiGoldenError {}

/// Canonical serializable mirror of [`SolvedNodeLayout`](ae_ui_core::layout_solver::SolvedNodeLayout).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutTreeNodeSnapshot {
    /// ECS entity raw bits.
    pub entity_bits: u64,
    /// Parent entity raw bits (`None` for the root canvas).
    pub parent_bits: Option<u64>,
    /// Optional persistent [`EntityGuid`] attached to the entity.
    pub guid: Option<EntityGuid>,
    /// Resolved visual bounding box in logical pixels.
    pub rect: UiRect,
    /// Expanded hit-test bounding box in logical pixels.
    pub hit_test_rect: UiRect,
    /// Resolved writing direction (`Ltr` or `Rtl`).
    pub resolved_direction: UiLayoutDirection,
    /// Resolved opacity `[0.0..1.0]`.
    pub resolved_alpha: f32,
    /// `true` if solved by `taffy` container flow, `false` if positioned by `RectTransform`.
    pub participated_in_flow: bool,
    /// Sub-pixel post-layout render transform.
    pub render_transform: UiRenderTransform,
    /// Effective visibility (`visible && ancestor_visible`).
    pub visible: bool,
}

/// Canonical serializable snapshot of an entire solved UI layout tree in pre-order sequence.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LayoutTreeSnapshot {
    /// Layout snapshot schema version (`CURRENT_GOLDEN_SNAPSHOT_VERSION`).
    pub format_version: u32,
    /// Root canvas entity raw bits.
    pub canvas_entity_bits: Option<u64>,
    /// Effective canvas scale factor computed from `UiCanvas::scale_mode`.
    pub canvas_scale_factor: f32,
    /// Solved nodes in deterministic pre-order sequence.
    pub nodes: Vec<LayoutTreeNodeSnapshot>,
}

impl LayoutTreeSnapshot {
    /// Extracts a canonical [`LayoutTreeSnapshot`] from `world` and `layout`.
    ///
    /// Normalizes all floating-point channels via [`canonicalize_f32`] so `-0.0` never causes
    /// spurious golden mismatches.
    #[must_use]
    pub fn from_solved(world: &World, layout: &SolvedCanvasLayout) -> Self {
        let nodes = layout
            .ordered_entities()
            .iter()
            .filter_map(|&entity| {
                let solved = layout.get(entity)?;
                let guid = world.get_copied::<EntityGuid>(entity).ok();
                Some(LayoutTreeNodeSnapshot {
                    entity_bits: entity.to_bits().get(),
                    parent_bits: solved.parent.map(|p| p.to_bits().get()),
                    guid,
                    rect: canonicalize_rect(solved.rect),
                    hit_test_rect: canonicalize_rect(solved.hit_test_rect),
                    resolved_direction: solved.resolved_direction,
                    resolved_alpha: canonicalize_f32(solved.resolved_alpha).clamp(0.0, 1.0),
                    participated_in_flow: solved.participated_in_flow,
                    render_transform: canonicalize_render_transform(solved.render_transform),
                    visible: solved.visible,
                })
            })
            .collect();

        Self {
            format_version: CURRENT_GOLDEN_SNAPSHOT_VERSION,
            canvas_entity_bits: layout.canvas_entity.map(|e| e.to_bits().get()),
            canvas_scale_factor: canonicalize_f32(layout.canvas_scale_factor),
            nodes,
        }
    }
}

/// Complete headless frame verification artifact bundling `LayoutTreeSnapshot`,
/// `ResolvedUiDrawStream`, telemetry `stats`, and a deterministic `digest_fnv1a`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiGoldenSnapshot {
    /// Envelope schema revision (`CURRENT_GOLDEN_SNAPSHOT_VERSION`).
    pub format_version: u32,
    /// Deterministic replay frame number (`0`, `1`, ...).
    pub frame_index: u64,
    /// Solved UI hierarchy and geometry snapshot.
    pub layout_tree: LayoutTreeSnapshot,
    /// Unified Z-ordered draw stream emitted from [`Self::layout_tree`].
    pub draw_stream: ResolvedUiDrawStream,
    /// Frame draw/layout telemetry counters.
    pub stats: UiFrameStats,
    /// Deterministic 64-bit FNV-1a checksum covering frame, layout, draw stream, and stats.
    pub digest_fnv1a: u64,
}

impl UiGoldenSnapshot {
    /// Captures and seals a [`UiGoldenSnapshot`] with a freshly computed FNV-1a integrity digest.
    #[must_use]
    pub fn seal(
        frame_index: u64,
        layout_tree: LayoutTreeSnapshot,
        draw_stream: ResolvedUiDrawStream,
        stats: UiFrameStats,
    ) -> Self {
        let mut snap = Self {
            format_version: CURRENT_GOLDEN_SNAPSHOT_VERSION,
            frame_index,
            layout_tree,
            draw_stream,
            stats,
            digest_fnv1a: 0,
        };
        snap.digest_fnv1a = compute_golden_digest_fnv1a(&snap);
        snap
    }

    /// Serializes this snapshot to canonical indented JSON for version-controlled golden fixtures.
    ///
    /// # Errors
    /// Returns [`UiGoldenError::Serde`] if serialization fails.
    pub fn to_canonical_json(&self) -> Result<String, UiGoldenError> {
        serde_json::to_string_pretty(self).map_err(|e| UiGoldenError::Serde(e.to_string()))
    }

    /// Parses and validates a JSON golden snapshot, verifying both `format_version` bounds and
    /// embedded `digest_fnv1a` integrity.
    ///
    /// # Errors
    /// Returns [`UiGoldenError`] on malformed JSON, unsupported schema versions, or tampered digests.
    pub fn from_json(json: &str) -> Result<Self, UiGoldenError> {
        let parsed: Self =
            serde_json::from_str(json).map_err(|e| UiGoldenError::Serde(e.to_string()))?;
        if parsed.format_version == 0 {
            return Err(UiGoldenError::InvalidVersionZero);
        }
        if parsed.format_version > CURRENT_GOLDEN_SNAPSHOT_VERSION {
            return Err(UiGoldenError::UnsupportedFutureVersion {
                found: parsed.format_version,
                max_supported: CURRENT_GOLDEN_SNAPSHOT_VERSION,
            });
        }
        let expected = parsed.digest_fnv1a;
        let actual = compute_golden_digest_fnv1a(&parsed);
        if expected != actual {
            return Err(UiGoldenError::DigestMismatch { expected, actual });
        }
        Ok(parsed)
    }
}

#[derive(Serialize)]
struct GoldenDigestView<'a> {
    format_version: u32,
    frame_index: u64,
    layout_tree: &'a LayoutTreeSnapshot,
    draw_stream: &'a ResolvedUiDrawStream,
    stats: &'a UiFrameStats,
}

/// Computes a deterministic 64-bit FNV-1a hash across all semantic fields of `snapshot`.
#[must_use]
pub fn compute_golden_digest_fnv1a(snapshot: &UiGoldenSnapshot) -> u64 {
    let view = GoldenDigestView {
        format_version: snapshot.format_version,
        frame_index: snapshot.frame_index,
        layout_tree: &snapshot.layout_tree,
        draw_stream: &snapshot.draw_stream,
        stats: &snapshot.stats,
    };
    let Ok(bytes) = serde_json::to_vec(&view) else {
        return 0;
    };
    let mut hash = FNV1A_OFFSET_BASIS_64;
    for byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV1A_PRIME_64);
    }
    hash
}

/// Category of structural discrepancy uncovered between two [`UiGoldenSnapshot`] values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiGoldenMismatchKind {
    /// Envelope or sub-component `format_version` or `canvas_scale_factor` differed.
    HeaderMismatch,
    /// Snapshot `frame_index` values differed.
    FrameIndexMismatch,
    /// `layout_tree.nodes.len()` differed.
    LayoutNodeCountMismatch,
    /// A specific node in `layout_tree.nodes` differed.
    LayoutNodeMismatch {
        /// Zero-based pre-order index of the mismatching layout node.
        index: usize,
    },
    /// `draw_stream.items.len()` or stream header counts differed.
    DrawItemCountMismatch,
    /// A specific command inside `draw_stream.items` differed.
    DrawItemMismatch {
        /// Zero-based command index inside `draw_stream.items`.
        index: usize,
    },
    /// Frame telemetry `UiFrameStats` differed.
    StatsMismatch,
    /// Exact bit-level FNV-1a digests differed while structural fields otherwise matched within epsilon.
    DigestMismatch,
}

/// Human-readable structural difference entry returned inside [`UiGoldenDiff`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiGoldenMismatch {
    /// Categorized structural difference kind.
    pub kind: UiGoldenMismatchKind,
    /// Descriptive diagnostic message pinpointing differing fields.
    pub detail: String,
}

/// Result returned by [`compare_golden_snapshots`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiGoldenDiff {
    /// `true` when zero structural or numeric discrepancies exceeded tolerance.
    pub is_match: bool,
    /// Ordered list of uncovered mismatches (empty when [`Self::is_match`] is `true`).
    pub mismatches: Vec<UiGoldenMismatch>,
}

/// Structurally compares `expected` and `actual` [`UiGoldenSnapshot`] values within `float_epsilon`.
///
/// Use `float_epsilon == 0.0` to enforce bit-exact deterministic replay parity. Rejects `NaN` or
/// negative tolerances via [`UiGoldenError::InvalidEpsilon`].
///
/// # Errors
/// Returns [`UiGoldenError::InvalidEpsilon`] when `float_epsilon` is non-finite or `< 0.0`.
pub fn compare_golden_snapshots(
    expected: &UiGoldenSnapshot,
    actual: &UiGoldenSnapshot,
    float_epsilon: f32,
) -> Result<UiGoldenDiff, UiGoldenError> {
    if !float_epsilon.is_finite() || float_epsilon < 0.0 {
        return Err(UiGoldenError::InvalidEpsilon);
    }
    let mut mismatches = Vec::new();
    if expected.format_version != actual.format_version
        || expected.layout_tree.format_version != actual.layout_tree.format_version
        || expected.draw_stream.format_version != actual.draw_stream.format_version
        || expected.layout_tree.canvas_entity_bits != actual.layout_tree.canvas_entity_bits
        || expected.draw_stream.sorting_order != actual.draw_stream.sorting_order
        || !approx_eq(
            expected.layout_tree.canvas_scale_factor,
            actual.layout_tree.canvas_scale_factor,
            float_epsilon,
        )
    {
        mismatches.push(UiGoldenMismatch {
            kind: UiGoldenMismatchKind::HeaderMismatch,
            detail: format!(
                "header/canvas mismatch (scale {} vs {})",
                expected.layout_tree.canvas_scale_factor, actual.layout_tree.canvas_scale_factor
            ),
        });
    }
    if expected.frame_index != actual.frame_index {
        mismatches.push(UiGoldenMismatch {
            kind: UiGoldenMismatchKind::FrameIndexMismatch,
            detail: format!(
                "frame_index expected {}, found {}",
                expected.frame_index, actual.frame_index
            ),
        });
    }

    diff_layout_nodes(expected, actual, float_epsilon, &mut mismatches);
    diff_draw_items(expected, actual, float_epsilon, &mut mismatches);

    if expected.stats != actual.stats {
        mismatches.push(UiGoldenMismatch {
            kind: UiGoldenMismatchKind::StatsMismatch,
            detail: format!("stats {:?} vs {:?}", expected.stats, actual.stats),
        });
    }
    if float_epsilon == 0.0 && mismatches.is_empty() && expected.digest_fnv1a != actual.digest_fnv1a
    {
        mismatches.push(UiGoldenMismatch {
            kind: UiGoldenMismatchKind::DigestMismatch,
            detail: format!(
                "digest {:#018x} vs {:#018x}",
                expected.digest_fnv1a, actual.digest_fnv1a
            ),
        });
    }

    Ok(UiGoldenDiff {
        is_match: mismatches.is_empty(),
        mismatches,
    })
}

fn diff_layout_nodes(
    expected: &UiGoldenSnapshot,
    actual: &UiGoldenSnapshot,
    eps: f32,
    out: &mut Vec<UiGoldenMismatch>,
) {
    if expected.layout_tree.nodes.len() != actual.layout_tree.nodes.len() {
        out.push(UiGoldenMismatch {
            kind: UiGoldenMismatchKind::LayoutNodeCountMismatch,
            detail: format!(
                "layout node count expected {}, found {}",
                expected.layout_tree.nodes.len(),
                actual.layout_tree.nodes.len()
            ),
        });
        return;
    }
    for (index, (lhs, rhs)) in expected
        .layout_tree
        .nodes
        .iter()
        .zip(actual.layout_tree.nodes.iter())
        .enumerate()
    {
        if !layout_node_matches(lhs, rhs, eps) {
            out.push(UiGoldenMismatch {
                kind: UiGoldenMismatchKind::LayoutNodeMismatch { index },
                detail: format!(
                    "node {index} (entity {}) differed: rect {:?} vs {:?}",
                    lhs.entity_bits, lhs.rect, rhs.rect
                ),
            });
        }
    }
}

fn diff_draw_items(
    expected: &UiGoldenSnapshot,
    actual: &UiGoldenSnapshot,
    eps: f32,
    out: &mut Vec<UiGoldenMismatch>,
) {
    if expected.draw_stream.items.len() != actual.draw_stream.items.len()
        || expected.draw_stream.quad_count != actual.draw_stream.quad_count
        || expected.draw_stream.triangle_count != actual.draw_stream.triangle_count
        || expected.draw_stream.text_run_count != actual.draw_stream.text_run_count
        || expected.draw_stream.glyph_count != actual.draw_stream.glyph_count
    {
        out.push(UiGoldenMismatch {
            kind: UiGoldenMismatchKind::DrawItemCountMismatch,
            detail: format!(
                "draw stream count expected {} items ({} quads, {} runs), found {} items ({} quads, {} runs)",
                expected.draw_stream.items.len(),
                expected.draw_stream.quad_count,
                expected.draw_stream.text_run_count,
                actual.draw_stream.items.len(),
                actual.draw_stream.quad_count,
                actual.draw_stream.text_run_count,
            ),
        });
        return;
    }
    for (index, (lhs, rhs)) in expected
        .draw_stream
        .items
        .iter()
        .zip(actual.draw_stream.items.iter())
        .enumerate()
    {
        if !draw_item_matches(lhs, rhs, eps) {
            out.push(UiGoldenMismatch {
                kind: UiGoldenMismatchKind::DrawItemMismatch { index },
                detail: format!("draw item {index} differed"),
            });
        }
    }
}

fn layout_node_matches(a: &LayoutTreeNodeSnapshot, b: &LayoutTreeNodeSnapshot, eps: f32) -> bool {
    a.entity_bits == b.entity_bits
        && a.parent_bits == b.parent_bits
        && a.guid == b.guid
        && a.resolved_direction == b.resolved_direction
        && a.participated_in_flow == b.participated_in_flow
        && a.visible == b.visible
        && rect_approx_eq(a.rect, b.rect, eps)
        && rect_approx_eq(a.hit_test_rect, b.hit_test_rect, eps)
        && approx_eq(a.resolved_alpha, b.resolved_alpha, eps)
        && transform_approx_eq(a.render_transform, b.render_transform, eps)
}

fn draw_item_matches(a: &ResolvedUiDrawItem, b: &ResolvedUiDrawItem, eps: f32) -> bool {
    match (a, b) {
        (
            ResolvedUiDrawItem::PushLayer {
                node_bits: na,
                guid: ga,
                alpha: aa,
                isolated: ia,
                bounds: ba,
                transform: ta,
            },
            ResolvedUiDrawItem::PushLayer {
                node_bits: nb,
                guid: gb,
                alpha: ab,
                isolated: ib,
                bounds: bb,
                transform: tb,
            },
        ) => {
            na == nb
                && ga == gb
                && ia == ib
                && approx_eq(*aa, *ab, eps)
                && rect_approx_eq(*ba, *bb, eps)
                && transform_approx_eq(*ta, *tb, eps)
        }
        (ResolvedUiDrawItem::PopLayer, ResolvedUiDrawItem::PopLayer)
        | (ResolvedUiDrawItem::PopClip, ResolvedUiDrawItem::PopClip) => true,
        (
            ResolvedUiDrawItem::PushClip {
                node_bits: na,
                clip: ca,
            },
            ResolvedUiDrawItem::PushClip {
                node_bits: nb,
                clip: cb,
            },
        ) => {
            na == nb
                && rect_approx_eq(ca.rect, cb.rect, eps)
                && approx_eq(ca.corner_radius, cb.corner_radius, eps)
        }
        (
            ResolvedUiDrawItem::Quad {
                node_bits: na,
                guid: ga,
                z_index: za,
                quad: qa,
            },
            ResolvedUiDrawItem::Quad {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                quad: qb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && rect_approx_eq(qa.rect, qb.rect, eps)
                && rect_approx_eq(qa.uv, qb.uv, eps)
                && rgba_approx_eq(qa.color, qb.color, eps)
                && rgba_approx_eq(qa.border_color, qb.border_color, eps)
                && approx_eq(qa.border_width, qb.border_width, eps)
                && approx_eq(qa.corner_radius, qb.corner_radius, eps)
                && qa.texture_id == qb.texture_id
        }
        (
            ResolvedUiDrawItem::Triangle {
                node_bits: na,
                guid: ga,
                z_index: za,
                triangle: ta,
            },
            ResolvedUiDrawItem::Triangle {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                triangle: tb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && ta.texture_id == tb.texture_id
                && rgba_approx_eq(ta.color, tb.color, eps)
                && vec2_slice_approx_eq(&ta.positions, &tb.positions, eps)
                && vec2_slice_approx_eq(&ta.uvs, &tb.uvs, eps)
        }
        (
            ResolvedUiDrawItem::TextRun {
                node_bits: na,
                guid: ga,
                z_index: za,
                run: ra,
            },
            ResolvedUiDrawItem::TextRun {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                run: rb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && ra.text == rb.text
                && ra.font_id == rb.font_id
                && ra.line_count == rb.line_count
                && ra.alignment == rb.alignment
                && ra.direction == rb.direction
                && ra.truncated_with_ellipsis == rb.truncated_with_ellipsis
                && rect_approx_eq(ra.bounds, rb.bounds, eps)
                && approx_eq(ra.font_size, rb.font_size, eps)
                && approx_eq(ra.measured_size[0], rb.measured_size[0], eps)
                && approx_eq(ra.measured_size[1], rb.measured_size[1], eps)
                && rgba_approx_eq(ra.color, rb.color, eps)
                && opt_rgba_approx_eq(ra.shadow_color, rb.shadow_color, eps)
                && rgba_approx_eq(ra.effects.outline_color, rb.effects.outline_color, eps)
                && approx_eq(ra.effects.outline_width, rb.effects.outline_width, eps)
                && approx_eq(
                    ra.effects.shadow_offset[0],
                    rb.effects.shadow_offset[0],
                    eps,
                )
                && approx_eq(
                    ra.effects.shadow_offset[1],
                    rb.effects.shadow_offset[1],
                    eps,
                )
                && approx_eq(ra.effects.shadow_softness, rb.effects.shadow_softness, eps)
                && rgba_approx_eq(ra.effects.underlay_color, rb.effects.underlay_color, eps)
                && approx_eq(
                    ra.effects.underlay_offset[0],
                    rb.effects.underlay_offset[0],
                    eps,
                )
                && approx_eq(
                    ra.effects.underlay_offset[1],
                    rb.effects.underlay_offset[1],
                    eps,
                )
                && approx_eq(ra.effects.underlay_dilate, rb.effects.underlay_dilate, eps)
                && approx_eq(
                    ra.effects.underlay_softness,
                    rb.effects.underlay_softness,
                    eps,
                )
                && vec2_slice_approx_eq(&ra.glyph_offsets, &rb.glyph_offsets, eps)
                && f32_slice_approx_eq(&ra.glyph_alphas, &rb.glyph_alphas, eps)
                && ra.inline_icons.len() == rb.inline_icons.len()
                && ra
                    .inline_icons
                    .iter()
                    .zip(rb.inline_icons.iter())
                    .all(|(ia, ib)| {
                        ia.glyph_index == ib.glyph_index
                            && ia.texture_id == ib.texture_id
                            && approx_eq(ia.size_px, ib.size_px, eps)
                            && rgba_approx_eq(ia.tint, ib.tint, eps)
                    })
        }
        (
            ResolvedUiDrawItem::BackdropFilter {
                node_bits: na,
                rect: ra,
                corner_radius: ca,
                blur_radius: ba,
            },
            ResolvedUiDrawItem::BackdropFilter {
                node_bits: nb,
                rect: rb,
                corner_radius: cb,
                blur_radius: bb,
            },
        ) => {
            na == nb
                && rect_approx_eq(*ra, *rb, eps)
                && approx_eq(*ca, *cb, eps)
                && approx_eq(*ba, *bb, eps)
        }
        _ => false,
    }
}

#[inline]
fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= eps
}

#[inline]
fn rect_approx_eq(a: UiRect, b: UiRect, eps: f32) -> bool {
    approx_eq(a.min_x, b.min_x, eps)
        && approx_eq(a.min_y, b.min_y, eps)
        && approx_eq(a.max_x, b.max_x, eps)
        && approx_eq(a.max_y, b.max_y, eps)
}

#[inline]
fn rgba_approx_eq(a: [f32; 4], b: [f32; 4], eps: f32) -> bool {
    approx_eq(a[0], b[0], eps)
        && approx_eq(a[1], b[1], eps)
        && approx_eq(a[2], b[2], eps)
        && approx_eq(a[3], b[3], eps)
}

#[inline]
fn opt_rgba_approx_eq(a: Option<[f32; 4]>, b: Option<[f32; 4]>, eps: f32) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => rgba_approx_eq(x, y, eps),
        _ => false,
    }
}

#[inline]
fn transform_approx_eq(a: UiRenderTransform, b: UiRenderTransform, eps: f32) -> bool {
    approx_eq(a.translation[0], b.translation[0], eps)
        && approx_eq(a.translation[1], b.translation[1], eps)
        && approx_eq(a.scale[0], b.scale[0], eps)
        && approx_eq(a.scale[1], b.scale[1], eps)
        && approx_eq(a.rotation_deg, b.rotation_deg, eps)
        && approx_eq(a.shear[0], b.shear[0], eps)
        && approx_eq(a.shear[1], b.shear[1], eps)
        && approx_eq(a.pivot[0], b.pivot[0], eps)
        && approx_eq(a.pivot[1], b.pivot[1], eps)
}

fn vec2_slice_approx_eq(a: &[[f32; 2]], b: &[[f32; 2]], eps: f32) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| approx_eq(x[0], y[0], eps) && approx_eq(x[1], y[1], eps))
}

fn f32_slice_approx_eq(a: &[f32], b: &[f32], eps: f32) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| approx_eq(*x, *y, eps))
}
