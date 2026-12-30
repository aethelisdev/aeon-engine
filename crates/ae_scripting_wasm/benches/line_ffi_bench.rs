// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe-Rust benchmark measuring `queue_line_set_points_2d` host FFI copy & queue latency for
//! 50 dynamic ropes × 24 2D control points per frame.

use std::hint::black_box;
use std::io::Write;
use std::time::Instant;

use ae_ecs::World;
use ae_scripting::LineScriptCommand;
use ae_scripting_wasm::HostStateBuffer;

const ROPES: usize = 50;
const POINTS_PER_ROPE: usize = 24;
const WARMUP_ITERS: usize = 10;
const MEASURE_ITERS: usize = 100;

fn main() {
    let mut world = World::new();
    let entity_bits: Vec<u64> = (0..ROPES)
        .map(|_| world.spawn(()).to_bits().get())
        .collect();
    let pts: Vec<[f32; 2]> = (0..POINTS_PER_ROPE)
        .map(|i| [i as f32 * 0.25, (i as f32 * 0.3).sin()])
        .collect();
    let guest_bytes: &[u8] = bytemuck::cast_slice(&pts);

    let mut host = HostStateBuffer::default();
    for _ in 0..WARMUP_ITERS {
        for &bits in &entity_bits {
            black_box(host.queue_line_set_points_2d(
                guest_bytes,
                bits,
                0,
                POINTS_PER_ROPE as i32,
                0.0,
            ));
        }
        black_box(host.ext_commands.drain::<LineScriptCommand>());
    }

    let mut samples = Vec::with_capacity(MEASURE_ITERS);
    let mut total_ok = 0_usize;
    for _ in 0..MEASURE_ITERS {
        let start = Instant::now();
        for &bits in &entity_bits {
            total_ok += host.queue_line_set_points_2d(
                black_box(guest_bytes),
                bits,
                0,
                POINTS_PER_ROPE as i32,
                0.0,
            ) as usize;
        }
        let drained = black_box(host.ext_commands.drain::<LineScriptCommand>());
        total_ok += drained.len();
        samples.push(start.elapsed().as_secs_f64() * 1_000.0);
    }

    samples.sort_by(f64::total_cmp);
    let avg_ms = samples.iter().sum::<f64>() / samples.len() as f64;
    let p95 = samples[((samples.len() as f64 * 0.95).ceil() as usize).saturating_sub(1)];
    let status = if avg_ms <= 0.08 {
        "PASS"
    } else {
        "OVER_BUDGET"
    };

    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "| {:44} | {:6.3} ms | {:6.3} ms | {:6.3} ms | {} (ok={}) |",
        "50 ropes x 24 pts (WASM set_points_2d)", avg_ms, p95, 0.08, status, total_ok
    );
    let _ = writeln!(
        out,
        "Note: queue_line_set_points_2d allocates 1 Vec<[f32;2]> + 1 Box<dyn ExtensionCommand> per call (disclosed per Rule 13)."
    );
}
