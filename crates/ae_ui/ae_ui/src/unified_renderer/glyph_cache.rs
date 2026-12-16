// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! CPU-side text shaper and GPU RGBA8 glyph atlas cache for the unified UI renderer.
//!
//! Shapes [`ResolvedUiTextRun`] instances deterministically with [`cosmic_text`], packs
//! rasterized glyph masks into a single `Rgba8Unorm` texture atlas, applies per-glyph offsets
//! and alpha modulation, and computes exact quad placements for `[icon:...]` inline slots.

use std::collections::HashMap;
use std::sync::Arc;

use ae_plugin_api::{UiRect, UiTextAlignment};
use ae_ui_core::rich_text::parser::INLINE_SLOT_CHAR;
use ae_ui_reactive::ResolvedUiTextRun;
use cosmic_text::{
    Align, Attrs, Buffer, CacheKey, Family, FontSystem, LayoutGlyph, Metrics, Shaping, SwashCache,
    SwashContent, Wrap, fontdb,
};

const BUNDLED_SANS_FONT: &[u8] =
    include_bytes!("../../../../irisui/irisui-text/assets/fonts/NotoSans-Regular.ttf");

/// Default square dimension in texels for the GPU glyph texture atlas.
pub const DEFAULT_GLYPH_ATLAS_SIZE: u32 = 1024;

const ATLAS_PADDING_PX: u32 = 1;

/// Positioned glyph quad in logical UI coordinates paired with atlas UVs and tint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiGlyphQuad {
    /// Logical destination rectangle `[x, y, width, height]`.
    pub bounds: [f32; 4],
    /// Normalized atlas UV coordinates `[u_min, v_min, u_max, v_max]`.
    pub uv_rect: [f32; 4],
    /// Straight RGBA color after effective layer opacity and per-glyph modulation.
    pub color: [f32; 4],
}

/// Positioned inline icon quad resolved inside a shaped rich-text line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiInlineIconPlacement {
    /// Logical destination square `[x, y, width, height]`.
    pub bounds: [f32; 4],
    /// Engine texture identifier resolved through `UiTextureRegistry`.
    pub texture_id: u64,
    /// Straight RGBA tint color modulated by run and layer opacity.
    pub tint: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
struct AtlasGlyphEntry {
    uv_rect: [f32; 4],
    width: u32,
    height: u32,
    left: i32,
    top: i32,
}

#[derive(Debug, Clone, Copy)]
struct AtlasRectPacker {
    width: u32,
    height: u32,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
}

impl AtlasRectPacker {
    const fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            cursor_x: ATLAS_PADDING_PX,
            cursor_y: ATLAS_PADDING_PX,
            row_height: 0,
        }
    }

    fn allocate(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if w == 0 || h == 0 {
            return None;
        }
        let padded_w = w.saturating_add(ATLAS_PADDING_PX);
        let padded_h = h.saturating_add(ATLAS_PADDING_PX);
        if self.cursor_x.saturating_add(padded_w) > self.width {
            self.cursor_x = ATLAS_PADDING_PX;
            self.cursor_y = self.cursor_y.saturating_add(self.row_height);
            self.row_height = 0;
        }
        if self.cursor_x.saturating_add(padded_w) > self.width
            || self.cursor_y.saturating_add(padded_h) > self.height
        {
            return None;
        }
        let x = self.cursor_x;
        let y = self.cursor_y;
        self.cursor_x = self.cursor_x.saturating_add(padded_w);
        self.row_height = self.row_height.max(padded_h);
        Some((x, y))
    }
}

struct GlyphRasterizerCore {
    font_system: FontSystem,
    swash_cache: SwashCache,
    atlas_pixels: Vec<u8>,
    atlas_width: u32,
    atlas_height: u32,
    packer: AtlasRectPacker,
    entries: HashMap<CacheKey, Option<AtlasGlyphEntry>>,
    atlas_dirty: bool,
}

impl GlyphRasterizerCore {
    fn ensure_rasterized(&mut self, cache_key: CacheKey) -> Option<AtlasGlyphEntry> {
        if let Some(&cached) = self.entries.get(&cache_key) {
            return cached;
        }
        let image = self
            .swash_cache
            .get_image_uncached(&mut self.font_system, cache_key)?;
        let width = image.placement.width;
        let height = image.placement.height;
        if width == 0 || height == 0 {
            self.entries.insert(cache_key, None);
            return None;
        }
        let (atlas_x, atlas_y) = self.packer.allocate(width, height)?;
        blit_glyph_image(BlitTarget {
            atlas_pixels: &mut self.atlas_pixels,
            atlas_width: self.atlas_width,
            dst_x: atlas_x,
            dst_y: atlas_y,
            width,
            height,
            content: image.content,
            src_data: &image.data,
        });
        self.atlas_dirty = true;

        let inv_w = 1.0 / (self.atlas_width as f32);
        let inv_h = 1.0 / (self.atlas_height as f32);
        let entry = AtlasGlyphEntry {
            uv_rect: [
                (atlas_x as f32) * inv_w,
                (atlas_y as f32) * inv_h,
                ((atlas_x + width) as f32) * inv_w,
                ((atlas_y + height) as f32) * inv_h,
            ],
            width,
            height,
            left: image.placement.left,
            top: image.placement.top,
        };
        self.entries.insert(cache_key, Some(entry));
        Some(entry)
    }
}

/// Deterministic CPU font shaper and RGBA8 GPU atlas texture cache for UI text runs.
///
/// Embeds a bundled sans font so headless and cross-platform golden tests produce identical
/// glyph shaping without depending on host operating system font discovery.
pub struct UiGlyphAtlasCache {
    core: GlyphRasterizerCore,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    scratch_buffer: Buffer,
}

impl UiGlyphAtlasCache {
    /// Creates a new glyph atlas cache backed by an initialized `Rgba8Unorm` GPU texture.
    ///
    /// Loads the deterministic bundled font database and pre-allocates a zeroed RGBA8 atlas
    /// surface ready for incremental glyph uploads.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, atlas_size: u32) -> Self {
        let size = atlas_size.clamp(128, 4096);
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(Arc::new(BUNDLED_SANS_FONT)));
        let mut font_system = FontSystem::new_with_locale_and_db("en-US".to_string(), db);
        let scratch_buffer = Buffer::new(&mut font_system, Metrics::new(16.0, 20.0));

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ae_ui_glyph_atlas"),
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
        let atlas_pixels = vec![0_u8; (size as usize) * (size as usize) * 4];
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas_pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size * 4),
                rows_per_image: Some(size),
            },
            wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
        );

        Self {
            core: GlyphRasterizerCore {
                font_system,
                swash_cache: SwashCache::new(),
                atlas_pixels,
                atlas_width: size,
                atlas_height: size,
                packer: AtlasRectPacker::new(size, size),
                entries: HashMap::with_capacity(256),
                atlas_dirty: false,
            },
            texture,
            view,
            scratch_buffer,
        }
    }

    /// Loads additional TrueType/OpenType font bytes into the internal shaping database.
    pub fn load_font_bytes(&mut self, bytes: Vec<u8>) {
        self.core.font_system.db_mut().load_font_data(bytes);
    }

    /// Returns the atlas dimensions `[width, height]` in texels.
    #[must_use]
    pub const fn atlas_extent(&self) -> [u32; 2] {
        [self.core.atlas_width, self.core.atlas_height]
    }

    /// Returns a reference to the GPU texture view backing the glyph atlas.
    #[must_use]
    pub const fn texture_view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Uploads modified atlas texels to the GPU queue if any new glyphs were rasterized.
    ///
    /// Returns `true` when a GPU transfer was issued.
    pub fn flush_atlas_if_dirty(&mut self, queue: &wgpu::Queue) -> bool {
        if !self.core.atlas_dirty {
            return false;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &self.core.atlas_pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.core.atlas_width * 4),
                rows_per_image: Some(self.core.atlas_height),
            },
            wgpu::Extent3d {
                width: self.core.atlas_width,
                height: self.core.atlas_height,
                depth_or_array_layers: 1,
            },
        );
        self.core.atlas_dirty = false;
        true
    }

    /// Shapes a resolved text run into GPU-ready glyph quads and inline icon slots.
    ///
    /// Appends emitted geometry directly into `out_glyphs` and `out_icons` without intermediate
    /// heap allocations. Invalid bounds, non-positive font sizes, and empty runs are ignored.
    pub fn shape_text_run(
        &mut self,
        run: &ResolvedUiTextRun,
        effective_alpha: f32,
        raster_scale: f32,
        out_glyphs: &mut Vec<UiGlyphQuad>,
        out_icons: &mut Vec<UiInlineIconPlacement>,
    ) {
        if !run_inputs_valid(run, effective_alpha) {
            return;
        }
        let scale = sanitize_raster_scale(raster_scale);
        let font_size = run.font_size.max(1.0);
        let line_height = (font_size * 1.25).max(font_size + 2.0);
        let max_width = run.bounds.width().max(1.0);
        let max_height = run.bounds.height().max(line_height);
        let cosmic_align = map_alignment(run.alignment);

        self.scratch_buffer
            .set_metrics(Metrics::new(font_size, line_height));
        self.scratch_buffer.set_wrap(Wrap::Word);
        self.scratch_buffer
            .set_size(Some(max_width), Some(max_height));
        let attrs = Attrs::new().family(Family::SansSerif);
        self.scratch_buffer
            .set_text(&run.text, &attrs, Shaping::Advanced, Some(cosmic_align));
        self.scratch_buffer
            .shape_until_scroll(&mut self.core.font_system, false);

        let line_count = self.scratch_buffer.layout_runs().count();
        let block_height = (line_count as f32) * line_height;
        let vertical_offset = ((run.bounds.height() - block_height) * 0.5).max(0.0);
        let run_origin_x = run.bounds.min_x;
        let run_origin_y = run.bounds.min_y;
        let mut placed_icon_mask: u64 = 0;
        let mut shaped_lines_empty = true;

        for layout_run in self.scratch_buffer.layout_runs() {
            shaped_lines_empty = false;
            let baseline_y = run_origin_y + vertical_offset + layout_run.line_y;
            for glyph in layout_run.glyphs {
                let char_idx = char_index_for_byte(&run.text, glyph.start);
                if handle_inline_slot(
                    &InlineSlotArgs {
                        run,
                        glyph,
                        char_idx,
                        run_origin_x,
                        baseline_y,
                        effective_alpha,
                    },
                    &mut placed_icon_mask,
                    out_icons,
                ) {
                    continue;
                }
                let glyph_alpha = modulated_glyph_alpha(run, char_idx, effective_alpha);
                if glyph_alpha <= 0.0005 {
                    continue;
                }
                let glyph_offset = per_glyph_offset(run, char_idx);
                let physical = glyph.physical(
                    (
                        (run_origin_x + glyph_offset[0]) * scale,
                        (vertical_offset + run_origin_y + glyph_offset[1]) * scale,
                    ),
                    scale,
                );
                let Some(entry) = self.core.ensure_rasterized(physical.cache_key) else {
                    continue;
                };
                let gx = (physical.x + entry.left) as f32 / scale;
                let gy = ((layout_run.line_y * scale).round() as i32 + physical.y - entry.top)
                    as f32
                    / scale;
                out_glyphs.push(UiGlyphQuad {
                    bounds: [
                        gx,
                        gy,
                        entry.width as f32 / scale,
                        entry.height as f32 / scale,
                    ],
                    uv_rect: entry.uv_rect,
                    color: [run.color[0], run.color[1], run.color[2], glyph_alpha],
                });
            }
        }

        append_fallback_icons(
            run,
            effective_alpha,
            shaped_lines_empty,
            vertical_offset,
            placed_icon_mask,
            out_icons,
        );
    }
}

fn run_inputs_valid(run: &ResolvedUiTextRun, effective_alpha: f32) -> bool {
    if run.text.is_empty() && run.inline_icons.is_empty() {
        return false;
    }
    if !effective_alpha.is_finite() || effective_alpha <= 0.0005 {
        return false;
    }
    if !run.font_size.is_finite() || run.font_size <= 0.0 {
        return false;
    }
    rect_is_positive_finite(run.bounds)
}

fn rect_is_positive_finite(rect: UiRect) -> bool {
    rect.min_x.is_finite()
        && rect.min_y.is_finite()
        && rect.max_x.is_finite()
        && rect.max_y.is_finite()
        && rect.width() > 0.0
        && rect.height() > 0.0
}

const fn sanitize_raster_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale >= 0.5 && scale <= 4.0 {
        scale
    } else if scale.is_finite() && scale > 4.0 {
        4.0
    } else {
        1.0
    }
}

const fn map_alignment(align: UiTextAlignment) -> Align {
    match align {
        UiTextAlignment::Left => Align::Left,
        UiTextAlignment::Center => Align::Center,
        UiTextAlignment::Right => Align::Right,
    }
}

fn char_index_for_byte(text: &str, byte_idx: usize) -> usize {
    let clamped = byte_idx.min(text.len());
    let safe_end = text
        .char_indices()
        .take_while(|&(idx, _)| idx <= clamped)
        .last()
        .map_or(0, |(idx, _)| if idx == clamped { clamped } else { idx });
    text.get(..safe_end)
        .map_or(0, |slice| slice.chars().count())
}

fn per_glyph_offset(run: &ResolvedUiTextRun, char_idx: usize) -> [f32; 2] {
    let offset = run
        .glyph_offsets
        .get(char_idx)
        .copied()
        .unwrap_or([0.0, 0.0]);
    [
        if offset[0].is_finite() {
            offset[0]
        } else {
            0.0
        },
        if offset[1].is_finite() {
            offset[1]
        } else {
            0.0
        },
    ]
}

fn modulated_glyph_alpha(run: &ResolvedUiTextRun, char_idx: usize, effective_alpha: f32) -> f32 {
    let per_glyph = run.glyph_alphas.get(char_idx).copied().unwrap_or(1.0);
    let safe_glyph = if per_glyph.is_finite() {
        per_glyph.clamp(0.0, 1.0)
    } else {
        1.0
    };
    (run.color[3].clamp(0.0, 1.0)) * effective_alpha.clamp(0.0, 1.0) * safe_glyph
}

struct InlineSlotArgs<'a> {
    run: &'a ResolvedUiTextRun,
    glyph: &'a LayoutGlyph,
    char_idx: usize,
    run_origin_x: f32,
    baseline_y: f32,
    effective_alpha: f32,
}

fn handle_inline_slot(
    args: &InlineSlotArgs<'_>,
    placed_icon_mask: &mut u64,
    out_icons: &mut Vec<UiInlineIconPlacement>,
) -> bool {
    let starts_with_slot = args
        .run
        .text
        .get(args.glyph.start..)
        .is_some_and(|tail| tail.starts_with(INLINE_SLOT_CHAR));
    let mut matched = false;
    for (idx, icon) in args.run.inline_icons.iter().enumerate() {
        if icon.glyph_index == args.char_idx {
            let size = if icon.size_px.is_finite() && icon.size_px > 0.0 {
                icon.size_px
            } else {
                args.run.font_size.max(8.0)
            };
            let icon_alpha = (icon.tint[3].clamp(0.0, 1.0)) * args.effective_alpha.clamp(0.0, 1.0);
            let x = args.run_origin_x + args.glyph.x;
            let y = args.baseline_y - size * 0.8;
            out_icons.push(UiInlineIconPlacement {
                bounds: [x, y, size, size],
                texture_id: icon.texture_id,
                tint: [icon.tint[0], icon.tint[1], icon.tint[2], icon_alpha],
            });
            if idx < 64 {
                *placed_icon_mask |= 1_u64 << idx;
            }
            matched = true;
        }
    }
    starts_with_slot || matched
}

fn append_fallback_icons(
    run: &ResolvedUiTextRun,
    effective_alpha: f32,
    shaped_lines_empty: bool,
    vertical_offset: f32,
    placed_icon_mask: u64,
    out_icons: &mut Vec<UiInlineIconPlacement>,
) {
    let mut cursor_x = run.bounds.min_x;
    let top_y = if shaped_lines_empty {
        run.bounds.min_y + ((run.bounds.height() - run.font_size).max(0.0) * 0.5)
    } else {
        run.bounds.min_y + vertical_offset
    };
    for (idx, icon) in run.inline_icons.iter().enumerate() {
        let already_placed = idx < 64 && (placed_icon_mask & (1_u64 << idx)) != 0;
        if already_placed {
            continue;
        }
        let size = if icon.size_px.is_finite() && icon.size_px > 0.0 {
            icon.size_px
        } else {
            run.font_size.max(8.0)
        };
        let icon_alpha = (icon.tint[3].clamp(0.0, 1.0)) * effective_alpha.clamp(0.0, 1.0);
        out_icons.push(UiInlineIconPlacement {
            bounds: [cursor_x, top_y, size, size],
            texture_id: icon.texture_id,
            tint: [icon.tint[0], icon.tint[1], icon.tint[2], icon_alpha],
        });
        cursor_x += size + 2.0;
    }
}

struct BlitTarget<'a> {
    atlas_pixels: &'a mut [u8],
    atlas_width: u32,
    dst_x: u32,
    dst_y: u32,
    width: u32,
    height: u32,
    content: SwashContent,
    src_data: &'a [u8],
}

fn blit_glyph_image(target: BlitTarget<'_>) {
    let stride = (target.atlas_width as usize) * 4;
    for row in 0..target.height as usize {
        for col in 0..target.width as usize {
            let dst_off =
                (target.dst_y as usize + row) * stride + (target.dst_x as usize + col) * 4;
            let pixel_idx = row * (target.width as usize) + col;
            let rgba = match target.content {
                SwashContent::Mask => {
                    let a = target.src_data.get(pixel_idx).copied().unwrap_or(0);
                    [255, 255, 255, a]
                }
                SwashContent::SubpixelMask => {
                    let off = pixel_idx * 4;
                    let r = u16::from(target.src_data.get(off).copied().unwrap_or(0));
                    let g = u16::from(target.src_data.get(off + 1).copied().unwrap_or(0));
                    let b = u16::from(target.src_data.get(off + 2).copied().unwrap_or(0));
                    let avg = ((r + g + b) / 3) as u8;
                    [255, 255, 255, avg]
                }
                SwashContent::Color => {
                    let off = pixel_idx * 4;
                    [
                        target.src_data.get(off).copied().unwrap_or(0),
                        target.src_data.get(off + 1).copied().unwrap_or(0),
                        target.src_data.get(off + 2).copied().unwrap_or(0),
                        target.src_data.get(off + 3).copied().unwrap_or(0),
                    ]
                }
            };
            if let Some(dst_slice) = target.atlas_pixels.get_mut(dst_off..dst_off + 4) {
                dst_slice.copy_from_slice(&rgba);
            }
        }
    }
}
