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

fn material_entry_style(theme: Theme) -> Style {
    Style::new()
        .flex_col()
        .gap(4.0)
        .padding_insets(Insets::new(6.0, 8.0, 6.0, 8.0))
        .background(theme.card_bg)
        .border(1.0, theme.card_border)
        .border_radius(6.0)
}

fn write_asset_count(b: &mut StackString<32>, count: usize) {
    _ = std::fmt::Write::write_fmt(b, format_args!("{count} registered assets"));
}

fn write_material_entry_title(b: &mut StackString<48>, idx: usize, guid: AssetGuid, revision: u64) {
    _ = std::fmt::Write::write_fmt(
        b,
        format_args!(
            "Material #{idx} (GUID {:08X}) · rev {revision}",
            guid.as_u128() as u32
        ),
    );
}

fn copy_from_asset(asset: &PhysicsMaterial2DAsset) -> ColliderMaterial2D {
    ColliderMaterial2D {
        friction: asset.friction,
        restitution: asset.restitution,
        friction_combine: asset.friction_combine,
        restitution_combine: asset.restitution_combine,
        density: asset.density,
    }
}

fn apply_material_snapshot(asset: &mut PhysicsMaterial2DAsset, next: ColliderMaterial2D) {
    asset.friction = next.friction;
    asset.restitution = next.restitution;
    asset.friction_combine = next.friction_combine;
    asset.restitution_combine = next.restitution_combine;
    asset.density = next.density;
}

fn draw_material_snapshot_fields(s: &mut UiScope<'_>, mat: &mut ColliderMaterial2D) {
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
}

fn draw_material_asset_fields(scope: &mut UiScope<'_>, asset: &mut PhysicsMaterial2DAsset) {
    scope.edit_snapshot(
        &copy_from_asset(asset),
        draw_material_snapshot_fields,
        |_, next| apply_material_snapshot(asset, next),
    );
}

fn emit_upsert_material(
    bus: &mut ActionBus<EngineUiAction>,
    guid: AssetGuid,
    asset: PhysicsMaterial2DAsset,
) {
    bus.emit(EngineUiAction::Physics2D(
        Physics2DUiAction::UpsertMaterial { guid, asset },
    ));
}

fn emit_remove_material(bus: &mut ActionBus<EngineUiAction>, guid: AssetGuid) {
    bus.emit(EngineUiAction::Physics2D(
        Physics2DUiAction::RemoveMaterial(guid),
    ));
}

fn emit_add_default_material(bus: &mut ActionBus<EngineUiAction>, cfg: &Physics2DSettings) {
    emit_upsert_material(
        bus,
        next_material_guid(cfg),
        PhysicsMaterial2DAsset::default(),
    );
}

fn draw_materials_header(
    card: &mut UiScope<'_>,
    cfg: &Physics2DSettings,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    card.row_with().gap(8.0).show(|hdr| {
        hdr.button("+ Add Material Asset##p2d_add_mat")
            .on_click(|| emit_add_default_material(action_bus, cfg));
        hdr.text_colored_fmt(hdr.theme().text_muted, |b| {
            write_asset_count(b, cfg.materials.len())
        });
    });
}

fn draw_material_entry_card(
    entry: &mut UiScope<'_>,
    idx: usize,
    guid: AssetGuid,
    asset: &PhysicsMaterial2DAsset,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    entry.row_with().gap(8.0).show(|top| {
        top.text_colored_fmt(top.theme().text_primary, |b| {
            write_material_entry_title(b, idx, guid, asset.revision)
        });
        top.button("Remove##p2d_rm_mat")
            .on_click(|| emit_remove_material(action_bus, guid));
    });
    entry.edit_snapshot_with(
        action_bus,
        asset,
        |es, _, draft| draw_material_asset_fields(es, draft),
        |bus, _, updated| emit_upsert_material(bus, guid, updated),
    );
}

fn draw_material_entry_shell(
    ms: &mut UiScope<'_>,
    idx: usize,
    guid: AssetGuid,
    asset: &PhysicsMaterial2DAsset,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    ms.container_named(
        "SharedMat2DEntry",
        material_entry_style(ms.theme()),
        |entry| {
            draw_material_entry_card(entry, idx, guid, asset, action_bus);
        },
    );
}

fn draw_materials_body(
    card: &mut UiScope<'_>,
    cfg: &Physics2DSettings,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_materials_header(card, cfg, action_bus);
    if cfg.materials.is_empty() {
        card.empty_notice(
            "NoSharedMat2D",
            "No shared 2D physics materials yet. Click + Add Material Asset.",
        );
        return;
    }
    for (idx, (&guid, asset)) in cfg.materials.iter().enumerate() {
        card.with_id(idx, |ms| {
            draw_material_entry_shell(ms, idx, guid, asset, action_bus)
        });
    }
}

/// Renders the shared 2D material asset library manager inside Preferences `Physics 2D`.
pub fn draw_physics_2d_materials_section(
    scope: &mut UiScope<'_>,
    cfg: &Physics2DSettings,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.titled_surface_card("Shared Physics Materials", |card| {
        draw_materials_body(card, cfg, action_bus)
    });
}
