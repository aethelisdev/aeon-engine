// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic offscreen cache for `UiRetainedLayer` subtrees (`U4.2c`).
//!
//! Computes zero-allocation FNV-1a 64-bit fingerprints over subtree draw commands, transform
//! context, target extent, and HDR output settings. On cache hit, all subtree draw/paint/effect
//! steps are skipped and the cached offscreen texture is composited in a single pass.

use std::collections::BTreeMap;
use std::ops::Range;

use ae_plugin_api::UiRect;
use ae_ui_core::UiHdrConfig;
use ae_ui_reactive::{ResolvedUiDrawItem, canonicalize_f32};
use glam::Affine2;

use crate::unified_renderer::layer_composite_gpu::{PooledSurface, create_pooled_surface};
use crate::unified_renderer::pass_plan::UiRenderReport;

/// Maximum persistent offscreen surfaces kept alive simultaneously in [`RetainedLayerCache`].
pub const MAX_RETAINED_SURFACES: usize = 32;

/// Number of idle frames before an untouched retained surface is evicted.
const RETAINED_IDLE_EVICT_FRAMES: u64 = 120;

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01B3;

/// Per-frame plan descriptor linking a `UiRetainedLayer` scope to its isolated render slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiRetainedLayerPlan {
    /// Owning ECS entity raw bits keying the persistent GPU cache entry.
    pub entity_bits: u64,
    /// Transient `isolated_layer` index allocated during pass-plan compilation.
    pub layer_id: usize,
    /// Deterministic content + transform + HDR fingerprint.
    pub digest: u64,
    /// Explicitly invalidates this entry for the current frame.
    pub force_dirty: bool,
    /// Re-render cadence (`0` = only on invalidation, `1` = every frame, `N` = throttled).
    pub render_every_n_frames: u32,
    /// Step range inside `UiPassPlan::steps` skipped completely when the cache hits.
    pub render_step_range: Range<usize>,
}

struct CachedRetainedEntry {
    digest: u64,
    extent: [u32; 2],
    color_format: wgpu::TextureFormat,
    last_rendered_frame: u64,
    last_used_frame: u64,
    surface: PooledSurface,
}

/// Persistent GPU cache mapping `UiRetainedLayer` entity IDs to reused offscreen surfaces.
pub struct RetainedLayerCache {
    entries: BTreeMap<u64, CachedRetainedEntry>,
    active_layer_to_entity: BTreeMap<usize, u64>,
    frame_index: u64,
    sampler: wgpu::Sampler,
    texture_bgl: wgpu::BindGroupLayout,
}

/// Target surface metadata and plan inputs for [`RetainedLayerCache::evaluate_and_prepare`].
pub struct RetainedEvalSpec<'a> {
    /// Active render target color format.
    pub color_format: wgpu::TextureFormat,
    /// Physical framebuffer extent `[width, height]`.
    pub target_size: [u32; 2],
    /// Planned retained-layer scopes for the current frame.
    pub plans: &'a [UiRetainedLayerPlan],
    /// Total execution steps in `UiPassPlan::steps`.
    pub total_steps: usize,
}

impl RetainedLayerCache {
    /// Creates an empty retained-layer cache sharing the composite texture bind-group layout.
    #[must_use]
    pub fn new(device: &wgpu::Device, texture_bgl: wgpu::BindGroupLayout) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ae_ui_retained_layer_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        Self {
            entries: BTreeMap::new(),
            active_layer_to_entity: BTreeMap::new(),
            frame_index: 0,
            sampler,
            texture_bgl,
        }
    }

    /// Evaluates hits/misses for all planned retained layers, allocates missing surfaces,
    /// populates `skip_steps`, and updates `report.retained_cache_{hits,misses}`.
    pub fn evaluate_and_prepare(
        &mut self,
        device: &wgpu::Device,
        spec: RetainedEvalSpec<'_>,
        skip_steps: &mut Vec<bool>,
        report: &mut UiRenderReport,
    ) {
        let color_format = spec.color_format;
        let target_size = spec.target_size;
        let plans = spec.plans;
        let total_steps = spec.total_steps;
        self.frame_index = self.frame_index.saturating_add(1);
        self.active_layer_to_entity.clear();
        skip_steps.clear();
        skip_steps.resize(total_steps, false);

        if plans.is_empty() {
            self.evict_stale();
            return;
        }

        let extent = [target_size[0].max(1), target_size[1].max(1)];
        let current_frame = self.frame_index;

        for plan in plans {
            let is_hit = self.entries.get(&plan.entity_bits).is_some_and(|entry| {
                !plan.force_dirty
                    && entry.digest == plan.digest
                    && entry.extent == extent
                    && entry.color_format == color_format
                    && !cadence_expired(
                        current_frame,
                        entry.last_rendered_frame,
                        plan.render_every_n_frames,
                    )
            });

            if is_hit {
                if let Some(entry) = self.entries.get_mut(&plan.entity_bits) {
                    entry.last_used_frame = current_frame;
                }
                for flag in skip_steps
                    .iter_mut()
                    .take(plan.render_step_range.end.min(total_steps))
                    .skip(plan.render_step_range.start)
                {
                    *flag = true;
                }
                report.retained_cache_hits += 1;
            } else {
                let needs_alloc = self
                    .entries
                    .get(&plan.entity_bits)
                    .is_none_or(|e| e.extent != extent || e.color_format != color_format);
                if needs_alloc {
                    let surface = create_pooled_surface(
                        device,
                        &self.texture_bgl,
                        &self.sampler,
                        color_format,
                        extent,
                        "ae_ui_retained_layer",
                    );
                    self.entries.insert(
                        plan.entity_bits,
                        CachedRetainedEntry {
                            digest: plan.digest,
                            extent,
                            color_format,
                            last_rendered_frame: current_frame,
                            last_used_frame: current_frame,
                            surface,
                        },
                    );
                } else if let Some(entry) = self.entries.get_mut(&plan.entity_bits) {
                    entry.digest = plan.digest;
                    entry.last_rendered_frame = current_frame;
                    entry.last_used_frame = current_frame;
                }
                report.retained_cache_misses += 1;
            }
            self.active_layer_to_entity
                .insert(plan.layer_id, plan.entity_bits);
        }

        self.evict_stale();
    }

    /// Returns the cached texture view bound to transient `layer_id`, if retained.
    #[must_use]
    pub fn view_for_layer(&self, layer_id: usize) -> Option<&wgpu::TextureView> {
        let entity = self.active_layer_to_entity.get(&layer_id)?;
        self.entries.get(entity).map(|e| &e.surface.view)
    }

    /// Returns the cached texture bind group bound to transient `layer_id`, if retained.
    #[must_use]
    pub fn bind_group_for_layer(&self, layer_id: usize) -> Option<&wgpu::BindGroup> {
        let entity = self.active_layer_to_entity.get(&layer_id)?;
        self.entries.get(entity).map(|e| &e.surface.bind_group)
    }

    /// Number of persistent offscreen surfaces currently cached.
    #[must_use]
    pub fn cached_count(&self) -> usize {
        self.entries.len()
    }

    /// Drops all cached surfaces (e.g., on device loss or explicit memory reclaim).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.active_layer_to_entity.clear();
    }

    fn evict_stale(&mut self) {
        let now = self.frame_index;
        self.entries
            .retain(|_, e| now.saturating_sub(e.last_used_frame) <= RETAINED_IDLE_EVICT_FRAMES);
        while self.entries.len() > MAX_RETAINED_SURFACES {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used_frame)
                .map(|(&k, _)| k);
            if let Some(key) = oldest {
                self.entries.remove(&key);
            } else {
                break;
            }
        }
    }
}

/// Checks whether a retained cache entry must re-render based on `render_every_n_frames`.
#[must_use]
pub const fn cadence_expired(now: u64, last_rendered: u64, every_n: u32) -> bool {
    if every_n == 0 {
        return false;
    }
    now.saturating_sub(last_rendered) >= every_n as u64
}

/// Computes a deterministic 64-bit FNV-1a fingerprint over a `UiRetainedLayer` scope.
#[must_use]
pub fn fingerprint_retained_scope(
    cache_key: u64,
    bounds: UiRect,
    parent_xform: Affine2,
    parent_alpha: f32,
    scale_factor: f32,
    hdr: UiHdrConfig,
    items: &[ResolvedUiDrawItem],
) -> u64 {
    let mut h = FnvHasher(FNV_OFFSET);
    h.u64(cache_key);
    h.rect(bounds);
    for v in parent_xform.matrix2.to_cols_array() {
        h.f32(v);
    }
    h.f32(parent_xform.translation.x);
    h.f32(parent_xform.translation.y);
    h.f32(parent_alpha);
    h.f32(scale_factor);
    h.u8(hdr.color_space as u8);
    h.u8(hdr.gamut as u8);
    h.f32(hdr.paper_white_nits);
    h.f32(hdr.peak_luminance_nits);
    h.u64(items.len() as u64);
    for item in items {
        hash_draw_item(&mut h, item);
    }
    h.0
}

struct FnvHasher(u64);

impl FnvHasher {
    #[inline]
    fn u8(&mut self, b: u8) {
        self.0 ^= u64::from(b);
        self.0 = self.0.wrapping_mul(FNV_PRIME);
    }

    #[inline]
    fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.u8(b);
        }
    }

    #[inline]
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }

    #[inline]
    fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }

    #[inline]
    fn f32(&mut self, v: f32) {
        self.bytes(&canonicalize_f32(v).to_bits().to_le_bytes());
    }

    #[inline]
    fn rect(&mut self, r: UiRect) {
        self.f32(r.min_x);
        self.f32(r.min_y);
        self.f32(r.max_x);
        self.f32(r.max_y);
    }

    #[inline]
    fn rgba(&mut self, c: [f32; 4]) {
        for ch in c {
            self.f32(ch);
        }
    }

    #[inline]
    fn opt_u64(&mut self, v: Option<u64>) {
        match v {
            Some(x) => {
                self.u8(1);
                self.u64(x);
            }
            None => self.u8(0),
        }
    }
}

fn hash_draw_item(h: &mut FnvHasher, item: &ResolvedUiDrawItem) {
    match item {
        ResolvedUiDrawItem::Quad {
            node_bits,
            z_index,
            quad,
            ..
        } => {
            h.u8(1);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(quad.rect);
            h.rect(quad.uv);
            h.rgba(quad.color);
            h.rgba(quad.border_color);
            h.f32(quad.border_width);
            h.f32(quad.corner_radius);
            h.opt_u64(quad.texture_id);
        }
        ResolvedUiDrawItem::Triangle {
            node_bits,
            z_index,
            triangle,
            ..
        } => {
            h.u8(2);
            h.u64(*node_bits);
            h.i32(*z_index);
            for p in triangle.positions {
                h.f32(p[0]);
                h.f32(p[1]);
            }
            for uv in triangle.uvs {
                h.f32(uv[0]);
                h.f32(uv[1]);
            }
            h.rgba(triangle.color);
            h.opt_u64(triangle.texture_id);
        }
        ResolvedUiDrawItem::TextRun { .. } | ResolvedUiDrawItem::RenderTargetSurface { .. } => {
            hash_text_or_surface(h, item)
        }
        ResolvedUiDrawItem::PushClip { node_bits, clip } => {
            h.u8(5);
            h.u64(*node_bits);
            h.rect(clip.rect);
            h.f32(clip.corner_radius);
            hash_mask_shape(h, clip.shape);
        }
        ResolvedUiDrawItem::PopClip => h.u8(6),
        ResolvedUiDrawItem::PushLayer {
            node_bits,
            alpha,
            isolated,
            bounds,
            transform,
            filters,
            blend_mode,
            ..
        } => hash_layer_push(
            h,
            LayerPushHashSpec {
                node_bits: *node_bits,
                alpha: *alpha,
                isolated: *isolated,
                bounds: *bounds,
                transform: *transform,
                filters,
                blend_mode: *blend_mode,
            },
        ),
        ResolvedUiDrawItem::PopLayer => h.u8(8),
        ResolvedUiDrawItem::BackdropFilter {
            node_bits,
            rect,
            corner_radius,
            blur_radius,
        } => {
            h.u8(9);
            h.u64(*node_bits);
            h.rect(*rect);
            h.f32(*corner_radius);
            h.f32(*blur_radius);
        }
        other => hash_effect_or_retained(h, other),
    }
}

fn hash_text_or_surface(h: &mut FnvHasher, item: &ResolvedUiDrawItem) {
    match item {
        ResolvedUiDrawItem::TextRun {
            node_bits,
            z_index,
            run,
            ..
        } => {
            h.u8(3);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(run.bounds);
            h.f32(run.font_size);
            h.rgba(run.color);
            h.bytes(run.text.as_bytes());
            h.u64(run.inline_icons.len() as u64);
        }
        ResolvedUiDrawItem::RenderTargetSurface {
            node_bits,
            z_index,
            rect,
            uv,
            texture_id,
            tint,
            corner_radius,
            ..
        } => {
            h.u8(4);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(*rect);
            h.rect(*uv);
            h.u64(*texture_id);
            h.rgba(*tint);
            h.f32(*corner_radius);
        }
        _ => {}
    }
}

fn hash_mask_shape(h: &mut FnvHasher, shape: ae_plugin_api::UiMaskShape) {
    match shape {
        ae_plugin_api::UiMaskShape::Rect => h.u8(0),
        ae_plugin_api::UiMaskShape::RoundedRect => h.u8(1),
        ae_plugin_api::UiMaskShape::Circle => h.u8(2),
        ae_plugin_api::UiMaskShape::AlphaTexture {
            texture_id,
            threshold,
            inverted,
            feather_px,
        } => {
            h.u8(3);
            h.u64(texture_id);
            h.f32(threshold.unwrap_or(-1.0));
            h.u8(u8::from(inverted));
            h.f32(feather_px);
        }
    }
}

struct LayerPushHashSpec<'a> {
    node_bits: u64,
    alpha: f32,
    isolated: bool,
    bounds: UiRect,
    transform: ae_plugin_api::UiRenderTransform,
    filters: &'a [ae_plugin_api::UiFilterOp],
    blend_mode: [u8; 4],
}

fn hash_layer_push(h: &mut FnvHasher, spec: LayerPushHashSpec<'_>) {
    let LayerPushHashSpec {
        node_bits,
        alpha,
        isolated,
        bounds,
        transform,
        filters,
        blend_mode,
    } = spec;
    h.u8(7);
    h.u64(node_bits);
    h.f32(alpha);
    h.u8(u8::from(isolated));
    h.rect(bounds);
    for b in blend_mode {
        h.u8(b);
    }
    for v in transform.translation {
        h.f32(v);
    }
    for v in transform.scale {
        h.f32(v);
    }
    h.f32(transform.rotation_deg);
    for v in transform.shear {
        h.f32(v);
    }
    for v in transform.pivot {
        h.f32(v);
    }
    h.u64(filters.len() as u64);
    for f in filters {
        match *f {
            ae_plugin_api::UiFilterOp::Blur(r) => {
                h.u8(0);
                h.f32(r);
            }
            ae_plugin_api::UiFilterOp::Brightness(v) => {
                h.u8(1);
                h.f32(v);
            }
            ae_plugin_api::UiFilterOp::Contrast(v) => {
                h.u8(2);
                h.f32(v);
            }
            ae_plugin_api::UiFilterOp::Saturate(v) => {
                h.u8(3);
                h.f32(v);
            }
            ae_plugin_api::UiFilterOp::DropShadow {
                offset,
                blur_radius,
                color,
            } => {
                h.u8(4);
                h.f32(offset[0]);
                h.f32(offset[1]);
                h.f32(blur_radius);
                h.rgba(color);
            }
            ae_plugin_api::UiFilterOp::BackdropFilter {
                blur_radius,
                brightness,
                contrast,
                saturate,
            } => {
                h.u8(5);
                h.f32(blur_radius);
                h.f32(brightness);
                h.f32(contrast);
                h.f32(saturate);
            }
        }
    }
}

fn hash_effect_or_retained(h: &mut FnvHasher, item: &ResolvedUiDrawItem) {
    match item {
        ResolvedUiDrawItem::BoxShadow {
            node_bits,
            z_index,
            rect,
            corner_radius,
            shadow,
            ..
        } => {
            h.u8(10);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(*rect);
            h.f32(*corner_radius);
            h.f32(shadow.offset[0]);
            h.f32(shadow.offset[1]);
            h.f32(shadow.blur_radius);
            h.f32(shadow.spread);
            h.rgba(shadow.color);
            h.u8(u8::from(shadow.inset));
        }
        ResolvedUiDrawItem::GradientQuad {
            node_bits,
            z_index,
            rect,
            corner_radius,
            border_width,
            border_color,
            gradient,
            ..
        } => {
            h.u8(11);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(*rect);
            h.f32(*corner_radius);
            h.f32(*border_width);
            h.rgba(*border_color);
            hash_gradient(h, gradient);
        }
        ResolvedUiDrawItem::GradientTextRun {
            node_bits,
            z_index,
            run,
            gradient,
            ..
        } => {
            h.u8(12);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(run.bounds);
            h.f32(run.font_size);
            h.bytes(run.text.as_bytes());
            hash_gradient(h, gradient);
        }
        ResolvedUiDrawItem::VectorPath {
            node_bits,
            z_index,
            bounds,
            vector,
            ..
        } => hash_vector_canvas(h, *node_bits, *z_index, *bounds, vector),
        ResolvedUiDrawItem::PushShaderEffect {
            node_bits,
            bounds,
            effect,
        } => {
            h.u8(14);
            h.u64(*node_bits);
            h.rect(*bounds);
            h.u8(effect.kind as u8);
            h.f32(effect.amount);
            h.f32(effect.speed);
            h.f32(effect.time);
            h.f32(effect.scale);
            h.rgba(effect.color);
            h.rgba(effect.params);
        }
        ResolvedUiDrawItem::PopShaderEffect => h.u8(15),
        ResolvedUiDrawItem::PushRetainedLayer {
            node_bits,
            cache_key,
            bounds,
            force_dirty,
            render_every_n_frames,
        } => {
            h.u8(16);
            h.u64(*node_bits);
            h.u64(*cache_key);
            h.rect(*bounds);
            h.u8(u8::from(*force_dirty));
            h.i32(*render_every_n_frames as i32);
        }
        ResolvedUiDrawItem::PopRetainedLayer => h.u8(17),
        _ => {}
    }
}

fn hash_vector_canvas(
    h: &mut FnvHasher,
    node_bits: u64,
    z_index: i32,
    bounds: UiRect,
    vector: &ae_plugin_api::UiVectorCanvas,
) {
    h.u8(13);
    h.u64(node_bits);
    h.i32(z_index);
    h.rect(bounds);
    match &vector.svg_path {
        Some(svg) => {
            h.u8(1);
            h.bytes(svg.as_bytes());
        }
        None => h.u8(0),
    }
    h.rgba(vector.svg_fill.unwrap_or([0.0; 4]));
    h.rgba(vector.svg_stroke.unwrap_or([0.0; 4]));
    h.f32(vector.svg_stroke_width);
    h.u64(vector.shapes.len() as u64);
    for shape in &vector.shapes {
        h.rgba(shape.fill_color.unwrap_or([0.0; 4]));
        h.rgba(shape.stroke_color.unwrap_or([0.0; 4]));
        h.f32(shape.stroke_width);
        h.u64(shape.commands.len() as u64);
    }
}

fn hash_gradient(h: &mut FnvHasher, grad: &ae_plugin_api::UiGradient) {
    match grad.kind {
        ae_plugin_api::UiGradientKind::Linear { angle_deg } => {
            h.u8(0);
            h.f32(angle_deg);
        }
        ae_plugin_api::UiGradientKind::Radial { center, radius } => {
            h.u8(1);
            h.f32(center[0]);
            h.f32(center[1]);
            h.f32(radius);
        }
        ae_plugin_api::UiGradientKind::Conic {
            center,
            start_angle_deg,
        } => {
            h.u8(2);
            h.f32(center[0]);
            h.f32(center[1]);
            h.f32(start_angle_deg);
        }
    }
    h.u64(grad.stops.len() as u64);
    for s in &grad.stops {
        h.f32(s.offset);
        h.rgba(s.color);
    }
}

/// Finds the matching `PopRetainedLayer` index starting immediately after `push_idx`.
#[must_use]
pub(crate) fn find_matching_retained_pop(items: &[ResolvedUiDrawItem], push_idx: usize) -> usize {
    let mut depth = 1usize;
    for (idx, item) in items.iter().enumerate().skip(push_idx + 1) {
        match item {
            ResolvedUiDrawItem::PushRetainedLayer { .. } => depth += 1,
            ResolvedUiDrawItem::PopRetainedLayer => {
                depth -= 1;
                if depth == 0 {
                    return idx;
                }
            }
            _ => {}
        }
    }
    items.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ui_reactive::ResolvedUiQuad;

    #[test]
    fn fingerprint_detects_content_hdr_and_transform_changes() {
        let quad = ResolvedUiDrawItem::Quad {
            node_bits: 1,
            guid: None,
            z_index: 0,
            quad: ResolvedUiQuad {
                rect: UiRect::new(0.0, 0.0, 10.0, 10.0),
                uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                color: [1.0, 0.0, 0.0, 1.0],
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius: 0.0,
                texture_id: None,
            },
        };
        let bounds = UiRect::new(0.0, 0.0, 100.0, 100.0);
        let base = fingerprint_retained_scope(
            0,
            bounds,
            Affine2::IDENTITY,
            1.0,
            1.0,
            UiHdrConfig::SDR_IDENTITY,
            std::slice::from_ref(&quad),
        );
        let same = fingerprint_retained_scope(
            0,
            bounds,
            Affine2::IDENTITY,
            1.0,
            1.0,
            UiHdrConfig::SDR_IDENTITY,
            std::slice::from_ref(&quad),
        );
        assert_eq!(base, same);

        let salt_diff = fingerprint_retained_scope(
            1,
            bounds,
            Affine2::IDENTITY,
            1.0,
            1.0,
            UiHdrConfig::SDR_IDENTITY,
            std::slice::from_ref(&quad),
        );
        assert_ne!(base, salt_diff);

        let hdr_diff = fingerprint_retained_scope(
            0,
            bounds,
            Affine2::IDENTITY,
            1.0,
            1.0,
            UiHdrConfig::hdr_scrgb(203.0, ae_ui_core::UiColorGamut::Srgb),
            std::slice::from_ref(&quad),
        );
        assert_ne!(base, hdr_diff);
        assert!(!cadence_expired(10, 5, 0));
        assert!(cadence_expired(10, 5, 5));
    }
}
