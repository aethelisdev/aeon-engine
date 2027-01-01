// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dual-mode UI glyph cache combining a hinted bitmap atlas (`<= 28px`), an MTSDF vector atlas
//! (`> 28px`, rotated, `WorldSpace`, or outline/underlay effects), dynamic LRU shelf eviction,
//! and a bounded [`ShapedTextCache`].

use ae_ui_reactive::ResolvedUiTextRun;
use cosmic_text::{CacheKey, SwashCache};

use crate::unified_renderer::atlas_allocator::AtlasAllocatorStats;
use crate::unified_renderer::glyph_atlas_host::{AtlasPlane, GlyphRasterizerHost};
use crate::unified_renderer::msdf_generator::MSDF_REFERENCE_FONT_SIZE;
use crate::unified_renderer::text_advanced_shape::{
    InlineWidgetPlacementSpec, append_fallback_icons, apply_glyphs_on_path, build_ruby_overlay_run,
    collect_inline_widget_placements, modulated_glyph_alpha, per_glyph_offset, record_inline_icons,
};
use crate::unified_renderer::text_layout_cache::{
    CachedShapedGlyph, DEFAULT_SHAPED_TEXT_CACHE_CAPACITY, ShapedTextCache, ShapedTextCacheStats,
};
use crate::unified_renderer::text_measurer::create_bundled_font_system;
use crate::unified_renderer::texture_registry::{
    GLYPH_ATLAS_TEXTURE_INDEX, GLYPH_MSDF_ATLAS_INDEX,
};

/// Default square dimension in texels for each dynamic GPU glyph atlas.
pub const DEFAULT_GLYPH_ATLAS_SIZE: u32 = 1024;

/// Maximum effective logical-times-scale pixel size eligible for the hinted bitmap cache.
pub const MSDF_FONT_SIZE_THRESHOLD_PX: f32 = 28.0;

/// Active glyph rasterization contract selected per text run cleanly from geometry and effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiGlyphRenderMode {
    /// Crisp subpixel-hinted coverage bitmap for unrotated screen text `<= 28px`.
    HintedBitmap,
    /// Scale-invariant 4-channel MTSDF tiles for `> 28px`, rotated, `WorldSpace`, or outlined text.
    Msdf,
}

/// Configuration customizing atlas texture dimensions and shaped text cache capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiGlyphCacheConfig {
    /// Square texture dimension for the hinted bitmap atlas (`128..=4096`, or `64..=4096` in tests).
    pub bitmap_atlas_size: u32,
    /// Square texture dimension for the vector MTSDF atlas (`64..=4096`).
    pub msdf_atlas_size: u32,
    /// Maximum number of paragraphs stored in the [`ShapedTextCache`].
    pub shaped_cache_capacity: usize,
}

impl Default for UiGlyphCacheConfig {
    fn default() -> Self {
        Self {
            bitmap_atlas_size: DEFAULT_GLYPH_ATLAS_SIZE,
            msdf_atlas_size: DEFAULT_GLYPH_ATLAS_SIZE,
            shaped_cache_capacity: DEFAULT_SHAPED_TEXT_CACHE_CAPACITY,
        }
    }
}

/// Contextual render transforms passed when resolving glyph mode and emission passes for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextRunShapeSpec {
    /// Effective ancestor opacity `[0.0..=1.0]`.
    pub alpha: f32,
    /// Framebuffer DPI scale factor.
    pub raster_scale: f32,
    /// `true` when any ancestor layer introduces rotation or shear.
    pub is_rotated_or_skewed: bool,
    /// `true` when the owning canvas projects in 3D `WorldSpace`.
    pub is_world_space: bool,
    /// When `false` (e.g., [`ae_ui_core::UiQualityTier::Low`]), drops shadow & underlay passes.
    pub enable_shadows: bool,
}

/// Combined diagnostics covering bitmap atlas, MSDF atlas, and shaped paragraph cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UiGlyphCacheStats {
    /// Shelf occupancy & LRU eviction counters for the hinted bitmap atlas.
    pub bitmap_atlas: AtlasAllocatorStats,
    /// Shelf occupancy & LRU eviction counters for the MTSDF atlas.
    pub msdf_atlas: AtlasAllocatorStats,
    /// Hit/miss/eviction metrics for the shaped text paragraph cache.
    pub shaped_text: ShapedTextCacheStats,
}

/// Positioned glyph quad emitted for either HintedBitmap or MTSDF rendering (fill, outline,
/// shadow, or underlay).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiGlyphQuad {
    /// Target dense texture slot (`GLYPH_ATLAS_TEXTURE_INDEX` or `GLYPH_MSDF_ATLAS_INDEX`).
    pub texture_slot: u32,
    /// Logical destination rectangle `[x, y, width, height]`.
    pub bounds: [f32; 4],
    /// Normalized atlas UV coordinates `[u_min, v_min, u_max, v_max]`.
    pub uv_rect: [f32; 4],
    /// Primary RGBA color (fill, shadow, or underlay tint after opacity modulation).
    pub color: [f32; 4],
    /// Optional MSDF outline stroke RGBA color (`[0; 4]` when unused).
    pub outline_color: [f32; 4],
    /// Shader vertex mode encoded in `rect_half_ext`: `[0, 0]` bitmap, `[-1, 0]` MSDF, `[-2, 0]` soft shadow/underlay.
    pub mode_flag: [f32; 2],
    /// Shader parameters: `[unit_range_u, unit_range_v, outline_or_dilate, softness]`.
    pub sdf_params: [f32; 4],
    /// Local glyph rotation in radians around its quad center (populated by `apply_glyphs_on_path`).
    pub rotation_rad: f32,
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

#[derive(Default)]
struct GlyphEffectBuckets {
    underlays: Vec<UiGlyphQuad>,
    shadows: Vec<UiGlyphQuad>,
    mains: Vec<UiGlyphQuad>,
}

impl GlyphEffectBuckets {
    fn clear(&mut self) {
        self.underlays.clear();
        self.shadows.clear();
        self.mains.clear();
    }

    fn flush_ordered(&self, out_glyphs: &mut Vec<UiGlyphQuad>) {
        out_glyphs.extend_from_slice(&self.underlays);
        out_glyphs.extend_from_slice(&self.shadows);
        out_glyphs.extend_from_slice(&self.mains);
    }
}

/// Evaluates whether a shaped text run uses hinted bitmap caching or MSDF distance rendering.
#[must_use]
pub fn select_glyph_render_mode(
    run: &ResolvedUiTextRun,
    spec: TextRunShapeSpec,
) -> UiGlyphRenderMode {
    let scale = sanitize_raster_scale(spec.raster_scale);
    let effective_px = run.font_size * scale;
    if effective_px > MSDF_FONT_SIZE_THRESHOLD_PX
        || spec.is_rotated_or_skewed
        || spec.is_world_space
        || run.effects.requires_msdf()
    {
        UiGlyphRenderMode::Msdf
    } else {
        UiGlyphRenderMode::HintedBitmap
    }
}

/// Dual-atlas glyph cache and text layout coordinator for [`crate::unified_renderer::renderer::UnifiedUiRenderer`].
pub struct UiGlyphAtlasCache {
    raster: GlyphRasterizerHost,
    layout_cache: ShapedTextCache,
    buckets: GlyphEffectBuckets,
    inline_widgets: Vec<ae_ui_core::InlineWidgetSpan>,
    ruby_annotations: Vec<ae_ui_core::RubyAnnotation>,
    text_path: Option<(ae_ui_core::ArcLengthPath, f32)>,
    system_fonts_loaded: bool,
}

impl UiGlyphAtlasCache {
    /// Creates dual hinted bitmap + MTSDF atlases with default production dimensions.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, atlas_size: u32) -> Self {
        Self::with_config(
            device,
            queue,
            UiGlyphCacheConfig {
                bitmap_atlas_size: atlas_size,
                msdf_atlas_size: atlas_size,
                shaped_cache_capacity: DEFAULT_SHAPED_TEXT_CACHE_CAPACITY,
            },
        )
    }

    /// Creates dual hinted bitmap + MTSDF atlases with explicit sizing for testing or tiers.
    #[must_use]
    pub fn with_config(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        config: UiGlyphCacheConfig,
    ) -> Self {
        let mut font_system = create_bundled_font_system();
        let layout_cache = ShapedTextCache::new(&mut font_system, config.shaped_cache_capacity);
        let bitmap_plane = AtlasPlane::new(
            device,
            queue,
            "ae_ui_bitmap_glyph_atlas",
            config.bitmap_atlas_size,
        );
        let msdf_plane = AtlasPlane::new(
            device,
            queue,
            "ae_ui_msdf_glyph_atlas",
            config.msdf_atlas_size,
        );
        Self {
            raster: GlyphRasterizerHost {
                font_system,
                swash_cache: SwashCache::new(),
                bitmap_plane,
                msdf_plane,
            },
            layout_cache,
            buckets: GlyphEffectBuckets::default(),
            inline_widgets: Vec::new(),
            ruby_annotations: Vec::new(),
            text_path: None,
            system_fonts_loaded: false,
        }
    }

    /// Advances LRU frame stamps across bitmap, MSDF, and shaped text caches prior to pass build.
    pub fn begin_frame(&mut self) {
        self.raster.bitmap_plane.allocator.begin_frame();
        self.raster.msdf_plane.allocator.begin_frame();
        self.layout_cache.begin_frame();
    }

    /// Loads additional TrueType/OpenType font bytes and clears stale shaped paragraph caches.
    pub fn load_font_bytes(&mut self, bytes: Vec<u8>) {
        self.raster.font_system.db_mut().load_font_data(bytes);
        self.layout_cache.clear();
    }

    /// Non-blocking variant of [`Self::load_system_fonts`].
    ///
    /// Returns `None` while the background OS font cache is still populating so render frames
    /// never block waiting for filesystem traversal.
    pub fn try_load_system_fonts(&mut self) -> Option<usize> {
        if self.system_fonts_loaded {
            return Some(0);
        }
        let added = crate::unified_renderer::text_measurer::try_load_system_fonts_into_db(
            self.raster.font_system.db_mut(),
        )?;
        self.system_fonts_loaded = true;
        if added > 0 {
            self.layout_cache.clear();
        }
        Some(added)
    }

    /// Loads cached OS system font metadata once for missing-glyph fallback after bundled faces.
    pub fn load_system_fonts(&mut self) -> usize {
        if self.system_fonts_loaded {
            return 0;
        }
        let added = crate::unified_renderer::text_measurer::load_system_fonts_into_db(
            self.raster.font_system.db_mut(),
        );
        self.system_fonts_loaded = true;
        if added > 0 {
            self.layout_cache.clear();
        }
        added
    }

    /// Loads TrueType/OpenType font bytes and binds the newly registered typeface family name to
    /// `font_id` so `UiDyslexiaFontProfile::preferred_font_id` and `UiText::font_id` can select it.
    pub fn load_font_bytes_with_id(&mut self, font_id: u64, bytes: Vec<u8>) -> Option<String> {
        let db = self.raster.font_system.db_mut();
        let before: std::collections::HashSet<_> = db.faces().map(|f| f.id).collect();
        db.load_font_data(bytes);
        let family_name = db
            .faces()
            .find(|f| !before.contains(&f.id))
            .and_then(|f| f.families.first().map(|(name, _)| name.clone()));
        if let Some(ref name) = family_name {
            self.layout_cache.register_font_family(font_id, name);
        } else {
            self.layout_cache.clear();
        }
        family_name
    }

    /// Configures ordered fallback font family names forwarded to the shaping cache.
    pub fn set_fallback_families(&mut self, families: Vec<String>) {
        self.layout_cache.set_fallback_families(families);
    }

    /// Returns hinted bitmap atlas dimensions `[width, height]`.
    #[must_use]
    pub const fn atlas_extent(&self) -> [u32; 2] {
        self.raster.bitmap_plane.allocator.extent()
    }

    /// Returns MTSDF atlas dimensions `[width, height]`.
    #[must_use]
    pub const fn msdf_atlas_extent(&self) -> [u32; 2] {
        self.raster.msdf_plane.allocator.extent()
    }

    /// Returns the hinted bitmap atlas texture view (`slot 1`).
    #[must_use]
    pub const fn texture_view(&self) -> &wgpu::TextureView {
        &self.raster.bitmap_plane.view
    }

    /// Returns the MTSDF atlas texture view (`slot 2`).
    #[must_use]
    pub const fn msdf_texture_view(&self) -> &wgpu::TextureView {
        &self.raster.msdf_plane.view
    }

    /// Returns aggregate allocation, eviction, and shaping cache telemetry.
    #[must_use]
    pub fn stats(&self) -> UiGlyphCacheStats {
        UiGlyphCacheStats {
            bitmap_atlas: self.raster.bitmap_plane.allocator.stats(),
            msdf_atlas: self.raster.msdf_plane.allocator.stats(),
            shaped_text: self.layout_cache.stats(),
        }
    }

    /// Uploads modified bitmap and/or MSDF atlas texels to the GPU queue cleanly.
    pub fn flush_atlas_if_dirty(&mut self, queue: &wgpu::Queue) -> bool {
        let b = self.raster.bitmap_plane.flush_if_dirty(queue);
        let m = self.raster.msdf_plane.flush_if_dirty(queue);
        b || m
    }

    /// Updates the readability [`ae_ui_core::UiDyslexiaFontProfile`] on the shaped text cache.
    pub fn set_dyslexia_profile(&mut self, profile: ae_ui_core::UiDyslexiaFontProfile) {
        self.layout_cache.set_dyslexia_profile(profile);
    }

    /// Configures OpenType feature overrides (`liga`, `tnum`, `smcp`, etc.) forwarded into shaping.
    pub fn set_opentype_features(&mut self, features: ae_ui_core::UiOpenTypeFeatureSet) {
        self.layout_cache.set_opentype_features(features);
    }

    /// Configures the default variable-font weight axis (`100..=900`) used during shaping.
    pub fn set_default_weight(&mut self, weight: u16) {
        self.layout_cache.set_default_weight(weight);
    }

    /// Configures horizontal vs vertical CJK writing mode applied during shaping.
    pub fn set_writing_mode(&mut self, mode: ae_ui_core::UiWritingMode) {
        self.layout_cache.set_writing_mode(mode);
    }

    /// Configures inline widget reservations preserved alongside shaped text runs.
    pub fn set_inline_widgets(&mut self, spans: Vec<ae_ui_core::InlineWidgetSpan>) {
        self.inline_widgets.clone_from(&spans);
        self.layout_cache.set_inline_widgets(spans);
    }

    /// Configures arc-length curve placement (`Text-on-Path`) for subsequent glyph emissions.
    pub fn set_text_path(&mut self, path: Option<ae_ui_core::ArcLengthPath>, start_distance: f32) {
        self.text_path = path.map(|p| (p, start_distance));
    }

    /// Configures active Ruby/furigana annotations paired cleanly onto matching base text spans.
    pub fn set_ruby_annotations(&mut self, annotations: Vec<ae_ui_core::RubyAnnotation>) {
        self.ruby_annotations = annotations;
    }

    /// Shapes `run` via [`ShapedTextCache`], chooses HintedBitmap vs MSDF mode, and emits
    /// back-to-front underlays, drop shadows, main/outlined glyphs, and inline icon placements.
    pub fn shape_text_run(
        &mut self,
        run: &ResolvedUiTextRun,
        spec: TextRunShapeSpec,
        out_glyphs: &mut Vec<UiGlyphQuad>,
        out_icons: &mut Vec<UiInlineIconPlacement>,
    ) {
        self.shape_text_run_inner(run, spec, true, out_glyphs, out_icons);
    }

    fn shape_text_run_inner(
        &mut self,
        run: &ResolvedUiTextRun,
        spec: TextRunShapeSpec,
        allow_extensions: bool,
        out_glyphs: &mut Vec<UiGlyphQuad>,
        out_icons: &mut Vec<UiInlineIconPlacement>,
    ) {
        if !run_inputs_valid(run, spec.alpha) {
            return;
        }
        let scale = sanitize_raster_scale(spec.raster_scale);
        let mode = select_glyph_render_mode(run, spec);
        let start_glyph_idx = out_glyphs.len();
        let shaped = self
            .layout_cache
            .get_or_shape(&mut self.raster.font_system, run);

        let vertical_offset = ((run.bounds.height() - shaped.block_height) * 0.5).max(0.0);
        let run_origin_x = run.bounds.min_x;
        let run_origin_y = run.bounds.min_y;
        let mut placed_icon_mask: u64 = 0;
        self.buckets.clear();

        if allow_extensions && !self.inline_widgets.is_empty() {
            collect_inline_widget_placements(
                &self.inline_widgets,
                &shaped.glyphs,
                InlineWidgetPlacementSpec {
                    run_origin_x,
                    run_origin_y,
                    vertical_offset,
                    font_size: run.font_size,
                    layer_alpha: spec.alpha,
                },
                out_icons,
            );
        }

        for glyph in &shaped.glyphs {
            let baseline_y = run_origin_y + vertical_offset + glyph.line_y;
            if glyph.is_inline_slot {
                record_inline_icons(
                    run,
                    glyph,
                    run_origin_x,
                    baseline_y,
                    spec.alpha,
                    &mut placed_icon_mask,
                    out_icons,
                );
                continue;
            }
            let glyph_alpha = modulated_glyph_alpha(run, glyph.char_index, spec.alpha);
            if glyph_alpha <= 0.0005 {
                continue;
            }
            let glyph_offset = per_glyph_offset(run, glyph.char_index);
            // Color-emoji glyphs (COLR/CBDT/sbix) always rasterize through the RGBA bitmap plane
            // so multi-color pixels are never flattened into single-channel MSDF outline distances.
            let effective_mode = if glyph.is_color_emoji {
                UiGlyphRenderMode::HintedBitmap
            } else {
                mode
            };
            match effective_mode {
                UiGlyphRenderMode::HintedBitmap => emit_bitmap_glyph(
                    &mut self.raster,
                    run,
                    glyph,
                    BitmapEmitOrigin {
                        run_origin_x,
                        run_origin_y,
                        vertical_offset,
                        baseline_y,
                        glyph_offset,
                        glyph_alpha,
                        layer_alpha: spec.alpha,
                        scale,
                        enable_shadows: spec.enable_shadows,
                    },
                    &mut self.buckets,
                ),
                UiGlyphRenderMode::Msdf => {
                    if !emit_msdf_glyph(
                        &mut self.raster,
                        run,
                        glyph,
                        MsdfEmitOrigin {
                            run_origin_x,
                            baseline_y,
                            glyph_offset,
                            glyph_alpha,
                            layer_alpha: spec.alpha,
                            enable_shadows: spec.enable_shadows,
                        },
                        &mut self.buckets,
                    ) {
                        emit_bitmap_glyph(
                            &mut self.raster,
                            run,
                            glyph,
                            BitmapEmitOrigin {
                                run_origin_x,
                                run_origin_y,
                                vertical_offset,
                                baseline_y,
                                glyph_offset,
                                glyph_alpha,
                                layer_alpha: spec.alpha,
                                scale,
                                enable_shadows: spec.enable_shadows,
                            },
                            &mut self.buckets,
                        );
                    }
                }
            }
        }

        self.buckets.flush_ordered(out_glyphs);
        append_fallback_icons(
            run,
            spec.alpha,
            shaped.empty_lines,
            vertical_offset,
            placed_icon_mask,
            out_icons,
        );
        if allow_extensions {
            if let Some((ref path, start_distance)) = self.text_path
                && out_glyphs.len() > start_glyph_idx
            {
                let _ =
                    apply_glyphs_on_path(&mut out_glyphs[start_glyph_idx..], path, start_distance);
            }
            if !self.ruby_annotations.is_empty() {
                let rubies: Vec<_> = self
                    .ruby_annotations
                    .iter()
                    .filter_map(|ann| {
                        run.text.find(&ann.base_text).and_then(|byte_pos| {
                            let char_pos = run.text[..byte_pos].chars().count();
                            build_ruby_overlay_run(
                                run,
                                ann,
                                char_pos,
                                &shaped.glyphs,
                                run_origin_x,
                                run_origin_y,
                                vertical_offset,
                            )
                        })
                    })
                    .collect();
                for ruby_run in &rubies {
                    let ruby_start = out_glyphs.len();
                    self.shape_text_run_inner(ruby_run, spec, false, out_glyphs, out_icons);
                    if let Some((ref path, start_distance)) = self.text_path
                        && out_glyphs.len() > ruby_start
                    {
                        let _ = apply_glyphs_on_path(
                            &mut out_glyphs[ruby_start..],
                            path,
                            start_distance,
                        );
                    }
                }
            }
        }
    }
}

struct BitmapEmitOrigin {
    run_origin_x: f32,
    run_origin_y: f32,
    vertical_offset: f32,
    baseline_y: f32,
    glyph_offset: [f32; 2],
    glyph_alpha: f32,
    layer_alpha: f32,
    scale: f32,
    enable_shadows: bool,
}

fn emit_bitmap_glyph(
    raster: &mut GlyphRasterizerHost,
    run: &ResolvedUiTextRun,
    glyph: &CachedShapedGlyph,
    origin: BitmapEmitOrigin,
    buckets: &mut GlyphEffectBuckets,
) {
    let x_shift = glyph.font_size * glyph.x_offset;
    let y_shift = glyph.font_size * glyph.y_offset;
    let (cache_key, px, py) = CacheKey::new(
        glyph.font_id,
        glyph.glyph_id,
        glyph.font_size * origin.scale,
        (
            (glyph.x + x_shift).mul_add(
                origin.scale,
                (origin.run_origin_x + origin.glyph_offset[0]) * origin.scale,
            ),
            ((glyph.y - y_shift).mul_add(
                origin.scale,
                (origin.vertical_offset + origin.run_origin_y + origin.glyph_offset[1])
                    * origin.scale,
            ))
            .trunc(),
        ),
        glyph.font_weight,
        glyph.cache_key_flags,
    );
    let Some(entry) = raster.ensure_bitmap(cache_key) else {
        return;
    };
    let gx = (px + entry.meta.left) as f32 / origin.scale;
    let gy =
        ((glyph.line_y * origin.scale).round() as i32 + py - entry.meta.top) as f32 / origin.scale;
    let gw = (entry.width as f32) / origin.scale;
    let gh = (entry.height as f32) / origin.scale;
    let _ = origin.baseline_y;

    if origin.enable_shadows
        && let Some(sc) = run.shadow_color
    {
        let sa = (sc[3].clamp(0.0, 1.0)) * origin.layer_alpha.clamp(0.0, 1.0);
        if sa > 0.0005 {
            buckets.shadows.push(UiGlyphQuad {
                texture_slot: GLYPH_ATLAS_TEXTURE_INDEX,
                bounds: [
                    gx + run.effects.shadow_offset[0],
                    gy + run.effects.shadow_offset[1],
                    gw,
                    gh,
                ],
                uv_rect: entry.uv_rect,
                color: [sc[0], sc[1], sc[2], sa],
                outline_color: [0.0; 4],
                // [1.0, 0.0] keeps shader.wgsl in bitmap branch (y == 0) while letting
                // paint_effects.wgsl preserve shadow tint instead of replacing it with gradient.
                mode_flag: [1.0, 0.0],
                sdf_params: [0.0; 4],
                rotation_rad: 0.0,
            });
        }
    }

    let is_color = entry.meta.is_color;
    let (main_color, main_mode) = if is_color {
        ([1.0, 1.0, 1.0, origin.glyph_alpha], [2.0, 0.0])
    } else {
        (
            [run.color[0], run.color[1], run.color[2], origin.glyph_alpha],
            [0.0, 0.0],
        )
    };
    buckets.mains.push(UiGlyphQuad {
        texture_slot: GLYPH_ATLAS_TEXTURE_INDEX,
        bounds: [gx, gy, gw, gh],
        uv_rect: entry.uv_rect,
        color: main_color,
        outline_color: [0.0; 4],
        mode_flag: main_mode,
        sdf_params: [0.0; 4],
        rotation_rad: 0.0,
    });
}

struct MsdfEmitOrigin {
    run_origin_x: f32,
    baseline_y: f32,
    glyph_offset: [f32; 2],
    glyph_alpha: f32,
    layer_alpha: f32,
    enable_shadows: bool,
}

fn emit_msdf_glyph(
    raster: &mut GlyphRasterizerHost,
    run: &ResolvedUiTextRun,
    glyph: &CachedShapedGlyph,
    origin: MsdfEmitOrigin,
    buckets: &mut GlyphEffectBuckets,
) -> bool {
    let Some(entry) = raster.ensure_msdf(glyph) else {
        return false;
    };
    let [atlas_w, atlas_h] = raster.msdf_plane.allocator.extent();
    let em_scale = glyph.font_size / MSDF_REFERENCE_FONT_SIZE;
    let x_shift = glyph.font_size * glyph.x_offset;
    let y_shift = glyph.font_size * glyph.y_offset;
    let gx = origin.run_origin_x
        + glyph.x
        + x_shift
        + origin.glyph_offset[0]
        + entry.meta.outline_left * em_scale;
    let gy =
        origin.baseline_y - y_shift + origin.glyph_offset[1] - entry.meta.outline_top * em_scale;
    let gw = (entry.meta.outline_width * em_scale).max(1e-3);
    let gh = (entry.meta.outline_height * em_scale).max(1e-3);
    let unit_u = entry.meta.px_range / (atlas_w as f32);
    let unit_v = entry.meta.px_range / (atlas_h as f32);

    let uc = run.effects.underlay_color;
    let ua = if origin.enable_shadows {
        (uc[3].clamp(0.0, 1.0)) * origin.layer_alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if ua > 0.0005 && (run.effects.underlay_dilate > 0.0 || run.effects.underlay_softness > 0.0) {
        buckets.underlays.push(UiGlyphQuad {
            texture_slot: GLYPH_MSDF_ATLAS_INDEX,
            bounds: [
                gx + run.effects.underlay_offset[0],
                gy + run.effects.underlay_offset[1],
                gw,
                gh,
            ],
            uv_rect: entry.uv_rect,
            color: [uc[0], uc[1], uc[2], ua],
            outline_color: [0.0; 4],
            mode_flag: [-2.0, 0.0],
            sdf_params: [
                unit_u,
                unit_v,
                run.effects.underlay_dilate.clamp(0.0, 0.45),
                run.effects.underlay_softness.max(0.75),
            ],
            rotation_rad: 0.0,
        });
    }

    if origin.enable_shadows
        && let Some(sc) = run.shadow_color
    {
        let sa = (sc[3].clamp(0.0, 1.0)) * origin.layer_alpha.clamp(0.0, 1.0);
        if sa > 0.0005 {
            buckets.shadows.push(UiGlyphQuad {
                texture_slot: GLYPH_MSDF_ATLAS_INDEX,
                bounds: [
                    gx + run.effects.shadow_offset[0],
                    gy + run.effects.shadow_offset[1],
                    gw,
                    gh,
                ],
                uv_rect: entry.uv_rect,
                color: [sc[0], sc[1], sc[2], sa],
                outline_color: [0.0; 4],
                mode_flag: [-2.0, 0.0],
                sdf_params: [unit_u, unit_v, 0.0, run.effects.shadow_softness.max(0.5)],
                rotation_rad: 0.0,
            });
        }
    }

    let texels_per_logical = (entry.width as f32) / gw;
    let outline_norm = if run.effects.outline_width > 0.0 && run.effects.outline_color[3] > 0.0005 {
        (run.effects.outline_width * texels_per_logical / entry.meta.px_range).clamp(0.0, 0.45)
    } else {
        0.0
    };
    let oc = run.effects.outline_color;
    let oa = (oc[3].clamp(0.0, 1.0)) * origin.layer_alpha.clamp(0.0, 1.0);
    buckets.mains.push(UiGlyphQuad {
        texture_slot: GLYPH_MSDF_ATLAS_INDEX,
        bounds: [gx, gy, gw, gh],
        uv_rect: entry.uv_rect,
        color: [run.color[0], run.color[1], run.color[2], origin.glyph_alpha],
        outline_color: [oc[0], oc[1], oc[2], oa],
        mode_flag: [-1.0, 0.0],
        sdf_params: [unit_u, unit_v, outline_norm, 0.0],
        rotation_rad: 0.0,
    });
    true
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
    run.bounds.min_x.is_finite()
        && run.bounds.min_y.is_finite()
        && run.bounds.max_x.is_finite()
        && run.bounds.max_y.is_finite()
        && run.bounds.width() > 0.0
        && run.bounds.height() > 0.0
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
