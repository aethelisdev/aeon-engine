// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Secondary-window HUD surface lifecycle and render-pass execution backed by
//! [`UiMultiWindowSurfaceRegistry`].

use ae_app::platform_display::{SecondaryHudPassPlan, UiMultiWindowSurfaceRegistry};
use ae_ecs::World;
use ae_ui::core::{SafeAreaInsets, UiHdrConfig, UiQualityTier};
use ae_ui::{RuntimeHudOverlay, RuntimeUiRenderTarget};
use std::collections::BTreeMap;
use std::sync::Arc;
use winit::window::Window;

/// Owned OS window and configured swapchain target for an auxiliary HUD window.
pub struct SecondaryWindowHudTarget {
    /// Host window handle owned for the lifetime of the secondary surface.
    pub window: Arc<Window>,
    /// Configured `wgpu` presentation surface bound to [`Self::window`].
    pub surface: wgpu::Surface<'static>,
    /// Active swapchain configuration matching [`Self::surface`].
    pub config: wgpu::SurfaceConfiguration,
    /// Window-specific safe-area insets applied to HUD passes targeting this window.
    pub safe_area: SafeAreaInsets,
}

/// Synchronizes all registered secondary windows into `registry` and removes stale IDs no longer
/// present in `targets` (preserving `primary_window_id`).
pub fn sync_secondary_window_surfaces(
    primary_window_id: u64,
    targets: &BTreeMap<u64, SecondaryWindowHudTarget>,
    registry: &mut UiMultiWindowSurfaceRegistry,
) {
    let stale: Vec<u64> = registry
        .iter()
        .map(|s| s.window_id)
        .filter(|&id| id != primary_window_id && !targets.contains_key(&id))
        .collect();
    for id in stale {
        let _ = registry.remove(id);
    }
    for (&id, target) in targets {
        let size = target.window.inner_size();
        let scale = target.window.scale_factor().max(1e-4) as f32;
        registry.upsert(id, [size.width, size.height], scale, target.safe_area);
    }
}

/// Renders HUD overlays onto every secondary window listed in `plans`, returning the number of
/// frames successfully presented.
pub struct SecondaryHudRenderContext<'a> {
    /// Active GPU device used to create command encoders.
    pub device: &'a wgpu::Device,
    /// Active GPU queue receiving submitted HUD command buffers.
    pub queue: &'a wgpu::Queue,
    /// ECS world holding `UiCanvas` hierarchies.
    pub world: &'a World,
    /// Fidelity tier applied to secondary HUD passes.
    pub quality_tier: UiQualityTier,
    /// HDR configuration applied to secondary HUD passes.
    pub hdr: UiHdrConfig,
}

/// Acquires, renders, submits, and presents each planned secondary HUD window surface.
pub fn render_secondary_hud_passes(
    ctx: SecondaryHudRenderContext<'_>,
    hud_overlay: &mut RuntimeHudOverlay,
    targets: &mut BTreeMap<u64, SecondaryWindowHudTarget>,
    plans: &[SecondaryHudPassPlan],
) -> usize {
    let mut rendered = 0usize;
    for plan in plans {
        let Some(target) = targets.get_mut(&plan.window_id) else {
            continue;
        };
        let [w, h] = [plan.physical_size[0].max(1), plan.physical_size[1].max(1)];
        if target.config.width != w || target.config.height != h {
            target.config.width = w;
            target.config.height = h;
            target.surface.configure(ctx.device, &target.config);
        }
        let frame = match target.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            _ => continue,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ae_secondary_hud_encoder"),
            });
        let draw_ok = hud_overlay
            .unified_ui_mut()
            .render_world(
                ctx.device,
                ctx.queue,
                &mut encoder,
                ctx.world,
                RuntimeUiRenderTarget {
                    color_view: &view,
                    color_texture: Some(&frame.texture),
                    color_format: target.config.format,
                    depth_view: None,
                    target_size: [w, h],
                    logical_size: plan.logical_size,
                    scale_factor: plan.scale_factor,
                    quality_tier: ctx.quality_tier,
                    hdr: ctx.hdr,
                },
            )
            .is_ok();
        ctx.queue.submit(Some(encoder.finish()));
        ctx.queue.present(frame);
        if draw_ok {
            rendered += 1;
        }
    }
    rendered
}

/// Synchronizes secondary targets into `registry`, plans passes excluding `primary_window_id`,
/// and presents every active secondary HUD window in one cohesive call.
pub fn sync_and_render_secondary_huds(
    primary_window_id: u64,
    registry: &mut UiMultiWindowSurfaceRegistry,
    plans: &mut Vec<SecondaryHudPassPlan>,
    targets: &mut BTreeMap<u64, SecondaryWindowHudTarget>,
    hud_overlay: &mut RuntimeHudOverlay,
    ctx: SecondaryHudRenderContext<'_>,
) -> usize {
    if targets.is_empty() {
        return 0;
    }
    sync_secondary_window_surfaces(primary_window_id, targets, registry);
    registry.plan_secondary_hud_passes(primary_window_id, plans);
    render_secondary_hud_passes(ctx, hud_overlay, targets, plans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_secondary_window_surfaces_prunes_closed_secondary_windows_only() {
        let mut registry = UiMultiWindowSurfaceRegistry::new();
        registry.upsert(1, [1280, 720], 1.0, SafeAreaInsets::default());
        registry.upsert(2, [800, 600], 1.0, SafeAreaInsets::default());
        registry.upsert(3, [640, 480], 1.5, SafeAreaInsets::default());

        let targets = BTreeMap::new();
        sync_secondary_window_surfaces(1, &targets, &mut registry);
        assert_eq!(registry.len(), 1);
        assert!(registry.get(1).is_some());
        assert!(registry.get(2).is_none());
        assert!(registry.get(3).is_none());
    }
}
