// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Shared PhysicsMaterial2DAsset Library Section
//!
//! Declarative authoring view for creating, editing (with monotonic hot-reload `revision`
//! bumps), and deleting shared [`PhysicsMaterial2DAsset`] entries in [`Physics2DSettings`].

use ae_plugin_api::{AssetGuid, ColliderMaterial2D, Physics2DSettings, PhysicsMaterial2DAsset};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::iris_bridge::inspector::components::physics_2d::common::{
    COMBINE_RULE_LABELS, combine_rule_to_index, index_to_combine_rule,
};
use crate::ui::physics_2d_types::Physics2DUiAction;
use crate::ui::types::EngineUiAction;

fn next_material_guid(cfg: &Physics2DSettings) -> AssetGuid {
    AssetGuid::from_raw(
        cfg.materials
            .keys()
            .map(|g| g.as_u128())
            .max()
            .unwrap_or(0)
            .saturating_add(1),
    )
}

fn draw_material_asset_fields(scope: &mut UiScope<'_>, asset: &mut PhysicsMaterial2DAsset) {
    scope.edit_snapshot(
        &ColliderMaterial2D {
            friction: asset.friction,
            restitution: asset.restitution,
            friction_combine: asset.friction_combine,
            restitution_combine: asset.restitution_combine,
            density: asset.density,
        },
        |s, mat| {
            s.prop_f32("Friction:", &mut mat.friction, 0.0..=10.0, 0.02);
            s.prop_f32("Restitution:", &mut mat.restitution, 0.0..=1.0, 0.02);
            s.prop_f32("Density:", &mut mat.density, 0.0..=1000.0, 0.05);
            s.prop_combobox_mapped(
                "Friction Combine:",
                combine_rule_to_index(mat.friction_combine),
                &COMBINE_RULE_LABELS,
                &mut mat.friction_combine,
                index_to_combine_rule,
            );
            s.prop_combobox_mapped(
                "Bounce Combine:",
                combine_rule_to_index(mat.restitution_combine),
                &COMBINE_RULE_LABELS,
                &mut mat.restitution_combine,
                index_to_combine_rule,
            );
        },
        |_, next| {
            asset.friction = next.friction;
            asset.restitution = next.restitution;
            asset.friction_combine = next.friction_combine;
            asset.restitution_combine = next.restitution_combine;
            asset.density = next.density;
        },
    );
}

/// Renders the shared 2D material asset library manager inside Preferences `Physics 2D`.
pub fn draw_physics_2d_materials_section(
    scope: &mut UiScope<'_>,
    cfg: &Physics2DSettings,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.titled_surface_card("Shared Physics Materials", |card| {
        card.row_with().gap(8.0).show(|hdr| {
            hdr.button("+ Add Material Asset##p2d_add_mat")
                .on_click(|| {
                    action_bus.emit(EngineUiAction::Physics2D(
                        Physics2DUiAction::UpsertMaterial {
                            guid: next_material_guid(cfg),
                            asset: PhysicsMaterial2DAsset::default(),
                        },
                    ));
                });
            hdr.text_colored_fmt(hdr.theme().text_muted, |b: &mut StackString<32>| {
                _ = std::fmt::Write::write_fmt(
                    b,
                    format_args!("{} registered assets", cfg.materials.len()),
                );
            });
        });

        card.when(cfg.materials.is_empty(), |es| {
            es.empty_notice(
                "NoSharedMat2D",
                "No shared 2D physics materials yet. Click + Add Material Asset.",
            );
        });

        cfg.materials
            .iter()
            .enumerate()
            .for_each(|(idx, (&guid, asset))| {
                card.with_id(idx, |ms| {
                    ms.container_named(
                        "SharedMat2DEntry",
                        Style::new()
                            .flex_col()
                            .gap(4.0)
                            .padding_insets(Insets::new(6.0, 8.0, 6.0, 8.0))
                            .background(ms.theme().card_bg)
                            .border(1.0, ms.theme().card_border)
                            .border_radius(6.0),
                        |entry| {
                            entry.row_with().gap(8.0).show(|top| {
                                top.text_colored_fmt(
                                    top.theme().text_primary,
                                    |b: &mut StackString<48>| {
                                        _ = std::fmt::Write::write_fmt(
                                            b,
                                            format_args!(
                                                "Material #{idx} (GUID {:08X}) · rev {}",
                                                guid.as_u128() as u32,
                                                asset.revision
                                            ),
                                        );
                                    },
                                );
                                top.button("Remove##p2d_rm_mat").on_click(|| {
                                    action_bus.emit(EngineUiAction::Physics2D(
                                        Physics2DUiAction::RemoveMaterial(guid),
                                    ));
                                });
                            });
                            entry.edit_snapshot_with(
                                action_bus,
                                asset,
                                |es, _, draft| draw_material_asset_fields(es, draft),
                                |bus, _, updated| {
                                    bus.emit(EngineUiAction::Physics2D(
                                        Physics2DUiAction::UpsertMaterial {
                                            guid,
                                            asset: updated,
                                        },
                                    ));
                                },
                            );
                        },
                    );
                });
            });
    });
}
