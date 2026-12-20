// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Asset Thumbnail Generation & Software Rasterization Subsystem.
//!
//! Generates studio-quality thumbnails for:
//! - 3D Models (.gltf, .glb): Software depth-buffered 3D studio render.
//! - 2D Textures (.png, .jpg, .hdr): Downscaled high-fidelity texture previews.
//! - Shaders (.wgsl): 3D Material/Shader preview sphere with glowing WGSL core.
//! - Scenes (.aeworld): 3D Isometric scene perspective grid and center beacon.
//! - Materials (.mat): PBR Material sphere with specular highlight and Fresnel rim.
//! - Audio (.wav, .mp3, .ogg): Acoustic equalizer waveform visualization.

use super::types::AssetCategory;
use std::path::Path;

/// Generates a 64x64 raw RGBA byte buffer for the given asset.
pub fn generate_thumbnail_rgba_64(path: &Path, category: AssetCategory) -> Option<Vec<u8>> {
    match category {
        AssetCategory::Textures2D => rasterize_image_thumbnail(path, 64, 64),
        AssetCategory::Models3D => Some(
            rasterize_model_thumbnail(path, 64, 64)
                .unwrap_or_else(|| rasterize_fallback_cube(64, 64)),
        ),
        AssetCategory::Shaders => Some(rasterize_shader_thumbnail(64, 64)),
        AssetCategory::Scenes => Some(rasterize_scene_thumbnail(64, 64)),
        AssetCategory::Materials => Some(rasterize_material_thumbnail(64, 64)),
        AssetCategory::Audio => Some(rasterize_audio_thumbnail(64, 64)),
        AssetCategory::Scripts => Some(rasterize_script_thumbnail(64, 64)),
        AssetCategory::Data => Some(rasterize_data_thumbnail(64, 64)),
        AssetCategory::All => None,
    }
}

/// Decodes an image from disk and downscales it to `width x height` raw RGBA bytes.
fn rasterize_image_thumbnail(path: &Path, width: u32, height: u32) -> Option<Vec<u8>> {
    let img = image::open(path).ok()?;
    let rgba = img.to_rgba8();
    Some(resample_rgba_alpha_weighted(
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
        width,
        height,
    ))
}

/// Resizes an RGBA8 image into `dst_w x dst_h` using alpha-weighted area averaging so fully
/// transparent pixels carrying white RGB padding never bleed white fringes onto edges.
fn resample_rgba_alpha_weighted(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    for dy in 0..dst_h {
        let sy0 = (u64::from(dy) * u64::from(src_h) / u64::from(dst_h)) as u32;
        let sy1 = ((u64::from(dy + 1) * u64::from(src_h) / u64::from(dst_h)) as u32)
            .max(sy0 + 1)
            .min(src_h);
        for dx in 0..dst_w {
            let sx0 = (u64::from(dx) * u64::from(src_w) / u64::from(dst_w)) as u32;
            let sx1 = ((u64::from(dx + 1) * u64::from(src_w) / u64::from(dst_w)) as u32)
                .max(sx0 + 1)
                .min(src_w);
            let mut rgb_sum = [0u64; 3];
            let mut alpha_sum = 0u64;
            let mut count = 0u64;
            for sy in sy0..sy1 {
                let row = (sy as usize) * (src_w as usize) * 4;
                for sx in sx0..sx1 {
                    let i = row + (sx as usize) * 4;
                    let a = u64::from(src[i + 3]);
                    alpha_sum += a;
                    rgb_sum[0] += u64::from(src[i]) * a;
                    rgb_sum[1] += u64::from(src[i + 1]) * a;
                    rgb_sum[2] += u64::from(src[i + 2]) * a;
                    count += 1;
                }
            }
            let out_i = ((dy as usize) * (dst_w as usize) + (dx as usize)) * 4;
            if let Some(div) = std::num::NonZeroU64::new(alpha_sum) {
                let d = div.get();
                out[out_i] = (rgb_sum[0] / d) as u8;
                out[out_i + 1] = (rgb_sum[1] / d) as u8;
                out[out_i + 2] = (rgb_sum[2] / d) as u8;
                out[out_i + 3] = (alpha_sum / count.max(1)) as u8;
            }
        }
    }
    out
}

/// Software depth-buffered rasterizer for 3D model thumbnails.
fn rasterize_model_thumbnail(path: &Path, width: usize, height: usize) -> Option<Vec<u8>> {
    let geom = ae_mesh::parse_gltf_raw_geometry(path)?;
    if geom.vertices.is_empty() {
        return None;
    }
    let vertices = geom.vertices;
    let normals = geom.normals;
    let indices = geom.indices;

    let mut pixels = vec![0u8; width * height * 4];
    let mut z_buffer = vec![f32::INFINITY; width * height];

    // Compute AABB
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for v in &vertices {
        min[0] = min[0].min(v[0]);
        min[1] = min[1].min(v[1]);
        min[2] = min[2].min(v[2]);
        max[0] = max[0].max(v[0]);
        max[1] = max[1].max(v[1]);
        max[2] = max[2].max(v[2]);
    }

    let center = [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ];
    let extent = (max[0] - min[0])
        .max(max[1] - min[1])
        .max(max[2] - min[2])
        .max(0.001);
    let scale = 1.6 / extent;

    // Fill studio background: subtle dark radial gradient with ground shadow
    for y in 0..height {
        for x in 0..width {
            let dx = (x as f32 - (width as f32 * 0.5)) / (width as f32 * 0.5);
            let dy = (y as f32 - (height as f32 * 0.5)) / (height as f32 * 0.5);
            let dist_sq = (dx * dx + dy * dy).min(1.0);

            let r = (24.0 - dist_sq * 11.0) as u8;
            let g = (27.0 - dist_sq * 13.0) as u8;
            let b = (34.0 - dist_sq * 16.0) as u8;

            let idx = (y * width + x) * 4;
            pixels[idx] = r;
            pixels[idx + 1] = g;
            pixels[idx + 2] = b;
            pixels[idx + 3] = 255;
        }
    }

    // Camera angles: yaw = 35 deg, pitch = 22 deg
    let yaw = 35.0f32.to_radians();
    let pitch = 22.0f32.to_radians();
    let (cos_y, sin_y) = (yaw.cos(), yaw.sin());
    let (cos_p, sin_p) = (pitch.cos(), pitch.sin());

    // Light direction (key light from top-left front)
    let light_dir = [-0.55f32, 0.72, 0.42];
    let len_l =
        (light_dir[0] * light_dir[0] + light_dir[1] * light_dir[1] + light_dir[2] * light_dir[2])
            .sqrt();
    let light_dir = [
        light_dir[0] / len_l,
        light_dir[1] / len_l,
        light_dir[2] / len_l,
    ];

    let scale_factor = (width as f32) * (26.0 / 96.0);
    let transform_point = |v: &[f32; 3]| -> ([f32; 3], f32, f32) {
        let x0 = (v[0] - center[0]) * scale;
        let y0 = (v[1] - center[1]) * scale;
        let z0 = (v[2] - center[2]) * scale;

        let x1 = x0 * cos_y - z0 * sin_y;
        let z1 = x0 * sin_y + z0 * cos_y;

        let y2 = y0 * cos_p - z1 * sin_p;
        let z2 = y0 * sin_p + z1 * cos_p;

        let screen_x = (x1 * scale_factor) + (width as f32 * 0.5);
        let screen_y = (-y2 * scale_factor) + (height as f32 * 0.52);

        ([x1, y2, z2], screen_x, screen_y)
    };

    let transform_normal = |n: &[f32; 3]| -> [f32; 3] {
        let x1 = n[0] * cos_y - n[2] * sin_y;
        let z1 = n[0] * sin_y + n[2] * cos_y;
        let y2 = n[1] * cos_p - z1 * sin_p;
        let z2 = n[1] * sin_p + z1 * cos_p;
        let len = (x1 * x1 + y2 * y2 + z2 * z2).sqrt().max(0.0001);
        [x1 / len, y2 / len, z2 / len]
    };

    for tri in indices.as_chunks::<3>().0 {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;

        if i0 >= vertices.len() || i1 >= vertices.len() || i2 >= vertices.len() {
            continue;
        }

        let (p0_cam, sx0, sy0) = transform_point(&vertices[i0]);
        let (p1_cam, sx1, sy1) = transform_point(&vertices[i1]);
        let (p2_cam, sx2, sy2) = transform_point(&vertices[i2]);

        let e1x = sx1 - sx0;
        let e1y = sy1 - sy0;
        let e2x = sx2 - sx0;
        let e2y = sy2 - sy0;
        let cross = e1x * e2y - e1y * e2x;
        if cross <= 0.0 {
            continue;
        }

        let n0 = if i0 < normals.len() {
            transform_normal(&normals[i0])
        } else {
            [0.0, 0.0, 1.0]
        };
        let n1 = if i1 < normals.len() {
            transform_normal(&normals[i1])
        } else {
            [0.0, 0.0, 1.0]
        };
        let n2 = if i2 < normals.len() {
            transform_normal(&normals[i2])
        } else {
            [0.0, 0.0, 1.0]
        };

        let min_x =
            (sx0.min(sx1).min(sx2).floor() as isize).clamp(0, (width - 1) as isize) as usize;
        let max_x = (sx0.max(sx1).max(sx2).ceil() as isize).clamp(0, (width - 1) as isize) as usize;
        let min_y =
            (sy0.min(sy1).min(sy2).floor() as isize).clamp(0, (height - 1) as isize) as usize;
        let max_y =
            (sy0.max(sy1).max(sy2).ceil() as isize).clamp(0, (height - 1) as isize) as usize;

        let denom = cross;
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let fy = py as f32 + 0.5;

                let w0 = ((sx1 - fx) * (sy2 - fy) - (sx2 - fx) * (sy1 - fy)) / denom;
                let w1 = ((sx2 - fx) * (sy0 - fy) - (sx0 - fx) * (sy2 - fy)) / denom;
                let w2 = 1.0 - w0 - w1;

                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let z = w0 * p0_cam[2] + w1 * p1_cam[2] + w2 * p2_cam[2];
                    let idx = py * width + px;

                    if z < z_buffer[idx] {
                        z_buffer[idx] = z;

                        let nx = w0 * n0[0] + w1 * n1[0] + w2 * n2[0];
                        let ny = w0 * n0[1] + w1 * n1[1] + w2 * n2[1];
                        let nz = w0 * n0[2] + w1 * n1[2] + w2 * n2[2];
                        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(0.0001);
                        let norm = [nx / len, ny / len, nz / len];

                        let n_dot_l = (norm[0] * light_dir[0]
                            + norm[1] * light_dir[1]
                            + norm[2] * light_dir[2])
                            .max(0.0);
                        let ambient = 0.28;
                        let diffuse = n_dot_l * 0.65;
                        let rim = (1.0 - norm[2].abs()).powf(2.5) * 0.32;

                        let base_r = 185.0;
                        let base_g = 195.0;
                        let base_b = 215.0;

                        let lit_r = ((base_r * (ambient + diffuse) + 255.0 * rim).min(255.0)) as u8;
                        let lit_g = ((base_g * (ambient + diffuse) + 255.0 * rim).min(255.0)) as u8;
                        let lit_b = ((base_b * (ambient + diffuse) + 255.0 * rim).min(255.0)) as u8;

                        let p_idx = idx * 4;
                        pixels[p_idx] = lit_r;
                        pixels[p_idx + 1] = lit_g;
                        pixels[p_idx + 2] = lit_b;
                        pixels[p_idx + 3] = 255;
                    }
                }
            }
        }
    }

    Some(pixels)
}

/// Rasterizes fallback cube thumbnail pixels.
fn rasterize_fallback_cube(width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];

    for y in 0..height {
        for x in 0..width {
            let dx = (x as f32 - (width as f32 * 0.5)) / (width as f32 * 0.5);
            let dy = (y as f32 - (height as f32 * 0.5)) / (height as f32 * 0.5);
            let dist_sq = (dx * dx + dy * dy).min(1.0);

            let r = (24.0 - dist_sq * 10.0) as u8;
            let g = (27.0 - dist_sq * 12.0) as u8;
            let b = (36.0 - dist_sq * 16.0) as u8;

            let idx = (y * width + x) * 4;
            pixels[idx] = r;
            pixels[idx + 1] = g;
            pixels[idx + 2] = b;
            pixels[idx + 3] = 255;
        }
    }

    pixels
}

/// Rasterizes shader thumbnail preview sphere into RGBA pixels.
fn rasterize_shader_thumbnail(width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];

    let radius = (width as f32) * (34.0 / 96.0);
    let center_x = width as f32 * 0.5;
    let center_y = height as f32 * 0.5;
    let light_dir = [-0.5f32, 0.7, 0.5];
    let len_l =
        (light_dir[0] * light_dir[0] + light_dir[1] * light_dir[1] + light_dir[2] * light_dir[2])
            .sqrt();
    let light_dir = [
        light_dir[0] / len_l,
        light_dir[1] / len_l,
        light_dir[2] / len_l,
    ];

    for y in 0..height {
        for x in 0..width {
            let dx = x as f32 - center_x;
            let dy = y as f32 - center_y;
            let dist_sq = dx * dx + dy * dy;
            let r_sq = radius * radius;

            let idx = (y * width + x) * 4;

            if dist_sq <= r_sq {
                let dz = (r_sq - dist_sq).sqrt();
                let nx = dx / radius;
                let ny = -dy / radius;
                let nz = dz / radius;

                let n_dot_l = (nx * light_dir[0] + ny * light_dir[1] + nz * light_dir[2]).max(0.0);
                let diffuse = n_dot_l * 0.65;
                let ambient = 0.25;
                let rim = (1.0 - nz).powf(2.5) * 0.45;

                // Shader metallic amber glow
                let base_r = 240.0;
                let base_g = 160.0;
                let base_b = 40.0;

                let r = ((base_r * (ambient + diffuse) + 255.0 * rim).min(255.0)) as u8;
                let g = ((base_g * (ambient + diffuse) + 220.0 * rim).min(255.0)) as u8;
                let b = ((base_b * (ambient + diffuse) + 120.0 * rim).min(255.0)) as u8;

                pixels[idx] = r;
                pixels[idx + 1] = g;
                pixels[idx + 2] = b;
                pixels[idx + 3] = 255;
            } else {
                let norm_d = (dist_sq / (width as f32 * height as f32 * 0.25)).min(1.0);
                pixels[idx] = (22.0 - norm_d * 10.0) as u8;
                pixels[idx + 1] = (24.0 - norm_d * 11.0) as u8;
                pixels[idx + 2] = (30.0 - norm_d * 14.0) as u8;
                pixels[idx + 3] = 255;
            }
        }
    }

    pixels
}

/// Rasterizes 3D isometric scene preview grid with coordinate axes into RGBA pixels.
fn rasterize_scene_thumbnail(width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];

    for y in 0..height {
        for x in 0..width {
            let dx = (x as f32 - (width as f32 * 0.5)) / (width as f32 * 0.5);
            let dy = (y as f32 - (height as f32 * 0.5)) / (height as f32 * 0.5);
            let dist_sq = (dx * dx + dy * dy).min(1.0);

            let r = (20.0 - dist_sq * 9.0) as u8;
            let g = (23.0 - dist_sq * 11.0) as u8;
            let b = (32.0 - dist_sq * 15.0) as u8;

            let idx = (y * width + x) * 4;
            pixels[idx] = r;
            pixels[idx + 1] = g;
            pixels[idx + 2] = b;
            pixels[idx + 3] = 255;
        }
    }

    // Draw stylized 3D isometric perspective grid lines
    let center_x = width as isize / 2;
    let center_y = (height as isize * 55) / 100;
    let step_max = (width as isize * 32) / 96;
    let offset_scale = (width as isize * 11) / 96;

    for i in -3..=3 {
        let offset = i * offset_scale;
        // Diagonal grid line 1
        for step in -step_max..=step_max {
            let px = center_x + step + offset;
            let py = center_y + (step / 2) - (offset / 2);
            if px >= 0 && px < width as isize && py >= 0 && py < height as isize {
                let idx = ((py as usize) * width + (px as usize)) * 4;
                pixels[idx] = pixels[idx].saturating_add(35);
                pixels[idx + 1] = pixels[idx + 1].saturating_add(65);
                pixels[idx + 2] = pixels[idx + 2].saturating_add(95);
            }
        }
        // Diagonal grid line 2
        for step in -step_max..=step_max {
            let px = center_x + step - offset;
            let py = center_y - (step / 2) - (offset / 2);
            if px >= 0 && px < width as isize && py >= 0 && py < height as isize {
                let idx = ((py as usize) * width + (px as usize)) * 4;
                pixels[idx] = pixels[idx].saturating_add(35);
                pixels[idx + 1] = pixels[idx + 1].saturating_add(65);
                pixels[idx + 2] = pixels[idx + 2].saturating_add(95);
            }
        }
    }

    // Center scene beacon dot
    let beacon_r = ((width as isize * 3) / 96).max(2);
    for dy in -beacon_r..=beacon_r {
        for dx in -beacon_r..=beacon_r {
            if dx * dx + dy * dy <= beacon_r * beacon_r {
                let px = (center_x + dx) as usize;
                let py = (center_y + dy) as usize;
                if px < width && py < height {
                    let idx = (py * width + px) * 4;
                    pixels[idx] = 0;
                    pixels[idx + 1] = 229;
                    pixels[idx + 2] = 255;
                }
            }
        }
    }

    pixels
}

/// Rasterizes PBR material preview sphere into RGBA pixels.
fn rasterize_material_thumbnail(width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];

    let radius = (width as f32) * (34.0 / 96.0);
    let center_x = width as f32 * 0.5;
    let center_y = height as f32 * 0.5;
    let light_dir = [-0.55f32, 0.72, 0.42];
    let len_l =
        (light_dir[0] * light_dir[0] + light_dir[1] * light_dir[1] + light_dir[2] * light_dir[2])
            .sqrt();
    let light_dir = [
        light_dir[0] / len_l,
        light_dir[1] / len_l,
        light_dir[2] / len_l,
    ];

    for y in 0..height {
        for x in 0..width {
            let dx = x as f32 - center_x;
            let dy = y as f32 - center_y;
            let dist_sq = dx * dx + dy * dy;
            let r_sq = radius * radius;

            let idx = (y * width + x) * 4;

            if dist_sq <= r_sq {
                let dz = (r_sq - dist_sq).sqrt();
                let nx = dx / radius;
                let ny = -dy / radius;
                let nz = dz / radius;

                let n_dot_l = (nx * light_dir[0] + ny * light_dir[1] + nz * light_dir[2]).max(0.0);
                let diffuse = n_dot_l * 0.65;
                let ambient = 0.28;
                let rim = (1.0 - nz).powf(2.5) * 0.35;

                let base_r = 175.0;
                let base_g = 185.0;
                let base_b = 205.0;

                let r = ((base_r * (ambient + diffuse) + 255.0 * rim).min(255.0)) as u8;
                let g = ((base_g * (ambient + diffuse) + 255.0 * rim).min(255.0)) as u8;
                let b = ((base_b * (ambient + diffuse) + 255.0 * rim).min(255.0)) as u8;

                pixels[idx] = r;
                pixels[idx + 1] = g;
                pixels[idx + 2] = b;
                pixels[idx + 3] = 255;
            } else {
                let norm_d = (dist_sq / (width as f32 * height as f32 * 0.25)).min(1.0);
                pixels[idx] = (22.0 - norm_d * 10.0) as u8;
                pixels[idx + 1] = (24.0 - norm_d * 11.0) as u8;
                pixels[idx + 2] = (30.0 - norm_d * 14.0) as u8;
                pixels[idx + 3] = 255;
            }
        }
    }

    pixels
}

/// Rasterizes acoustic audio waveform preview thumbnail into RGBA pixels.
fn rasterize_audio_thumbnail(width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];

    for y in 0..height {
        for x in 0..width {
            let dx = (x as f32 - (width as f32 * 0.5)) / (width as f32 * 0.5);
            let dy = (y as f32 - (height as f32 * 0.5)) / (height as f32 * 0.5);
            let dist_sq = (dx * dx + dy * dy).min(1.0);

            let r = (20.0 - dist_sq * 9.0) as u8;
            let g = (23.0 - dist_sq * 11.0) as u8;
            let b = (30.0 - dist_sq * 14.0) as u8;

            let idx = (y * width + x) * 4;
            pixels[idx] = r;
            pixels[idx + 1] = g;
            pixels[idx + 2] = b;
            pixels[idx + 3] = 255;
        }
    }

    // Draw dynamic audio waveform bars
    let bar_count = 14;
    let bar_width = ((width * 4) / 96).max(2);
    let gap = ((width * 2) / 96).max(1);
    let total_w = bar_count * (bar_width + gap) - gap;
    let start_x = if width > total_w {
        (width - total_w) / 2
    } else {
        0
    };
    let center_y = height / 2;

    let base_heights = [8, 14, 22, 34, 28, 38, 26, 32, 20, 26, 16, 24, 12, 6];

    for (i, &h_base) in base_heights.iter().enumerate() {
        let h = (h_base * height) / 96;
        let bx = start_x + i * (bar_width + gap);
        let top_y = center_y.saturating_sub(h / 2);
        let bot_y = (center_y + h / 2).min(height - 1);

        for py in top_y..=bot_y {
            for px in bx..bx + bar_width {
                if px < width {
                    let idx = (py * width + px) * 4;
                    pixels[idx] = 60;
                    pixels[idx + 1] = 220;
                    pixels[idx + 2] = 140;
                }
            }
        }
    }

    pixels
}

struct ThumbCanvas {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
}

impl ThumbCanvas {
    fn new(width: usize, height: usize) -> Self {
        let mut pixels = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let dx = (x as f32 - (width as f32 * 0.5)) / (width as f32 * 0.5);
                let dy = (y as f32 - (height as f32 * 0.5)) / (height as f32 * 0.5);
                let dist_sq = (dx * dx + dy * dy).min(1.0);
                let idx = (y * width + x) * 4;
                pixels[idx] = (20.0 - dist_sq * 9.0) as u8;
                pixels[idx + 1] = (23.0 - dist_sq * 11.0) as u8;
                pixels[idx + 2] = (32.0 - dist_sq * 14.0) as u8;
                pixels[idx + 3] = 255;
            }
        }
        Self {
            pixels,
            width,
            height,
        }
    }

    fn fill_rect(&mut self, rect: [usize; 4], rgb: [u8; 3]) {
        let [x0, y0, x1, y1] = rect;
        let max_x = x1.min(self.width);
        let max_y = y1.min(self.height);
        for py in y0..max_y {
            for px in x0..max_x {
                let idx = (py * self.width + px) * 4;
                self.pixels[idx] = rgb[0];
                self.pixels[idx + 1] = rgb[1];
                self.pixels[idx + 2] = rgb[2];
            }
        }
    }
}

/// Rasterizes script asset code-block thumbnail into RGBA pixels.
fn rasterize_script_thumbnail(width: usize, height: usize) -> Vec<u8> {
    let mut canvas = ThumbCanvas::new(width, height);
    let pad_x = width / 5;
    let bar_h = (height / 14).max(2);
    let accent = [110, 175, 255];
    let bright = [165, 220, 255];
    for (row, (indent_num, span_num)) in [(0, 6), (2, 7), (4, 4), (2, 6), (0, 5)].iter().enumerate()
    {
        let y = height / 4 + row * (bar_h * 2);
        let x0 = pad_x + (width * indent_num) / 24;
        let x1 = x0 + (width * span_num) / 14;
        let color = if row == 0 || row == 4 { bright } else { accent };
        canvas.fill_rect([x0, y, x1, y + bar_h], color);
    }
    canvas.pixels
}

/// Rasterizes structured `.aedata` key/value table thumbnail into RGBA pixels.
fn rasterize_data_thumbnail(width: usize, height: usize) -> Vec<u8> {
    let mut canvas = ThumbCanvas::new(width, height);
    let pad_x = width / 6;
    let key_w = (width * 2) / 9;
    let val_x = pad_x + key_w + (width / 12);
    let val_w = width - val_x - pad_x;
    let row_h = (height / 11).max(3);
    for row in 0..4 {
        let y = height / 5 + row * (row_h + height / 12);
        canvas.fill_rect([pad_x, y, pad_x + key_w, y + row_h], [235, 195, 85]);
        canvas.fill_rect([val_x, y, val_x + val_w, y + row_h], [95, 220, 180]);
    }
    canvas.pixels
}

#[cfg(test)]
mod tests {
    use super::resample_rgba_alpha_weighted;

    #[test]
    fn alpha_weighted_thumbnail_resample_blocks_white_transparent_bleed() {
        #[rustfmt::skip]
        let src = [
            30, 10, 90, 255,    255, 255, 255, 0,
            255, 255, 255, 0,   30, 10, 90, 255,
        ];
        let out = resample_rgba_alpha_weighted(&src, 2, 2, 1, 1);
        assert_eq!(out, [30, 10, 90, 127]);

        let empty = resample_rgba_alpha_weighted(&[255, 255, 255, 0], 1, 1, 1, 1);
        assert_eq!(empty, [0, 0, 0, 0]);
        assert!(resample_rgba_alpha_weighted(&[], 0, 0, 4, 4).is_empty());
    }
}
