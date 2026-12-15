// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standalone determinism verification probe executable for cross-architecture (`x86_64` vs
//! `aarch64`) checksum comparison on target hosts, Android runners, or QEMU user-space.

use std::io::Write;

use ae_2d_physics::determinism::{build_determinism_profile, compute_cross_arch_physics_digest};

fn main() {
    let profile = build_determinism_profile();
    let digest = compute_cross_arch_physics_digest();
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "ae-2d-physics determinism_probe arch={} os={} profile={profile:?} digest=0x{digest:016x}",
        std::env::consts::ARCH,
        std::env::consts::OS,
    );
}
