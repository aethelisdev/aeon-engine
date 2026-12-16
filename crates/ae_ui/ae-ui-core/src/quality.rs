// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data-driven UI rendering quality tiers ([`UiQualityTier`]) and feature fallback tables
//! (`blur`, `filter_stack`, `shadows`, `particles`, `isolated_layers`, and ScreenFlow VRAM preload
//! budgets) shared deterministically across headless `ae-ui-core`, `ae-ui-flow`, and GPU `ae_ui`.

use serde::{Deserialize, Serialize};

/// Device performance / fidelity tier controlling runtime UI visual effect fallbacks.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum UiQualityTier {
    /// Mobile / low-end GPU fallback: disables backdrop blur, filter stack, shadows, and particles.
    Low,
    /// Mid-range GPU tier: single-step half-res Dual-Kawase blur and capped UI particle counts.
    Medium,
    /// Desktop baseline tier: 2-iteration Dual-Kawase blur, full filters, shadows, and particles.
    High,
    /// High-DPI / flagship tier: 3-iteration wide-radius Dual-Kawase blur and maximum preload budget.
    #[default]
    Ultra,
}

/// Per-tier capability gates, iteration limits, and VRAM budgets resolved from [`UiQualityTier`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiQualityProfile {
    /// Target tier represented by this profile.
    pub tier: UiQualityTier,
    /// Enables GPU shared downsampled `BackdropBlur` / `BackdropFilter` passes.
    pub backdrop_blur_enabled: bool,
    /// Number of Dual-Kawase downsample iterations (`0` when disabled, `1..=3` active).
    pub backdrop_downsample_iterations: u32,
    /// Maximum clamped blur radius in logical pixels allowed under this tier.
    pub max_blur_radius_px: f32,
    /// Enables CSS-like post filter stacks (`brightness`, `contrast`, `saturate`, `drop-shadow`).
    pub filter_stack_enabled: bool,
    /// Enables box/inner/glow shadows cleanly on UI panels and containers.
    pub box_shadows_enabled: bool,
    /// Enables text drop-shadow and dilated MSDF underlay passes.
    pub text_shadows_enabled: bool,
    /// Enables isolated intermediate targets for `UiCanvasGroup::isolated_layer`.
    pub isolated_layers_enabled: bool,
    /// Maximum active `UiParticleEmitter` particle budget across all active UI screens.
    pub ui_particles_max_count: u32,
    /// Maximum VRAM footprint in bytes reserved for `UiScreenFlowController` preloaded assets.
    pub screen_preload_vram_budget_bytes: u64,
}

impl UiQualityProfile {
    /// Constructs the deterministic built-in fallback profile for `tier`.
    #[must_use]
    pub const fn default_for(tier: UiQualityTier) -> Self {
        match tier {
            UiQualityTier::Low => Self {
                tier,
                backdrop_blur_enabled: false,
                backdrop_downsample_iterations: 0,
                max_blur_radius_px: 0.0,
                filter_stack_enabled: false,
                box_shadows_enabled: false,
                text_shadows_enabled: false,
                isolated_layers_enabled: false,
                ui_particles_max_count: 0,
                screen_preload_vram_budget_bytes: 16 * 1024 * 1024,
            },
            UiQualityTier::Medium => Self {
                tier,
                backdrop_blur_enabled: true,
                backdrop_downsample_iterations: 1,
                max_blur_radius_px: 12.0,
                filter_stack_enabled: true,
                box_shadows_enabled: true,
                text_shadows_enabled: true,
                isolated_layers_enabled: true,
                ui_particles_max_count: 64,
                screen_preload_vram_budget_bytes: 48 * 1024 * 1024,
            },
            UiQualityTier::High => Self {
                tier,
                backdrop_blur_enabled: true,
                backdrop_downsample_iterations: 2,
                max_blur_radius_px: 24.0,
                filter_stack_enabled: true,
                box_shadows_enabled: true,
                text_shadows_enabled: true,
                isolated_layers_enabled: true,
                ui_particles_max_count: 256,
                screen_preload_vram_budget_bytes: 96 * 1024 * 1024,
            },
            UiQualityTier::Ultra => Self {
                tier,
                backdrop_blur_enabled: true,
                backdrop_downsample_iterations: 3,
                max_blur_radius_px: 48.0,
                filter_stack_enabled: true,
                box_shadows_enabled: true,
                text_shadows_enabled: true,
                isolated_layers_enabled: true,
                ui_particles_max_count: 1024,
                screen_preload_vram_budget_bytes: 192 * 1024 * 1024,
            },
        }
    }

    /// Computes effective blur radius after applying tier enablement, finiteness, and ceiling guards.
    ///
    /// Returns `0.0` when `backdrop_blur_enabled` is `false` or `requested_px` is non-positive/non-finite.
    #[must_use]
    pub fn resolve_blur_radius(&self, requested_px: f32) -> f32 {
        if !self.backdrop_blur_enabled
            || self.backdrop_downsample_iterations == 0
            || !requested_px.is_finite()
            || requested_px <= 0.0
        {
            return 0.0;
        }
        let max_px = if self.max_blur_radius_px.is_finite() && self.max_blur_radius_px > 0.0 {
            self.max_blur_radius_px
        } else {
            return 0.0;
        };
        requested_px.min(max_px)
    }

    /// Returns `true` when `current_vram_bytes + additional_bytes` stays within screen preload budget.
    #[must_use]
    pub const fn fits_preload_budget(
        &self,
        current_vram_bytes: u64,
        additional_bytes: u64,
    ) -> bool {
        match current_vram_bytes.checked_add(additional_bytes) {
            Some(total) => total <= self.screen_preload_vram_budget_bytes,
            None => false,
        }
    }
}

/// Complete customizable four-tier fallback matrix used by runtime UI renderers and profilers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiQualityFallbackTable {
    /// Profile applied under [`UiQualityTier::Low`].
    pub low: UiQualityProfile,
    /// Profile applied under [`UiQualityTier::Medium`].
    pub medium: UiQualityProfile,
    /// Profile applied under [`UiQualityTier::High`].
    pub high: UiQualityProfile,
    /// Profile applied under [`UiQualityTier::Ultra`].
    pub ultra: UiQualityProfile,
}

impl Default for UiQualityFallbackTable {
    fn default() -> Self {
        Self {
            low: UiQualityProfile::default_for(UiQualityTier::Low),
            medium: UiQualityProfile::default_for(UiQualityTier::Medium),
            high: UiQualityProfile::default_for(UiQualityTier::High),
            ultra: UiQualityProfile::default_for(UiQualityTier::Ultra),
        }
    }
}

impl UiQualityFallbackTable {
    /// Looks up the active [`UiQualityProfile`] matching `tier`.
    #[must_use]
    pub const fn profile_for(&self, tier: UiQualityTier) -> UiQualityProfile {
        match tier {
            UiQualityTier::Low => self.low,
            UiQualityTier::Medium => self.medium,
            UiQualityTier::High => self.high,
            UiQualityTier::Ultra => self.ultra,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_fallback_table_gates_low_tier_effects_and_validates_bounds() {
        let table = UiQualityFallbackTable::default();
        let low = table.profile_for(UiQualityTier::Low);
        let medium = table.profile_for(UiQualityTier::Medium);
        let high = table.profile_for(UiQualityTier::High);
        let ultra = table.profile_for(UiQualityTier::Ultra);

        assert!(!low.backdrop_blur_enabled);
        assert_eq!(low.backdrop_downsample_iterations, 0);
        assert_eq!(low.resolve_blur_radius(24.0), 0.0);
        assert!(!low.filter_stack_enabled);
        assert!(!low.box_shadows_enabled);
        assert!(!low.text_shadows_enabled);
        assert!(!low.isolated_layers_enabled);
        assert_eq!(low.ui_particles_max_count, 0);

        assert_eq!(medium.resolve_blur_radius(40.0), 12.0);
        assert_eq!(high.resolve_blur_radius(40.0), 24.0);
        assert_eq!(ultra.resolve_blur_radius(40.0), 40.0);

        // Negative & overflow boundary checks.
        assert_eq!(ultra.resolve_blur_radius(f32::NAN), 0.0);
        assert_eq!(ultra.resolve_blur_radius(-8.0), 0.0);
        assert!(!low.fits_preload_budget(u64::MAX, 1));
        assert!(low.fits_preload_budget(8 * 1024 * 1024, 8 * 1024 * 1024));
        assert!(!low.fits_preload_budget(16 * 1024 * 1024, 1));
    }
}
