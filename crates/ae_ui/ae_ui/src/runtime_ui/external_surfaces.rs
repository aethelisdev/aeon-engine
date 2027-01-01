// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Lifecycle host binding offscreen 3D/scene render targets onto [`UnifiedUiRenderer`] via
//! [`ExternalTextureId`] with automatic allocation, resize recreation, copy-before-UI-pass
//! isolation (preventing read-write texture hazards), and unregister cleanup.

use crate::unified_renderer::UnifiedUiRenderer;
use ae_ecs::World;
use ae_plugin_api::{ExternalTextureId, UiRenderTargetSurface};
use std::collections::{BTreeMap, BTreeSet};

/// Well-known [`ExternalTextureId`] reserved for live viewport/scene mirrors sampled by
/// [`UiRenderTargetSurface`] widgets without overwriting caller-managed custom external textures.
pub const LIVE_VIEWPORT_SURFACE_ID: ExternalTextureId = ExternalTextureId(0xAE00_0001);

struct CachedExternalSurface {
    texture: wgpu::Texture,
    format: wgpu::TextureFormat,
    extent: [u32; 2],
}

/// Persistent manager owning offscreen snapshot textures registered with [`UnifiedUiRenderer`].
#[derive(Default)]
pub(crate) struct ExternalSurfaceHost {
    mirrors: BTreeMap<u64, CachedExternalSurface>,
    explicit_ids: BTreeSet<u64>,
}

impl ExternalSurfaceHost {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn register_explicit(
        &mut self,
        device: &wgpu::Device,
        renderer: &mut UnifiedUiRenderer,
        id: ExternalTextureId,
        view: &wgpu::TextureView,
        extent: [u32; 2],
    ) -> u32 {
        self.explicit_ids.insert(id.0);
        renderer.register_external_surface(device, id, view, extent)
    }

    pub(crate) fn unregister(
        &mut self,
        device: &wgpu::Device,
        renderer: &mut UnifiedUiRenderer,
        id: ExternalTextureId,
    ) -> bool {
        self.mirrors.remove(&id.0);
        self.explicit_ids.remove(&id.0);
        renderer.unregister_external_surface(device, id)
    }

    /// Synchronizes live offscreen snapshots referenced by active [`UiRenderTargetSurface`]
    /// components in `world`, recreating textures on resize/format change and unregistering
    /// mirror handles once no entity references them.
    pub(crate) fn sync_from_world(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        renderer: &mut UnifiedUiRenderer,
        world: &World,
        src_color_texture: Option<(&wgpu::Texture, [u32; 2])>,
    ) {
        let wants_live_mirror = world
            .query::<(ae_ecs::Entity, &UiRenderTargetSurface)>()
            .iter()
            .any(|(_, s)| s.texture_id == LIVE_VIEWPORT_SURFACE_ID);
        if !wants_live_mirror {
            self.release_mirror(device, renderer);
            return;
        }

        let Some((src_tex, extent)) = src_color_texture else {
            return;
        };
        if extent[0] == 0 || extent[1] == 0 {
            return;
        }
        let format = src_tex.format();
        let needs_alloc = self
            .mirrors
            .get(&LIVE_VIEWPORT_SURFACE_ID.0)
            .is_none_or(|c| c.extent != extent || c.format != format);
        if needs_alloc {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("AeUiExternalViewportMirror"),
                size: wgpu::Extent3d {
                    width: extent[0],
                    height: extent[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            renderer.register_external_surface(device, LIVE_VIEWPORT_SURFACE_ID, &view, extent);
            self.mirrors.insert(
                LIVE_VIEWPORT_SURFACE_ID.0,
                CachedExternalSurface {
                    texture,
                    format,
                    extent,
                },
            );
        }
        if let Some(cached) = self.mirrors.get(&LIVE_VIEWPORT_SURFACE_ID.0) {
            let copy_w = extent[0].min(src_tex.width());
            let copy_h = extent[1].min(src_tex.height());
            if copy_w > 0 && copy_h > 0 {
                encoder.copy_texture_to_texture(
                    src_tex.as_image_copy(),
                    cached.texture.as_image_copy(),
                    wgpu::Extent3d {
                        width: copy_w,
                        height: copy_h,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
    }

    pub(crate) fn clear_all(&mut self, device: &wgpu::Device, renderer: &mut UnifiedUiRenderer) {
        let mirror_ids: Vec<u64> = self.mirrors.keys().copied().collect();
        for id in mirror_ids {
            let _ = renderer.unregister_external_surface(device, ExternalTextureId(id));
        }
        self.mirrors.clear();
        let explicit: Vec<u64> = self.explicit_ids.iter().copied().collect();
        for id in explicit {
            let _ = renderer.unregister_external_surface(device, ExternalTextureId(id));
        }
        self.explicit_ids.clear();
    }

    pub(crate) fn sync_frame_target(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        renderer: &mut UnifiedUiRenderer,
        world: &World,
        has_canvases: bool,
        target: &crate::runtime_ui_pass::RuntimeUiRenderTarget<'_>,
    ) {
        let src = has_canvases
            .then_some(target.color_texture.map(|t| (t, target.target_size)))
            .flatten();
        self.sync_from_world(device, encoder, renderer, world, src);
    }

    fn release_mirror(&mut self, device: &wgpu::Device, renderer: &mut UnifiedUiRenderer) {
        if self.mirrors.remove(&LIVE_VIEWPORT_SURFACE_ID.0).is_some() {
            let _ = renderer.unregister_external_surface(device, LIVE_VIEWPORT_SURFACE_ID);
        }
    }

    pub(crate) fn release_if_unused(
        &mut self,
        device: &wgpu::Device,
        renderer: &mut UnifiedUiRenderer,
        world: &World,
    ) {
        let still_needed = world
            .query::<(ae_ecs::Entity, &UiRenderTargetSurface)>()
            .iter()
            .any(|(_, s)| s.texture_id == LIVE_VIEWPORT_SURFACE_ID);
        if !still_needed {
            self.release_mirror(device, renderer);
        }
    }

    pub(crate) fn mirror_extent(&self, id: ExternalTextureId) -> Option<[u32; 2]> {
        self.mirrors.get(&id.0).map(|m| m.extent)
    }
}

impl crate::runtime_ui_pass::UnifiedRuntimeUiPass {
    /// Synchronizes live external mirror textures for the current frame target before rendering.
    pub(crate) fn sync_frame_surfaces(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        world: &World,
        target: &crate::runtime_ui_pass::RuntimeUiRenderTarget<'_>,
    ) -> bool {
        let has_canvases = !self.snapshot.canvases().is_empty();
        self.external_surfaces.sync_frame_target(
            device,
            encoder,
            &mut self.renderer,
            world,
            has_canvases,
            target,
        );
        has_canvases
    }

    /// Returns the currently allocated mirror extent for `id`, if one is live.
    #[must_use]
    pub fn external_surface_mirror_extent(&self, id: ExternalTextureId) -> Option<[u32; 2]> {
        self.external_surfaces.mirror_extent(id)
    }

    /// Registers or replaces an external 3D/offscreen/video texture handle for `UiRenderTargetSurface`
    /// sampling and tracks it for deterministic teardown via [`Self::clear_external_surfaces`].
    pub fn register_external_surface(
        &mut self,
        device: &wgpu::Device,
        id: ExternalTextureId,
        view: &wgpu::TextureView,
        extent: [u32; 2],
    ) -> u32 {
        self.external_surfaces
            .register_explicit(device, &mut self.renderer, id, view, extent)
    }

    /// Unregisters an external surface handle and releases any cached mirror texture backing it.
    pub fn unregister_external_surface(
        &mut self,
        device: &wgpu::Device,
        id: ExternalTextureId,
    ) -> bool {
        self.external_surfaces
            .unregister(device, &mut self.renderer, id)
    }

    /// Unregisters and drops every tracked external surface (mirror and caller-registered).
    pub fn clear_external_surfaces(&mut self, device: &wgpu::Device) {
        self.external_surfaces.clear_all(device, &mut self.renderer);
    }

    /// Non-blocking variant of [`Self::load_system_fonts`] that attaches cached OS fallback faces
    /// only after background scanning has completed, preventing first-frame Play-mode stalls.
    pub fn try_load_system_fonts(&mut self) -> bool {
        let measurer_ready = self.text_measurer.try_load_system_fonts().is_some();
        let renderer_ready = self.renderer.try_load_system_fonts().is_some();
        measurer_ready && renderer_ready
    }

    /// Scans OS system font directories into both the renderer glyph cache and layout measurer
    /// for missing-glyph fallback, preserving bundled fonts cleanly when none are found.
    pub fn load_system_fonts(&mut self) -> usize {
        let _ = self.text_measurer.load_system_fonts();
        self.renderer.load_system_fonts()
    }
}
