// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Mipmapped 2D Texture Array Atlas (`TextureArrayAtlas`)
//!
//! Encapsulates WGPU `D2Array` texture allocation, sampler bind-group creation, and CPU-side 2x2
//! box-filtered mipmap generation/upload for sprite sheets and dynamic UI thumbnail layers.

use crate::sdf_icon::{ICON_SDF_SPREAD_TEXELS, generate_tile_sdf_r8, is_monochrome_white_tile};
use crate::texture_pipeline::TextureQuadPipeline;

/// Maximum number of static atlas layers tracked by the 32-bit SDF layer bitmask.
const MAX_SDF_STATIC_LAYERS: u32 = 32;

/// Computes the full mipmap chain depth (`floor(log2(tile_size)) + 1`) down to `1x1`.
#[inline]
#[must_use]
pub const fn compute_mip_level_count(tile_size: u32) -> u32 {
    if tile_size == 0 {
        1
    } else {
        tile_size.ilog2() + 1
    }
}

/// Downsamples an uncompressed RGBA8 buffer by 2x using alpha-weighted 2x2 box averaging into `dst`.
///
/// RGB channels are weighted by each source texel's alpha so fully transparent neighbors (such as
/// white RGB padding emitted by vector exporters) never bleed into semi-transparent edges. Odd
/// dimensions clamp at the trailing texel edge so non-power-of-two levels stay in bounds.
pub(crate) fn downsample_rgba_2x2(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst: &mut Vec<u8>,
) -> (u32, u32) {
    dst.clear();
    if src_w == 0 || src_h == 0 {
        return (0, 0);
    }
    let next_w = (src_w / 2).max(1);
    let next_h = (src_h / 2).max(1);
    let needed = (next_w as usize) * (next_h as usize) * 4;
    dst.reserve(needed);

    for ny in 0..next_h {
        let y0 = ny * 2;
        let y1 = (y0 + 1).min(src_h - 1);
        for nx in 0..next_w {
            let x0 = nx * 2;
            let x1 = (x0 + 1).min(src_w - 1);

            let offsets = [
                ((y0 * src_w + x0) * 4) as usize,
                ((y0 * src_w + x1) * 4) as usize,
                ((y1 * src_w + x0) * 4) as usize,
                ((y1 * src_w + x1) * 4) as usize,
            ];

            let mut rgb_sum = [0u32; 3];
            let mut alpha_sum = 0u32;
            for off in offsets {
                let a = u32::from(src[off + 3]);
                alpha_sum += a;
                rgb_sum[0] += u32::from(src[off]) * a;
                rgb_sum[1] += u32::from(src[off + 1]) * a;
                rgb_sum[2] += u32::from(src[off + 2]) * a;
            }
            if let Some(div) = std::num::NonZeroU32::new(alpha_sum) {
                let d = div.get();
                dst.push((rgb_sum[0] / d) as u8);
                dst.push((rgb_sum[1] / d) as u8);
                dst.push((rgb_sum[2] / d) as u8);
                dst.push((alpha_sum / 4) as u8);
            } else {
                dst.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }

    (next_w, next_h)
}

/// Copies a single `tile_size x tile_size` RGBA8 region at grid cell `(col, row)` into `dst`.
///
/// Reuses `dst` capacity across calls to eliminate per-tile heap allocations when slicing
/// packed icon sheets. Returns `false` if coordinates exceed the sheet bounds.
pub(crate) fn extract_rgba_tile(
    sheet_rgba: &[u8],
    sheet_width: u32,
    sheet_height: u32,
    tile_size: u32,
    col: u32,
    row: u32,
    dst: &mut Vec<u8>,
) -> bool {
    dst.clear();
    if tile_size == 0
        || (col + 1).saturating_mul(tile_size) > sheet_width
        || (row + 1).saturating_mul(tile_size) > sheet_height
    {
        return false;
    }
    let expected_len = (sheet_width as usize) * (sheet_height as usize) * 4;
    if sheet_rgba.len() < expected_len {
        return false;
    }

    let tile_bytes_len = (tile_size as usize) * (tile_size as usize) * 4;
    dst.reserve(tile_bytes_len);
    let src_x = col * tile_size;
    let row_byte_len = (tile_size as usize) * 4;
    for y in 0..tile_size {
        let src_y = row * tile_size + y;
        let start = ((src_y * sheet_width + src_x) * 4) as usize;
        dst.extend_from_slice(&sheet_rgba[start..start + row_byte_len]);
    }
    true
}

pub(crate) fn resample_cropped_rgba_box(
    src_rgba: &[u8],
    src_w: u32,
    src_h: u32,
    crop_rect: [u32; 4],
    dst_size: u32,
) -> Option<Vec<u8>> {
    if src_w == 0 || src_h == 0 || dst_size == 0 {
        return None;
    }
    let expected_len = (src_w as usize)
        .checked_mul(src_h as usize)?
        .checked_mul(4)?;
    if src_rgba.len() < expected_len {
        return None;
    }
    let [cx, cy, cw, ch] = crop_rect;
    if cx >= src_w || cy >= src_h || cw == 0 || ch == 0 {
        return None;
    }
    let crop_w = cw.min(src_w - cx);
    let crop_h = ch.min(src_h - cy);
    let mut out = vec![0u8; (dst_size as usize) * (dst_size as usize) * 4];

    for dy in 0..dst_size {
        let sy0 = cy + (u64::from(dy) * u64::from(crop_h) / u64::from(dst_size)) as u32;
        let sy1 = (cy + (u64::from(dy + 1) * u64::from(crop_h) / u64::from(dst_size)) as u32)
            .max(sy0 + 1)
            .min(cy + crop_h);
        for dx in 0..dst_size {
            let sx0 = cx + (u64::from(dx) * u64::from(crop_w) / u64::from(dst_size)) as u32;
            let sx1 = (cx + (u64::from(dx + 1) * u64::from(crop_w) / u64::from(dst_size)) as u32)
                .max(sx0 + 1)
                .min(cx + crop_w);

            let mut rgb_sum = [0u64; 3];
            let mut alpha_sum = 0u64;
            let mut count = 0u64;
            for sy in sy0..sy1 {
                let row_off = (sy as usize) * (src_w as usize) * 4;
                for sx in sx0..sx1 {
                    let px = row_off + (sx as usize) * 4;
                    let a = u64::from(src_rgba[px + 3]);
                    alpha_sum += a;
                    rgb_sum[0] += u64::from(src_rgba[px]) * a;
                    rgb_sum[1] += u64::from(src_rgba[px + 1]) * a;
                    rgb_sum[2] += u64::from(src_rgba[px + 2]) * a;
                    count += 1;
                }
            }
            let out_idx = ((dy as usize) * (dst_size as usize) + (dx as usize)) * 4;
            if let Some(div) = std::num::NonZeroU64::new(alpha_sum) {
                let d = div.get();
                out[out_idx] = (rgb_sum[0] / d) as u8;
                out[out_idx + 1] = (rgb_sum[1] / d) as u8;
                out[out_idx + 2] = (rgb_sum[2] / d) as u8;
                out[out_idx + 3] = (alpha_sum / count.max(1)) as u8;
            } else {
                out[out_idx..out_idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    Some(out)
}

/// Managed `D2Array` GPU texture atlas for tile-uniform icons and thumbnails.
///
/// Isolates each icon/thumbnail in its own array slice with independent mipmaps, preventing
/// cross-tile bilinear/trilinear filtering bleed.
pub struct TextureArrayAtlas {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    sdf_texture: wgpu::Texture,
    sdf_layer_count: u32,
    sdf_layer_mask: u32,
    bind_group: wgpu::BindGroup,
    tile_size: u32,
    layer_count: u32,
    mip_level_count: u32,
    next_dynamic_layer: u32,
}

impl TextureArrayAtlas {
    /// Allocates a new `D2Array` RGBA8 sRGB texture atlas and binds it to `pipeline`.
    ///
    /// Both `tile_size` and `layer_count` are clamped to at least `1`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        pipeline: &TextureQuadPipeline,
        tile_size: u32,
        layer_count: u32,
        label: Option<&str>,
    ) -> Self {
        let tile_size = tile_size.max(1);
        let layer_count = layer_count.max(1);
        let mip_level_count = compute_mip_level_count(tile_size);

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width: tile_size,
                height: tile_size,
                depth_or_array_layers: layer_count,
            },
            mip_level_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label,
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });

        let sdf_layer_count = layer_count.clamp(1, MAX_SDF_STATIC_LAYERS);
        let sdf_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Iris UI SDF Icon Texture Array"),
            size: wgpu::Extent3d {
                width: tile_size,
                height: tile_size,
                depth_or_array_layers: sdf_layer_count,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let sdf_view = sdf_texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("Iris UI SDF Icon Texture Array View"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });

        let bind_group = pipeline.create_texture_bind_group_with_sdf(device, &view, &sdf_view);

        Self {
            texture,
            view,
            sdf_texture,
            sdf_layer_count,
            sdf_layer_mask: 0,
            bind_group,
            tile_size,
            layer_count,
            mip_level_count,
            next_dynamic_layer: 0,
        }
    }

    /// Reserves `reserved` leading static layers (`0..reserved`) so subsequent calls to
    /// [`Self::alloc_rgba_layer`] allocate only at or above `reserved`.
    #[inline]
    pub fn set_reserved_static_layers(&mut self, reserved: u32) {
        self.next_dynamic_layer = self.next_dynamic_layer.max(reserved.min(self.layer_count));
    }

    /// Returns the next dynamic array layer index returned by [`Self::alloc_rgba_layer`].
    #[inline]
    #[must_use]
    pub const fn next_dynamic_layer(&self) -> u32 {
        self.next_dynamic_layer
    }

    /// Allocates the next available dynamic layer, uploads `rgba` with full mipmaps, and returns
    /// the allocated layer index, or `None` if capacity is exhausted or upload validation fails.
    pub fn alloc_rgba_layer(&mut self, queue: &wgpu::Queue, rgba: &[u8]) -> Option<u32> {
        let layer = self.next_dynamic_layer;
        if layer >= self.layer_count {
            return None;
        }
        if self.upload_rgba_layer(queue, layer, rgba) {
            self.next_dynamic_layer += 1;
            Some(layer)
        } else {
            None
        }
    }

    /// Returns the square pixel width/height of each array layer.
    #[inline]
    #[must_use]
    pub const fn tile_size(&self) -> u32 {
        self.tile_size
    }

    /// Returns the total number of array layers allocated in this atlas.
    #[inline]
    #[must_use]
    pub const fn layer_count(&self) -> u32 {
        self.layer_count
    }

    /// Returns the mipmap chain depth uploaded per layer.
    #[inline]
    #[must_use]
    pub const fn mip_level_count(&self) -> u32 {
        self.mip_level_count
    }

    /// Returns the underlying `wgpu::Texture` backing this array atlas.
    #[inline]
    #[must_use]
    pub const fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    /// Returns the `D2Array` `wgpu::TextureView` for custom bindings.
    #[inline]
    #[must_use]
    pub const fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Returns the `TextureQuadPipeline` bind group referencing this atlas.
    #[inline]
    #[must_use]
    pub const fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    /// Returns the 32-bit bitmask of static layers (`0..32`) backed by linear `R8Unorm` SDF tiles.
    ///
    /// Consumers sync this mask into [`TextureQuadPipeline::set_sdf_layer_mask`] after uploads.
    #[inline]
    #[must_use]
    pub const fn sdf_layer_mask(&self) -> u32 {
        self.sdf_layer_mask
    }

    /// Uploads a single `tile_size x tile_size` RGBA8 image into `layer` along with its full
    /// 2x2 box-filtered mipmap chain. Pure monochrome white tiles within `0..32` automatically
    /// receive a linear `R8Unorm` signed distance field companion slice.
    ///
    /// Returns `false` if `layer >= self.layer_count` or `rgba.len() != tile_size * tile_size * 4`.
    pub fn upload_rgba_layer(&mut self, queue: &wgpu::Queue, layer: u32, rgba: &[u8]) -> bool {
        let expected_len = (self.tile_size as usize) * (self.tile_size as usize) * 4;
        if layer >= self.layer_count || rgba.len() != expected_len {
            log::warn!(
                "Skipping invalid atlas upload (layer={layer}/{}, bytes={}/{}).",
                self.layer_count,
                rgba.len(),
                expected_len
            );
            return false;
        }

        self.write_mip_level(queue, layer, 0, self.tile_size, self.tile_size, rgba);

        if layer < self.sdf_layer_count {
            let bit = 1u32 << layer;
            if is_monochrome_white_tile(rgba, self.tile_size, self.tile_size) {
                let sdf = generate_tile_sdf_r8(
                    rgba,
                    self.tile_size,
                    self.tile_size,
                    ICON_SDF_SPREAD_TEXELS,
                );
                if sdf.len() == (self.tile_size as usize) * (self.tile_size as usize) {
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.sdf_texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: 0,
                                y: 0,
                                z: layer,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        &sdf,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(self.tile_size),
                            rows_per_image: Some(self.tile_size),
                        },
                        wgpu::Extent3d {
                            width: self.tile_size,
                            height: self.tile_size,
                            depth_or_array_layers: 1,
                        },
                    );
                    self.sdf_layer_mask |= bit;
                } else {
                    self.sdf_layer_mask &= !bit;
                }
            } else {
                self.sdf_layer_mask &= !bit;
            }
        }

        let mut cur_w = self.tile_size;
        let mut cur_h = self.tile_size;
        let mut scratch_a = Vec::new();
        let mut scratch_b = Vec::new();
        let mut using_a_as_src = false;

        for mip_level in 1..self.mip_level_count {
            let (next_w, next_h) = if mip_level == 1 {
                using_a_as_src = true;
                downsample_rgba_2x2(rgba, cur_w, cur_h, &mut scratch_a)
            } else if using_a_as_src {
                using_a_as_src = false;
                downsample_rgba_2x2(&scratch_a, cur_w, cur_h, &mut scratch_b)
            } else {
                using_a_as_src = true;
                downsample_rgba_2x2(&scratch_b, cur_w, cur_h, &mut scratch_a)
            };
            let level_bytes = if using_a_as_src {
                &scratch_a
            } else {
                &scratch_b
            };
            self.write_mip_level(queue, layer, mip_level, next_w, next_h, level_bytes);
            cur_w = next_w;
            cur_h = next_h;
        }

        true
    }

    /// Crops `crop_rect` (`[x, y, width, height]`) from a raw RGBA8 source image, box-resamples
    /// it to `tile_size x tile_size`, and uploads it into `layer` with full mipmaps.
    pub fn upload_cropped_rgba_layer(
        &mut self,
        queue: &wgpu::Queue,
        layer: u32,
        src_width: u32,
        src_height: u32,
        crop_rect: [u32; 4],
        src_rgba: &[u8],
    ) -> bool {
        let Some(tile) =
            resample_cropped_rgba_box(src_rgba, src_width, src_height, crop_rect, self.tile_size)
        else {
            return false;
        };
        self.upload_rgba_layer(queue, layer, &tile)
    }

    /// Slices a packed RGBA8 sprite sheet into `tile_size x tile_size` tiles in row-major order
    /// and uploads them into consecutive array layers starting at `start_layer`.
    ///
    /// Returns the number of uploaded tile layers.
    pub fn upload_sprite_sheet_tiles(
        &mut self,
        queue: &wgpu::Queue,
        sheet_width: u32,
        sheet_height: u32,
        sheet_rgba: &[u8],
        start_layer: u32,
    ) -> u32 {
        let cols = sheet_width / self.tile_size;
        let rows = sheet_height / self.tile_size;
        let mut tile_buf = Vec::with_capacity((self.tile_size as usize).pow(2) * 4);
        let mut uploaded = 0u32;

        for r in 0..rows {
            for c in 0..cols {
                let target_layer = start_layer.saturating_add(r * cols + c);
                if target_layer >= self.layer_count {
                    return uploaded;
                }
                if extract_rgba_tile(
                    sheet_rgba,
                    sheet_width,
                    sheet_height,
                    self.tile_size,
                    c,
                    r,
                    &mut tile_buf,
                ) && self.upload_rgba_layer(queue, target_layer, &tile_buf)
                {
                    uploaded += 1;
                }
            }
        }

        uploaded
    }

    fn write_mip_level(
        &self,
        queue: &wgpu::Queue,
        layer: u32,
        mip_level: u32,
        width: u32,
        height: u32,
        bytes: &[u8],
    ) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        compute_mip_level_count, downsample_rgba_2x2, extract_rgba_tile, resample_cropped_rgba_box,
    };

    #[test]
    fn test_compute_mip_level_count() {
        assert_eq!(compute_mip_level_count(0), 1);
        assert_eq!(compute_mip_level_count(1), 1);
        assert_eq!(compute_mip_level_count(2), 2);
        assert_eq!(compute_mip_level_count(64), 7);
        assert_eq!(compute_mip_level_count(256), 9);
    }

    #[test]
    fn test_downsample_rgba_2x2_averages_quadrants_and_handles_edges() {
        #[rustfmt::skip]
        let src = [
            10, 20, 30, 40,   30, 40, 50, 60,
            50, 60, 70, 80,   70, 80, 90, 100,
        ];
        let mut dst = Vec::new();
        let (nw, nh) = downsample_rgba_2x2(&src, 2, 2, &mut dst);
        assert_eq!((nw, nh), (1, 1));
        // Alpha-weighted RGB: (10*40+30*60+50*80+70*100)/280=47, G=16000/280=57, B=18800/280=67.
        assert_eq!(dst, [47, 57, 67, 70]);

        let (ew, eh) = downsample_rgba_2x2(&[], 0, 0, &mut dst);
        assert_eq!((ew, eh), (0, 0));
        assert!(dst.is_empty());

        let single = [200u8, 100, 50, 255];
        let (sw, sh) = downsample_rgba_2x2(&single, 1, 1, &mut dst);
        assert_eq!((sw, sh), (1, 1));
        assert_eq!(dst, [200, 100, 50, 255]);
    }

    #[test]
    fn test_extract_rgba_tile_row_major_and_bounds_check() {
        // 4x4 sheet of 2x2 tiles -> 4 distinct solid-color tiles
        let mut sheet = vec![0u8; 4 * 4 * 4];
        for y in 0..4u32 {
            for x in 0..4u32 {
                let tile_id = ((y / 2) * 2 + (x / 2)) as u8;
                let idx = ((y * 4 + x) * 4) as usize;
                sheet[idx..idx + 4].copy_from_slice(&[tile_id, tile_id + 10, tile_id + 20, 255]);
            }
        }

        let mut tile = Vec::new();
        assert!(extract_rgba_tile(&sheet, 4, 4, 2, 1, 1, &mut tile));
        assert_eq!(tile.len(), 2 * 2 * 4);
        assert!(
            tile.as_chunks::<4>()
                .0
                .iter()
                .all(|px| *px == [3, 13, 23, 255])
        );

        assert!(!extract_rgba_tile(&sheet, 4, 4, 2, 2, 0, &mut tile));
        assert!(!extract_rgba_tile(&sheet[..8], 4, 4, 2, 0, 0, &mut tile));
        assert!(!extract_rgba_tile(&sheet, 4, 4, 0, 0, 0, &mut tile));
    }

    #[test]
    fn test_resample_cropped_rgba_box_crops_and_averages() {
        // 4x4 image where bottom-right 2x2 quadrant is solid [10, 20, 30, 255]
        let mut img = vec![0u8; 4 * 4 * 4];
        for y in 2..4u32 {
            for x in 2..4u32 {
                let idx = ((y * 4 + x) * 4) as usize;
                img[idx..idx + 4].copy_from_slice(&[10, 20, 30, 255]);
            }
        }
        let tile = resample_cropped_rgba_box(&img, 4, 4, [2, 2, 2, 2], 1).expect("crop 2x2->1x1");
        assert_eq!(tile, [10, 20, 30, 255]);
        assert!(resample_cropped_rgba_box(&img, 4, 4, [4, 0, 1, 1], 1).is_none());
        assert!(resample_cropped_rgba_box(&img, 0, 4, [0, 0, 1, 1], 1).is_none());
    }

    #[test]
    fn test_alpha_weighted_resample_and_mip_prevent_white_halo_bleed() {
        // Two dark-purple opaque pixels beside two transparent pixels carrying white RGB padding.
        #[rustfmt::skip]
        let src = [
            40, 0, 88, 255,     255, 255, 255, 0,
            255, 255, 255, 0,   40, 0, 88, 255,
        ];
        let mut mip = Vec::new();
        let (nw, nh) = downsample_rgba_2x2(&src, 2, 2, &mut mip);
        assert_eq!((nw, nh), (1, 1));
        assert_eq!(mip, [40, 0, 88, 127]);

        let cropped =
            resample_cropped_rgba_box(&src, 2, 2, [0, 0, 2, 2], 1).expect("crop 2x2->1x1");
        assert_eq!(cropped, [40, 0, 88, 127]);

        // Fully transparent input must collapse cleanly to zero RGBA without dividing by zero.
        let transparent = [255u8, 255, 255, 0].repeat(4);
        downsample_rgba_2x2(&transparent, 2, 2, &mut mip);
        assert_eq!(mip, [0, 0, 0, 0]);
        assert_eq!(
            resample_cropped_rgba_box(&transparent, 2, 2, [0, 0, 2, 2], 1),
            Some(vec![0, 0, 0, 0])
        );
    }
}
