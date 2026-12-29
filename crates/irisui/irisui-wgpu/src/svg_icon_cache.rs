// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-backed `Texture2D` shelf-atlas cache for runtime-rasterized SVG icons.
//!
//! Caches exact physical-pixel `(icon_id, px_w, px_h)` entries inside a single mipmap-free
//! `Texture2D` texture with 1-pixel transparent gutters, automatic growth (`512x512 -> 1024x1024`),
//! LRU eviction when full, and full invalidation on DPI scale changes.

use std::collections::HashMap;

use crate::icon_pipeline::{IconAtlasFormat, IconQuadPipeline};
use crate::shelf_packer::{ShelfPacker, ShelfRect};
use crate::svg_raster::rasterize_svg_for_atlas;

/// Initial width and height (pixels) allocated for the `Texture2D` UI icon shelf atlas.
pub const INITIAL_ICON_ATLAS_SIZE: u32 = 512;

/// Maximum width and height (pixels) before LRU eviction compacts the shelf atlas.
/// At `1024x1024`: `Rgba16Float` = 8 MiB VRAM; `Rgba8UnormSrgb` fallback = 4 MiB VRAM.
pub const MAX_ICON_ATLAS_SIZE: u32 = 1024;

/// Transparent gutter width (pixels) separating neighboring shelf allocations.
pub const ICON_ATLAS_PADDING: u32 = 1;

/// Maximum rasterized dimension allowed per cached SVG icon entry.
pub const MAX_CACHED_ICON_DIM: u32 = 256;

/// Cache lookup key uniquely identifying an icon at an exact physical pixel size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SvgIconKey {
    /// Numeric icon identifier registered via [`SvgIconCache::register_svg`].
    pub icon_id: u32,
    /// Target physical width in pixels.
    pub px_w: u32,
    /// Target physical height in pixels.
    pub px_h: u32,
}

#[derive(Debug, Clone, Copy)]
struct CacheEntry {
    rect: ShelfRect,
    uv: [f32; 4],
    last_used_tick: u64,
}

/// GPU-backed `Texture2D` shelf atlas storing lazily rasterized SVG UI icons.
pub struct SvgIconCache {
    format: IconAtlasFormat,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    packer: ShelfPacker,
    sources: HashMap<u32, &'static [u8]>,
    entries: HashMap<SvgIconKey, CacheEntry>,
    dpi_scale: f32,
    tick: u64,
    atlas_generation: u64,
}

impl SvgIconCache {
    /// Allocates a new [`SvgIconCache`] starting at `512x512` using `icon_pipeline`'s format.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        icon_pipeline: &IconQuadPipeline,
        dpi_scale: f32,
    ) -> Self {
        let format = icon_pipeline.atlas_format();
        let (texture, view, bind_group) = create_shelf_gpu_resources(
            device,
            queue,
            icon_pipeline,
            INITIAL_ICON_ATLAS_SIZE,
            format,
        );
        let safe_dpi = if dpi_scale.is_finite() && dpi_scale > 0.0 {
            dpi_scale
        } else {
            1.0
        };
        Self {
            format,
            texture,
            view,
            bind_group,
            packer: ShelfPacker::new(
                INITIAL_ICON_ATLAS_SIZE,
                INITIAL_ICON_ATLAS_SIZE,
                ICON_ATLAS_PADDING,
            ),
            sources: HashMap::new(),
            entries: HashMap::new(),
            dpi_scale: safe_dpi,
            tick: 0,
            atlas_generation: 1,
        }
    }

    /// Registers static UTF-8 SVG source bytes under `icon_id`.
    pub fn register_svg(&mut self, icon_id: u32, svg_bytes: &'static [u8]) {
        self.sources.insert(icon_id, svg_bytes);
    }

    /// Registers multiple `(icon_id, svg_bytes)` entries in one call.
    pub fn register_catalog(&mut self, entries: impl IntoIterator<Item = (u32, &'static [u8])>) {
        for (icon_id, svg_bytes) in entries {
            self.sources.insert(icon_id, svg_bytes);
        }
    }

    /// Returns the number of registered SVG source entries.
    #[inline]
    #[must_use]
    pub fn registered_count(&self) -> usize {
        self.sources.len()
    }

    /// Returns the number of currently resident rasterized icon slots.
    #[inline]
    #[must_use]
    pub fn cached_count(&self) -> usize {
        self.entries.len()
    }

    /// Returns the current shelf atlas side length in pixels (`512` or `1024`).
    #[inline]
    #[must_use]
    pub const fn atlas_size(&self) -> u32 {
        self.packer.width()
    }

    /// Returns the monotonically incremented generation bumped whenever the GPU texture is replaced.
    #[inline]
    #[must_use]
    pub const fn atlas_generation(&self) -> u64 {
        self.atlas_generation
    }

    /// Returns the active [`IconAtlasFormat`] backing this shelf atlas.
    #[inline]
    #[must_use]
    pub const fn format(&self) -> IconAtlasFormat {
        self.format
    }

    /// Returns the active `Texture2D` bind group for [`IconQuadPipeline`].
    #[inline]
    #[must_use]
    pub const fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    /// Returns the underlying `Texture2D` view.
    #[inline]
    #[must_use]
    pub const fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Updates the tracked DPI scale; invalidates cached rasterizations if scale changed so visible
    /// icons re-rasterize cleanly at their new physical pixel size.
    pub fn set_dpi_scale(&mut self, queue: &wgpu::Queue, dpi_scale: f32) -> bool {
        if !dpi_scale.is_finite() || dpi_scale <= 0.0 {
            return false;
        }
        if (self.dpi_scale - dpi_scale).abs() <= 1e-4 {
            return false;
        }
        self.dpi_scale = dpi_scale;
        self.clear_entries(queue);
        true
    }

    /// Clears all resident shelf entries and zeros the GPU atlas so padding gutters stay transparent.
    pub fn clear_entries(&mut self, queue: &wgpu::Queue) {
        self.entries.clear();
        self.packer.reset();
        clear_texture_zeros(queue, &self.texture, self.packer.width(), self.format);
    }

    /// Looks up `(icon_id, px_w, px_h)` in the shelf atlas, rasterizing and uploading on miss.
    ///
    /// Cache hits perform zero heap allocations and return a `Copy` `[u0, v0, u1, v1]` UV rect.
    pub fn get_or_rasterize(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        icon_pipeline: &IconQuadPipeline,
        icon_id: u32,
        px_w: u32,
        px_h: u32,
    ) -> Option<[f32; 4]> {
        if px_w == 0 || px_h == 0 {
            return None;
        }
        let w = px_w.clamp(1, MAX_CACHED_ICON_DIM);
        let h = px_h.clamp(1, MAX_CACHED_ICON_DIM);
        let key = SvgIconKey {
            icon_id,
            px_w: w,
            px_h: h,
        };
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;

        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used_tick = now;
            return Some(entry.uv);
        }

        let svg_bytes = *self.sources.get(&icon_id)?;
        let raster = rasterize_svg_for_atlas(svg_bytes, w, h, self.format)?;

        let rect = if let Some(slot) = self.packer.allocate(w, h) {
            slot
        } else if self.packer.width() < MAX_ICON_ATLAS_SIZE {
            self.grow_atlas(device, queue, icon_pipeline);
            self.packer.allocate(w, h)?
        } else {
            self.evict_lru_and_compact(queue);
            self.packer.allocate(w, h)?
        };

        write_slot_texels(queue, &self.texture, rect, self.format, &raster.bytes);
        let uv = rect.to_uv(self.packer.width(), self.packer.height());
        self.entries.insert(
            key,
            CacheEntry {
                rect,
                uv,
                last_used_tick: now,
            },
        );
        Some(uv)
    }

    fn grow_atlas(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        icon_pipeline: &IconQuadPipeline,
    ) {
        let new_size = MAX_ICON_ATLAS_SIZE;
        let (texture, view, bind_group) =
            create_shelf_gpu_resources(device, queue, icon_pipeline, new_size, self.format);
        self.texture = texture;
        self.view = view;
        self.bind_group = bind_group;
        self.packer = ShelfPacker::new(new_size, new_size, ICON_ATLAS_PADDING);
        self.entries.clear();
        self.atlas_generation = self.atlas_generation.wrapping_add(1);
    }

    fn evict_lru_and_compact(&mut self, queue: &wgpu::Queue) {
        let mut retained: Vec<(SvgIconKey, u64)> = self
            .entries
            .iter()
            .map(|(k, v)| (*k, v.last_used_tick))
            .collect();
        retained.sort_unstable_by_key(|a| std::cmp::Reverse(a.1));
        retained.truncate(retained.len() / 2);

        self.clear_entries(queue);
        let size = self.packer.width();
        for (key, tick) in retained {
            let Some(&svg_bytes) = self.sources.get(&key.icon_id) else {
                continue;
            };
            let Some(raster) = rasterize_svg_for_atlas(svg_bytes, key.px_w, key.px_h, self.format)
            else {
                continue;
            };
            let Some(rect) = self.packer.allocate(key.px_w, key.px_h) else {
                break;
            };
            write_slot_texels(queue, &self.texture, rect, self.format, &raster.bytes);
            self.entries.insert(
                key,
                CacheEntry {
                    rect,
                    uv: rect.to_uv(size, size),
                    last_used_tick: tick,
                },
            );
        }
    }

    /// Returns the cached shelf rectangle for `key` when resident (for diagnostics/tests).
    #[inline]
    #[must_use]
    pub fn resident_rect(&self, key: SvgIconKey) -> Option<ShelfRect> {
        self.entries.get(&key).map(|entry| entry.rect)
    }
}

fn bytes_per_pixel(format: IconAtlasFormat) -> u32 {
    match format {
        IconAtlasFormat::LinearPremulF16 => 8,
        IconAtlasFormat::StraightSrgbFallback => 4,
    }
}

fn create_shelf_gpu_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    icon_pipeline: &IconQuadPipeline,
    size: u32,
    format: IconAtlasFormat,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Iris UI SVG Icon Shelf Atlas"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: format.wgpu_format(),
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    clear_texture_zeros(queue, &texture, size, format);
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("Iris UI SVG Icon Shelf Atlas View"),
        dimension: Some(wgpu::TextureViewDimension::D2),
        ..Default::default()
    });
    let bind_group = icon_pipeline.create_atlas_bind_group(device, &view);
    (texture, view, bind_group)
}

fn clear_texture_zeros(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    size: u32,
    format: IconAtlasFormat,
) {
    let bpp = bytes_per_pixel(format);
    let zeros = vec![0u8; (size as usize) * (size as usize) * (bpp as usize)];
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &zeros,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size * bpp),
            rows_per_image: Some(size),
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
    );
}

fn write_slot_texels(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    rect: ShelfRect,
    format: IconAtlasFormat,
    bytes: &[u8],
) {
    let bpp = bytes_per_pixel(format);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: rect.x,
                y: rect.y,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(rect.width * bpp),
            rows_per_image: Some(rect.height),
        },
        wgpu::Extent3d {
            width: rect.width,
            height: rect.height,
            depth_or_array_layers: 1,
        },
    );
}
