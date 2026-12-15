// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Collider2D Component Inspector Card
//!
//! Declarative inspector card for [`ae_plugin_api::Collider2D`] covering all 10
//! [`ColliderShape2D`] variants, uniform `edge_radius`, vertex list editing,
//! shared [`PhysicsMaterial2DAsset`] binding, local material overrides, collision layers,
//! event opt-in thresholds, and Marching Squares sprite auto-outline generation.

use ae_plugin_api::{
    Collider2D, ColliderMaterial2D, ColliderShape2D, CompositeGeometryMode2D, Physics2DSettings,
    SpriteRenderer,
};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::common::{draw_layer_mask_row, draw_material_2d_fields};
use crate::ui::iris_bridge::icons::ICON_SPHERE;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_with_bus;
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
                r.with_bracket_label(row.index(), |ls, lbl| {
                    ls.prop_vec2_xy(lbl, pt, 0.05);
                });
                row.reorder_and_remove_buttons(r);
            });
        },
    );
    scope.button("+ Add Vertex##col2d_vtx").on_click(|| {
        pts.push([0.0, 0.0]);
    });
}

fn draw_shape_fields(scope: &mut UiScope<'_>, shape: &mut ColliderShape2D) {
    match shape {
        ColliderShape2D::Cuboid {
            half_extents,
            edge_radius,
        } => {
            scope.prop_vec2("Half Extents:", half_extents, ["W/2", "H/2"], 0.05);
            scope.prop_f32("Edge Radius:", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::Circle {
            radius,
            edge_radius,
        } => {
            scope.prop_f32("Radius:", radius, 0.001..=10_000.0, 0.05);
            scope.prop_f32("Edge Radius:", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::Capsule {
            half_height,
            radius,
            horizontal,
            edge_radius,
        } => {
            scope.prop_f32("Half Height:", half_height, 0.001..=10_000.0, 0.05);
            scope.prop_f32("Radius:", radius, 0.001..=10_000.0, 0.05);
            scope.prop_bool("Horizontal:", horizontal);
            scope.prop_f32("Edge Radius:", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::Segment { a, b, edge_radius } => {
            scope.prop_vec2_xy("Point A:", a, 0.05);
            scope.prop_vec2_xy("Point B:", b, 0.05);
            scope.prop_f32("Edge Radius:", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::Triangle {
            a,
            b,
            c,
            edge_radius,
        } => {
            scope.prop_vec2_xy("Point A:", a, 0.05);
            scope.prop_vec2_xy("Point B:", b, 0.05);
            scope.prop_vec2_xy("Point C:", c, 0.05);
            scope.prop_f32("Edge Radius:", edge_radius, 0.0..=10.0, 0.01);
        }
        ColliderShape2D::ConvexPolygon {
            points,
            edge_radius,
        }
        | ColliderShape2D::Polygon {
            points,
            edge_radius,
        } => {
            scope.prop_f32("Edge Radius:", edge_radius, 0.0..=10.0, 0.01);
            draw_vertex_list_editor(scope, "Polygon Vertices:", points);
        }
        ColliderShape2D::Polyline {
            vertices,
            closed,
            edge_radius,
        } => {
            scope.prop_bool("Closed Loop:", closed);
            scope.prop_f32("Edge Radius:", edge_radius, 0.0..=10.0, 0.01);
            draw_vertex_list_editor(scope, "Polyline Vertices:", vertices);
        }
        ColliderShape2D::CompositeGrid {
            cell_size,
            chunk_size,
            occupied_chunks,
            mode,
            edge_radius,
            custom_palette,
        } => {
            scope.prop_vec2("Cell Size:", cell_size, ["W", "H"], 0.05);
            scope.prop_combobox_mapped(
                "Geometry Mode:",
                composite_mode_to_index(*mode),
                &COMPOSITE_MODE_LABELS,
                mode,
                index_to_composite_mode,
            );
            scope.prop_f32("Edge Radius:", edge_radius, 0.0..=10.0, 0.01);
            scope.text_colored_fmt(scope.theme().text_muted, |b: &mut StackString<64>| {
                _ = std::fmt::Write::write_fmt(
                    b,
                    format_args!(
                        "Chunk {}x{} · {} chunks · {} custom shapes",
                        chunk_size[0],
                        chunk_size[1],
                        occupied_chunks.len(),
                        custom_palette.len(),
                    ),
                );
            });
        }
        ColliderShape2D::Compound { parts } => {
            scope.text_colored_fmt(scope.theme().text_muted, |b: &mut StackString<48>| {
                _ = std::fmt::Write::write_fmt(
                    b,
                    format_args!("{} compound child shapes", parts.len()),
                );
            });
        }
    }
}

fn draw_shared_material_picker(
    scope: &mut UiScope<'_>,
    col: &mut Collider2D,
    settings: Option<&Physics2DSettings>,
) {
    scope.row_with().gap(4.0).show(|r| {
        r.label_styled_passive(
            "MatAssetLbl",
            "Material Asset:",
            11.0,
            r.theme().text_muted,
            TextAlign::Left,
            Style::new().width(105.0).height(22.0),
        );
        r.text_colored_fmt(r.theme().text_primary, |b: &mut StackString<32>| {
            _ = match col.material_asset {
                Some(guid) => std::fmt::Write::write_fmt(
                    b,
                    format_args!("GUID {:08X}", guid.as_u128() as u32),
                ),
                None => std::fmt::Write::write_str(b, "Project Default"),
            };
        });
        r.when(col.material_asset.is_some(), |s| {
            s.button("Clear##mat2d")
                .on_click(|| col.material_asset = None);
        });
    });

    scope.when_some(settings, |s, cfg| {
        s.when(!cfg.materials.is_empty(), |ms| {
            ms.row_with().gap(4.0).show(|pills| {
                cfg.materials
                    .iter()
                    .enumerate()
                    .for_each(|(idx, (&guid, asset))| {
                        pills.with_id(idx, |ps| {
                            ps.container_tagged_resp(
                                "Mat2DPill",
                                Style::new()
                                    .padding_insets(Insets::new(2.0, 6.0, 2.0, 6.0))
                                    .border_radius(4.0)
                                    .border(
                                        1.0,
                                        if col.material_asset == Some(guid) {
                                            ps.theme().accent
                                        } else {
                                            ps.theme().card_border
                                        },
                                    )
                                    .background(if col.material_asset == Some(guid) {
                                        ps.theme().accent
                                    } else {
                                        ps.theme().card_bg
                                    }),
                                WidgetRole::Button,
                                ps.tag_for("Mat2DPill"),
                                |inner| {
                                    inner.text_colored_fmt(
                                        Color::WHITE,
                                        |b: &mut StackString<24>| {
                                            _ = std::fmt::Write::write_fmt(
                                                b,
                                                format_args!("#{idx} μ{:.2}", asset.friction),
                                            );
                                        },
                                    );
                                },
                            )
                            .on_click(|| col.material_asset = Some(guid));
                        });
                    });
            });
        });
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
    edit_component_with_bus::<Collider2D>(
        scope,
        world,
        entity,
        "Collider2D",
        action_bus,
        |s, bus, col| {
            s.card_panel("Collider2DCard", |card| {
                card.card_header_desc(
                    CardHeaderDescriptor::new("Collider2D")
                        .icon("◈")
                        .atlas_icon(ICON_SPHERE)
                        .color(Color::rgba(0.28, 0.88, 0.52, 1.0))
                        .action("×", UiScope::action_tag("Collider2D")),
                );
                card.prop_bool("Enabled:", &mut col.enabled);
                card.prop_bool("Is Sensor:", &mut col.is_sensor);
                card.prop_combobox_select(
                    "Shape:",
                    shape_to_index(&col.shape),
                    &SHAPE_LABELS,
                    |next_idx| {
                        col.shape = default_shape_for_index(next_idx, col.shape.edge_radius())
                    },
                );
                draw_shape_fields(card, &mut col.shape);
                card.when(world.has::<SpriteRenderer>(entity), |spr| {
                    spr.button("Auto Outline from Sprite##col2d_outline")
                        .on_click(|| {
                            bus.emit(EngineUiAction::Physics2D(
                                Physics2DUiAction::GenerateSpriteOutline2D(entity),
                            ));
                        });
                });

                card.prop_vec2_xy("Offset:", &mut col.offset, 0.02);
                card.prop_f32(
                    "Rot Offset (rad):",
                    &mut col.rotation_offset_rad,
                    -std::f32::consts::TAU..=std::f32::consts::TAU,
                    0.02,
                );

                card.collapsing_section("col2d_layer", "Layers & Collision Events", false, |sec| {
                    sec.edit_snapshot(
                        &i32::from(col.layer),
                        |ls, layer_idx| {
                            ls.prop_i32("Layer (0-31):", layer_idx, 0..=31);
                        },
                        |_, next| col.layer = next.clamp(0, 31) as u8,
                    );
                    sec.when_some(settings, |ls, cfg| {
                        ls.text_colored_fmt(ls.theme().text_muted, |b: &mut StackString<48>| {
                            _ = std::fmt::Write::write_fmt(
                                b,
                                format_args!(
                                    "Layer Name: {}",
                                    cfg.layer_names[usize::from(col.layer.min(31))]
                                ),
                            );
                        });
                    });
                    sec.prop_toggle("Filter Override:", col.filter_override.is_some(), || {
                        col.filter_override = if col.filter_override.is_some() {
                            None
                        } else {
                            Some(u32::MAX)
                        };
                    });
                    sec.when_some(col.filter_override.as_mut(), |fs, mask| {
                        draw_layer_mask_row(fs, "Filter Mask:", mask);
                    });
                    sec.prop_bool("Report Collisions:", &mut col.report_collision_events);
                    sec.when(col.report_collision_events, |cs| {
                        cs.prop_f32(
                            "Force Threshold:",
                            &mut col.contact_force_threshold,
                            0.0..=1_000_000.0,
                            0.5,
                        );
                    });
                });

                card.collapsing_section("col2d_mat", "Surface Material", false, |sec| {
                    draw_shared_material_picker(sec, col, settings);
                    sec.prop_toggle("Local Override:", col.material_override.is_some(), || {
                        col.material_override = if col.material_override.is_some() {
                            None
                        } else {
                            Some(ColliderMaterial2D::default())
                        };
                    });
                    sec.when_some(col.material_override.as_mut(), draw_material_2d_fields);
                });
            });
        },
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
