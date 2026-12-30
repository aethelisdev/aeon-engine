// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Global Physics2DSettings Section
//!
//! Pure declarative view for gravity, length unit, solver/substep counts, query filters,
//! read-only determinism profile, and project default surface material.

use ae_plugin_api::{DeterminismProfile2D, Physics2DSettings, PhysicsSimulationMode2D};
use irisui::prelude::*;

use crate::ui::iris_bridge::inspector::components::physics_2d::common::draw_material_2d_fields;

const SIM_MODE_LABELS: [&str; 2] = ["FixedAuto", "ScriptManual"];

#[inline]
#[must_use]
const fn sim_mode_to_index(mode: PhysicsSimulationMode2D) -> usize {
    match mode {
        PhysicsSimulationMode2D::FixedAuto => 0,
        PhysicsSimulationMode2D::ScriptManual => 1,
    }
}

#[inline]
#[must_use]
const fn index_to_sim_mode(idx: usize) -> PhysicsSimulationMode2D {
    match idx {
        1 => PhysicsSimulationMode2D::ScriptManual,
        _ => PhysicsSimulationMode2D::FixedAuto,
    }
}

fn draw_u32_prop(scope: &mut UiScope<'_>, label: &str, val: &mut u32, min: i32, max: i32) {
    scope.edit_snapshot(
        &(*val as i32),
        |s, draft| {
            s.prop_i32(label, draft, min..=max);
        },
        |_, next| *val = next.clamp(min, max) as u32,
    );
}

fn draw_usize_prop(scope: &mut UiScope<'_>, label: &str, val: &mut usize, min: i32, max: i32) {
    scope.edit_snapshot(
        &(*val as i32),
        |s, draft| {
            s.prop_i32(label, draft, min..=max);
        },
        |_, next| *val = next.clamp(min, max) as usize,
    );
}

/// Renders global solver, simulation step, query, and default material controls for [`Physics2DSettings`].
pub fn draw_physics_2d_settings_section(scope: &mut UiScope<'_>, cfg: &mut Physics2DSettings) {
    scope.titled_surface_card("Simulation & Solver Settings", |card| {
        card.prop_vec2_xy("Gravity:", &mut cfg.gravity, 0.1);
        card.prop_f32(
            "Length Unit (px/m):",
            &mut cfg.length_unit,
            0.01..=10_000.0,
            0.1,
        );
        card.prop_combobox_mapped(
            "Simulation Mode:",
            sim_mode_to_index(cfg.simulation_mode),
            &SIM_MODE_LABELS,
            &mut cfg.simulation_mode,
            index_to_sim_mode,
        );
        card.labeled_status(
            "Build Determinism:",
            match cfg.build_determinism {
                DeterminismProfile2D::Strict => "Strict (Single-Thread + libm)",
                DeterminismProfile2D::Fast => "Fast (Parallel Solver)",
            },
            match cfg.build_determinism {
                DeterminismProfile2D::Strict => Color::rgba(0.32, 0.88, 0.56, 1.0),
                DeterminismProfile2D::Fast => Color::rgba(0.95, 0.72, 0.28, 1.0),
            },
        );
        card.divider_themed();
        draw_usize_prop(
            card,
            "Solver Iterations:",
            &mut cfg.solver_iterations,
            1,
            64,
        );
        draw_usize_prop(card, "PGS Iterations:", &mut cfg.pgs_iterations, 1, 32);
        draw_usize_prop(
            card,
            "Stabilization Iters:",
            &mut cfg.stabilization_iterations,
            0,
            16,
        );
        draw_u32_prop(card, "Substeps:", &mut cfg.substeps, 1, 16);
        draw_usize_prop(card, "Max CCD Substeps:", &mut cfg.max_ccd_substeps, 0, 16);
        draw_u32_prop(
            card,
            "Max Steps / Frame:",
            &mut cfg.max_steps_per_frame,
            1,
            32,
        );
        card.divider_themed();
        card.prop_bool("Auto Sync Transforms:", &mut cfg.auto_sync_transforms);
        card.prop_bool("Queries Hit Triggers:", &mut cfg.queries_hit_triggers);
        card.prop_bool("Queries Start Inside:", &mut cfg.queries_start_in_colliders);
        card.collapsing_section(
            "p2d_default_mat",
            None,
            "Project Default Material",
            false,
            |ms| {
                draw_material_2d_fields(ms, &mut cfg.default_material);
            },
        );
    });
}
