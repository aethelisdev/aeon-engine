// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Material & Surface Studio PBR Component & Texture Slot View
//!
//! Renders declarative [`ae_plugin_api::PbrMaterial`] editing (BSDF model, PBR scalars,
//! extended clear-coat/anisotropy/detail lobes) and all 7 `@group(3)` GPU texture channel
//! slot bindings cleanly with zero imperative `let` plumbing.

use crate::ui::iris_bridge::icons::{ICON_CLOSE, ICON_CUBE, ICON_FOLDER, ICON_PLUS, ICON_WORLD};
use crate::ui::iris_bridge::inspector::component_edit::emit_component_modify;
use crate::ui::iris_bridge::inspector::components::pbr::draw_pbr_material_properties;
use crate::ui::iris_bridge::inspector::section::inspect_component;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{PbrMaterial, PbrTextureSlot};
use ae_renderer::asset::{AssetHandle, AssetStorage};
use ae_renderer::render::TextureAsset;
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::fmt::Write;

#[inline]
fn slot_texture_filename(
    handle: Option<AssetHandle>,
    textures: &AssetStorage<TextureAsset>,
) -> &str {
    handle
        .and_then(|h| textures.get(h))
        .map(|tex| {
            std::path::Path::new(&tex.source_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&tex.source_path)
        })
        .unwrap_or("1x1 Fallback")
}

/// Renders an interactive [`PbrMaterial`] Studio section including BSDF properties and all
/// 7 `@group(3)` texture channel pick/clear controls.
pub fn build_pbr_override_section(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    world: &ae_ecs::World,
    textures: &AssetStorage<TextureAsset>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    inspect_component::<PbrMaterial>(world, entity, |current| {
        scope.edit_snapshot_with(
            action_bus,
            current,
            |card_scope, bus, mat| {
                card_scope.card("PBR Surface Material", None, None, |card| {
                    draw_pbr_material_properties(card, mat);
                    card.divider(Color::rgba(0.16, 0.17, 0.20, 0.85));
                    card.colored_label(
                        Color::rgba(0.65, 0.72, 0.84, 1.0),
                        "Surface Texture Maps (7 Slots)",
                    );
                    for slot in PbrTextureSlot::ALL {
                        card.with_id(slot.label(), |slot_scope| {
                            render_pbr_slot_row(
                                slot_scope,
                                entity,
                                slot,
                                mat.texture_slot(slot),
                                textures,
                                bus,
                            );
                        });
                    }
                });
            },
            |bus, _, updated| emit_component_modify(entity, "PbrMaterial", &updated, bus),
        );
    });
}

fn render_pbr_slot_row(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    slot: PbrTextureSlot,
    bound: Option<AssetHandle>,
    textures: &AssetStorage<TextureAsset>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.row(|row| {
        row.label_styled_passive(
            "PbrSlotLabel",
            slot.label(),
            10.5,
            Color::rgba(0.75, 0.78, 0.84, 1.0),
            TextAlign::Left,
            Style::new().width(118.0),
        );
        row.text_colored_fmt::<64, _>(Color::rgba(0.45, 0.78, 0.96, 1.0), |buf| {
            _ = write!(buf, "{}", slot_texture_filename(bound, textures));
        });
        row.button_with_icon_styled_tagged(
            ICON_FOLDER,
            Color::rgba(0.95, 0.80, 0.25, 0.95),
            "Set",
            None,
            row.tag_for("SetPbrTex"),
        )
        .on_click(|| {
            action_bus.emit(EngineUiAction::PickAndSetPbrMaterialTexture(entity, slot));
        });
        row.when(bound.is_some(), |clear_scope| {
            draw_clear_texture_button(clear_scope, clear_scope.tag_for("ClearPbrTex"), || {
                action_bus.emit(EngineUiAction::ClearPbrMaterialTexture(entity, slot));
            });
        });
    });
}

/// Renders a compact icon-only clear button backed by [`ICON_CLOSE`] for material texture slots.
///
/// Shared between [`draw_pbr_texture_slot_row`] and the 3D submesh texture slot table.
pub(super) fn draw_clear_texture_button(
    scope: &mut UiScope<'_>,
    tag: u64,
    on_click: impl FnOnce(),
) {
    scope
        .container_tagged_resp(
            "ClearTexBtn",
            Style::new()
                .flex_row()
                .align_items(AlignItems::Center)
                .justify_content(JustifyContent::Center)
                .width(22.0)
                .height(22.0)
                .border_radius(4.0)
                .background(Color::rgba(0.12, 0.14, 0.18, 0.90))
                .hover_background(Color::rgba(0.55, 0.16, 0.18, 0.90))
                .border(1.0, Color::rgba(0.20, 0.24, 0.30, 0.85))
                .hover_border(1.0, Color::rgba(0.95, 0.38, 0.38, 0.95)),
            WidgetRole::Button,
            tag,
            |btn| {
                btn.icon_hover_named(
                    "ClearTexIcon",
                    ICON_CLOSE,
                    Color::rgba(0.75, 0.78, 0.85, 1.0),
                    Color::WHITE,
                    12.0,
                );
            },
        )
        .on_click(on_click);
}

/// Prompts the user to attach a [`PbrMaterial`] override onto a primitive geometry entity.
pub fn build_attach_pbr_material_card(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.card("Procedural 3D Surface", None, None, |card| {
        card.row(|row| {
            row.icon(ICON_CUBE, Color::rgba(0.20, 0.85, 0.60, 1.0), 16.0);
            row.colored_label(
                Color::rgba(0.85, 0.88, 0.94, 1.0),
                "Entity uses Shape default surface shading.",
            );
        });
        card.icon_label_badge(
            ICON_WORLD,
            Color::rgba(0.45, 0.72, 0.95, 0.9),
            "Attach PbrMaterial for ClearCoat, Anisotropy & 7 Texture Slots",
            Color::rgba(0.60, 0.68, 0.80, 1.0),
        );
        card.add(
            Button::new("Add PbrMaterial")
                .icon(ICON_PLUS, 14.0)
                .fill(Color::rgba(0.18, 0.50, 0.85, 0.85))
                .text_color(Color::WHITE),
        )
        .on_click(|| {
            action_bus.emit(EngineUiAction::AddComponent(entity, "PbrMaterial"));
        });
    });
}
