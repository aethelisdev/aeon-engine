// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared application icon discovery and procedural fallback PNG encoding reused across
//! Android (`ic_launcher.png`), Windows PE (`RT_ICON`), and Linux (`icon.png` + `.desktop`).

use crate::error::{ExportError, ExportResult};
use std::io::Cursor;
use std::path::Path;

/// Resolves the project application icon as RGBA image bytes (`PNG`), checking `explicit_icon`
/// first, then standard project icon filenames, and falling back to a generated emblem.
pub fn resolve_app_icon_image(
    project_root: &Path,
    explicit_icon: Option<&Path>,
) -> ExportResult<image::RgbaImage> {
    if let Some(explicit) = explicit_icon {
        let resolved = if explicit.is_absolute() {
            explicit.to_path_buf()
        } else {
            project_root.join(explicit)
        };
        if resolved.is_file() {
            return image::open(&resolved)
                .map(|img| img.to_rgba8())
                .map_err(|err| {
                    ExportError::Io(std::io::Error::other(format!(
                        "Failed to decode icon '{}': {err}",
                        resolved.display()
                    )))
                });
        }
    }

    for candidate in [
        project_root.join("icon.png"),
        project_root.join("Content").join("icon.png"),
        project_root.join("ProjectIcon.png"),
    ] {
        if candidate.is_file()
            && let Ok(img) = image::open(&candidate)
        {
            return Ok(img.to_rgba8());
        }
    }

    Ok(generate_fallback_icon(256))
}

/// Encodes `img` to PNG bytes in memory.
pub fn encode_rgba_png(img: &image::RgbaImage) -> ExportResult<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut cursor = Cursor::new(&mut bytes);
    img.write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(|e| ExportError::Io(std::io::Error::other(format!("PNG encode failed: {e}"))))?;
    Ok(bytes)
}

/// Resizes `img` with bilinear filtering when needed and preserves square RGBA dimensions.
#[must_use]
pub fn resize_icon_square(img: &image::RgbaImage, size: u32) -> image::RgbaImage {
    if img.width() == size && img.height() == size {
        return img.clone();
    }
    image::imageops::resize(img, size, size, image::imageops::FilterType::Triangle)
}

/// Generates a crisp default circular emblem icon when no project icon asset exists.
#[must_use]
pub fn generate_fallback_icon(size: u32) -> image::RgbaImage {
    let center = size as f32 * 0.5;
    let outer = size as f32 * 0.29;
    let inner = size as f32 * 0.20;
    let dot = size as f32 * 0.125;
    image::RgbaImage::from_fn(size, size, |x, y| {
        let dx = x as f32 - center;
        let dy = y as f32 - center;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < outer && dist > inner {
            [56, 189, 248, 255].into()
        } else if dist < dot {
            [248, 250, 252, 255].into()
        } else {
            [18, 24, 38, 255].into()
        }
    })
}
