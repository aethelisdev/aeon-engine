// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe-Rust benchmark measuring `queue_line_set_points_2d` host FFI copy, queue push
//! (direct unboxed on non-sharded ticks), and ECS `LineRenderer` flush for
//! 50 dynamic ropes × 24 2D control points per frame.

use std::hint::black_box;
use std::io::Write;
use std::time::Instant;

use ae_ecs::{Entity, World};
use ae_plugin_api::LineRenderer;
use ae_scripting::LineScriptCommand;
use ae_scripting_wasm::HostStateBuffer;

const ROPES: usize = 50;
const POINTS_PER_ROPE: usize = 24;
const WARMUP_ITERS: usize = 10;
const MEASURE_ITERS: usize = 100;

fn flush_set_points_2d(
    world: &mut World,
    host: &mut HostStateBuffer,
    cmds: Vec<LineScriptCommand>,
) -> usize {
    let mut applied = 0_usize;
    for cmd in cmds {
        if let LineScriptCommand::SetPoints2D {
            entity_bits,
            points,
            z,
        } = cmd
        {
            if let Some(entity) = Entity::from_bits(entity_bits)
                && let Ok(line) = world.get_mut::<LineRenderer>(entity)
            {
                line.points.clear();
                line.points.reserve(points.len());
                for &[x, y] in &points {
                    line.points.push([x, y, z]);
                }
                line.bump_revision();
                applied += 1;
            }
            host.recycle_line_points_2d(points);
        }
    }
    applied
}

fn main() {
    let mut world = World::new();
    let entity_bits: Vec<u64> = (0..ROPES)
        .map(|_| world.spawn((LineRenderer::default(),)).to_bits().get())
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
        let cmds = host.ext_commands.drain::<LineScriptCommand>();
        black_box(flush_set_points_2d(&mut world, &mut host, cmds));
    }

    let mut samples = Vec::with_capacity(MEASURE_ITERS);
    let mut last_applied = 0_usize;
    for _ in 0..MEASURE_ITERS {
        let start = Instant::now();
        for &bits in &entity_bits {
            black_box(host.queue_line_set_points_2d(
                black_box(guest_bytes),
                bits,
                0,
                POINTS_PER_ROPE as i32,
                0.0,
            ));
        }
        let cmds = host.ext_commands.drain::<LineScriptCommand>();
        last_applied = black_box(flush_set_points_2d(&mut world, &mut host, cmds));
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
        "=== ae_scripting_wasm LineRenderer FFI + Flush Benchmark ==="
    );
    let _ = writeln!(
        out,
        "| {:46} | {:9} | {:9} | {:9} | {:10} |",
        "Scenario", "Avg", "P95", "Budget", "Status",
    );
    let _ = writeln!(out, "| :--- | :---: | :---: | :---: | :--- |");
    let _ = writeln!(
        out,
        "| {:46} | {:6.3} ms | {:6.3} ms | {:6.3} ms | {} (n={}) |",
        "50 ropes x 24 pts (FFI copy + ECS flush)", avg_ms, p95, 0.08, status, last_applied
    );
    let _ = writeln!(
        out,
        "Alloc note: 0 Box allocs + pooled Vec<[f32;2]> reuse via ExtensionCommandQueue buffer pool (pool_len={}).",
        host.ext_commands.buffer_pool_len::<Vec<[f32; 2]>>()
    );
}
