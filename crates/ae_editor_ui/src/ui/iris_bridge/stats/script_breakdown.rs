// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Per-File Scripting Budget Breakdown Builder
//!
//! Renders real-time WASM and Rhai per-script CPU execution telemetry, faulted counts,
//! segmented cost bars, and zero-heap reactive row updates inside the `Stats` panel.

use super::cpu_breakdown::write_ms_fixed2;
use ae_plugin_api::ScriptLanguageKind;
use ae_scripting::{ScriptBudgetSnapshot, ScriptPerFileTelemetry};
use irisui::prelude::*;
use std::fmt::Write;

/// Maximum number of sorted script file telemetry rows rendered inside the breakdown card.
pub const MAX_SCRIPT_STAT_ROWS: usize = 8;

/// Semantic tag for the scripting summary CPU time readout.
pub const STATS_TAG_SCRIPT_TOTAL: u64 = UiTag::from_str("stats.script.total").raw();
/// Semantic tag for the total active script instance count readout.
pub const STATS_TAG_SCRIPT_INSTANCES: u64 = UiTag::from_str("stats.script.instances").raw();
/// Semantic tag for the faulted script instance count readout.
pub const STATS_TAG_SCRIPT_FAULTED: u64 = UiTag::from_str("stats.script.faulted").raw();

const SCRIPT_ROW_TAGS: [u64; MAX_SCRIPT_STAT_ROWS] = [
    UiTag::from_str("stats.script.row.0").raw(),
    UiTag::from_str("stats.script.row.1").raw(),
    UiTag::from_str("stats.script.row.2").raw(),
    UiTag::from_str("stats.script.row.3").raw(),
    UiTag::from_str("stats.script.row.4").raw(),
    UiTag::from_str("stats.script.row.5").raw(),
    UiTag::from_str("stats.script.row.6").raw(),
    UiTag::from_str("stats.script.row.7").raw(),
];

const SCRIPT_BAR_PALETTE: [Color; MAX_SCRIPT_STAT_ROWS] = [
    Color::rgba(0.18, 0.78, 0.96, 1.0),
    Color::rgba(0.96, 0.56, 0.16, 1.0),
    Color::rgba(0.42, 0.86, 0.44, 1.0),
    Color::rgba(0.70, 0.46, 0.95, 1.0),
    Color::rgba(0.95, 0.36, 0.52, 1.0),
    Color::rgba(0.92, 0.78, 0.22, 1.0),
    Color::rgba(0.28, 0.66, 0.90, 1.0),
    Color::rgba(0.60, 0.74, 0.82, 1.0),
];

/// Returns whether `tag` belongs to the Stats panel's per-file scripting breakdown rows.
#[inline]
#[must_use]
pub fn is_script_stats_tag(tag: u64) -> bool {
    tag == STATS_TAG_SCRIPT_TOTAL
        || tag == STATS_TAG_SCRIPT_INSTANCES
        || tag == STATS_TAG_SCRIPT_FAULTED
        || SCRIPT_ROW_TAGS.contains(&tag)
}

/// Computes a structural digest over `(script_path, language)` ordering so [`super::StatsPanelState`]
/// triggers a structural panel redraw only when active script files or their descending sort order changes.
#[must_use]
pub fn script_budget_structural_digest(budget: &ScriptBudgetSnapshot) -> u64 {
    budget
        .per_file
        .iter()
        .take(MAX_SCRIPT_STAT_ROWS)
        .fold(budget.per_file.len() as u64, |acc, row| {
            hash_step(acc, row.script_path.as_bytes(), row.language)
        })
}

#[inline]
fn hash_step(acc: u64, bytes: &[u8], language: ScriptLanguageKind) -> u64 {
    bytes.iter().fold(
        (acc ^ match language {
            ScriptLanguageKind::Wasm => 1_u64,
            ScriptLanguageKind::Rhai => 2_u64,
        })
        .wrapping_mul(0x0100_0000_01b3),
        |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3),
    )
}

#[inline]
const fn language_tag(language: ScriptLanguageKind) -> &'static str {
    match language {
        ScriptLanguageKind::Wasm => "WASM",
        ScriptLanguageKind::Rhai => "Rhai",
    }
}

#[inline]
fn write_micros<const N: usize>(buf: &mut StackString<N>, exec_us: u64) {
    if exec_us >= 1_000 {
        write_ms_fixed2(buf, exec_us as f32 / 1_000.0);
    } else {
        buf.write_fmt(format_args!("{exec_us} us")).ok();
    }
}

#[inline]
fn write_row_value<const N: usize>(buf: &mut StackString<N>, row: &ScriptPerFileTelemetry) {
    if row.faulted_count > 0 {
        buf.write_fmt(format_args!(
            "{} [{}x | {} err] ",
            language_tag(row.language),
            row.instance_count,
            row.faulted_count
        ))
        .ok();
    } else {
        buf.write_fmt(format_args!(
            "{} [{}x] ",
            language_tag(row.language),
            row.instance_count
        ))
        .ok();
    }
    write_micros(buf, row.total_exec_us);
}

#[inline]
fn total_budget_den(budget: &ScriptBudgetSnapshot) -> f32 {
    (budget.total_exec_us.max(1)) as f32
}

#[inline]
fn build_script_segment_array(
    budget: &ScriptBudgetSnapshot,
) -> [(f32, Color); MAX_SCRIPT_STAT_ROWS] {
    core::array::from_fn(|idx| {
        budget
            .per_file
            .get(idx)
            .map_or((0.0, SCRIPT_BAR_PALETTE[idx]), |entry| {
                (
                    entry.total_exec_us as f32 / total_budget_den(budget),
                    SCRIPT_BAR_PALETTE[idx],
                )
            })
    })
}

/// Renders the declarative per-file Scripting CPU Budget telemetry section inside a Stats card.
pub fn build_script_budget_content(scope: &mut UiScope<'_>, budget: &ScriptBudgetSnapshot) {
    scope.container(Style::new().flex_col().gap(4.0), |col| {
        col.metric_dot_row_fmt::<24, _>(
            "Active Script Instances",
            STATS_TAG_SCRIPT_INSTANCES,
            Color::rgba(0.18, 0.78, 0.96, 1.0),
            None,
            |buf| {
                buf.write_fmt(format_args!("{}", budget.total_instances))
                    .ok();
            },
        );
        col.metric_dot_row_fmt::<24, _>(
            "Faulted Scripts",
            STATS_TAG_SCRIPT_FAULTED,
            if budget.total_faulted > 0 {
                Color::rgba(0.95, 0.30, 0.30, 1.0)
            } else {
                Color::rgba(0.38, 0.84, 0.48, 1.0)
            },
            None,
            |buf| {
                buf.write_fmt(format_args!("{}", budget.total_faulted)).ok();
            },
        );

        col.branch(
            budget.per_file.is_empty(),
            |empty| {
                empty.text_colored(
                    "No active script files ticking in current frame.",
                    empty.theme().text_muted,
                );
            },
            |populated| {
                populated.segmented_bar(&build_script_segment_array(budget));
                budget
                    .per_file
                    .iter()
                    .take(MAX_SCRIPT_STAT_ROWS)
                    .enumerate()
                    .for_each(|(idx, row)| {
                        populated.metric_dot_row_fmt::<48, _>(
                            &row.script_path,
                            SCRIPT_ROW_TAGS[idx],
                            SCRIPT_BAR_PALETTE[idx],
                            None,
                            |buf| write_row_value(buf, row),
                        );
                    });
            },
        );

        col.container(
            Style::new()
                .flex_row()
                .align_items(AlignItems::Center)
                .height(18.0)
                .margin_insets(Insets::new(2.0, 0.0, 0.0, 0.0)),
            |r| {
                r.text_colored("Total Script Frame:", Color::rgba(0.86, 0.88, 0.92, 1.0));
                r.spacer();
                r.text_colored_tagged_fmt::<24, _>(
                    Color::rgba(0.78, 0.90, 1.0, 1.0),
                    STATS_TAG_SCRIPT_TOTAL,
                    |buf| write_micros(buf, budget.total_exec_us),
                );
            },
        );
    });
}

/// Updates per-file scripting budget labels in-place without tree reconstruction or heap allocations.
pub fn update_script_budget_texts(scope: &mut UiScope<'_>, budget: &ScriptBudgetSnapshot) -> bool {
    scope.update_live_text_fmt::<24, _>(STATS_TAG_SCRIPT_INSTANCES, |buf| {
        buf.write_fmt(format_args!("{}", budget.total_instances))
            .ok();
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_SCRIPT_FAULTED, |buf| {
        buf.write_fmt(format_args!("{}", budget.total_faulted)).ok();
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_SCRIPT_TOTAL, |buf| {
        write_micros(buf, budget.total_exec_us);
    }) | budget
        .per_file
        .iter()
        .take(MAX_SCRIPT_STAT_ROWS)
        .enumerate()
        .fold(false, |changed, (idx, row)| {
            changed
                | scope.update_live_text_fmt::<48, _>(SCRIPT_ROW_TAGS[idx], |buf| {
                    write_row_value(buf, row);
                })
        })
}
