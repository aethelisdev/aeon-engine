// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Timing and percentile measurement helpers for the `ae-2d-physics` release benchmark suite.

use std::io::Write;
use std::time::Instant;

/// Summary metrics for a single repeatable 2D physics benchmark scenario.
pub struct BenchReport {
    /// Human-readable benchmark scenario name.
    pub name: &'static str,
    /// Measured sample count (e.g. physics steps or raycast batches).
    pub samples: usize,
    /// Mean step latency in milliseconds.
    pub avg_ms: f64,
    /// 95th-percentile step latency in milliseconds.
    pub p95_ms: f64,
    /// Worst-case step latency in milliseconds.
    pub max_ms: f64,
    /// Optional one-time setup duration in milliseconds.
    pub setup_ms: Option<f64>,
    /// Optional estimated memory usage in megabytes.
    pub memory_mb: Option<f64>,
    /// Target budget in milliseconds (`avg_ms <= target_ms`), if defined.
    pub target_ms: Option<f64>,
}

impl BenchReport {
    /// Writes a formatted summary row to `out` for terminal and Markdown capture.
    pub fn write_row(&self, out: &mut impl Write) {
        let setup = self
            .setup_ms
            .map_or_else(|| "-".to_string(), |v| format!("{v:.3} ms"));
        let mem = self
            .memory_mb
            .map_or_else(|| "-".to_string(), |v| format!("{v:.2} MB"));
        let status = match self.target_ms {
            Some(limit) if self.avg_ms <= limit => format!("PASS (<={limit:.2}ms)"),
            Some(limit) => format!("OVER (>{limit:.2}ms)"),
            None => "MEASURED".to_string(),
        };
        let _ = writeln!(
            out,
            "| {:34} | {:6} | {:8.4} ms | {:8.4} ms | {:8.4} ms | {:10} | {:8} | {} |",
            self.name, self.samples, self.avg_ms, self.p95_ms, self.max_ms, setup, mem, status
        );
    }
}

/// Runs `warmup` unmeasured iterations followed by `samples` timed iterations and summarizes ms latencies.
pub fn measure_samples(
    name: &'static str,
    warmup: usize,
    samples: usize,
    setup_ms: Option<f64>,
    memory_mb: Option<f64>,
    target_ms: Option<f64>,
    mut tick: impl FnMut(),
) -> BenchReport {
    for _ in 0..warmup {
        tick();
    }
    let mut durations = Vec::with_capacity(samples);
    for _ in 0..samples {
        let t0 = Instant::now();
        tick();
        durations.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    durations.sort_by(f64::total_cmp);
    let sum: f64 = durations.iter().sum();
    let count = durations.len().max(1);
    let p95_idx = ((count - 1) * 95) / 100;
    BenchReport {
        name,
        samples,
        avg_ms: sum / (count as f64),
        p95_ms: durations.get(p95_idx).copied().unwrap_or(0.0),
        max_ms: durations.last().copied().unwrap_or(0.0),
        setup_ms,
        memory_mb,
        target_ms,
    }
}
