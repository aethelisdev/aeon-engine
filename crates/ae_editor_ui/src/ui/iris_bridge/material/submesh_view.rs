// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Material & Surface Studio 3D Submesh View
//!
//! Declarative inspector for active 3D model geometry, submesh slot alpha blending,
//! material parameters, and texture slot bindings using [`UiScope`].

use super::pbr_view::{build_pbr_override_section, draw_clear_texture_button};
use crate::ui::iris_bridge::icons::{
    ICON_CUBE, ICON_CUT, ICON_DROPLET, ICON_FOLDER, ICON_OPAQUE, ICON_WORLD,
};
use crate::ui::types::EngineUiAction;
use ae_mesh::{ModelSubmesh, SubmeshAlphaMode};
use ae_plugin_api::PbrTextureSlot;
use ae_renderer::asset::{AssetHandle, AssetStorage};
use ae_renderer::render::{ModelAsset, TextureAsset};
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::fmt::Write;

const ALPHA_MODES: [(SubmeshAlphaMode, [f32; 4], &str); 3] = [
    (SubmeshAlphaMode::Opaque, ICON_OPAQUE, "Opaque"),
    (SubmeshAlphaMode::Mask, ICON_CUT, "Cutout"),
    (SubmeshAlphaMode::Blend, ICON_DROPLET, "Blend"),
];

#[inline]
fn asset_filename(source_path: &str) -> &str {
    std::path::Path::new(source_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(source_path)
}

#[inline]
fn submesh_slot_texture_index(submesh: &ModelSubmesh, slot: PbrTextureSlot) -> Option<usize> {
    match slot {
        PbrTextureSlot::Albedo => submesh.texture_index,
        PbrTextureSlot::Normal => submesh.normal_texture_index,
        PbrTextureSlot::MetallicRoughness => submesh.metallic_roughness_texture_index,
        PbrTextureSlot::Ao => submesh.occlusion_texture_index,
        PbrTextureSlot::Emissive => submesh.emissive_texture_index,
        PbrTextureSlot::DetailAlbedo | PbrTextureSlot::DetailNormal => None,
    }
}

#[inline]
fn submesh_texture_name<'a>(
    model: &'a ModelAsset,
    textures: &'a AssetStorage<TextureAsset>,
    texture_index: Option<usize>,
) -> &'a str {
    texture_index
        .and_then(|t_idx| model.embedded_textures.get(t_idx))
        .and_then(|&t_h| textures.get(t_h))
        .map_or("1x1 Fallback", |t| asset_filename(&t.source_path))
}

struct SubmeshSlotContext<'a> {
    model_handle: AssetHandle,
    model: &'a ModelAsset,
    textures: &'a AssetStorage<TextureAsset>,
    idx: usize,
    submesh: &'a ModelSubmesh,
}

/// Builds the 3D Model overview card and submesh material slot cards directly on [`UiScope`].
pub fn build_submesh_view(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    world: &ae_ecs::World,
    models: &ae_renderer::asset::AssetStorage<ae_renderer::render::ModelAsset>,
    textures: &ae_renderer::asset::AssetStorage<ae_renderer::render::TextureAsset>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.when_some(
        world
            .get_copied::<ae_plugin_api::ModelId>(entity)
            .ok()
            .and_then(|m| models.get(m.0).map(|model| (m.0, model))),
        |view, (model_handle, model)| {
            view.when(
                world.has::<ae_plugin_api::PbrMaterial>(entity),
                |ov_scope| {
                    build_pbr_override_section(ov_scope, entity, world, textures, action_bus);
                },
            );
            render_model_overview(view, model);

            for (idx, submesh) in model.submeshes.iter().enumerate() {
                render_submesh_slot(
                    view,
                    &SubmeshSlotContext {
                        model_handle,
                        model,
                        textures,
                        idx,
                        submesh,
                    },
                    action_bus,
                );
            }
        },
    );
}

fn render_model_overview(scope: &mut UiScope<'_>, model: &ModelAsset) {
    scope.card_custom(
        |header| render_model_overview_header(header, model),
        |card| render_model_overview_body(card, model),
    );
}

fn render_model_overview_header(header: &mut UiScope<'_>, model: &ModelAsset) {
    header.row(|row| {
        row.icon(ICON_CUBE, Color::rgba(0.0, 0.85, 1.0, 0.95), 14.0);
        row.text_colored_fmt::<128, _>(Color::rgba(0.88, 0.90, 0.94, 1.0), |buf| {
            _ = write!(buf, "3D Model: {}", asset_filename(&model.source_path));
        });
    });
}

fn render_model_overview_body(card: &mut UiScope<'_>, model: &ModelAsset) {
    card.divider(Color::rgba(0.16, 0.17, 0.20, 0.85));
    card.text_colored_fmt::<96, _>(Color::rgba(0.35, 0.82, 0.50, 1.0), |buf| {
        _ = write!(
            buf,
            "{} Submesh Slots • {} Vertices • {} Tris",
            model.submeshes.len(),
            model.gpu_vertices.len(),
            model.num_indices / 3
        );
    });
    card.colored_label(
        Color::rgba(0.55, 0.58, 0.64, 1.0),
        "Configure alpha blending and textures per submesh slot below:",
    );
}

fn render_submesh_slot(
    scope: &mut UiScope<'_>,
    ctx: &SubmeshSlotContext<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.with_id(ctx.idx, |sub_scope| {
        sub_scope.card_custom(
            |header| render_submesh_header(header, ctx),
            |card| render_submesh_body(card, ctx, action_bus),
        );
    });
}

fn render_submesh_header(header: &mut UiScope<'_>, ctx: &SubmeshSlotContext<'_>) {
    header.text_colored_fmt::<64, _>(Color::rgba(0.95, 0.82, 0.35, 1.0), |buf| {
        _ = write!(
            buf,
            "Submesh #{} ({} tris)",
            ctx.idx,
            ctx.submesh.index_count / 3
        );
    });
    header.color_swatch(
        Color::rgba(
            ctx.submesh.base_color[0],
            ctx.submesh.base_color[1],
            ctx.submesh.base_color[2],
            ctx.submesh.base_color[3],
        ),
        20.0,
        16.0,
    );
}

fn render_submesh_body(
    card: &mut UiScope<'_>,
    ctx: &SubmeshSlotContext<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    card.edit_with_state(
        action_bus,
        *ctx.submesh,
        |s, bus, draft| {
            s.label("Alpha Mode:");
            s.row(|row| render_alpha_mode_buttons(row, ctx, draft, bus));
            s.prop_checkbox("Double Sided", &mut draft.double_sided);
            match &mut draft.base_color {
                [r, g, b, a] => {
                    s.prop_color_rgba("Base Color:", (r, g, b, a));
                }
            }
            s.prop_f32("Metallic:", &mut draft.metallic_factor, 0.0..=1.0, 0.01);
            s.prop_f32("Roughness:", &mut draft.roughness_factor, 0.04..=1.0, 0.01);
            s.prop_f32("Reflectance:", &mut draft.reflectance, 0.0..=1.0, 0.01);
            s.prop_f32("Normal Scale:", &mut draft.normal_scale, 0.0..=4.0, 0.02);
            s.prop_f32(
                "AO Strength:",
                &mut draft.occlusion_strength,
                0.0..=1.0,
                0.01,
            );
            s.when(draft.alpha_mode == SubmeshAlphaMode::Mask, |cut_scope| {
                cut_scope.prop_f32("Alpha Cutoff:", &mut draft.alpha_cutoff, 0.0..=1.0, 0.01);
            });
            s.prop_f32(
                "Emissive R:",
                &mut draft.emissive_factor[0],
                0.0..=16.0,
                0.02,
            );
            s.prop_f32(
                "Emissive G:",
                &mut draft.emissive_factor[1],
                0.0..=16.0,
                0.02,
            );
            s.prop_f32(
                "Emissive B:",
                &mut draft.emissive_factor[2],
                0.0..=16.0,
                0.02,
            );
            s.prop_vec2("UV Scale:", &mut draft.uv_scale, ["U", "V"], 0.05);
            s.divider(Color::rgba(0.16, 0.17, 0.20, 0.85));
            for slot in PbrTextureSlot::SUBMESH_SLOTS {
                s.with_id(slot.label(), |slot_scope| {
                    render_submesh_slot_texture_row(slot_scope, ctx, slot, bus);
                });
            }
        },
        |bus, updated| {
            bus.emit(EngineUiAction::SetModelSubmeshParameters(
                ctx.model_handle,
                ctx.idx,
                updated,
            ));
        },
    );
}

fn render_alpha_mode_buttons(
    row: &mut UiScope<'_>,
    ctx: &SubmeshSlotContext<'_>,
    draft: &mut ModelSubmesh,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    for (mode, icon_uv, label) in &ALPHA_MODES {
        row.add(
            Button::new(*label)
                .icon(*icon_uv, 12.0)
                .small()
                .active(draft.alpha_mode == *mode)
                .flex(true),
        )
        .on_click(|| {
            draft.alpha_mode = *mode;
            action_bus.emit(EngineUiAction::SetModelSubmeshAlphaMode(
                ctx.model_handle,
                ctx.idx,
                *mode,
            ));
        });
    }
}

fn render_submesh_slot_texture_row(
    scope: &mut UiScope<'_>,
    ctx: &SubmeshSlotContext<'_>,
    slot: PbrTextureSlot,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.row(|row| {
        row.label_styled_passive(
            "SubmeshSlotLabel",
            slot.label(),
            10.5,
            Color::rgba(0.75, 0.78, 0.84, 1.0),
            TextAlign::Left,
            Style::new().width(116.0),
        );
        row.icon_label_badge(
            ICON_WORLD,
            Color::rgba(0.0, 0.85, 1.0, 0.85),
            submesh_texture_name(
                ctx.model,
                ctx.textures,
                submesh_slot_texture_index(ctx.submesh, slot),
            ),
            Color::rgba(0.35, 0.75, 0.98, 1.0),
        );
        row.button_with_icon_styled_tagged(
            ICON_FOLDER,
            Color::rgba(0.95, 0.80, 0.25, 0.95),
            "Set",
            None,
            row.tag_for("SetSubmeshTex"),
        )
        .on_click(|| {
            action_bus.emit(EngineUiAction::PickAndSetSubmeshTextureSlot(
                ctx.model_handle,
                ctx.idx,
                slot,
            ));
        });
        row.when(
            submesh_slot_texture_index(ctx.submesh, slot).is_some(),
            |cs| {
                draw_clear_texture_button(cs, cs.tag_for("ClearSubmeshTex"), || {
                    action_bus.emit(EngineUiAction::ClearSubmeshTextureSlot(
                        ctx.model_handle,
                        ctx.idx,
                        slot,
                    ));
                });
            },
        );
    });
}
