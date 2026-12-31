// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editor icon initialization adapter backed by [`ae_icons`] SVG sources and a separate
//! dynamic `Texture2DArray` dedicated exclusively to asset browser thumbnails.

pub use ae_icons::*;

/// Initializes the `Texture2D` SVG icon shelf atlas and the separate dynamic asset thumbnail
/// `Texture2DArray` on `surface`, registering every [`IconId`] from [`ae_icons`].
pub fn register_editor_svg_icons(
    surface: &mut irisui::IrisSurfaceHost,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    dpi_scale: f32,
) {
    // Reserve `0..FIRST_THUMBNAIL_LAYER` so dynamic thumbnail indices stay at or above
    // `static_icon_layer_limit` and are never routed through the SVG icon shelf pipeline.
    surface.init_texture_atlas(
        device,
        EDITOR_ATLAS_TILE_SIZE,
        EDITOR_ATLAS_LAYERS,
        FIRST_THUMBNAIL_LAYER,
        Some("Iris UI Asset Thumbnail Texture Array"),
    );

    surface
        .init_svg_icon_cache(device, queue, dpi_scale, FIRST_THUMBNAIL_LAYER)
        .register_catalog(IconId::ALL.iter().map(|&id| (id as u32, id.svg_bytes())));
}
