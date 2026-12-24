// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU RGBA8 texture planes and LRU shelf-cache coordinators for HintedBitmap and MTSDF glyphs.

use cosmic_text::{CacheKey, CacheKeyFlags, Command, FontSystem, SwashCache, SwashContent};

use crate::unified_renderer::atlas_allocator::{AtlasEntry, DynamicAtlasAllocator, GlyphAtlasKey};
use crate::unified_renderer::msdf_generator::{
    MSDF_PX_RANGE, MSDF_REFERENCE_FONT_SIZE, generate_msdf_glyph,
};
use crate::unified_renderer::text_layout_cache::CachedShapedGlyph;

const MSDF_MAX_TILE_TEXELS: u32 = 40;

#[derive(Debug, Clone, Copy)]
pub(crate) struct BitmapGlyphMeta {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) is_color: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MsdfGlyphMeta {
    pub(crate) outline_left: f32,
    pub(crate) outline_top: f32,
    pub(crate) outline_width: f32,
    pub(crate) outline_height: f32,
    pub(crate) px_range: f32,
}

pub(crate) struct AtlasPlane<M: Copy> {
    pub(crate) pixels: Vec<u8>,
    pub(crate) allocator: DynamicAtlasAllocator<M>,
    pub(crate) texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) dirty: bool,
}

impl<M: Copy> AtlasPlane<M> {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        atlas_size: u32,
    ) -> Self {
        let size = atlas_size.clamp(64, 4096);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let pixels = vec![0_u8; (size as usize) * (size as usize) * 4];
        upload_rgba_texture(queue, &texture, size, size, &pixels);
        Self {
            pixels,
            allocator: DynamicAtlasAllocator::new(size, size),
            texture,
            view,
            dirty: false,
        }
    }

    pub(crate) fn blit_rgba8_tile(&mut self, x: u32, y: u32, w: u32, h: u32, rgba: &[u8]) {
        let atlas_w = self.allocator.extent()[0] as usize;
        let dst_stride = atlas_w * 4;
        let src_stride = (w as usize) * 4;
        for row in 0..h as usize {
            let dst_off = ((y as usize) + row) * dst_stride + (x as usize) * 4;
            let src_off = row * src_stride;
            if let (Some(dst), Some(src)) = (
                self.pixels.get_mut(dst_off..dst_off + src_stride),
                rgba.get(src_off..src_off + src_stride),
            ) {
                dst.copy_from_slice(src);
            }
        }
        self.dirty = true;
    }

    pub(crate) fn blit_swash_tile(
        &mut self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        content: SwashContent,
        src_data: &[u8],
    ) {
        let atlas_w = self.allocator.extent()[0] as usize;
        let stride = atlas_w * 4;
        for row in 0..h as usize {
            for col in 0..w as usize {
                let dst_off = ((y as usize) + row) * stride + ((x as usize) + col) * 4;
                let pixel_idx = row * (w as usize) + col;
                let rgba = match content {
                    SwashContent::Mask => {
                        let a = src_data.get(pixel_idx).copied().unwrap_or(0);
                        [255, 255, 255, a]
                    }
                    SwashContent::SubpixelMask => {
                        let off = pixel_idx * 4;
                        let r = u16::from(src_data.get(off).copied().unwrap_or(0));
                        let g = u16::from(src_data.get(off + 1).copied().unwrap_or(0));
                        let b = u16::from(src_data.get(off + 2).copied().unwrap_or(0));
                        [255, 255, 255, ((r + g + b) / 3) as u8]
                    }
                    SwashContent::Color => {
                        let off = pixel_idx * 4;
                        [
                            src_data.get(off).copied().unwrap_or(0),
                            src_data.get(off + 1).copied().unwrap_or(0),
                            src_data.get(off + 2).copied().unwrap_or(0),
                            src_data.get(off + 3).copied().unwrap_or(0),
                        ]
                    }
                };
                if let Some(dst) = self.pixels.get_mut(dst_off..dst_off + 4) {
                    dst.copy_from_slice(&rgba);
                }
            }
        }
        self.dirty = true;
    }

    pub(crate) fn flush_if_dirty(&mut self, queue: &wgpu::Queue) -> bool {
        if !self.dirty {
            return false;
        }
        let [w, h] = self.allocator.extent();
        upload_rgba_texture(queue, &self.texture, w, h, &self.pixels);
        self.dirty = false;
        true
    }
}

pub(crate) struct GlyphRasterizerHost {
    pub(crate) font_system: FontSystem,
    pub(crate) swash_cache: SwashCache,
    pub(crate) bitmap_plane: AtlasPlane<BitmapGlyphMeta>,
    pub(crate) msdf_plane: AtlasPlane<MsdfGlyphMeta>,
}

impl GlyphRasterizerHost {
    pub(crate) fn ensure_bitmap(
        &mut self,
        cache_key: CacheKey,
    ) -> Option<AtlasEntry<BitmapGlyphMeta>> {
        let key = GlyphAtlasKey {
            cache_key,
            is_msdf: false,
        };
        if let Some(cached) = self.bitmap_plane.allocator.touch(key) {
            return cached;
        }
        let image = self
            .swash_cache
            .get_image_uncached(&mut self.font_system, cache_key)?;
        let w = image.placement.width;
        let h = image.placement.height;
        if w == 0 || h == 0 {
            self.bitmap_plane.allocator.insert_empty(key);
            return None;
        }
        let meta = BitmapGlyphMeta {
            left: image.placement.left,
            top: image.placement.top,
            is_color: matches!(image.content, SwashContent::Color),
        };
        let slot = self.bitmap_plane.allocator.allocate(key, w, h, meta).ok()?;
        self.bitmap_plane
            .blit_swash_tile(slot.x, slot.y, w, h, image.content, &image.data);
        Some(slot)
    }

    pub(crate) fn ensure_msdf(
        &mut self,
        glyph: &CachedShapedGlyph,
    ) -> Option<AtlasEntry<MsdfGlyphMeta>> {
        let (canonical_key, _, _) = CacheKey::new(
            glyph.font_id,
            glyph.glyph_id,
            MSDF_REFERENCE_FONT_SIZE,
            (0.0, 0.0),
            glyph.font_weight,
            glyph.cache_key_flags | CacheKeyFlags::DISABLE_HINTING,
        );
        let key = GlyphAtlasKey {
            cache_key: canonical_key,
            is_msdf: true,
        };
        if let Some(cached) = self.msdf_plane.allocator.touch(key) {
            return cached;
        }
        let commands: Vec<Command> = self
            .swash_cache
            .get_outline_commands_uncached(&mut self.font_system, canonical_key)
            .map(|b| b.into_vec())
            .unwrap_or_default();
        let Some(tile) = generate_msdf_glyph(&commands, MSDF_MAX_TILE_TEXELS, MSDF_PX_RANGE) else {
            self.msdf_plane.allocator.insert_empty(key);
            return None;
        };
        let meta = MsdfGlyphMeta {
            outline_left: tile.outline_left,
            outline_top: tile.outline_top,
            outline_width: tile.outline_width,
            outline_height: tile.outline_height,
            px_range: tile.px_range,
        };
        let slot = self
            .msdf_plane
            .allocator
            .allocate(key, tile.width, tile.height, meta)
            .ok()?;
        self.msdf_plane
            .blit_rgba8_tile(slot.x, slot.y, tile.width, tile.height, &tile.rgba8);
        Some(slot)
    }
}

fn upload_rgba_texture(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    rgba: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}
