// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative tab views for the `Export Project` window (`Target & Worlds`,
//! `Packaging & Budget`, and `Toolchain & Report`) with zero imperative `let` bindings.

use super::styles::{
    EXPORT_LABEL_WIDTH, export_button_group_style, export_card_body_style, export_combo_layout,
    export_field_flex_style, export_form_row_style, export_icon_preview_box_style,
    export_kv_row_style, export_kv_stack_style, export_label_style,
};
use super::types::{
    ANDROID_FORMAT_LABELS, BUILD_PROFILE_LABELS, COMPRESSION_LABELS,
    EXPORT_ICON_PREVIEW_TEXTURE_ID, ExportDialogState, ExportReportSummary,
    ExportToolchainSnapshot, ExportUiAction, TARGET_LABELS, android_format_to_index,
    compression_to_index, index_to_android_format, index_to_compression, index_to_profile,
    index_to_target, profile_to_index, target_texture_profile_label, target_to_index,
    write_formatted_bytes,
};
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::widgets::declarative::Button;
use irisui::widgets::declarative::scope::ComboBoxMapConfig;
use irisui::workbench::ActionBus;

/// Renders a compact native declarative button with stable semantic tag and intrinsic sizing.
pub(super) fn compact_button(
    scope: &mut UiScope<'_>,
    label: &str,
    tag_key: &str,
    on_click: impl FnOnce(),
) {
    scope
        .add(
            Button::new(label)
                .tag(UiTag::from_str(tag_key).raw())
                .height(26.0)
                .padding(Insets::new(4.0, 12.0, 4.0, 12.0)),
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
        None,
        "Target & Output",
        "Select deployment platform, texture profile, and output folder.",
    );
    col.titled_surface_card("Platform", |card| {
        card.container_passive_named("ExportPlatformBody", export_card_body_style(), |body| {
            body.prop_combobox_mapped_styled_on_change(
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
                    action_bus.emit(EngineUiAction::Export(ExportUiAction::RefreshEnvironment));
                },
            );
            body.container_passive_named("ExportPlatformMeta", export_kv_stack_style(), |meta| {
                status_kv_row(
                    meta,
                    "Cargo Triple",
                    state.target.cargo_triple(),
                    meta.theme().text_primary,
                );
                status_kv_row(
                    meta,
                    "Runtime Artifact",
                    state.target.binary_filename(),
                    meta.theme().text_primary,
                );
                status_kv_row(
                    meta,
                    "Texture Profile",
                    target_texture_profile_label(state.target),
                    meta.theme().text_primary,
                );
            });
            body.divider(body.theme().card_border);
            body.container_passive_named("ExportOutputDirRow", export_form_row_style(), |row| {
                row.label_styled_passive(
                    "Output Directory",
                    "Output Directory",
                    11.5,
                    row.theme().text_secondary,
                    TextAlign::Left,
                    export_label_style(),
                );
                row.container_passive_named(
                    "ExportOutFieldWrap",
                    export_field_flex_style(),
                    |wrap| {
                        wrap.text_input_with_width_tagged(
                            "dist_export/standalone",
                            UiTag::from_str("export.output_dir").raw(),
                            0.0,
                            &mut state.output_dir,
                        );
                        compact_button(wrap, "Browse...", "export.browse_output", || {
                            action_bus.emit(EngineUiAction::Export(ExportUiAction::PickOutputDir));
                        });
                    },
                );
            });
            body.prop_checkbox("Compile Standalone Binary", &mut state.build_binary);
            body.prop_combobox_mapped_styled(
                "Build Profile",
                profile_to_index(state.build_profile),
                &BUILD_PROFILE_LABELS,
                export_combo_layout(),
                &mut state.build_profile,
                index_to_profile,
            );
            body.when(state.target != ae_export::ExportTarget::AndroidArm64, |d| {
                d.prop_checkbox("Run After Export", &mut state.run_after_export);
            });
        });
    });

    col.titled_surface_card("App Metadata (Optional Overrides)", |card| {
        card.container_passive_named("ExportMetaBody", export_card_body_style(), |body| {
            body.prop_text_styled(
                "App Name",
                &mut state.app_name,
                Some(EXPORT_LABEL_WIDTH),
                "From aeon_project.json",
            );
            body.prop_text_styled(
                "Company Name",
                &mut state.company_name,
                Some(EXPORT_LABEL_WIDTH),
                "Aeon Engine",
            );
            body.prop_text_styled(
                "Package ID",
                &mut state.package_id,
                Some(EXPORT_LABEL_WIDTH),
                "Auto-derived (com.aeon...)",
            );
            body.prop_text_styled(
                "Version Name",
                &mut state.version_name,
                Some(EXPORT_LABEL_WIDTH),
                "1.0.0",
            );
            body.prop_text_styled(
                "Version Code",
                &mut state.version_code,
                Some(EXPORT_LABEL_WIDTH),
                "1",
            );
            body.container_passive_named("ExportIconRow", export_form_row_style(), |row| {
                row.label_styled_passive(
                    "App Icon (PNG)",
                    "App Icon (PNG)",
                    11.5,
                    row.theme().text_secondary,
                    TextAlign::Left,
                    export_label_style(),
                );
                row.container_passive_named("ExportIconWrap", export_field_flex_style(), |wrap| {
                    wrap.container_passive_named(
                        "ExportIconPreviewFrame",
                        export_icon_preview_box_style(&wrap.theme()),
                        |frame| {
                            frame.when(state.has_icon_preview, |f| {
                                f.external_texture(EXPORT_ICON_PREVIEW_TEXTURE_ID, 28.0, 28.0);
                            });
                        },
                    );
                    wrap.text_input_with_width_tagged(
                        "icon.png (optional)",
                        UiTag::from_str("export.icon_path").raw(),
                        0.0,
                        &mut state.icon_path,
                    );
                    compact_button(wrap, "Browse...", "export.browse_icon", || {
                        action_bus.emit(EngineUiAction::Export(ExportUiAction::PickIconPath));
                    });
                });
            });
        });
    });

    col.when(
        state.target == ae_export::ExportTarget::AndroidArm64,
        |android| {
            render_android_signing_card(android, state, action_bus);
        },
    );

    col.titled_surface_card("Worlds to Package", |card| {
        card.container_passive_named("ExportWorldsBody", export_card_body_style(), |body| {
            body.container_passive_named("ExportWorldActions", export_kv_row_style(), |bar| {
                bar.label_desc(
                    "ExportWorldsDesc",
                    "Entry world is always included; check extra .aeworld scenes to bundle.",
                );
                bar.container_passive_named(
                    "ExportWorldBtns",
                    export_button_group_style(),
                    |btns| {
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
                            action_bus
                                .emit(EngineUiAction::Export(ExportUiAction::RefreshEnvironment));
                        });
                    },
                );
            });
            body.when(state.available_worlds.is_empty(), |inner| {
                inner.empty_notice(
                    "ExportNoWorlds",
                    "No .aeworld files discovered yet. Active scene will be bundled automatically.",
                );
            });
            for world in &mut state.available_worlds {
                body.prop_checkbox(&world.label, &mut world.selected);
            }
        });
    });
}

fn render_android_signing_card(
    col: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.titled_surface_card("Android Package & Release Signing", |card| {
        card.container_passive_named("ExportAndroidBody", export_card_body_style(), |body| {
            body.prop_combobox_mapped_styled(
                "Output Format",
                android_format_to_index(state.android_output_format),
                &ANDROID_FORMAT_LABELS,
                export_combo_layout(),
                &mut state.android_output_format,
                index_to_android_format,
            );
            body.prop_checkbox("Enable Release Signing", &mut state.android_signing_enabled);
            body.label_desc(
                "ExportSigningSecurityNote",
                "Passwords stay in memory only and are never saved to export_presets.json (env fallback: AEON_ANDROID_STORE_PASSWORD).",
            );
            body.when(state.android_signing_enabled, |s| {
                render_android_signing_fields(s, state, action_bus);
            });
        });
    });
}

fn render_android_signing_fields(
    body: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    body.container_passive_named("ExportKsRow", export_form_row_style(), |row| {
        row.label_styled_passive(
            "Keystore Path",
            "Keystore Path",
            11.5,
            row.theme().text_secondary,
            TextAlign::Left,
            export_label_style(),
        );
        row.container_passive_named("ExportKsWrap", export_field_flex_style(), |wrap| {
            wrap.text_input_with_width_tagged(
                "release.jks",
                UiTag::from_str("export.android_keystore").raw(),
                0.0,
                &mut state.android_keystore_path,
            );
            compact_button(wrap, "Browse...", "export.browse_keystore", || {
                action_bus.emit(EngineUiAction::Export(ExportUiAction::PickKeystorePath));
            });
        });
    });
    body.prop_text_styled(
        "Key Alias",
        &mut state.android_key_alias,
        Some(EXPORT_LABEL_WIDTH),
        "release",
    );
    body.prop_text_with_options(
        "Store Password",
        &mut state.android_store_password,
        PropertyTextOptions {
            placeholder: "Memory only / env fallback",
            label_width: Some(EXPORT_LABEL_WIDTH),
            clipboard_shortcuts_enabled: false,
            password: true,
            ..PropertyTextOptions::new()
        },
    );
    body.prop_text_with_options(
        "Key Password",
        &mut state.android_key_password,
        PropertyTextOptions {
            placeholder: "Blank reuses store password",
            label_width: Some(EXPORT_LABEL_WIDTH),
            clipboard_shortcuts_enabled: false,
            password: true,
            ..PropertyTextOptions::new()
        },
    );
    body.container_passive_named("ExportKeyGenRow", export_kv_row_style(), |bar| {
        bar.label_desc(
            "ExportKeyGenHint",
            "No keystore yet? Generate a PKCS12 RSA-2048 keystore via JDK keytool.",
        );
        compact_button(bar, "Generate Keystore", "export.generate_keystore", || {
            action_bus.emit(EngineUiAction::Export(ExportUiAction::GenerateKeystore));
        });
    });
}

/// Renders Tab 1: `.aepak` compression profile, cache cleanup, and all 7 [`ae_export::BuildSizeBudget`] ceilings.
pub(super) fn render_packaging_and_budget_tab(
    col: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.section_heading(
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_PACKAGE)),
        "Packaging & Size Budgets",
        "Configure .aepak block compression and fail-fast byte ceilings enforced during cooking.",
    );
    col.titled_surface_card("Archive Compression", |card| {
        card.container_passive_named("ExportCompBody", export_card_body_style(), |body| {
            body.prop_combobox_mapped_styled(
                "Compression",
                compression_to_index(state.compression),
                &COMPRESSION_LABELS,
                export_combo_layout(),
                &mut state.compression,
                index_to_compression,
            );
            body.label_desc(
                "ExportCompressionHint",
                "LZ4 splits payloads into independent 64 KiB random-access blocks. Raw disables compression.",
            );
            body.divider(body.theme().card_border);
            body.container_passive_named("ExportCacheRow", export_kv_row_style(), |row| {
                row.prop_checkbox("Clean Before Build", &mut state.clean_before_build);
                compact_button(row, "Clean Cook Cache", "export.clean_cache", || {
                    action_bus.emit(EngineUiAction::Export(ExportUiAction::CleanCache));
                });
            });
        });
    });

    col.titled_surface_card("Build Size Budget (Bytes)", |card| {
        card.container_passive_named("ExportBudgetBody", export_card_body_style(), |body| {
            body.container_passive_named("ExportBudgetHeader", export_kv_row_style(), |bar| {
                bar.label_desc(
                    "ExportBudgetHint",
                    "Leave any ceiling blank to disable enforcement for that category.",
                );
                compact_button(bar, "Clear All", "export.budget_clear", || {
                    state.clear_budgets();
                });
            });
            aligned_text_row(
                body,
                "Max Pak Bytes",
                "export.budget_pak",
                &mut state.max_total_pak_bytes,
            );
            aligned_text_row(
                body,
                "Max Single Asset Bytes",
                "export.budget_single",
                &mut state.max_single_asset_bytes,
            );
            aligned_text_row(
                body,
                "Max Texture Bytes",
                "export.budget_texture",
                &mut state.max_texture_bytes,
            );
            aligned_text_row(
                body,
                "Max UI Atlas Bytes",
                "export.budget_ui_atlas",
                &mut state.max_ui_atlas_bytes,
            );
            aligned_text_row(
                body,
                "Max Hit Mask Bytes",
                "export.budget_hit_mask",
                &mut state.max_hit_mask_bytes,
            );
            aligned_text_row(
                body,
                "Max Audio Bytes",
                "export.budget_audio",
                &mut state.max_audio_bytes,
            );
            aligned_text_row(
                body,
                "Max Mesh Bytes",
                "export.budget_mesh",
                &mut state.max_mesh_bytes,
            );
            body.when_some(state.parse_budget().err(), |inner, err| {
                inner.label_styled_passive(
                    "ExportBudgetError",
                    &err,
                    11.0,
                    Color::rgba(0.937, 0.267, 0.267, 1.0),
                    TextAlign::Left,
                    Style::new(),
                );
            });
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
        card.container_passive_named("ExportToolchainBody", export_card_body_style(), |body| {
            body.container_passive_named("ExportToolchainBar", export_kv_row_style(), |bar| {
                bar.label_desc(
                    "ExportToolchainDesc",
                    "Checks rustup target stdlib, linker, and Android SDK/NDK/JDK/Gradle availability.",
                );
                compact_button(bar, "Refresh Checks", "export.toolchain_refresh", || {
                    action_bus.emit(EngineUiAction::Export(ExportUiAction::RefreshEnvironment));
                });
            });
            render_toolchain_status_body(body, is_android, toolchain);
        });
    });
}

fn render_toolchain_status_body(
    body: &mut UiScope<'_>,
    is_android: bool,
    toolchain: Option<&ExportToolchainSnapshot>,
) {
    body.branch(
        toolchain.is_none(),
        |empty| empty.empty_notice("ExportNoToolchain", "Preflight check has not run yet."),
        |filled| {
            filled.when_some(toolchain, |inner, snap| {
                render_toolchain_snapshot(inner, is_android, snap);
            });
        },
    );
}

fn render_toolchain_snapshot(
    inner: &mut UiScope<'_>,
    is_android: bool,
    snap: &ExportToolchainSnapshot,
) {
    inner.container_passive_named("ExportToolchainRows", export_kv_stack_style(), |rows| {
        status_kv_row(
            rows,
            "Rust Target",
            if snap.preflight.rustup_target_installed {
                "Installed"
            } else {
                "Missing"
            },
            ready_color(snap.preflight.rustup_target_installed),
        );
        status_kv_row(
            rows,
            "System Linker",
            if snap.preflight.linker_available {
                "Available"
            } else {
                "Missing"
            },
            ready_color(snap.preflight.linker_available),
        );
        rows.when(is_android, |a| {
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
    });
    for hint in &snap.preflight.missing_hints {
        inner.label_styled_passive(
            "ExportHint",
            hint,
            11.0,
            Color::rgba(0.961, 0.620, 0.043, 1.0),
            TextAlign::Left,
            Style::new(),
        );
    }
}

fn render_last_report_card(
    col: &mut UiScope<'_>,
    report: Option<&ExportReportSummary>,
    budget: Option<ae_export::BuildSizeBudget>,
) {
    col.titled_surface_card("Last Export Report", |card| {
        card.container_passive_named("ExportReportBody", export_card_body_style(), |body| {
            body.when(report.is_none(), |empty| {
                empty.empty_notice(
                    "ExportNoReport",
                    "Run an export to inspect cook cache hits, atlas/font bake stats, and byte breakdown.",
                );
            });
            body.when_some(report, |inner, rep| {
                render_report_details(inner, rep, budget);
            });
        });
    });
}

fn render_report_details(
    inner: &mut UiScope<'_>,
    rep: &ExportReportSummary,
    budget: Option<ae_export::BuildSizeBudget>,
) {
    inner.container_passive_named("ExportReportPaths", export_kv_stack_style(), |p| {
        status_kv_row(
            p,
            "Archive Path",
            &rep.pak_path.to_string_lossy(),
            p.theme().text_primary,
        );
        p.when_some(rep.executable_path.as_ref(), |exe_row, exe| {
            status_kv_row(
                exe_row,
                "Binary / APK",
                &exe.to_string_lossy(),
                exe_row.theme().text_primary,
            );
        });
    });
    inner.container_passive_named("ExportReportBytes", export_kv_stack_style(), |rows| {
        bytes_kv_row(
            rows,
            "Total .aepak",
            rep.summary.pak_bytes,
            budget.and_then(|b| b.max_total_pak_bytes),
        );
        bytes_kv_row(
            rows,
            "Textures",
            rep.size_report.texture_bytes,
            budget.and_then(|b| b.max_texture_bytes),
        );
        bytes_kv_row(
            rows,
            "UI Atlases",
            rep.size_report.ui_atlas_bytes,
            budget.and_then(|b| b.max_ui_atlas_bytes),
        );
        bytes_kv_row(
            rows,
            "Hit Masks",
            rep.size_report.hit_mask_bytes,
            budget.and_then(|b| b.max_hit_mask_bytes),
        );
        bytes_kv_row(
            rows,
            "Audio",
            rep.size_report.audio_bytes,
            budget.and_then(|b| b.max_audio_bytes),
        );
        bytes_kv_row(
            rows,
            "Meshes",
            rep.size_report.mesh_bytes,
            budget.and_then(|b| b.max_mesh_bytes),
        );
        bytes_kv_row(
            rows,
            "Largest Asset",
            rep.size_report.largest_asset_bytes,
            budget.and_then(|b| b.max_single_asset_bytes),
        );
    });
    inner.divider(inner.theme().card_border);
    inner.container_passive_named("ExportReportStats", export_kv_stack_style(), |st| {
        st.key_value("Worlds Packed", &rep.worlds_packed.to_string());
        st.key_value("Total Assets", &rep.summary.total_assets.to_string());
        st.key_value(
            "Cache Hits / Fresh / Raw",
            &format!(
                "{} / {} / {}",
                rep.summary.cache_hits, rep.summary.cooked_fresh, rep.summary.raw_copied
            ),
        );
        st.key_value("Hit Masks Baked", &rep.summary.hit_masks_baked.to_string());
        st.key_value(
            "UI Atlas Sprites",
            &rep.summary.ui_atlas_sprites.to_string(),
        );
        st.key_value(
            "Font Subset Glyphs",
            &rep.summary.font_subset_glyphs.to_string(),
        );
    });
    inner.when(!rep.warnings.is_empty(), |warn_box| {
        warn_box.divider(warn_box.theme().card_border);
        warn_box.label_styled_passive(
            "ExportWarnTitle",
            "Warnings",
            11.0,
            Color::rgba(0.961, 0.620, 0.043, 1.0),
            TextAlign::Left,
            Style::new(),
        );
        for warning in &rep.warnings {
            warn_box.label_desc("ExportWarningRow", warning);
        }
    });
}

/// Renders Tab 2: live toolchain preflight snapshot and detailed last export report.
pub(super) fn render_toolchain_and_report_tab(
    col: &mut UiScope<'_>,
    state: &ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.section_heading(
        None,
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
