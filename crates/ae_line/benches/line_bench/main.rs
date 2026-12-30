// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Repeatable safe-Rust CPU benchmark suite for `ae_line`.
//!
//! Run in release mode with:
//! `cargo bench -p ae_line`
//!
//! Measures single-threaded tessellation latency, static cache-check latency, and
//! [`ae_line::LineScratchBuffer`] capacity deltas without requiring unsafe global allocators
//! or GPU dependencies.

mod scenarios;

use std::io::Write;

fn main() {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "=== ae_line Benchmark Suite | arch={} | safe-rust scratch-capacity tracking ===",
        std::env::consts::ARCH
    );
    let _ = writeln!(
        out,
        "| {:44} | {:9} | {:9} | {:9} | {:10} | {:8} |",
        "Scenario", "Avg", "P95", "Budget", "CapDelta", "Status",
    );
    let _ = writeln!(out, "| :--- | :---: | :---: | :---: | :---: | :--- |");

    let reports = [
        scenarios::bench_1000_static_transform_z_32_pts(),
        scenarios::bench_200_dynamic_view_32_pts(),
        scenarios::bench_500_static_tube_6_16_pts(),
        scenarios::bench_50_dynamic_adaptive_24_pts(),
    ];

    for report in &reports {
        report.write_row(&mut out);
    }
}
