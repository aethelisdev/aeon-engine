// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU text rendering pass integrating with WGPU and Glyphon text atlas.

use crate::section::TextSection;
use crate::system::TextSystem;
use glyphon::{
    Cache, Resolution, TextArea, TextAtlas, TextBounds, TextRenderer as GlyphonTextRenderer,
    Viewport,
};

/// GPU text renderer backed by Glyphon and Cosmic-Text.
pub struct TextRenderer {
    text_renderer: GlyphonTextRenderer,
    text_atlas: TextAtlas,
    viewport: Viewport,
    _cache: Cache,
    buffer_indices: Vec<usize>,
    last_resolution: Option<(u32, u32)>,
    has_prepared_text: bool,
}

/// Shared preparation state passed to [`prepare_sections_into_renderer`].
struct PrepareTarget<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    max_right: i32,
    max_bottom: i32,
    zoom: f32,
    text_atlas: &'a mut TextAtlas,
    viewport: &'a Viewport,
}

fn sanitize_zoom(zoom_factor: f32) -> f32 {
    if zoom_factor.is_finite() && zoom_factor > 0.1 {
        zoom_factor
    } else {
        1.0
    }
}

fn prepare_sections_into_renderer(
    target: &mut PrepareTarget<'_>,
    renderer: &mut GlyphonTextRenderer,
    text_system: &mut TextSystem,
    buffer_indices: &mut Vec<usize>,
    sections: &[TextSection<'_>],
) -> bool {
    buffer_indices.clear();
    for section in sections {
        let idx = text_system.shape_text_indexed(
            &section.text,
            crate::system::TextShapeParams {
                font_size: section.font_size * target.zoom,
                line_height: section.line_height * target.zoom,
                bounds_width: section.bounds.width * target.zoom,
                bounds_height: section.bounds.height * target.zoom,
                align: section.align,
                wrap: section.wrap,
            },
        );
        buffer_indices.push(idx);
    }

    let (font_sys, swash_c, shape_entries) = text_system.parts_for_prepare();
    let mut text_areas: Vec<TextArea<'_>> = Vec::with_capacity(sections.len());
    for (sec, &buf_idx) in sections.iter().zip(buffer_indices.iter()) {
        let buf = &shape_entries[buf_idx].value;
        let scaled_bounds_h = sec.bounds.height * target.zoom;
        let scaled_line_h = sec.line_height * target.zoom;
        let line_count = buf.layout_runs().count().max(1) as f32;
        let total_text_h = line_count * scaled_line_h;
        let y_offset = ((scaled_bounds_h - total_text_h) * 0.5).max(0.0);
        let raw_clip = sec.clip_bounds.unwrap_or(sec.bounds);
        let bounds = TextBounds {
            left: (raw_clip.x * target.zoom).clamp(0.0, target.max_right as f32) as i32,
            top: (raw_clip.y * target.zoom).clamp(0.0, target.max_bottom as f32) as i32,
            right: (raw_clip.right() * target.zoom).clamp(0.0, target.max_right as f32) as i32,
            bottom: (raw_clip.bottom() * target.zoom).clamp(0.0, target.max_bottom as f32) as i32,
        };
        if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            continue;
        }
        text_areas.push(TextArea {
            buffer: buf,
            left: (sec.bounds.x * target.zoom).round(),
            top: ((sec.bounds.y * target.zoom) + y_offset).round(),
            scale: 1.0,
            bounds,
            default_color: cosmic_text::Color::rgba(
                (sec.color.r * 255.0) as u8,
                (sec.color.g * 255.0) as u8,
                (sec.color.b * 255.0) as u8,
                (sec.color.a * 255.0) as u8,
            ),
            custom_glyphs: &[],
        });
    }

    if text_areas.is_empty() {
        return false;
    }
    let _ = renderer.prepare(
        target.device,
        target.queue,
        font_sys,
        target.text_atlas,
        target.viewport,
        text_areas,
        swash_c,
    );
    true
}

impl TextRenderer {
    /// Creates a new `TextRenderer` for the given WGPU device, queue, and surface format.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let cache = Cache::new(device);
        let mut text_atlas = TextAtlas::new(device, queue, &cache, target_format);
        let text_renderer = GlyphonTextRenderer::new(
            &mut text_atlas,
            device,
            wgpu::MultisampleState::default(),
            None,
        );
        let viewport = Viewport::new(device, &cache);

        Self {
            text_renderer,
            text_atlas,
            viewport,
            _cache: cache,
            buffer_indices: Vec::with_capacity(128),
            last_resolution: None,
            has_prepared_text: false,
        }
    }

    /// Prepares text buffers and uploads font glyphs to the GPU text atlas.
    ///
    /// `physical_screen_size` defines the physical target framebuffer resolution (e.g. 1920x1080).
    /// `zoom_factor` specifies the active UI scaling factor (e.g. 1.25, 1.50) to render
    /// font glyphs at exact 1:1 physical pixel resolution without magnification blur or distortion.
    ///
    /// Shapes or resolves cached glyph buffers directly inside `text_system` with zero
    /// `cosmic_text::Buffer` cloning.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        text_system: &mut TextSystem,
        physical_screen_size: (u32, u32),
        zoom_factor: f32,
        sections: &[TextSection<'_>],
    ) {
        let width = physical_screen_size.0.max(1);
        let height = physical_screen_size.1.max(1);
        let zoom = sanitize_zoom(zoom_factor);

        if self.last_resolution != Some((width, height)) {
            self.viewport.update(queue, Resolution { width, height });
            self.last_resolution = Some((width, height));
        }

        text_system.begin_prepare_frame();
        let mut target = PrepareTarget {
            device,
            queue,
            max_right: width as i32,
            max_bottom: height as i32,
            zoom,
            text_atlas: &mut self.text_atlas,
            viewport: &self.viewport,
        };
        self.has_prepared_text = prepare_sections_into_renderer(
            &mut target,
            &mut self.text_renderer,
            text_system,
            &mut self.buffer_indices,
            sections,
        );
    }

    /// Renders all prepared text glyphs into the active WGPU render pass.
    pub fn render<'rp>(&'rp self, render_pass: &mut wgpu::RenderPass<'rp>) {
        if !self.has_prepared_text {
            return;
        }
        let _ = self
            .text_renderer
            .render(&self.text_atlas, &self.viewport, render_pass);
    }
}

/// Number of elevation layers supported by interleaved UI text rendering.
const UI_LAYER_COUNT: usize = 6;

/// Per-layer GPU text renderer sharing a single `TextAtlas`, `Cache`, and `Viewport` across
/// all six [`irisui_core::UiLayer`] buckets so quads and text interleave in exact Z-order.
struct PerLayerTextRenderer {
    layer_renderers: [GlyphonTextRenderer; UI_LAYER_COUNT],
    has_layer_text: [bool; UI_LAYER_COUNT],
    text_atlas: TextAtlas,
    viewport: Viewport,
    _cache: Cache,
    buffer_indices: Vec<usize>,
    last_resolution: Option<(u32, u32)>,
}

impl PerLayerTextRenderer {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, target_format: wgpu::TextureFormat) -> Self {
        let cache = Cache::new(device);
        let mut text_atlas = TextAtlas::new(device, queue, &cache, target_format);
        let layer_renderers = std::array::from_fn(|_| {
            GlyphonTextRenderer::new(
                &mut text_atlas,
                device,
                wgpu::MultisampleState::default(),
                None,
            )
        });
        let viewport = Viewport::new(device, &cache);
        Self {
            layer_renderers,
            has_layer_text: [false; UI_LAYER_COUNT],
            text_atlas,
            viewport,
            _cache: cache,
            buffer_indices: Vec::with_capacity(128),
            last_resolution: None,
        }
    }

    fn prepare_by_layer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        text_system: &mut TextSystem,
        physical_screen_size: (u32, u32),
        zoom_factor: f32,
        layers: &[Vec<TextSection<'_>>; UI_LAYER_COUNT],
    ) {
        let width = physical_screen_size.0.max(1);
        let height = physical_screen_size.1.max(1);
        let zoom = sanitize_zoom(zoom_factor);

        if self.last_resolution != Some((width, height)) {
            self.viewport.update(queue, Resolution { width, height });
            self.last_resolution = Some((width, height));
        }

        text_system.begin_prepare_frame();
        let mut target = PrepareTarget {
            device,
            queue,
            max_right: width as i32,
            max_bottom: height as i32,
            zoom,
            text_atlas: &mut self.text_atlas,
            viewport: &self.viewport,
        };
        for (layer_idx, sections) in layers.iter().enumerate() {
            if sections.is_empty() {
                self.has_layer_text[layer_idx] = false;
                continue;
            }
            self.has_layer_text[layer_idx] = prepare_sections_into_renderer(
                &mut target,
                &mut self.layer_renderers[layer_idx],
                text_system,
                &mut self.buffer_indices,
                sections,
            );
        }
    }

    #[inline]
    fn render_layer<'rp>(&'rp self, layer_idx: usize, render_pass: &mut wgpu::RenderPass<'rp>) {
        if !self.has_layer_text[layer_idx] {
            return;
        }
        let _ =
            self.layer_renderers[layer_idx].render(&self.text_atlas, &self.viewport, render_pass);
    }

    fn render_all<'rp>(&'rp self, render_pass: &mut wgpu::RenderPass<'rp>) {
        for layer_idx in 0..UI_LAYER_COUNT {
            self.render_layer(layer_idx, render_pass);
        }
    }
}

/// Two-tier per-layer GPU text renderer isolating static panel labels from high-frequency
/// volatile telemetry and canvas text (`Camera HUD`, `Compass`, live `Stats` readouts).
///
/// Each tier shares one glyph atlas across all six [`irisui_core::UiLayer`] buckets so
/// the surface host can interleave quads and text strictly layer by layer.
pub struct LayeredTextRenderer {
    static_layer: PerLayerTextRenderer,
    volatile_layer: PerLayerTextRenderer,
}

impl LayeredTextRenderer {
    /// Creates a new [`LayeredTextRenderer`] with isolated static and volatile per-layer text tiers.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        Self {
            static_layer: PerLayerTextRenderer::new(device, queue, target_format),
            volatile_layer: PerLayerTextRenderer::new(device, queue, target_format),
        }
    }

    /// Re-prepares the static text tier partitioned by [`irisui_core::UiLayer`].
    pub fn prepare_static_by_layer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        text_system: &mut TextSystem,
        physical_screen_size: (u32, u32),
        zoom_factor: f32,
        layers: &[Vec<TextSection<'_>>; UI_LAYER_COUNT],
    ) {
        self.static_layer.prepare_by_layer(
            device,
            queue,
            text_system,
            physical_screen_size,
            zoom_factor,
            layers,
        );
    }

    /// Re-prepares only the volatile/live text tier partitioned by [`irisui_core::UiLayer`].
    pub fn prepare_volatile_by_layer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        text_system: &mut TextSystem,
        physical_screen_size: (u32, u32),
        zoom_factor: f32,
        layers: &[Vec<TextSection<'_>>; UI_LAYER_COUNT],
    ) {
        self.volatile_layer.prepare_by_layer(
            device,
            queue,
            text_system,
            physical_screen_size,
            zoom_factor,
            layers,
        );
    }

    /// Renders prepared static text belonging to `layer_idx` (`0..6`).
    #[inline]
    pub fn render_static_layer<'rp>(
        &'rp self,
        layer_idx: usize,
        render_pass: &mut wgpu::RenderPass<'rp>,
    ) {
        self.static_layer.render_layer(layer_idx, render_pass);
    }

    /// Renders prepared volatile text belonging to `layer_idx` (`0..6`).
    #[inline]
    pub fn render_volatile_layer<'rp>(
        &'rp self,
        layer_idx: usize,
        render_pass: &mut wgpu::RenderPass<'rp>,
    ) {
        self.volatile_layer.render_layer(layer_idx, render_pass);
    }

    /// Renders all prepared volatile text layers in ascending [`irisui_core::UiLayer`] order.
    pub fn render_all_volatile<'rp>(&'rp self, render_pass: &mut wgpu::RenderPass<'rp>) {
        self.volatile_layer.render_all(render_pass);
    }

    /// Renders both static and volatile tiers interleaved layer by layer into `render_pass`.
    pub fn render<'rp>(&'rp self, render_pass: &mut wgpu::RenderPass<'rp>) {
        for layer_idx in 0..UI_LAYER_COUNT {
            self.static_layer.render_layer(layer_idx, render_pass);
            self.volatile_layer.render_layer(layer_idx, render_pass);
        }
    }
}
