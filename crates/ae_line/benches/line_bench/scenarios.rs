// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Individual CPU benchmark scenarios matching the `LineRenderer` performance budgets.

use std::collections::HashMap;
use std::hint::black_box;
use std::io::Write;
use std::time::{Duration, Instant};

use ae_line::{LineProjection, LineScratchBuffer, LineViewParams, tessellate_line_renderer};
use ae_plugin_api::{
    LineAlignment, LineCrossSection, LineLightingMode, LineRenderMode, LineRenderer,
    LineSubdivision,
};
use glam::{Mat4, Vec3};

const WARMUP_ITERS: usize = 10;
const MEASURE_ITERS: usize = 100;
const COLD_TUBE_ITERS: usize = 12;

/// Summary metrics for one timed benchmark scenario.
pub struct BenchReport {
    /// Human-readable scenario name.
    pub name: &'static str,
    /// Mean iteration time in milliseconds.
    pub avg_ms: f64,
    /// 95th-percentile iteration time in milliseconds.
    pub p95_ms: f64,
    /// Target budget in milliseconds.
    pub budget_ms: f64,
    /// Steady-state `LineScratchBuffer` element-capacity growth after warm-up.
    pub cap_delta_elems: usize,
    /// Total vertices emitted in one measured iteration (prevents dead-code elimination).
    pub checksum_verts: usize,
}

impl BenchReport {
    /// Writes a formatted Markdown table row to `out`.
    pub fn write_row(&self, out: &mut impl Write) {
        let status = if self.avg_ms <= self.budget_ms && self.cap_delta_elems == 0 {
            "PASS"
        } else {
            "OVER_BUDGET"
        };
        let _ = writeln!(
            out,
            "| {:46} | {:6.3} ms | {:6.3} ms | {:6.3} ms | {:6} el  | {} (v={}) |",
            self.name,
            self.avg_ms,
            self.p95_ms,
            self.budget_ms,
            self.cap_delta_elems,
            status,
            self.checksum_verts
        );
    }
}

fn build_curved_points(count: usize, seed: f32) -> Vec<[f32; 3]> {
    (0..count)
        .map(|i| {
            let t = i as f32 / count.max(1) as f32;
            [
                t * 10.0 + seed * 0.1,
                (t * core::f32::consts::TAU + seed).sin() * 1.25,
                (t * core::f32::consts::PI + seed * 0.5).cos() * 0.75,
            ]
        })
        .collect()
}

fn perspective_view() -> LineViewParams {
    LineViewParams {
        camera_pos: Vec3::new(5.0, 2.5, 14.0),
        camera_forward: Vec3::new(0.0, -0.1, -1.0).normalize(),
        camera_up: Vec3::Y,
        viewport_height_px: 1080.0,
        projection: LineProjection::Perspective {
            fov_y_rad: core::f32::consts::FRAC_PI_3,
        },
        ..Default::default()
    }
}

fn measure_samples<F>(warmup: usize, iters: usize, mut run: F) -> (f64, f64, usize)
where
    F: FnMut() -> usize,
{
    let mut checksum = 0_usize;
    for _ in 0..warmup {
        checksum = black_box(run());
    }
    let mut samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let start = Instant::now();
        checksum = black_box(run());
        let elapsed: Duration = start.elapsed();
        samples.push(elapsed.as_secs_f64() * 1_000.0);
    }
    samples.sort_by(f64::total_cmp);
    let avg = samples.iter().sum::<f64>() / samples.len() as f64;
    let p95_idx = ((samples.len() as f64 * 0.95).ceil() as usize).saturating_sub(1);
    let p95 = samples[p95_idx.min(samples.len() - 1)];
    (avg, p95, checksum)
}

/// CPU-only static cache lookup latency (real extraction/culling lives in `ae_renderer`'s bench).
pub fn bench_1000_static_transform_z_32_pts() -> BenchReport {
    let lines: Vec<LineRenderer> = (0..1_000)
        .map(|idx| {
            let mut line = LineRenderer {
                alignment: LineAlignment::TransformZ,
                render_mode: LineRenderMode::Opaque,
                min_screen_width_px: 0.0,
                ..Default::default()
            };
            line.set_points(build_curved_points(32, idx as f32 * 0.13));
            line
        })
        .collect();
    let mut cache: HashMap<(u64, u64), usize> = HashMap::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        cache.insert((idx as u64, line.geometry_revision), idx);
    }

    let (avg_ms, p95_ms, checksum) = measure_samples(WARMUP_ITERS, MEASURE_ITERS, || {
        let mut hits = 0_usize;
        for (idx, line) in lines.iter().enumerate() {
            if line.is_static_cacheable()
                && cache.contains_key(&(black_box(idx as u64), line.geometry_revision))
            {
                hits += 1;
            }
        }
        hits
    });

    BenchReport {
        name: "1000 static TransformZ (CPU cache lookup only)",
        avg_ms,
        p95_ms,
        budget_ms: 0.15,
        cap_delta_elems: 0,
        checksum_verts: checksum,
    }
}

fn build_dynamic_view_lines() -> Vec<LineRenderer> {
    (0..200)
        .map(|idx| {
            let mut line = LineRenderer {
                alignment: LineAlignment::View,
                ..Default::default()
            };
            line.set_points(build_curved_points(32, idx as f32 * 0.27));
            line
        })
        .collect()
}

/// Scenario 2 (single thread): 200 dynamic `View`-aligned × 32 pts CPU tessellation.
pub fn bench_200_dynamic_view_32_pts() -> BenchReport {
    let lines = build_dynamic_view_lines();
    let view = perspective_view();
    let mut scratch = LineScratchBuffer::new();

    for line in &lines {
        let _ = tessellate_line_renderer(line, Mat4::IDENTITY, &view, &mut scratch);
    }
    let cap_before = scratch.total_capacity_elements();

    let (avg_ms, p95_ms, checksum) = measure_samples(WARMUP_ITERS, MEASURE_ITERS, || {
        let mut verts = 0_usize;
        for line in &lines {
            let stats = tessellate_line_renderer(
                black_box(line),
                Mat4::IDENTITY,
                black_box(&view),
                &mut scratch,
            );
            verts += stats.vertex_count;
        }
        verts
    });

    BenchReport {
        name: "200 dynamic View x 32 pts (single thread)",
        avg_ms,
        p95_ms,
        budget_ms: 0.60,
        cap_delta_elems: scratch.total_capacity_elements().saturating_sub(cap_before),
        checksum_verts: checksum,
    }
}

/// Scenario 2 (parallel): 200 dynamic `View`-aligned × 32 pts on a persistent 4-worker pool.
pub fn bench_200_dynamic_view_32_pts_parallel() -> BenchReport {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};

    let lines = Arc::new(build_dynamic_view_lines());
    let view = perspective_view();
    let workers = 4_usize;
    let chunk_size = lines.len().div_ceil(workers);
    let start_bar = Arc::new(Barrier::new(workers + 1));
    let done_bar = Arc::new(Barrier::new(workers + 1));
    let stop = Arc::new(AtomicBool::new(false));
    let verts_sum = Arc::new(AtomicUsize::new(0));
    let cap_delta_sum = Arc::new(AtomicUsize::new(0));

    let handles: Vec<_> = (0..workers)
        .map(|w| {
            let lines = Arc::clone(&lines);
            let start_bar = Arc::clone(&start_bar);
            let done_bar = Arc::clone(&done_bar);
            let stop = Arc::clone(&stop);
            let verts_sum = Arc::clone(&verts_sum);
            let cap_delta_sum = Arc::clone(&cap_delta_sum);
            let start = w * chunk_size;
            let end = (start + chunk_size).min(lines.len());
            std::thread::spawn(move || {
                let mut sc = LineScratchBuffer::new();
                for line in &lines[start..end] {
                    let _ = tessellate_line_renderer(line, Mat4::IDENTITY, &view, &mut sc);
                }
                let cap_before = sc.total_capacity_elements();
                loop {
                    start_bar.wait();
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let mut verts = 0_usize;
                    for line in &lines[start..end] {
                        let stats = tessellate_line_renderer(
                            black_box(line),
                            Mat4::IDENTITY,
                            black_box(&view),
                            &mut sc,
                        );
                        verts += stats.vertex_count;
                    }
                    verts_sum.fetch_add(verts, Ordering::Relaxed);
                    cap_delta_sum.fetch_max(
                        sc.total_capacity_elements().saturating_sub(cap_before),
                        Ordering::Relaxed,
                    );
                    done_bar.wait();
                }
            })
        })
        .collect();

    let (avg_ms, p95_ms, checksum) = measure_samples(WARMUP_ITERS, MEASURE_ITERS, || {
        verts_sum.store(0, Ordering::Relaxed);
        start_bar.wait();
        done_bar.wait();
        verts_sum.load(Ordering::Relaxed)
    });
    stop.store(true, Ordering::Relaxed);
    start_bar.wait();
    for h in handles {
        let _ = h.join();
    }

    BenchReport {
        name: "200 dynamic View x 32 pts (4-thread pool)",
        avg_ms,
        p95_ms,
        budget_ms: 0.20,
        cap_delta_elems: cap_delta_sum.load(Ordering::Relaxed),
        checksum_verts: checksum,
    }
}

fn build_tube_lines() -> Vec<LineRenderer> {
    (0..500)
        .map(|idx| {
            let mut line = LineRenderer {
                alignment: LineAlignment::ParallelTransport {
                    initial_normal: [0.0, 1.0, 0.0],
                },
                lighting_mode: LineLightingMode::Lit,
                render_mode: LineRenderMode::Opaque,
                cross_section: LineCrossSection::Tube { sides: 6 },
                ..Default::default()
            };
            line.set_points(build_curved_points(16, idx as f32 * 0.31));
            line
        })
        .collect()
}

/// Scenario 3 (cold): 500 static `Tube { sides: 6 }` × 16 pts baked into a fresh scratch buffer.
pub fn bench_500_static_tube_6_16_pts_cold() -> BenchReport {
    let lines = build_tube_lines();
    let view = perspective_view();
    let (avg_ms, p95_ms, checksum) = measure_samples(1, COLD_TUBE_ITERS, || {
        let mut scratch = LineScratchBuffer::new();
        let mut verts = 0_usize;
        for line in &lines {
            let stats = tessellate_line_renderer(
                black_box(line),
                Mat4::IDENTITY,
                black_box(&view),
                &mut scratch,
            );
            verts += stats.vertex_count;
        }
        verts
    });

    BenchReport {
        name: "500 Tube{6} x 16 pts (cold fresh scratch)",
        avg_ms,
        p95_ms,
        budget_ms: 2.50,
        cap_delta_elems: 0,
        checksum_verts: checksum,
    }
}

/// Scenario 3 (warm): 500 static `Tube { sides: 6 }` × 16 pts re-tessellated on reused scratch.
pub fn bench_500_static_tube_6_16_pts_warm() -> BenchReport {
    let lines = build_tube_lines();
    let view = perspective_view();
    let mut scratch = LineScratchBuffer::new();
    for line in &lines {
        let _ = tessellate_line_renderer(line, Mat4::IDENTITY, &view, &mut scratch);
    }
    let cap_before = scratch.total_capacity_elements();

    let (avg_ms, p95_ms, checksum) = measure_samples(WARMUP_ITERS, MEASURE_ITERS, || {
        let mut verts = 0_usize;
        for line in &lines {
            let stats = tessellate_line_renderer(
                black_box(line),
                Mat4::IDENTITY,
                black_box(&view),
                &mut scratch,
            );
            verts += stats.vertex_count;
        }
        verts
    });

    BenchReport {
        name: "500 Tube{6} x 16 pts (warm reused scratch)",
        avg_ms,
        p95_ms,
        budget_ms: 2.50,
        cap_delta_elems: scratch.total_capacity_elements().saturating_sub(cap_before),
        checksum_verts: checksum,
    }
}

/// Supplementary Faz 11 check: 50 dynamic `Adaptive` × 24 pts steady-state tessellation.
pub fn bench_50_dynamic_adaptive_24_pts() -> BenchReport {
    let lines: Vec<LineRenderer> = (0..50)
        .map(|idx| {
            let mut line = LineRenderer {
                alignment: LineAlignment::View,
                subdivision: LineSubdivision::Adaptive {
                    max_angle_deg: 8.0,
                    max_screen_error_px: 1.5,
                    max_depth: 4,
                },
                ..Default::default()
            };
            line.set_points(build_curved_points(24, idx as f32 * 0.19));
            line
        })
        .collect();
    let view = perspective_view();
    let mut scratch = LineScratchBuffer::new();

    for line in &lines {
        let _ = tessellate_line_renderer(line, Mat4::IDENTITY, &view, &mut scratch);
    }
    let cap_before = scratch.total_capacity_elements();

    let (avg_ms, p95_ms, checksum) = measure_samples(WARMUP_ITERS, MEASURE_ITERS, || {
        let mut verts = 0_usize;
        for line in &lines {
            let stats = tessellate_line_renderer(
                black_box(line),
                Mat4::IDENTITY,
                black_box(&view),
                &mut scratch,
            );
            verts += stats.vertex_count;
        }
        verts
    });

    BenchReport {
        name: "50 dynamic Adaptive View x 24 pts",
        avg_ms,
        p95_ms,
        budget_ms: 1.00,
        cap_delta_elems: scratch.total_capacity_elements().saturating_sub(cap_before),
        checksum_verts: checksum,
    }
}
