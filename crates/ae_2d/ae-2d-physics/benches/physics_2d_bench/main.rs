// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Repeatable release benchmark suite for `ae-2d-physics` (Faz 10 / M3).
//!
//! Run with:
//! - Strict profile: `cargo bench -p ae-2d-physics`
//! - Fast (parallel) profile: `cargo bench -p ae-2d-physics --features parallel-solver`

mod bodies;
mod constraints;
mod metrics;
mod queries;
mod tilemap;

use std::io::Write;

use ae_2d_physics::determinism::{build_determinism_profile, compute_cross_arch_physics_digest};

fn main() {
    let profile = build_determinism_profile();
    let digest = compute_cross_arch_physics_digest();
    let mut out = std::io::stdout().lock();

    let _ = writeln!(
        out,
        "=== ae-2d-physics Benchmark Suite | arch={} | profile={profile:?} | digest=0x{digest:016x} ===",
        std::env::consts::ARCH
    );
    let _ = writeln!(
        out,
        "| {:34} | {:6} | {:11} | {:11} | {:11} | {:10} | {:8} | Status |",
        "Scenario", "Steps", "Avg", "P95", "Max", "Setup", "Mem",
    );
    let _ = writeln!(
        out,
        "| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |"
    );

    let reports = [
        bodies::run_500_boxes_bench(),
        bodies::run_10k_sleeping_bench(),
        tilemap::run_100k_sloped_tilemap_bench(),
        queries::run_10k_raycasts_bench(),
        constraints::run_20_link_ragdoll_bench(),
        constraints::run_15_tier_pyramid_bench(),
        bodies::run_scaled_boxes_bench(2_000, "2,000 Dynamic Boxes"),
        bodies::run_scaled_boxes_bench(5_000, "5,000 Dynamic Boxes"),
    ];

    for report in &reports {
        report.write_row(&mut out);
    }
}
