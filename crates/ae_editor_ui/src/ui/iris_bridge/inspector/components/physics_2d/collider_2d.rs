// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Collider2D Component Inspector Card
//!
//! Declarative inspector card for [`ae_plugin_api::Collider2D`] covering all 10
//! [`ColliderShape2D`] variants, uniform `edge_radius`, vertex list editing,
//! shared [`PhysicsMaterial2DAsset`] binding, local material overrides, collision layers,
//! event opt-in thresholds, and Marching Squares sprite auto-outline generation.

use ae_plugin_api::{
    AssetGuid, Collider2D, ColliderMaterial2D, ColliderShape2D, CompositeGeometryMode2D,
    Physics2DSettings, SpriteRenderer,
};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::common::{draw_layer_mask_row, draw_material_2d_fields};
use crate::ui::iris_bridge::icons::ICON_SPHERE;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section_with_bus;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::physics_2d_types::Physics2DUiAction;
use crate::ui::types::EngineUiAction;

const SHAPE_LABELS: [&str; 10] = [
    "Cuboid",
    "Circle",
    "Capsule",
    "Segment",
    "Triangle",
    "ConvexPolygon",
    "Polygon",
    "Polyline",
    "CompositeGrid",
    "Compound",
];

const COMPOSITE_MODE_LABELS: [&str; 2] = ["Outlines", "Polygons"];

#[inline]
#[must_use]
const fn shape_to_index(shape: &ColliderShape2D) -> usize {
    match shape {
        ColliderShape2D::Cuboid { .. } => 0,
        ColliderShape2D::Circle { .. } => 1,
        ColliderShape2D::Capsule { .. } => 2,
        ColliderShape2D::Segment { .. } => 3,
        ColliderShape2D::Triangle { .. } => 4,
        ColliderShape2D::ConvexPolygon { .. } => 5,
        ColliderShape2D::Polygon { .. } => 6,
        ColliderShape2D::Polyline { .. } => 7,
        ColliderShape2D::CompositeGrid { .. } => 8,
        ColliderShape2D::Compound { .. } => 9,
    }
}

#[must_use]
fn default_shape_for_index(idx: usize, radius_keep: f32) -> ColliderShape2D {
    match idx {
        0 => ColliderShape2D::Cuboid {
            half_extents: [0.5, 0.5],
            edge_radius: radius_keep,
        },
        1 => ColliderShape2D::Circle {
            radius: 0.5,
            edge_radius: radius_keep,
        },
        2 => ColliderShape2D::Capsule {
            half_height: 0.45,
            radius: 0.25,
            horizontal: false,
            edge_radius: radius_keep,
        },
        3 => ColliderShape2D::Segment {
            a: [-0.5, 0.0],
            b: [0.5, 0.0],
            edge_radius: radius_keep,
        },
        4 => ColliderShape2D::Triangle {
            a: [0.0, 0.5],
            b: [-0.5, -0.5],
            c: [0.5, -0.5],
            edge_radius: radius_keep,
        },
        5 => ColliderShape2D::ConvexPolygon {
            points: vec![[-0.5, -0.5], [0.5, -0.5], [0.0, 0.5]],
            edge_radius: radius_keep,
        },
        6 => ColliderShape2D::Polygon {
            points: vec![[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]],
            edge_radius: radius_keep,
        },
        7 => ColliderShape2D::Polyline {
            vertices: vec![[-0.5, 0.0], [0.5, 0.0]],
            closed: false,
            edge_radius: radius_keep,
        },
        8 => ColliderShape2D::CompositeGrid {
            cell_size: [1.0, 1.0],
            chunk_size: [16, 16],
            custom_palette: Vec::new(),
            occupied_chunks: std::collections::BTreeMap::new(),
            mode: CompositeGeometryMode2D::Outlines,
            edge_radius: radius_keep,
        },
        _ => ColliderShape2D::Compound { parts: Vec::new() },
    }
}

#[inline]
#[must_use]
const fn composite_mode_to_index(mode: CompositeGeometryMode2D) -> usize {
    match mode {
        CompositeGeometryMode2D::Outlines => 0,
        CompositeGeometryMode2D::Polygons => 1,
    }
}

#[inline]
#[must_use]
const fn index_to_composite_mode(idx: usize) -> CompositeGeometryMode2D {
    match idx {
        1 => CompositeGeometryMode2D::Polygons,
        _ => CompositeGeometryMode2D::Outlines,
    }
}

fn draw_vertex_list_editor(scope: &mut UiScope<'_>, title: &str, pts: &mut Vec<[f32; 2]>) {
    scope.label_desc("VertexCountLbl", title);
    scope.editable_list(
        pts,
        |idx, _| idx as u64,
        |s, pt, row| {
            s.row_with().gap(4.0).show(|r| {
                r.with_bracket_label(row.index(), |ls, lbl| ls.prop_vec2_xy(lbl, pt, 0.05));
                row.reorder_and_remove_buttons(r);
            });
        },
    );
    scope
        .button("+ Add Vertex##col2d_vtx")
        .on_click(|| pts.push([0.0, 0.0]));
}

fn write_composite_summary(
    b: &mut StackString<64>,
    chunk_size: [u16; 2],
    chunk_count: usize,
    custom_count: usize,
) {
    _ = std::fmt::Write::write_fmt(
        b,
        format_args!(
            "Chunk {}x{} · {chunk_count} chunks · {custom_count} custom shapes",
            chunk_size[0], chunk_size[1]
        ),
    );
}

fn write_compound_summary(b: &mut StackString<48>, part_count: usize) {
    _ = std::fmt::Write::write_fmt(b, format_args!("{part_count} compound child shapes"));
}

fn draw_composite_fields(
    scope: &mut UiScope<'_>,
    cell_size: &mut [f32; 2],
    mode: &mut CompositeGeometryMode2D,
    edge_radius: &mut f32,
    chunk_size: [u16; 2],
    chunk_count: usize,
    custom_count: usize,
) {
    fields::prop_vec2(scope, "Cell Size", cell_size, ["W", "H"], 0.05);
    fields::prop_combobox(
        scope,
        "Geometry Mode",
        composite_mode_to_index(*mode),
        &COMPOSITE_MODE_LABELS,
        mode,
        index_to_composite_mode,
    );
    fields::prop_f32(scope, "Edge Radius", edge_radius, 0.0..=10.0, 0.01);
    scope.text_colored_fmt(scope.theme().text_muted, |b| {
        write_composite_summary(b, chunk_size, chunk_count, custom_count);
    });
}

fn draw_shape_fields(scope: &mut UiScope<'_>, shape: &mut ColliderShape2D) {
    match shape {
        ColliderShape2D::Cuboid {
            half_extents,
            edge_radius,
        } => {
            fields::prop_vec2(scope, "Half Extents", half_extents, ["W/2", "H/2"], 0.05);
            fields::prop_f32(scope, "Edge Radius", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::Circle {
            radius,
            edge_radius,
        } => {
            fields::prop_f32(scope, "Radius", radius, 0.001..=10_000.0, 0.05);
            fields::prop_f32(scope, "Edge Radius", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::Capsule {
            half_height,
            radius,
            horizontal,
            edge_radius,
        } => {
            fields::prop_f32(scope, "Half Height", half_height, 0.001..=10_000.0, 0.05);
            fields::prop_f32(scope, "Radius", radius, 0.001..=10_000.0, 0.05);
            fields::prop_bool(scope, "Horizontal", horizontal);
            fields::prop_f32(scope, "Edge Radius", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::Segment { a, b, edge_radius } => {
            fields::prop_vec2_xy(scope, "Point A", a, 0.05);
            fields::prop_vec2_xy(scope, "Point B", b, 0.05);
            fields::prop_f32(scope, "Edge Radius", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::Triangle {
            a,
            b,
            c,
            edge_radius,
        } => {
            fields::prop_vec2_xy(scope, "Point A", a, 0.05);
            fields::prop_vec2_xy(scope, "Point B", b, 0.05);
            fields::prop_vec2_xy(scope, "Point C", c, 0.05);
            fields::prop_f32(scope, "Edge Radius", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::ConvexPolygon {
            points,
            edge_radius,
        }
        | ColliderShape2D::Polygon {
            points,
            edge_radius,
        } => {
            fields::prop_f32(scope, "Edge Radius", edge_radius, 0.0..=10.0, 0.01);
            draw_vertex_list_editor(scope, "Polygon Vertices", points);
        }
        ColliderShape2D::Polyline {
            vertices,
            closed,
            edge_radius,
        } => {
            fields::prop_bool(scope, "Closed Loop", closed);
            fields::prop_f32(scope, "Edge Radius", edge_radius, 0.0..=10.0, 0.01);
            draw_vertex_list_editor(scope, "Polyline Vertices", vertices);
        }
        ColliderShape2D::CompositeGrid {
            cell_size,
            chunk_size,
            occupied_chunks,
            mode,
            edge_radius,
            custom_palette,
        } => {
            draw_composite_fields(
                scope,
                cell_size,
                mode,
                edge_radius,
                *chunk_size,
                occupied_chunks.len(),
                custom_palette.len(),
            );
        }
        ColliderShape2D::Compound { parts } => {
            scope.text_colored_fmt(scope.theme().text_muted, |b| {
                write_compound_summary(b, parts.len());
            });
        }
    }
}

fn mat_pill_style(selected: bool, theme: Theme) -> Style {
    Style::new()
        .padding_insets(Insets::new(2.0, 6.0, 2.0, 6.0))
        .border_radius(4.0)
        .border(
            1.0,
            if selected {
                theme.accent
            } else {
                theme.card_border
            },
        )
        .background(if selected {
            theme.accent
        } else {
            theme.card_bg
        })
}

fn write_mat_guid_label(b: &mut StackString<32>, mat_asset: Option<AssetGuid>) {
    _ = match mat_asset {
        Some(guid) => {
            std::fmt::Write::write_fmt(b, format_args!("GUID {:08X}", guid.as_u128() as u32))
        }
        None => std::fmt::Write::write_str(b, "Project Default"),
    };
}

fn draw_material_asset_header(scope: &mut UiScope<'_>, col: &mut Collider2D) {
    scope.row_with().gap(4.0).show(|r| {
        r.label_styled_passive(
            "MatAssetLbl",
            "Material Asset:",
            11.0,
            r.theme().text_muted,
            TextAlign::Left,
            Style::new().width(105.0).height(22.0),
        );
        r.text_colored_fmt(r.theme().text_primary, |b| {
            write_mat_guid_label(b, col.material_asset)
        });
        if col.material_asset.is_some() {
            r.button("Clear##mat2d")
                .on_click(|| col.material_asset = None);
        }
    });
}

fn draw_single_material_pill(
    ps: &mut UiScope<'_>,
    idx: usize,
    guid: AssetGuid,
    friction: f32,
    col: &mut Collider2D,
) {
    ps.container_tagged_resp(
        "Mat2DPill",
        mat_pill_style(col.material_asset == Some(guid), ps.theme()),
        WidgetRole::Button,
        ps.tag_for("Mat2DPill"),
        |inner| {
            inner.text_colored_fmt(Color::WHITE, |b: &mut StackString<24>| {
                _ = std::fmt::Write::write_fmt(b, format_args!("#{idx} μ{friction:.2}"));
            });
        },
    )
    .on_click(|| col.material_asset = Some(guid));
}

fn draw_material_pills_row(pills: &mut UiScope<'_>, cfg: &Physics2DSettings, col: &mut Collider2D) {
    for (idx, (&guid, asset)) in cfg.materials.iter().enumerate() {
        pills.with_id(idx, |ps| {
            draw_single_material_pill(ps, idx, guid, asset.friction, col)
        });
    }
}

fn draw_shared_material_picker(
    scope: &mut UiScope<'_>,
    col: &mut Collider2D,
    settings: Option<&Physics2DSettings>,
) {
    draw_material_asset_header(scope, col);
    match settings {
        Some(cfg) if !cfg.materials.is_empty() => {
            scope
                .row_with()
                .gap(4.0)
                .show(|pills| draw_material_pills_row(pills, cfg, col));
        }
        _ => {}
    }
}

fn write_layer_name(b: &mut StackString<48>, cfg: &Physics2DSettings, layer: u8) {
    _ = std::fmt::Write::write_fmt(
        b,
        format_args!(
            "Layer Name: {}",
            cfg.layer_names[usize::from(layer.min(31))]
        ),
    );
}

fn draw_layer_and_events_section(
    sec: &mut UiScope<'_>,
    col: &mut Collider2D,
    settings: Option<&Physics2DSettings>,
) {
    sec.edit_snapshot(
        &i32::from(col.layer),
        |ls, layer_idx| fields::prop_i32(ls, "Layer (0-31)", layer_idx, 0..=31),
        |_, next| col.layer = next.clamp(0, 31) as u8,
    );
    sec.when_some(settings, |s, cfg| {
        s.text_colored_fmt(s.theme().text_muted, |b| {
            write_layer_name(b, cfg, col.layer)
        });
    });
    fields::prop_toggle(
        sec,
        "Filter Override",
        col.filter_override.is_some(),
        || {
            col.filter_override = if col.filter_override.is_some() {
                None
            } else {
                Some(u32::MAX)
            };
        },
    );
    sec.when_some(col.filter_override.as_mut(), |fs, mask| {
        draw_layer_mask_row(fs, "Filter Mask", mask)
    });
    fields::prop_bool(sec, "Report Collisions", &mut col.report_collision_events);
    fields::prop_bool(sec, "Report Stay", &mut col.report_stay_events);
    if col.report_collision_events {
        fields::prop_f32(
            sec,
            "Force Threshold",
            &mut col.contact_force_threshold,
            0.0..=1_000_000.0,
            0.5,
        );
    }
}

fn draw_surface_material_section(
    sec: &mut UiScope<'_>,
    col: &mut Collider2D,
    settings: Option<&Physics2DSettings>,
) {
    draw_shared_material_picker(sec, col, settings);
    fields::prop_toggle(
        sec,
        "Local Override",
        col.material_override.is_some(),
        || {
            col.material_override = if col.material_override.is_some() {
                None
            } else {
                Some(ColliderMaterial2D::default())
            };
        },
    );
    sec.when_some(col.material_override.as_mut(), draw_material_2d_fields);
}

fn emit_generate_sprite_outline(bus: &mut ActionBus<EngineUiAction>, entity: ae_ecs::Entity) {
    bus.emit(EngineUiAction::Physics2D(
        Physics2DUiAction::GenerateSpriteOutline2D(entity),
    ));
}

fn draw_collider_shape_selector(card: &mut UiScope<'_>, col: &mut Collider2D) {
    card.edit_snapshot(
        &shape_to_index(&col.shape),
        |s, idx| {
            fields::prop_combobox(s, "Shape", *idx, &SHAPE_LABELS, idx, |next| next);
        },
        |_, next_idx| {
            col.shape = default_shape_for_index(next_idx, col.shape.edge_radius());
        },
    );
}

fn draw_collider_2d_body(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    settings: Option<&Physics2DSettings>,
    bus: &mut ActionBus<EngineUiAction>,
    col: &mut Collider2D,
) {
    fields::prop_bool(card, "Enabled", &mut col.enabled);
    fields::prop_bool(card, "Is Sensor", &mut col.is_sensor);
    draw_collider_shape_selector(card, col);
    draw_shape_fields(card, &mut col.shape);
    if world.has::<SpriteRenderer>(entity) {
        fields::prop_action_button(card, "Auto Outline from Sprite##col2d_outline", || {
            emit_generate_sprite_outline(bus, entity);
        });
    }
    fields::prop_vec2_xy(card, "Offset", &mut col.offset, 0.02);
    fields::prop_f32(
        card,
        "Rot Offset (rad)",
        &mut col.rotation_offset_rad,
        -std::f32::consts::TAU..=std::f32::consts::TAU,
        0.02,
    );
    fields::sub_foldout(
        card,
        "col2d_layer",
        "Layers & Collision Events",
        false,
        |s| {
            draw_layer_and_events_section(s, col, settings);
        },
    );
    fields::sub_foldout(card, "col2d_mat", "Surface Material", false, |s| {
        draw_surface_material_section(s, col, settings);
    });
}

/// Renders the declarative [`Collider2D`] inspector card with optional project [`Physics2DSettings`] context.
pub fn draw_collider_2d_card_with_settings(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    settings: Option<&Physics2DSettings>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section_with_bus::<Collider2D>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "Collider2DCard",
            "Collider2D",
            "Collider2D",
            "◈",
            Color::rgba(0.28, 0.88, 0.52, 1.0),
        )
        .atlas_icon(ICON_SPHERE),
        action_bus,
        |card, bus, col| draw_collider_2d_body(card, world, entity, settings, bus, col),
    );
}

/// Convenience entry point rendering [`Collider2D`] without external project settings context.
pub fn draw_collider_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_collider_2d_card_with_settings(scope, world, entity, None, action_bus);
}
