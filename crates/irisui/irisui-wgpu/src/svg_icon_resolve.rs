// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Resolves static icon `DrawTexture` placeholders into crisp pixel-snapped `DrawIcon` commands
//! backed by [`SvgIconCache`] (`Texture2D` shelf atlas) while leaving dynamic `Texture2DArray`
//! thumbnails (`layer >= static_icon_layer_limit`) untouched on the straight-alpha mipmap path.

use irisui_core::{Color, Rect};

use crate::color_space::srgb_to_linear;
use crate::command::{DrawCommand, DrawCommandList};
use crate::icon_pipeline::{IconQuadInstance, IconQuadPipeline};
use crate::svg_icon_cache::SvgIconCache;

/// Returns `true` when a `TextureQuadInstance` represents a full-tile static icon ID rather than
/// a dynamic `Texture2DArray` asset thumbnail or cropped sub-region.
#[inline]
#[must_use]
pub fn is_static_icon_quad(uv_rect: [f32; 4], layer: u32, static_icon_layer_limit: u32) -> bool {
    layer < static_icon_layer_limit && uv_rect == [0.0, 0.0, 1.0, 1.0]
}

/// Converts a logical sRGB tint into linear RGB when targeting an sRGB swapchain format so linear
/// `Rgba16Float` / decoded `Rgba8UnormSrgb` icon texels match exact authored hex colors.
#[inline]
#[must_use]
pub fn prepare_icon_tint(tint: [f32; 4], target_is_srgb: bool) -> Color {
    if target_is_srgb {
        Color::rgba(
            srgb_to_linear(tint[0]),
            srgb_to_linear(tint[1]),
            srgb_to_linear(tint[2]),
            tint[3].clamp(0.0, 1.0),
        )
    } else {
        Color::rgba(tint[0], tint[1], tint[2], tint[3].clamp(0.0, 1.0))
    }
}

/// Parameters configuring [`resolve_svg_icons_in_command_list`].
#[derive(Debug, Clone, Copy)]
pub struct IconResolveParams {
    /// Active physical display scaling factor used for `.round()` snapping and raster dimensions.
    pub dpi_scale: f32,
    /// Upper exclusive bound separating static SVG icon IDs (`< limit`) from `Texture2DArray` thumbnails.
    pub static_icon_layer_limit: u32,
    /// Whether the target render surface is sRGB-encoded (converts tint RGB to linear light).
    pub target_is_srgb: bool,
}

/// Resolves static icon commands inside `command_list` through `cache` in exact Z-order.
///
/// Updates `cache` DPI scaling, replaces matching `DrawTexture` entries with physical-pixel-snapped
/// `DrawIcon` commands, and returns `true` when `cache`'s underlying GPU texture generation grew
/// (signaling callers to rebind `cache.bind_group()` on `IrisRenderer::set_icon_bind_group`).
pub fn resolve_svg_icons_in_command_list(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    icon_pipeline: &IconQuadPipeline,
    cache: &mut SvgIconCache,
    command_list: &mut DrawCommandList,
    params: IconResolveParams,
) -> bool {
    let prev_gen = cache.atlas_generation();
    let _ = cache.set_dpi_scale(queue, params.dpi_scale);
    if params.static_icon_layer_limit == 0 || command_list.texture_quads.is_empty() {
        return cache.atlas_generation() != prev_gen;
    }

    let safe_dpi = if params.dpi_scale.is_finite() && params.dpi_scale > 0.0 {
        params.dpi_scale
    } else {
        1.0
    };

    let mut resolved_any = false;
    for cmd in &mut command_list.commands {
        let DrawCommand::DrawTexture { instance_index } = *cmd else {
            continue;
        };
        let Some(tq) = command_list.texture_quads.get(instance_index as usize) else {
            continue;
        };
        if !is_static_icon_quad(tq.uv_rect, tq.layer, params.static_icon_layer_limit) {
            continue;
        }
        let logical_rect = Rect::new(tq.rect[0], tq.rect[1], tq.rect[2], tq.rect[3]);
        let phys_w = (tq.rect[2].max(0.0) * safe_dpi).round().max(1.0) as u32;
        let phys_h = (tq.rect[3].max(0.0) * safe_dpi).round().max(1.0) as u32;

        let Some(shelf_uv) =
            cache.get_or_rasterize(device, queue, icon_pipeline, tq.layer, phys_w, phys_h)
        else {
            continue;
        };
        let clip = if tq.clip_rect[2] > tq.clip_rect[0] && tq.clip_rect[3] > tq.clip_rect[1] {
            Some(Rect::new(
                tq.clip_rect[0],
                tq.clip_rect[1],
                tq.clip_rect[2] - tq.clip_rect[0],
                tq.clip_rect[3] - tq.clip_rect[1],
            ))
        } else {
            None
        };
        let icon_idx = command_list.icon_quads.len() as u32;
        command_list
            .icon_quads
            .push(IconQuadInstance::from_logical_snapped(
                logical_rect,
                safe_dpi,
                shelf_uv,
                prepare_icon_tint(tq.tint, params.target_is_srgb),
                clip,
            ));
        *cmd = DrawCommand::DrawIcon {
            instance_index: icon_idx,
        };
        resolved_any = true;
    }

    if resolved_any {
        // Keep `icon_boundary_slices` clear when dynamically remapped; full upload handles DrawIcon.
        command_list.icon_boundary_slices.clear();
    }
    cache.atlas_generation() != prev_gen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_static_icon_quad_distinguishes_icons_from_thumbnails() {
        assert!(is_static_icon_quad([0.0, 0.0, 1.0, 1.0], 0, 64));
        assert!(is_static_icon_quad([0.0, 0.0, 1.0, 1.0], 63, 64));
        assert!(!is_static_icon_quad([0.0, 0.0, 1.0, 1.0], 64, 64));
        assert!(!is_static_icon_quad([0.0, 0.0, 0.5, 1.0], 5, 64));
        assert!(!is_static_icon_quad([0.0, 0.0, 1.0, 1.0], 5, 0));
    }

    #[test]
    fn test_prepare_icon_tint_converts_srgb_and_clamps_alpha() {
        let lin = prepare_icon_tint([0.5, 1.0, 0.0, 1.5], true);
        assert!((lin.r - 0.214_041_14).abs() < 1e-5);
        assert_eq!(lin.g, 1.0);
        assert_eq!(lin.b, 0.0);
        assert_eq!(lin.a, 1.0);

        let raw = prepare_icon_tint([0.5, 1.0, 0.0, -0.5], false);
        assert_eq!(raw.r, 0.5);
        assert_eq!(raw.a, 0.0);
    }
}
