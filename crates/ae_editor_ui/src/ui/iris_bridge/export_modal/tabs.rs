// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative tab views for the `Export Project` window (`Target & Worlds`,
//! `Packaging & Budget`, and `Toolchain & Report`) with zero imperative `let` bindings.

use super::styles::{
    EXPORT_LABEL_WIDTH, export_button_group_style, export_combo_layout, export_compact_btn_style,
    export_field_flex_style, export_form_row_style, export_kv_row_style, export_label_style,
};
use super::types::{
    COMPRESSION_LABELS, ExportDialogState, ExportReportSummary, ExportToolchainSnapshot,
    TARGET_LABELS, compression_to_index, index_to_compression, index_to_target,
    target_texture_profile_label, target_to_index, write_formatted_bytes,
};
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::widgets::declarative::scope::ComboBoxMapConfig;
use irisui::workbench::ActionBus;

/// Renders a compact declarative button with stable semantic tag and hover styling.
pub(super) fn compact_button(
    scope: &mut UiScope<'_>,
    label: &str,
    tag_key: &str,
    on_click: impl FnOnce(),
) {
    scope
        .container_tagged_resp(
            tag_key,
            export_compact_btn_style(
                &scope.theme(),
                scope.is_tag_hovered(UiTag::from_str(tag_key).raw()),
            ),
            WidgetRole::Button,
            UiTag::from_str(tag_key).raw(),
            |btn| {
                btn.label_styled_passive(
                    label,
                    label,
                    11.0,
                    btn.theme().text_primary,
                    TextAlign::Center,
                    Style::new(),
                );
            },
        )
        .on_click(on_click);
}

fn aligned_text_row(scope: &mut UiScope<'_>, label: &str, _tag_key: &str, value: &mut String) {
    scope.prop_text_styled(label, value, Some(EXPORT_LABEL_WIDTH), "Unlimited");
}

fn status_kv_row(scope: &mut UiScope<'_>, label: &str, value: &str, color: Color) {
    scope.container_passive_named(label, export_kv_row_style(), |row| {
        row.label_styled_passive(
            label,
            label,
            11.0,
            row.theme().text_secondary,
            TextAlign::Left,
            Style::new().flex_shrink(0.0),
        );
        row.label_styled_passive(
            value,
            value,
            11.0,
            color,
            TextAlign::Right,
            Style::new().flex_shrink(1.0).min_width(0.0),
        );
    });
}

fn bytes_kv_row(scope: &mut UiScope<'_>, label: &str, bytes: u64, limit: Option<u64>) {
    scope.container_passive_named(label, export_kv_row_style(), |row| {
        row.label_styled_passive(
            label,
            label,
            11.0,
            row.theme().text_secondary,
            TextAlign::Left,
            Style::new().flex_shrink(0.0),
        );
        row.text_colored_fmt(
            if limit.is_some_and(|cap| bytes > cap) {
                Color::hex("#ef4444")
            } else {
                row.theme().text_primary
            },
            |b| {
                write_formatted_bytes(b, bytes);
                limit.into_iter().for_each(|cap| {
                    b.push_str(" / ");
                    write_formatted_bytes(b, cap);
                });
            },
        );
    });
}

/// Renders Tab 0: target platform metadata, output path picker, standalone toggle, and worlds checklist.
pub(super) fn render_target_and_worlds_tab(
    col: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.section_heading(
        "Target & Output",
        "Select deployment platform, texture profile, and output folder.",
    );
    col.titled_surface_card("Platform", |card| {
        card.prop_combobox_mapped_styled_on_change(
            ComboBoxMapConfig {
                label: "Target Platform",
                current_idx: target_to_index(state.target),
                options: &TARGET_LABELS,
                layout: export_combo_layout(),
            },
            &mut state.target,
            index_to_target,
            |_| {
                state.needs_env_refresh = true;
                action_bus.emit(EngineUiAction::RefreshExportEnvironment);
            },
        );
        status_kv_row(
            card,
            "Cargo Triple",
            state.target.cargo_triple(),
            card.theme().text_primary,
        );
        status_kv_row(
            card,
            "Runtime Artifact",
            state.target.binary_filename(),
            card.theme().text_primary,
        );
        status_kv_row(
            card,
            "Texture Profile",
            target_texture_profile_label(state.target),
            card.theme().text_primary,
        );
        card.container_passive_named("ExportOutputDirRow", export_form_row_style(), |row| {
            row.label_styled_passive(
                "Output Directory",
                "Output Directory",
                11.5,
                row.theme().text_secondary,
                TextAlign::Left,
                export_label_style(),
            );
            row.container_passive_named("ExportOutFieldWrap", export_field_flex_style(), |wrap| {
                wrap.text_input_with_width_tagged(
                    "dist_export/standalone",
                    UiTag::from_str("export.output_dir").raw(),
                    0.0,
                    &mut state.output_dir,
                );
                compact_button(wrap, "Browse...", "export.browse_output", || {
                    action_bus.emit(EngineUiAction::PickExportOutputDir);
                });
            });
        });
        card.prop_checkbox("Compile Standalone Binary", &mut state.build_binary);
    });

    col.titled_surface_card("Worlds to Package", |card| {
        card.container_passive_named("ExportWorldActions", export_kv_row_style(), |bar| {
            bar.label_desc(
                "ExportWorldsDesc",
                "Entry world is always included; check extra .aeworld scenes to bundle.",
            );
            bar.container_passive_named("ExportWorldBtns", export_button_group_style(), |btns| {
                compact_button(btns, "All", "export.worlds_all", || {
                    state
                        .available_worlds
                        .iter_mut()
                        .for_each(|w| w.selected = true);
                });
                compact_button(btns, "None", "export.worlds_none", || {
                    state
                        .available_worlds
                        .iter_mut()
                        .for_each(|w| w.selected = w.is_entry);
                });
                compact_button(btns, "Refresh", "export.worlds_refresh", || {
                    action_bus.emit(EngineUiAction::RefreshExportEnvironment);
                });
            });
        });
        card.when(state.available_worlds.is_empty(), |inner| {
            inner.empty_notice(
                "ExportNoWorlds",
                "No .aeworld files discovered yet. Active scene will be bundled automatically.",
            );
        });
        for world in &mut state.available_worlds {
            card.prop_checkbox(&world.label, &mut world.selected);
        }
    });
}

/// Renders Tab 1: `.aepak` compression profile and all 7 [`ae_export::BuildSizeBudget`] ceilings.
pub(super) fn render_packaging_and_budget_tab(
    col: &mut UiScope<'_>,
    state: &mut ExportDialogState,
) {
    col.section_heading(
        "Packaging & Size Budgets",
        "Configure .aepak block compression and fail-fast byte ceilings enforced during cooking.",
    );
    col.titled_surface_card("Archive Compression", |card| {
        card.prop_combobox_mapped_styled(
            "Compression",
            compression_to_index(state.compression),
            &COMPRESSION_LABELS,
            export_combo_layout(),
            &mut state.compression,
            index_to_compression,
        );
        card.label_desc(
            "ExportCompressionHint",
            "LZ4 splits payloads into independent 64 KiB random-access blocks. Raw disables compression.",
        );
    });

    col.titled_surface_card("Build Size Budget (Bytes)", |card| {
        card.container_passive_named("ExportBudgetHeader", export_kv_row_style(), |bar| {
            bar.label_desc(
                "ExportBudgetHint",
                "Leave any ceiling blank to disable enforcement for that category.",
            );
            compact_button(bar, "Clear All", "export.budget_clear", || {
                state.clear_budgets();
            });
        });
        aligned_text_row(
            card,
            "Max Pak Bytes",
            "export.budget_pak",
            &mut state.max_total_pak_bytes,
        );
        aligned_text_row(
            card,
            "Max Single Asset Bytes",
            "export.budget_single",
            &mut state.max_single_asset_bytes,
        );
        aligned_text_row(
            card,
            "Max Texture Bytes",
            "export.budget_texture",
            &mut state.max_texture_bytes,
        );
        aligned_text_row(
            card,
            "Max UI Atlas Bytes",
            "export.budget_ui_atlas",
            &mut state.max_ui_atlas_bytes,
        );
        aligned_text_row(
            card,
            "Max Hit Mask Bytes",
            "export.budget_hit_mask",
            &mut state.max_hit_mask_bytes,
        );
        aligned_text_row(
            card,
            "Max Audio Bytes",
            "export.budget_audio",
            &mut state.max_audio_bytes,
        );
        aligned_text_row(
            card,
            "Max Mesh Bytes",
            "export.budget_mesh",
            &mut state.max_mesh_bytes,
        );
        card.when_some(state.parse_budget().err(), |inner, err| {
            inner.label_styled_passive(
                "ExportBudgetError",
                &err,
                11.0,
                Color::hex("#ef4444"),
                TextAlign::Left,
                Style::new(),
            );
        });
    });
}

fn render_toolchain_card(
    col: &mut UiScope<'_>,
    is_android: bool,
    toolchain: Option<&ExportToolchainSnapshot>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.titled_surface_card("Toolchain Preflight", |card| {
        card.container_passive_named("ExportToolchainBar", export_kv_row_style(), |bar| {
            bar.label_desc(
                "ExportToolchainDesc",
                "Checks rustup target stdlib, linker, and Android SDK/NDK/JDK/Gradle availability.",
            );
            compact_button(bar, "Refresh Checks", "export.toolchain_refresh", || {
                action_bus.emit(EngineUiAction::RefreshExportEnvironment);
            });
        });
        card.branch(
            toolchain.is_none(),
            |empty| empty.empty_notice("ExportNoToolchain", "Preflight check has not run yet."),
            |filled| {
                filled.when_some(toolchain, |inner, snap| {
                    status_kv_row(
                        inner,
                        "Rust Target",
                        if snap.preflight.rustup_target_installed {
                            "Installed"
                        } else {
                            "Missing"
                        },
                        ready_color(snap.preflight.rustup_target_installed),
                    );
                    status_kv_row(
                        inner,
                        "System Linker",
                        if snap.preflight.linker_available {
                            "Available"
                        } else {
                            "Missing"
                        },
                        ready_color(snap.preflight.linker_available),
                    );
                    inner.when(is_android, |a| {
                        status_kv_row(
                            a,
                            "Android SDK",
                            bool_label(snap.android_sdk_ready),
                            ready_color(snap.android_sdk_ready),
                        );
                        status_kv_row(
                            a,
                            "Android NDK",
                            bool_label(snap.android_ndk_ready),
                            ready_color(snap.android_ndk_ready),
                        );
                        status_kv_row(
                            a,
                            "JDK (JAVA_HOME)",
                            bool_label(snap.android_java_ready),
                            ready_color(snap.android_java_ready),
                        );
                        status_kv_row(
                            a,
                            "Gradle CLI",
                            bool_label(snap.android_gradle_ready),
                            ready_color(snap.android_gradle_ready),
                        );
                    });
                    for hint in &snap.preflight.missing_hints {
                        inner.label_styled_passive(
                            "ExportHint",
                            hint,
                            11.0,
                            Color::hex("#f59e0b"),
                            TextAlign::Left,
                            Style::new(),
                        );
                    }
                });
            },
        );
    });
}

fn render_last_report_card(
    col: &mut UiScope<'_>,
    report: Option<&ExportReportSummary>,
    budget: Option<ae_export::BuildSizeBudget>,
) {
    col.titled_surface_card("Last Export Report", |card| {
        card.when(report.is_none(), |empty| {
            empty.empty_notice(
                "ExportNoReport",
                "Run an export to inspect cook cache hits, atlas/font bake stats, and byte breakdown.",
            );
        });
        card.when_some(report, |inner, rep| {
            status_kv_row(inner, "Archive Path", &rep.pak_path.to_string_lossy(), inner.theme().text_primary);
            inner.when_some(rep.executable_path.as_ref(), |exe_row, exe| {
                status_kv_row(exe_row, "Binary / APK", &exe.to_string_lossy(), exe_row.theme().text_primary);
            });
            bytes_kv_row(inner, "Total .aepak", rep.summary.pak_bytes, budget.and_then(|b| b.max_total_pak_bytes));
            bytes_kv_row(inner, "Textures", rep.size_report.texture_bytes, budget.and_then(|b| b.max_texture_bytes));
            bytes_kv_row(inner, "UI Atlases", rep.size_report.ui_atlas_bytes, budget.and_then(|b| b.max_ui_atlas_bytes));
            bytes_kv_row(inner, "Hit Masks", rep.size_report.hit_mask_bytes, budget.and_then(|b| b.max_hit_mask_bytes));
            bytes_kv_row(inner, "Audio", rep.size_report.audio_bytes, budget.and_then(|b| b.max_audio_bytes));
            bytes_kv_row(inner, "Meshes", rep.size_report.mesh_bytes, budget.and_then(|b| b.max_mesh_bytes));
            bytes_kv_row(inner, "Largest Asset", rep.size_report.largest_asset_bytes, budget.and_then(|b| b.max_single_asset_bytes));
            inner.divider(inner.theme().card_border);
            inner.key_value("Worlds Packed", &rep.worlds_packed.to_string());
            inner.key_value("Total Assets", &rep.summary.total_assets.to_string());
            inner.key_value("Cache Hits / Fresh / Raw", &format!("{} / {} / {}", rep.summary.cache_hits, rep.summary.cooked_fresh, rep.summary.raw_copied));
            inner.key_value("Hit Masks Baked", &rep.summary.hit_masks_baked.to_string());
            inner.key_value("UI Atlas Sprites", &rep.summary.ui_atlas_sprites.to_string());
            inner.key_value("Font Subset Glyphs", &rep.summary.font_subset_glyphs.to_string());
            inner.when(!rep.warnings.is_empty(), |warn_box| {
                warn_box.divider(warn_box.theme().card_border);
                warn_box.label_styled_passive(
                    "ExportWarnTitle",
                    "Warnings",
                    11.0,
                    Color::hex("#f59e0b"),
                    TextAlign::Left,
                    Style::new(),
                );
                for warning in &rep.warnings {
                    warn_box.label_desc("ExportWarningRow", warning);
                }
            });
        });
    });
}

/// Renders Tab 2: live toolchain preflight snapshot and detailed last export report.
pub(super) fn render_toolchain_and_report_tab(
    col: &mut UiScope<'_>,
    state: &ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.section_heading(
        "Toolchain & Report",
        "Verify compiler readiness and inspect the full cook summary and warnings.",
    );
    render_toolchain_card(
        col,
        state.target == ae_export::ExportTarget::AndroidArm64,
        state.toolchain.as_ref(),
        action_bus,
    );
    render_last_report_card(
        col,
        state.last_report.as_ref(),
        state.parse_budget().ok().flatten(),
    );
}

const fn ready_color(ready: bool) -> Color {
    if ready {
        Color::rgba(0.133, 0.773, 0.369, 1.0)
    } else {
        Color::rgba(0.937, 0.267, 0.267, 1.0)
    }
}

const fn bool_label(ready: bool) -> &'static str {
    if ready { "Detected" } else { "Missing" }
}
