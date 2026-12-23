// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! External render-target surfaces (`3D` preview / video SRP isolator), retained layer caching,
//! and headless UI particle emitter component schemas (`U4.2c`).

use serde::{Deserialize, Serialize};

use super::element::{UiRect, sanitize_finite};

/// Opaque type-safe handle identifying an externally owned GPU texture (`3D` preview render
/// target, decoded video frame, or offscreen camera view) bound inside UI rendering without
/// coupling `ae_ui` to `ae_renderer` or codec libraries.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct ExternalTextureId(pub u64);

/// Aspect-ratio fitting strategy applied when mapping a [`UiRenderTargetSurface`] into element bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiSurfaceFitMode {
    /// Stretches UV coordinates unconditionally to fill the target rectangle.
    Stretch,
    /// Letterboxes/pillarboxes inside bounds while preserving full source aspect ratio.
    #[default]
    Contain,
    /// Scales uniformly to fill bounds and crops excess edges via normalized UV adjustments.
    Cover,
}

/// ECS component displaying an externally rendered texture (`3D` viewport preview, video frame)
/// inside a UI element without embedding 3D cameras or video decoders in `ae_ui`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiRenderTargetSurface {
    /// External handle registered with the renderer's texture registry.
    pub texture_id: ExternalTextureId,
    /// Pixel extent `[width, height]` of the source texture used for aspect-preserving fitting.
    pub source_extent: [u32; 2],
    /// Normalized sub-rectangle `[min_x, min_y, max_x, max_y]` sampled from the source texture.
    pub uv_rect: UiRect,
    /// Linear RGBA modulation tint applied over the sampled texture.
    pub tint: [f32; 4],
    /// Optional SDF corner radius in logical pixels (`0.0` = sharp rectangle).
    pub corner_radius: f32,
    /// Swaps vertical UV sampling coordinates (`min_y` <-> `max_y`) for bottom-up sources.
    pub flip_y: bool,
    /// Aspect-ratio fitting strategy inside the element layout rectangle.
    pub fit_mode: UiSurfaceFitMode,
}

impl Default for UiRenderTargetSurface {
    fn default() -> Self {
        Self {
            texture_id: ExternalTextureId(0),
            source_extent: [1, 1],
            uv_rect: UiRect::new(0.0, 0.0, 1.0, 1.0),
            tint: [1.0, 1.0, 1.0, 1.0],
            corner_radius: 0.0,
            flip_y: false,
            fit_mode: UiSurfaceFitMode::Contain,
        }
    }
}

impl UiRenderTargetSurface {
    /// Returns a sanitized copy with finite clamped UV/color/radius fields and positive extent.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let min_x = sanitize_finite(self.uv_rect.min_x, 0.0).clamp(0.0, 1.0);
        let min_y = sanitize_finite(self.uv_rect.min_y, 0.0).clamp(0.0, 1.0);
        let max_x = sanitize_finite(self.uv_rect.max_x, 1.0).clamp(min_x, 1.0);
        let max_y = sanitize_finite(self.uv_rect.max_y, 1.0).clamp(min_y, 1.0);
        Self {
            texture_id: self.texture_id,
            source_extent: [self.source_extent[0].max(1), self.source_extent[1].max(1)],
            uv_rect: UiRect::new(min_x, min_y, max_x, max_y),
            tint: [
                sanitize_finite(self.tint[0], 1.0).max(0.0),
                sanitize_finite(self.tint[1], 1.0).max(0.0),
                sanitize_finite(self.tint[2], 1.0).max(0.0),
                sanitize_finite(self.tint[3], 1.0).clamp(0.0, 1.0),
            ],
            corner_radius: sanitize_finite(self.corner_radius, 0.0).max(0.0),
            flip_y: self.flip_y,
            fit_mode: self.fit_mode,
        }
    }
}

/// ECS component caching a UI subtree in an offscreen GPU texture and reusing it across frames
/// whenever its deterministic draw fingerprint, target format, and pixel bounds remain unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiRetainedLayer {
    /// Enables offscreen retained caching when `true`; bypasses caching when `false`.
    pub enabled: bool,
    /// Optional domain salt folded into cache fingerprinting (increment to force invalidation).
    pub cache_key: u64,
    /// Explicitly marks the cached surface stale for the next submission.
    pub dirty: bool,
    /// Re-render cadence in frames (`0` = only when invalidated, `1` = every frame, `N` = throttled).
    pub render_every_n_frames: u32,
}

impl Default for UiRetainedLayer {
    fn default() -> Self {
        Self {
            enabled: true,
            cache_key: 0,
            dirty: false,
            render_every_n_frames: 0,
        }
    }
}

/// Headless descriptor for a deterministic 2D UI particle emitter whose simulation output is
/// emitted as standard unified UI quads and bounded by `UiQualityProfile::ui_particles_max_count`.
///
/// Note: Aeon Engine does not yet provide a standalone 3D/2D particle crate; this descriptor
/// establishes the canonical data contract so a future engine particle subsystem can share it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiParticleEmitter {
    /// Toggles emission of new particles (existing alive particles continue aging out).
    pub enabled: bool,
    /// Optional sprite texture handle (`None` emits solid tinted square/soft quads).
    pub texture_id: Option<ExternalTextureId>,
    /// Particles spawned per second.
    pub emission_rate: f32,
    /// Hard per-emitter live particle cap before global quality-tier budget clamping.
    pub max_particles: u32,
    /// Inclusive `[min, max]` lifetime range in seconds.
    pub lifetime_range: [f32; 2],
    /// Inclusive `[min, max]` initial speed range in logical pixels per second.
    pub initial_speed_range: [f32; 2],
    /// Mean emission angle in degrees (`-90.0` = upward in top-down UI coordinates).
    pub direction_deg: f32,
    /// Full cone spread angle in degrees around `direction_deg`.
    pub spread_angle_deg: f32,
    /// Constant acceleration `[ax, ay]` in logical pixels per second squared.
    pub gravity: [f32; 2],
    /// Inclusive `[start_size, end_size]` square extent interpolated over particle life.
    pub size_range: [f32; 2],
    /// Linear RGBA color at normalized particle age `0.0`.
    pub start_color: [f32; 4],
    /// Linear RGBA color at normalized particle age `1.0`.
    pub end_color: [f32; 4],
    /// Fixed deterministic PRNG seed driving spawn angles, speeds, and lifetimes.
    pub seed: u64,
}

impl Default for UiParticleEmitter {
    fn default() -> Self {
        Self {
            enabled: true,
            texture_id: None,
            emission_rate: 16.0,
            max_particles: 64,
            lifetime_range: [0.5, 1.5],
            initial_speed_range: [20.0, 60.0],
            direction_deg: -90.0,
            spread_angle_deg: 60.0,
            gravity: [0.0, 40.0],
            size_range: [6.0, 2.0],
            start_color: [1.0, 1.0, 1.0, 1.0],
            end_color: [1.0, 1.0, 1.0, 0.0],
            seed: 0xAE04_2C01,
        }
    }
}

impl UiParticleEmitter {
    /// Returns a sanitized copy with finite, non-negative bounds suitable for deterministic stepping.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let lt_min = sanitize_finite(self.lifetime_range[0], 0.5).max(0.01);
        let lt_max = sanitize_finite(self.lifetime_range[1], 1.5).max(lt_min);
        let spd_min = sanitize_finite(self.initial_speed_range[0], 0.0).max(0.0);
        let spd_max = sanitize_finite(self.initial_speed_range[1], 0.0).max(spd_min);
        Self {
            enabled: self.enabled,
            texture_id: self.texture_id,
            emission_rate: sanitize_finite(self.emission_rate, 0.0).max(0.0),
            max_particles: self.max_particles,
            lifetime_range: [lt_min, lt_max],
            initial_speed_range: [spd_min, spd_max],
            direction_deg: sanitize_finite(self.direction_deg, -90.0),
            spread_angle_deg: sanitize_finite(self.spread_angle_deg, 0.0).clamp(0.0, 360.0),
            gravity: [
                sanitize_finite(self.gravity[0], 0.0),
                sanitize_finite(self.gravity[1], 0.0),
            ],
            size_range: [
                sanitize_finite(self.size_range[0], 4.0).max(0.0),
                sanitize_finite(self.size_range[1], 4.0).max(0.0),
            ],
            start_color: sanitize_rgba_non_neg(self.start_color, 1.0),
            end_color: sanitize_rgba_non_neg(self.end_color, 0.0),
            seed: if self.seed == 0 { 1 } else { self.seed },
        }
    }
}

fn sanitize_rgba_non_neg(rgba: [f32; 4], default_alpha: f32) -> [f32; 4] {
    [
        sanitize_finite(rgba[0], 1.0).max(0.0),
        sanitize_finite(rgba[1], 1.0).max(0.0),
        sanitize_finite(rgba[2], 1.0).max(0.0),
        sanitize_finite(rgba[3], default_alpha).clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_and_particle_sanitizers_clamp_malformed_inputs() {
        let bad_surface = UiRenderTargetSurface {
            texture_id: ExternalTextureId(42),
            source_extent: [0, 0],
            uv_rect: UiRect::new(f32::NAN, 0.8, -0.5, 0.2),
            tint: [f32::INFINITY, -2.0, 0.5, 3.0],
            corner_radius: -10.0,
            flip_y: true,
            fit_mode: UiSurfaceFitMode::Cover,
        }
        .sanitized();
        assert_eq!(bad_surface.source_extent, [1, 1]);
        assert_eq!(bad_surface.uv_rect, UiRect::new(0.0, 0.8, 0.0, 0.8));
        assert_eq!(bad_surface.tint, [1.0, 0.0, 0.5, 1.0]);
        assert_eq!(bad_surface.corner_radius, 0.0);

        let bad_emitter = UiParticleEmitter {
            emission_rate: -5.0,
            lifetime_range: [f32::NAN, -1.0],
            initial_speed_range: [50.0, 10.0],
            spread_angle_deg: 720.0,
            gravity: [f32::INFINITY, f32::NEG_INFINITY],
            size_range: [-4.0, f32::NAN],
            start_color: [-1.0, 2.0, f32::NAN, 5.0],
            seed: 0,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(bad_emitter.emission_rate, 0.0);
        assert!(bad_emitter.lifetime_range[0] > 0.0);
        assert!(bad_emitter.lifetime_range[1] >= bad_emitter.lifetime_range[0]);
        assert_eq!(bad_emitter.initial_speed_range, [50.0, 50.0]);
        assert_eq!(bad_emitter.spread_angle_deg, 360.0);
        assert_eq!(bad_emitter.gravity, [0.0, 0.0]);
        assert_eq!(bad_emitter.size_range, [0.0, 4.0]);
        assert_eq!(bad_emitter.start_color, [0.0, 2.0, 1.0, 1.0]);
        assert_eq!(bad_emitter.seed, 1);
    }
}
