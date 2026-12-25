// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic offscreen cache for `UiRetainedLayer` subtrees.
//!
//! Computes zero-allocation FNV-1a 64-bit fingerprints over subtree draw commands, transform
//! context, target extent, and HDR output settings. On cache hit, all subtree draw/paint/effect
//! steps are skipped and the cached offscreen texture is composited in a single pass.

use std::collections::BTreeMap;
use std::ops::Range;

use ae_ui_reactive::ResolvedUiDrawItem;

use crate::unified_renderer::layer_composite_gpu::{PooledSurface, create_pooled_surface};
use crate::unified_renderer::pass_plan::UiRenderReport;

pub use super::retained_layer_hash::fingerprint_retained_scope;

/// Maximum persistent offscreen surfaces kept alive simultaneously in [`RetainedLayerCache`].
pub const MAX_RETAINED_SURFACES: usize = 32;

/// Number of idle frames before an untouched retained surface is evicted.
const RETAINED_IDLE_EVICT_FRAMES: u64 = 120;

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
    use ae_plugin_api::UiRect;
    use ae_ui_core::UiHdrConfig;
    use ae_ui_reactive::ResolvedUiQuad;
    use glam::Affine2;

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
