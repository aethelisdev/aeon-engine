// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editor icon atlas startup upload adapter backed by [`ae_icons`].
//!
//! Re-exports all canonical `ICON_*` UV constants and layer indices from [`ae_icons`] and
//! stages the embedded PNG sheets into [`irisui::IrisSurfaceHost`] once at startup without
//! storing imperative state inside per-frame UI code.

pub use ae_icons::*;

/// Initializes the `Texture2D` SVG icon shelf atlas on `surface` and registers every
/// [`IconId`] from [`ae_icons`] for lazy, DPI-aware physical-pixel rasterization.
pub fn register_editor_svg_icons(
    surface: &mut irisui::IrisSurfaceHost,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    dpi_scale: f32,
) {
    let cache = surface.init_svg_icon_cache(device, queue, dpi_scale);
    cache.register_catalog(IconId::ALL.iter().map(|&id| (id as u32, id.svg_bytes())));
}

/// Initializes the editor's managed GPU texture array atlas on `surface` once at startup
/// and stages embedded PNG icon sheets from [`ae_icons`] for automatic GPU upload on the
/// first render pass.
pub fn register_editor_icon_atlas(surface: &mut irisui::IrisSurfaceHost, device: &wgpu::Device) {
    surface.init_texture_atlas(
        device,
        EDITOR_ATLAS_TILE_SIZE,
        EDITOR_ATLAS_LAYERS,
        FIRST_THUMBNAIL_LAYER,
        Some("Iris UI Editor Tools Texture Array"),
    );

    match image::load_from_memory(EDITOR_ATLAS_BYTES) {
        Ok(img) => stage_sprite_sheet_rgba(surface, img.to_rgba8()),
        Err(_) => log::warn!("Failed to decode editor_atlas.png texture atlas"),
    }

    image::load_from_memory(AEON_LOGO_BYTES)
        .into_iter()
        .for_each(|logo_img| stage_logo_rgba(surface, logo_img.to_rgba8()));
}

fn stage_sprite_sheet_rgba(surface: &mut irisui::IrisSurfaceHost, rgba: image::RgbaImage) {
    surface.stage_atlas_sprite_sheet(0, rgba.width(), rgba.height(), rgba.into_raw());
}

fn stage_logo_rgba(surface: &mut irisui::IrisSurfaceHost, rgba: image::RgbaImage) {
    surface.stage_atlas_cropped_rgba_layer(
        EDITOR_LOGO_LAYER,
        rgba.width(),
        rgba.height(),
        EDITOR_LOGO_CROP_RECT,
        rgba.into_raw(),
    );
}
