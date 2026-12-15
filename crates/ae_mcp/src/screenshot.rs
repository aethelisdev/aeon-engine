// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offscreen WGPU framebuffer screenshot capture with optional visual overlay compositing.

use crate::host::McpHost;
use crate::overlay::InspectVisualOverlay;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::imageops::FilterType as ResizeFilter;
use image::{ColorType, ImageEncoder, RgbaImage};
use std::path::Path;
use std::sync::mpsc;

/// Supported image encodings for MCP screenshot capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenshotFormat {
    /// Lossless PNG encoded with fast deflate compression (`image/png`).
    #[default]
    Png,
    /// Lossy JPEG encoding (`image/jpeg`) optimized for rapid frame streaming.
    Jpeg,
}

impl ScreenshotFormat {
    /// Parses a case-insensitive format token (`"png"`, `"jpeg"`, `"jpg"`).
    ///
    /// # Errors
    /// Returns an error string when `raw` names an unsupported format.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "png" => Ok(Self::Png),
            "jpeg" | "jpg" => Ok(Self::Jpeg),
            _ => Err(format!(
                "Unsupported screenshot format '{raw}' (expected 'png' or 'jpeg')"
            )),
        }
    }

    /// Returns the standard MIME type for this image encoding.
    #[must_use]
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }
}

/// Configuration options controlling resolution scaling, encoding, and optional disk persistence.
#[derive(Debug, Clone, Copy)]
pub struct ScreenshotOptions<'a> {
    /// Optional filesystem target path; when `None`, encoding stays in memory with zero disk I/O.
    pub path: Option<&'a Path>,
    /// Optional horizontal width cap preserving aspect ratio (`None` preserves native size).
    pub max_width: Option<u32>,
    /// Target encoded image format.
    pub format: ScreenshotFormat,
    /// JPEG encoder quality in `1..=100` (ignored for PNG).
    pub jpeg_quality: u8,
}

impl Default for ScreenshotOptions<'_> {
    fn default() -> Self {
        Self {
            path: None,
            max_width: None,
            format: ScreenshotFormat::Png,
            jpeg_quality: 85,
        }
    }
}

/// Encoded in-memory screenshot output produced by [`capture_ui_screenshot_with_options`].
#[derive(Debug, Clone)]
pub struct CapturedScreenshot {
    /// Output image width in pixels after any `max_width` downscale.
    pub width: u32,
    /// Output image height in pixels after any `max_width` downscale.
    pub height: u32,
    /// Encoded image MIME type (`image/png` or `image/jpeg`).
    pub mime_type: &'static str,
    /// Raw encoded PNG or JPEG byte buffer.
    pub bytes: Vec<u8>,
}

/// Captures the current composed host UI (+ active [`InspectVisualOverlay`]) into a PNG file.
///
/// # Errors
/// Returns an error string when surface dimensions are zero, GPU readback mapping fails,
/// or PNG encoding/writing fails.
pub fn capture_ui_screenshot<H: McpHost + ?Sized>(
    host: &mut H,
    overlay: &mut InspectVisualOverlay,
    path: &Path,
) -> Result<(u32, u32), String> {
    let captured = capture_ui_screenshot_with_options(
        host,
        overlay,
        &ScreenshotOptions {
            path: Some(path),
            ..ScreenshotOptions::default()
        },
    )?;
    Ok((captured.width, captured.height))
}

/// Captures, optionally downscales, encodes, and optionally saves the composed host UI + overlay.
///
/// # Errors
/// Returns an error string if surface dimensions are zero, GPU readback fails, `max_width == Some(0)`,
/// encoding fails, or disk persistence fails when `options.path` is `Some`.
pub fn capture_ui_screenshot_with_options<H: McpHost + ?Sized>(
    host: &mut H,
    overlay: &mut InspectVisualOverlay,
    options: &ScreenshotOptions<'_>,
) -> Result<CapturedScreenshot, String> {
    let gpu = host.gpu_handles();
    let (width, height) = gpu.physical_size;
    if width == 0 || height == 0 {
        return Err("Window surface has zero dimensions".to_string());
    }
    let format = gpu.format;

    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Aeon MCP Screenshot Texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Aeon MCP Screenshot Encoder"),
        });

    {
        let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Aeon MCP Screenshot Clear Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.05,
                        g: 0.06,
                        b: 0.08,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }

    let zoom = host.health_snapshot().scale_factor;
    host.render_ui_to_view(&mut encoder, &view, (width, height), zoom);

    let gpu = host.gpu_handles();
    overlay.render_overlay(
        gpu.device,
        gpu.queue,
        &mut encoder,
        &view,
        (width, height),
        zoom,
    );

    let bytes_per_pixel = 4u32;
    let unpadded_bytes_per_row = width * bytes_per_pixel;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let buffer_size = u64::from(padded_bytes_per_row) * u64::from(height);

    let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Aeon MCP Screenshot Readback"),
        size: buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );

    gpu.queue.submit(Some(encoder.finish()));

    let slice = staging.slice(..);
    let (tx, rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    rx.recv()
        .map_err(|e| format!("GPU readback channel failed: {e}"))?
        .map_err(|e| format!("GPU buffer map failed: {e:?}"))?;

    let is_bgra = matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    );
    let mapped = slice
        .get_mapped_range()
        .map_err(|e| format!("GPU mapped range failed: {e:?}"))?;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height as usize {
        let row_start = row * padded_bytes_per_row as usize;
        let row_bytes = &mapped[row_start..row_start + unpadded_bytes_per_row as usize];
        if is_bgra {
            for px in row_bytes.as_chunks::<4>().0 {
                rgba.push(px[2]);
                rgba.push(px[1]);
                rgba.push(px[0]);
                rgba.push(px[3]);
            }
        } else {
            rgba.extend_from_slice(row_bytes);
        }
    }
    drop(mapped);
    staging.unmap();

    encode_rgba_screenshot(rgba, width, height, options)
}

/// Resizes, encodes, and optionally writes a raw RGBA8 buffer using `options`.
///
/// # Errors
/// Returns an error string when `src_w`/`src_h` or `rgba` dimensions mismatch, `max_width == Some(0)`,
/// image encoding fails, or disk writing fails.
pub fn encode_rgba_screenshot(
    rgba: Vec<u8>,
    src_w: u32,
    src_h: u32,
    options: &ScreenshotOptions<'_>,
) -> Result<CapturedScreenshot, String> {
    if src_w == 0 || src_h == 0 {
        return Err("Source image dimensions must be non-zero".to_string());
    }
    let Some(img) = RgbaImage::from_raw(src_w, src_h, rgba) else {
        return Err("RGBA buffer length does not match source dimensions".to_string());
    };

    let final_img = match options.max_width {
        Some(0) => return Err("max_width must be greater than 0".to_string()),
        Some(max_w) if src_w > max_w => {
            let scaled_h = ((u64::from(src_h) * u64::from(max_w)) / u64::from(src_w)).max(1) as u32;
            image::imageops::resize(&img, max_w, scaled_h, ResizeFilter::Triangle)
        }
        _ => img,
    };

    let (out_w, out_h) = (final_img.width(), final_img.height());
    let mut bytes = Vec::with_capacity((out_w * out_h / 2).max(1024) as usize);
    match options.format {
        ScreenshotFormat::Png => {
            let encoder = PngEncoder::new_with_quality(
                &mut bytes,
                CompressionType::Default,
                PngFilterType::Sub,
            );
            encoder
                .write_image(final_img.as_raw(), out_w, out_h, ColorType::Rgba8.into())
                .map_err(|e| format!("Failed encoding PNG screenshot: {e}"))?;
        }
        ScreenshotFormat::Jpeg => {
            let quality = options.jpeg_quality.clamp(1, 100);
            let rgb = image::DynamicImage::ImageRgba8(final_img).to_rgb8();
            let encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
            encoder
                .write_image(rgb.as_raw(), out_w, out_h, ColorType::Rgb8.into())
                .map_err(|e| format!("Failed encoding JPEG screenshot: {e}"))?;
        }
    }

    if let Some(path) = options.path {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating screenshot parent dir: {e}"))?;
        }
        std::fs::write(path, &bytes).map_err(|e| format!("Failed writing screenshot file: {e}"))?;
    }

    Ok(CapturedScreenshot {
        width: out_w,
        height: out_h,
        mime_type: options.format.mime_type(),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_rgba_screenshot_downscales_and_encodes_png_and_jpeg() {
        let src_w = 20u32;
        let src_h = 10u32;
        let rgba = vec![128u8; (src_w * src_h * 4) as usize];

        let png = encode_rgba_screenshot(
            rgba.clone(),
            src_w,
            src_h,
            &ScreenshotOptions {
                max_width: Some(10),
                format: ScreenshotFormat::Png,
                ..ScreenshotOptions::default()
            },
        )
        .expect("png encode");
        assert_eq!((png.width, png.height), (10, 5));
        assert_eq!(png.mime_type, "image/png");
        assert!(png.bytes.starts_with(b"\x89PNG"));

        let jpg = encode_rgba_screenshot(
            rgba,
            src_w,
            src_h,
            &ScreenshotOptions {
                max_width: Some(8),
                format: ScreenshotFormat::Jpeg,
                jpeg_quality: 80,
                ..ScreenshotOptions::default()
            },
        )
        .expect("jpeg encode");
        assert_eq!((jpg.width, jpg.height), (8, 4));
        assert_eq!(jpg.mime_type, "image/jpeg");
        assert!(jpg.bytes.starts_with(&[0xFF, 0xD8]));
    }

    #[test]
    fn test_encode_rgba_screenshot_rejects_invalid_inputs() {
        assert!(ScreenshotFormat::parse("webp").is_err());
        assert_eq!(
            ScreenshotFormat::parse("JPG").ok(),
            Some(ScreenshotFormat::Jpeg)
        );

        let err_zero = encode_rgba_screenshot(
            vec![0u8; 4 * 4 * 4],
            4,
            4,
            &ScreenshotOptions {
                max_width: Some(0),
                ..ScreenshotOptions::default()
            },
        )
        .expect_err("zero max_width rejected");
        assert!(err_zero.contains("max_width"));

        let err_mismatch =
            encode_rgba_screenshot(vec![0u8; 4], 4, 4, &ScreenshotOptions::default())
                .expect_err("short buffer rejected");
        assert!(err_mismatch.contains("RGBA buffer"));
    }
}
