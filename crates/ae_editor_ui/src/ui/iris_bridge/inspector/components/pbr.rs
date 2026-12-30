// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # PBR Surface Material & Reflection Probe Inspector Cards
//!
//! Provides pure declarative [`UiScope`] inspector cards for [`ae_plugin_api::PbrMaterial`]
//! and [`ae_plugin_api::ReflectionProbe`], supporting in-place property editing, dropdown
//! mappers, clear-coat/anisotropy/detail lobes, and automatic cubemap recapture triggers.

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const SHADING_MODEL_LABELS: [&str; 5] = [
    "Default Lit",
    "Unlit",
    "Clear Coat",
    "Subsurface",
    "Cloth (Sheen)",
];

const PROBE_SHAPE_LABELS: [&str; 2] = ["Box (AABB)", "Sphere"];
const PROBE_RES_LABELS: [&str; 3] = ["64 px (Fast)", "128 px (Balanced)", "256 px (High)"];
const PROBE_RES_VALUES: [u32; 3] = [64, 128, 256];

/// Converts a [`ae_plugin_api::ShadingModel`] variant to its dropdown option index.
#[inline]
#[must_use]
pub const fn shading_model_to_index(model: ae_plugin_api::ShadingModel) -> usize {
    model.as_u32() as usize
}

/// Converts a dropdown option index back to [`ae_plugin_api::ShadingModel`].
#[inline]
#[must_use]
pub const fn index_to_shading_model(index: usize) -> ae_plugin_api::ShadingModel {
    ae_plugin_api::ShadingModel::from_index(index)
}

/// Converts a [`ae_plugin_api::ProbeInfluenceShape`] to its dropdown option index.
#[inline]
#[must_use]
pub const fn probe_shape_to_index(shape: ae_plugin_api::ProbeInfluenceShape) -> usize {
    match shape {
        ae_plugin_api::ProbeInfluenceShape::Box => 0,
        ae_plugin_api::ProbeInfluenceShape::Sphere => 1,
    }
}

/// Converts a dropdown option index back to [`ae_plugin_api::ProbeInfluenceShape`].
#[inline]
#[must_use]
pub const fn index_to_probe_shape(index: usize) -> ae_plugin_api::ProbeInfluenceShape {
    match index {
        1 => ae_plugin_api::ProbeInfluenceShape::Sphere,
        _ => ae_plugin_api::ProbeInfluenceShape::Box,
    }
}

/// Maps a cubemap face resolution (`64`, `128`, or `256`) to its combobox index.
#[inline]
#[must_use]
pub const fn probe_resolution_to_index(resolution: u32) -> usize {
    match resolution {
        0..=95 => 0,
        96..=191 => 1,
        _ => 2,
    }
}

/// Maps a combobox index back to a valid cubemap face resolution (`64`, `128`, or `256`).
#[inline]
#[must_use]
pub const fn index_to_probe_resolution(index: usize) -> u32 {
    match index {
        0 => PROBE_RES_VALUES[0],
        2 => PROBE_RES_VALUES[2],
        _ => PROBE_RES_VALUES[1],
    }
}

/// Renders all scalar and vector properties of an [`ae_plugin_api::PbrMaterial`] inside an
/// active declarative card scope.
///
/// Shared between Inspector cards and Material Studio so surface editing stays consistent
fn draw_pbr_emissive_fields(card: &mut UiScope<'_>, mat: &mut ae_plugin_api::PbrMaterial) {
    fields::prop_f32(
        card,
        "Emissive R",
        &mut mat.emissive_color[0],
        0.0..=1.0,
        0.01,
    );
    fields::prop_f32(
        card,
        "Emissive G",
        &mut mat.emissive_color[1],
        0.0..=1.0,
        0.01,
    );
    fields::prop_f32(
        card,
        "Emissive B",
        &mut mat.emissive_color[2],
        0.0..=1.0,
        0.01,
    );
    fields::prop_f32(
        card,
        "Emissive Power",
        &mut mat.emissive_intensity,
        0.0..=64.0,
        0.05,
    );
}

fn draw_pbr_coat_anisotropy_fields(card: &mut UiScope<'_>, mat: &mut ae_plugin_api::PbrMaterial) {
    fields::prop_f32(card, "Anisotropy", &mut mat.anisotropy, -1.0..=1.0, 0.02);
    fields::prop_f32(card, "Clear Coat", &mut mat.clear_coat, 0.0..=1.0, 0.01);
    fields::prop_f32(
        card,
        "Coat Roughness",
        &mut mat.clear_coat_roughness,
        0.04..=1.0,
        0.01,
    );
}

fn draw_pbr_detail_uv_fields(card: &mut UiScope<'_>, mat: &mut ae_plugin_api::PbrMaterial) {
    fields::prop_f32(
        card,
        "Detail Scale",
        &mut mat.detail_uv_scale,
        0.01..=64.0,
        0.1,
    );
    fields::prop_f32(
        card,
        "Detail Normal",
        &mut mat.detail_normal_strength,
        0.0..=2.0,
        0.02,
    );
    fields::prop_vec2(card, "UV Tiling", &mut mat.uv_tiling, ["U", "V"], 0.05);
    fields::prop_vec2(card, "UV Offset", &mut mat.uv_offset, ["U", "V"], 0.01);
}

/// Renders all scalar and vector properties of an [`ae_plugin_api::PbrMaterial`] inside an
/// active declarative card scope.
///
/// Shared between Inspector cards and Material Studio so surface editing stays consistent
/// without duplicating widgets.
pub fn draw_pbr_material_properties(card: &mut UiScope<'_>, mat: &mut ae_plugin_api::PbrMaterial) {
    fields::prop_combobox(
        card,
        "Shading Model",
        shading_model_to_index(mat.shading_model),
        &SHADING_MODEL_LABELS,
        &mut mat.shading_model,
        index_to_shading_model,
    );
    fields::prop_color_rgba(card, "Base Color", &mut mat.base_color);
    fields::prop_f32(card, "Metallic", &mut mat.metallic, 0.0..=1.0, 0.01);
    fields::prop_f32(card, "Roughness", &mut mat.roughness, 0.04..=1.0, 0.01);
    fields::prop_f32(card, "Reflectance", &mut mat.reflectance, 0.0..=1.0, 0.01);
    fields::prop_f32(card, "AO Strength", &mut mat.ao_strength, 0.0..=1.0, 0.01);
    fields::prop_f32(card, "Normal Scale", &mut mat.normal_scale, 0.0..=4.0, 0.02);
    fields::prop_f32(card, "Alpha Cutoff", &mut mat.alpha_cutoff, 0.0..=1.0, 0.01);
    fields::prop_bool(card, "Double Sided", &mut mat.double_sided);
    fields::prop_bool(card, "Override Submeshes", &mut mat.override_submesh_pbr);
    fields::sub_foldout(card, "pbr_emissive", "Emissive", false, |em| {
        draw_pbr_emissive_fields(em, mat);
    });
    fields::sub_foldout(card, "pbr_coat", "Clear Coat & Anisotropy", false, |c| {
        draw_pbr_coat_anisotropy_fields(c, mat);
    });
    fields::sub_foldout(card, "pbr_detail", "Detail & UV", false, |uv| {
        draw_pbr_detail_uv_fields(uv, mat);
    });
}

/// Renders the declarative [`ae_plugin_api::PbrMaterial`] component card into [`UiScope`].
pub fn draw_pbr_material_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::PbrMaterial>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "PbrMaterialCard",
            "PbrMaterial",
            "PBR Material",
            "",
            Color::rgba(0.95, 0.55, 0.25, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_MATERIAL),
        action_bus,
        draw_pbr_material_properties,
    );
}

fn draw_reflection_probe_body(card: &mut UiScope<'_>, probe: &mut ae_plugin_api::ReflectionProbe) {
    fields::prop_combobox(
        card,
        "Shape",
        probe_shape_to_index(probe.shape),
        &PROBE_SHAPE_LABELS,
        &mut probe.shape,
        index_to_probe_shape,
    );
    fields::prop_vec3(card, "Extents", &mut probe.extents, 0.1, None);
    fields::prop_f32(
        card,
        "Blend Dist",
        &mut probe.blend_distance,
        0.0..=100.0,
        0.1,
    );
    fields::prop_combobox(
        card,
        "Resolution",
        probe_resolution_to_index(probe.resolution),
        &PROBE_RES_LABELS,
        &mut probe.resolution,
        index_to_probe_resolution,
    );
    fields::prop_f32(card, "Intensity", &mut probe.intensity, 0.0..=16.0, 0.05);
    fields::prop_i32(card, "Priority", &mut probe.priority, -100..=100);
    if probe.shape == ae_plugin_api::ProbeInfluenceShape::Box {
        fields::prop_bool(card, "Box Projection", &mut probe.box_projection);
    }
    fields::prop_bool(card, "Recapture (Dirty)", &mut probe.dirty);
}

/// Renders the declarative [`ae_plugin_api::ReflectionProbe`] component card into [`UiScope`].
pub fn draw_reflection_probe_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::ReflectionProbe>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "ReflectionProbeCard",
            "ReflectionProbe",
            "Reflection Probe",
            "🔮",
            Color::rgba(0.55, 0.45, 0.98, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_CRYSTAL),
        action_bus,
        draw_reflection_probe_body,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_pbr_material_and_reflection_probe_cards_render_and_handle_missing_entities() {
        let mut world = ae_ecs::World::new();
        let mat_entity = world.spawn((ae_plugin_api::PbrMaterial::clear_coat(
            [0.8, 0.1, 0.1],
            0.25,
            1.0,
            0.05,
        ),));
        let probe_entity = world.spawn((ae_plugin_api::ReflectionProbe::default(),));
        let empty_entity = world.spawn(());

        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_pbr_material_card(&mut scope, &world, mat_entity, &mut bus);
        draw_reflection_probe_card(&mut scope, &world, probe_entity, &mut bus);
        // Negative/empty entity checks: must silently emit zero cards when components are absent.
        draw_pbr_material_card(&mut scope, &world, empty_entity, &mut bus);
        draw_reflection_probe_card(&mut scope, &world, empty_entity, &mut bus);
        assert!(bus.is_empty());

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("PbrMaterialCard"))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("ReflectionProbeCard"))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("PbrMaterial"))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("ReflectionProbe"))
        );
        {
            let mut menu_tree = UiTree::new();
            menu_tree.set_popup_tag_active(section_menu_tag("PbrMaterial"), true);
            menu_tree.set_popup_tag_active(section_menu_tag("ReflectionProbe"), true);
            let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
            draw_pbr_material_card(&mut menu_scope, &world, mat_entity, &mut bus);
            draw_reflection_probe_card(&mut menu_scope, &world, probe_entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("PbrMaterial"))
            );
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("ReflectionProbe"))
            );
        }

        // Boundary validation for index mappers (including out-of-bounds fallback).
        assert_eq!(
            index_to_shading_model(99),
            ae_plugin_api::ShadingModel::DefaultLit
        );
        assert_eq!(
            index_to_probe_shape(99),
            ae_plugin_api::ProbeInfluenceShape::Box
        );
        assert_eq!(index_to_probe_resolution(0), 64);
        assert_eq!(index_to_probe_resolution(2), 256);
        assert_eq!(index_to_probe_resolution(99), 128);
    }
}
