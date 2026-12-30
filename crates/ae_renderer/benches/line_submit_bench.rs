// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless `ae_renderer` benchmark timing real `extract_lines_from_world_culled` +
//! [`LineStaticCacheKey::from_line`] + `HashMap` lookup for 1,000 static `TransformZ` lines × 32
//! control points (CPU tessellation = 0 on cache hit).
//!
//! GPU command encoding requires a live `wgpu::Device`/`CommandEncoder` and is therefore
//! verified separately in `cargo test -p ae_renderer -- line`.

use std::collections::HashMap;
use std::hint::black_box;
use std::io::Write;
use std::time::Instant;

use ae_camera::{Camera, Frustum};
use ae_ecs::World;
use ae_plugin_api::{LineAlignment, LineRenderMode, LineRenderer, Position};
use ae_renderer::render::line::{
    ExtractedLineItem, LineStaticCacheKey, extract_lines_from_world_culled,
};
use glam::{Mat4, Vec3};

const LINE_COUNT: usize = 1_000;
const POINTS_PER_LINE: usize = 32;
const WARMUP_ITERS: usize = 10;
const MEASURE_ITERS: usize = 100;

fn build_world() -> (World, Camera) {
    let mut world = World::new();
    for idx in 0..LINE_COUNT {
        let row = (idx / 40) as f32 * 2.0 - 25.0;
        let col = (idx % 40) as f32 * 2.0 - 40.0;
        let mut line = LineRenderer {
            alignment: LineAlignment::TransformZ,
            render_mode: LineRenderMode::Opaque,
            min_screen_width_px: 0.0,
            ..Default::default()
        };
        let pts: Vec<[f32; 3]> = (0..POINTS_PER_LINE)
            .map(|p| {
                let t = p as f32 / POINTS_PER_LINE as f32;
                [col + t * 1.5, (t * core::f32::consts::PI).sin() * 0.4, row]
            })
            .collect();
        line.set_points(pts);
        world.spawn((Position::new(0.0, 0.0, 0.0), line));
    }
    let camera = Camera {
        position: cgmath::Point3::new(0.0, 35.0, -55.0),
        target: cgmath::Point3::new(0.0, 0.0, 0.0),
        yaw: cgmath::Rad(core::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(-0.55),
        aspect: 16.0 / 9.0,
        fovy: 60.0,
        znear: 0.1,
        zfar: 300.0,
        mode: ae_camera::ProjectionMode::Perspective,
        ortho_scale: 10.0,
    };
    (world, camera)
}

fn main() {
    let (world, camera) = build_world();
    let vp = camera.build_view_projection_matrix();
    let frustum = Frustum::from_matrix(vp);
    let mut extracted: Vec<ExtractedLineItem> = Vec::with_capacity(LINE_COUNT);
    let mut cache: HashMap<LineStaticCacheKey, usize> = HashMap::with_capacity(LINE_COUNT);

    extract_lines_from_world_culled(&world, Some(&frustum), &mut extracted);
    for (idx, item) in extracted.iter().enumerate() {
        let key = LineStaticCacheKey::from_line(item.entity_id, &item.line, item.world_matrix);
        cache.insert(key, idx);
    }

    let _ = black_box((Vec3::ZERO, Mat4::IDENTITY));
    for _ in 0..WARMUP_ITERS {
        extracted.clear();
        extract_lines_from_world_culled(&world, Some(&frustum), &mut extracted);
        let mut hits = 0_usize;
        for item in &extracted {
            let key = LineStaticCacheKey::from_line(item.entity_id, &item.line, item.world_matrix);
            if cache.contains_key(&key) {
                hits += 1;
            }
        }
        black_box(hits);
    }

    let mut samples = Vec::with_capacity(MEASURE_ITERS);
    let mut last_hits = 0_usize;
    for _ in 0..MEASURE_ITERS {
        let start = Instant::now();
        extracted.clear();
        extract_lines_from_world_culled(&world, Some(&frustum), &mut extracted);
        let mut hits = 0_usize;
        for item in &extracted {
            let key = LineStaticCacheKey::from_line(item.entity_id, &item.line, item.world_matrix);
            if cache.contains_key(&key) {
                hits += 1;
            }
        }
        last_hits = black_box(hits);
        samples.push(start.elapsed().as_secs_f64() * 1_000.0);
    }

    samples.sort_by(f64::total_cmp);
    let avg_ms = samples.iter().sum::<f64>() / samples.len() as f64;
    let p95 = samples[((samples.len() as f64 * 0.95).ceil() as usize).saturating_sub(1)];
    let status = if avg_ms <= 0.15 {
        "PASS"
    } else {
        "OVER_BUDGET"
    };

    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "=== ae_renderer Headless Line Extraction + Cache Key Benchmark ==="
    );
    let _ = writeln!(
        out,
        "| {:48} | {:9} | {:9} | {:9} | {:10} |",
        "Scenario", "Avg", "P95", "Budget", "Status",
    );
    let _ = writeln!(out, "| :--- | :---: | :---: | :---: | :--- |");
    let _ = writeln!(
        out,
        "| {:48} | {:6.3} ms | {:6.3} ms | {:6.3} ms | {} (hits={}) |",
        "1000 static TransformZ (cull+extract+cache key)", avg_ms, p95, 0.15, status, last_hits
    );
    let _ = writeln!(
        out,
        "Scope note: excludes GPU wgpu::RenderPass command encoding (no headless Device initialized here)."
    );
}
