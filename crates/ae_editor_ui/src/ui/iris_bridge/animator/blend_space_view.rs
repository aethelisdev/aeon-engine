// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Live 2D Delaunay Blend Space Preview & Editor
//!
//! Renders pre-triangulated 2D Delaunay blend spaces using [`PanZoomScope`], displaying
//! wireframe triangulation edges, interactive draggable sample points with real-time barycentric
//! weight readouts, the live `(X, Y)` cursor diamond, and Edit-mode preview scrubbing cleanly
//! without production `let` statements.

use super::inspector_cards::insp_f32;
use super::layers_params::{param_row_style, section_card_style};
use super::types::{
    ANIMATOR_TAG_BLEND2D_CANVAS, ANIMATOR_TAG_BLEND2D_MESH, ANIMATOR_TAG_BLEND2D_VP,
    AnimatorPanelState, AnimatorUiAction, indexed_tag,
};
use crate::ui::iris_bridge::inspector::component_edit::emit_action_opt;
use crate::ui::iris_bridge::ui_designer::panes::splitter::{
    PaneSplitterSpec, emit_vertical_pane_splitter_for_panel,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_animator::{
    CompiledBlendPoint2D, CompiledBlendSpace2D, CompiledStateMotion, ParamId, StableNodeId,
    StateMotionAsset, triangulate_blend_space_2d,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const BLEND_VIRTUAL_SIZE: Size = Size::new(500.0, 500.0);
const BLEND_CENTER: f32 = 250.0;
const BLEND_SCALE: f32 = 160.0;

#[inline]
fn param_to_virtual(pos: [f32; 2]) -> [f32; 2] {
    [
        BLEND_CENTER + pos[0].clamp(-1.5, 1.5) * BLEND_SCALE,
        BLEND_CENTER - pos[1].clamp(-1.5, 1.5) * BLEND_SCALE,
    ]
}

#[inline]
fn param_delta_to_virtual_inv(delta_virtual: Point) -> [f32; 2] {
    [
        delta_virtual.x / BLEND_SCALE,
        -delta_virtual.y / BLEND_SCALE,
    ]
}

/// Renders the live 2D Blend Space workspace (parameter controls, Delaunay wireframe & cursor).
pub fn build_blend_space_2d_view(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    live_entity: Option<ae_ecs::Entity>,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    match resolve_active_blend2d_indices(state) {
        None => {
            scope.centered_stretch(16.0, |c| {
                c.empty_notice(
                    "BlendSpace2DEmpty",
                    "No 2D Blend Space state found. Use '+ Blend2D' in the toolbar to create one.",
                );
            });
        }
        Some((m_idx, s_idx)) => {
            scope.container_named(
                "AnimatorBlend2DBody",
                Style::new()
                    .flex_row()
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .min_width(0.0),
                |layout| {
                    layout.container_named(
                        "AnimatorBlend2DLeftCol",
                        Style::new()
                            .width(state.blend2d_sidebar_width)
                            .flex_shrink(0.0)
                            .flex_col()
                            .min_height(0.0)
                            .clip_children(true),
                        |left| {
                            render_blend2d_controls(
                                left,
                                state,
                                m_idx,
                                s_idx,
                                &mut Blend2dControlCtx {
                                    live_entity,
                                    live_anim,
                                    is_editing,
                                    action_bus,
                                    notifier,
                                },
                            );
                        },
                    );
                    emit_vertical_pane_splitter_for_panel(
                        layout,
                        PaneSplitterSpec {
                            name: "AnimatorBlend2DSplitter",
                            tag: indexed_tag("animator.splitter.blend2d", 1),
                            min_width: 220.0,
                            max_width: 520.0,
                            grow_on_left_drag: false,
                            panel_id: PanelId::Animator,
                        },
                        &mut state.blend2d_sidebar_width,
                        notifier,
                    );

                    render_blend2d_canvas(layout, state, m_idx, s_idx, action_bus, notifier);
                },
            );
        }
    }
}

fn resolve_active_blend2d_indices(state: &AnimatorPanelState) -> Option<(usize, usize)> {
    state
        .active_blend2d_state
        .and_then(|ng| find_blend2d_state(state, ng))
        .or_else(|| {
            state
                .controller
                .state_machines
                .iter()
                .enumerate()
                .find_map(|(m_idx, m)| {
                    m.states
                        .iter()
                        .position(|s| matches!(s.motion, StateMotionAsset::BlendTree2D { .. }))
                        .map(|s_idx| (m_idx, s_idx))
                })
        })
}

fn find_blend2d_state(
    state: &AnimatorPanelState,
    node_guid: StableNodeId,
) -> Option<(usize, usize)> {
    state
        .controller
        .state_machines
        .iter()
        .enumerate()
        .find_map(|(m_idx, m)| {
            m.states
                .iter()
                .position(|s| {
                    s.guid == node_guid && matches!(s.motion, StateMotionAsset::BlendTree2D { .. })
                })
                .map(|s_idx| (m_idx, s_idx))
        })
}

struct Blend2dControlCtx<'a> {
    live_entity: Option<ae_ecs::Entity>,
    live_anim: Option<&'a ae_plugin_api::Animator>,
    is_editing: bool,
    action_bus: &'a mut ActionBus<EngineUiAction>,
    notifier: &'a mut DeferredNotifier<PanelId>,
}

fn render_blend2d_controls(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    m_idx: usize,
    s_idx: usize,
    ctx: &mut Blend2dControlCtx<'_>,
) {
    scope.container_tagged(
        "AnimatorBlend2DControls",
        Style::new()
            .flex_grow(1.0)
            .min_width(0.0)
            .min_height(0.0)
            .flex_col()
            .gap(8.0)
            .padding(8.0)
            .background(scope.theme().panel_bg)
            .border(1.0, scope.theme().card_border),
        WidgetRole::Default,
        indexed_tag("animator.blend2d.controls", 1),
        |panel| {
            sync_cursor_from_live_if_playing(state, m_idx, s_idx, ctx.live_anim, ctx.is_editing);

            ScrollAreaView::new("AnimatorBlend2DScroll")
                .scroll_key(indexed_tag("animator.blend2d.scroll", 1))
                .show_scrolled(panel, |col| {
                    col.container(section_card_style(col.theme()), |card| {
                        card.heading(
                            state.controller.state_machines[m_idx].states[s_idx]
                                .name
                                .as_str(),
                        );
                        card.divider_themed();
                        insp_f32(
                            card,
                            "Preview X",
                            &mut state.blend2d_cursor[0],
                            -1.2..=1.2,
                            0.02,
                        )
                        .on_change(|_| ctx.notifier.tag_redraw(PanelId::Animator));
                        insp_f32(
                            card,
                            "Preview Y",
                            &mut state.blend2d_cursor[1],
                            -1.2..=1.2,
                            0.02,
                        )
                        .on_change(|_| ctx.notifier.tag_redraw(PanelId::Animator));
                        insp_f32(
                            card,
                            "Edit Scrub",
                            &mut state.edit_scrub_time,
                            0.0..=2.5,
                            0.01,
                        )
                        .on_change(|_| {
                            emit_action_opt(
                                ctx.action_bus,
                                ctx.live_entity.map(|ent| {
                                    EngineUiAction::Animator(AnimatorUiAction::ScrubEditPreview {
                                        entity: ent,
                                        time_secs: state.edit_scrub_time.max(0.0),
                                    })
                                }),
                            );
                            ctx.notifier.tag_redraw(PanelId::Animator);
                        });
                        card.segmented_bar(&[(
                            (state.edit_scrub_time / 2.5).clamp(0.0, 1.0),
                            card.theme().accent,
                        )]);
                    });

                    col.container(section_card_style(col.theme()), |card| {
                        card.heading("Active Point Weights");
                        card.divider_themed();
                        render_point_weights_list(card, state, m_idx, s_idx);
                    });
                });
        },
    );
}

fn sync_cursor_from_live_if_playing(
    state: &mut AnimatorPanelState,
    m_idx: usize,
    s_idx: usize,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
) {
    if is_editing || !state.play_live_link {
        return;
    }
    match (
        live_anim.and_then(|a| a.runtime.as_ref()),
        &state.controller.state_machines[m_idx].states[s_idx].motion,
    ) {
        (
            Some(rt),
            StateMotionAsset::BlendTree2D {
                param_x_guid,
                param_y_guid,
                ..
            },
        ) => Some((rt, *param_x_guid, *param_y_guid)),
        _ => None,
    }
    .and_then(|(rt, px_g, py_g)| {
        state
            .compiled
            .find_param_by_guid(px_g)
            .zip(state.compiled.find_param_by_guid(py_g))
            .map(|(px, py)| (rt, px, py))
    })
    .into_iter()
    .for_each(|(rt, px, py)| {
        state.blend2d_cursor = [rt.get_float(px), rt.get_float(py)];
    });
}

fn compile_preview_blend_space(
    state: &AnimatorPanelState,
    m_idx: usize,
    s_idx: usize,
) -> Option<CompiledBlendSpace2D> {
    compile_preview_blend_space_from(&state.controller, &state.compiled, m_idx, s_idx)
}

fn compile_preview_blend_space_from(
    controller: &ae_animator::AnimatorControllerAsset,
    compiled: &ae_animator::CompiledAnimatorController,
    m_idx: usize,
    s_idx: usize,
) -> Option<CompiledBlendSpace2D> {
    match compiled
        .state_machines
        .get(m_idx)
        .and_then(|cm| cm.states.get(s_idx))
        .map(|cs| &cs.motion)
    {
        Some(CompiledStateMotion::BlendTree2D(bs)) => Some(bs.clone()),
        _ => match &controller.state_machines[m_idx].states[s_idx].motion {
            StateMotionAsset::BlendTree2D { points, .. } => Some(build_compiled_fallback(points)),
            _ => None,
        },
    }
}

fn build_compiled_fallback(points: &[ae_animator::BlendPoint2DAsset]) -> CompiledBlendSpace2D {
    CompiledBlendSpace2D {
        param_x: ParamId(0),
        param_y: ParamId(0),
        sync_group: None,
        points: points
            .iter()
            .enumerate()
            .map(|(i, p)| CompiledBlendPoint2D {
                clip_slot: ae_animator::ClipSlotId(i as u32),
                position: p.position,
                speed: p.speed,
            })
            .collect(),
        triangles: triangulate_blend_space_2d(
            &points
                .iter()
                .enumerate()
                .map(|(i, p)| CompiledBlendPoint2D {
                    clip_slot: ae_animator::ClipSlotId(i as u32),
                    position: p.position,
                    speed: p.speed,
                })
                .collect::<Vec<_>>(),
        )
        .0,
        hull_edges: Vec::new(),
    }
}

fn sample_weights_snapshot(
    bs: &CompiledBlendSpace2D,
    cursor: [f32; 2],
    hint: &mut u32,
) -> Vec<(ae_animator::ClipSlotId, f32, f32)> {
    [Vec::new()]
        .into_iter()
        .map(|mut out| {
            bs.sample_weights(cursor, hint, &mut out);
            out
        })
        .next()
        .unwrap_or_default()
}

fn render_point_weights_list(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    m_idx: usize,
    s_idx: usize,
) {
    match compile_preview_blend_space(state, m_idx, s_idx) {
        None => {}
        Some(bs) => {
            sample_weights_snapshot(&bs, state.blend2d_cursor, &mut state.blend2d_hint)
                .into_iter()
                .enumerate()
                .for_each(|(idx, (slot_id, weight, _))| {
                    scope.with_id(idx as u64 + 300, |rs| {
                        rs.container(param_row_style(idx % 2 == 1), |r| {
                            r.label_styled_passive(
                                "BlendPtLabel",
                                state
                                    .controller
                                    .clip_slots
                                    .get(slot_id.0 as usize)
                                    .map_or("Clip", |c| c.name.as_str()),
                                11.0,
                                r.theme().text_primary,
                                TextAlign::Left,
                                Style::new().width(96.0).flex_shrink(0.0),
                            );
                            r.container(Style::new().flex_grow(1.0).min_width(0.0), |bar| {
                                bar.segmented_bar(&[(weight.clamp(0.0, 1.0), bar.theme().accent)]);
                            });
                        });
                    });
                });
        }
    }
}

struct Blend2dViewportDoc<'a> {
    controller: &'a mut ae_animator::AnimatorControllerAsset,
    compiled: &'a mut ae_animator::CompiledAnimatorController,
    diagnostics: &'a mut Vec<ae_animator::CompileDiagnostic>,
    blend2d_cursor: &'a mut [f32; 2],
}

fn render_blend2d_canvas(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    m_idx: usize,
    s_idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    render_blend2d_canvas_split(
        scope,
        &mut state.blend2d_cam,
        &mut Blend2dViewportDoc {
            controller: &mut state.controller,
            compiled: &mut state.compiled,
            diagnostics: &mut state.diagnostics,
            blend2d_cursor: &mut state.blend2d_cursor,
        },
        m_idx,
        s_idx,
        action_bus,
        notifier,
    );
}

fn render_blend2d_canvas_split(
    scope: &mut UiScope<'_>,
    cam: &mut super::types::GraphCameraState,
    doc: &mut Blend2dViewportDoc<'_>,
    m_idx: usize,
    s_idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope
        .pan_zoom_viewport(
            PanZoomSpec::new(
                ANIMATOR_TAG_BLEND2D_VP,
                ANIMATOR_TAG_BLEND2D_CANVAS,
                BLEND_VIRTUAL_SIZE,
                &mut cam.zoom,
                &mut cam.pan,
            )
            .with_names("Blend2DViewport", "Blend2DCanvas")
            .themed(&scope.theme())
            .grid(true, 40.0)
            .show_dimensions_badge(false),
            |pz| {
                render_blend2d_mesh_overlay_doc(pz, doc.controller, doc.compiled, m_idx, s_idx);
                render_blend2d_points_doc(pz, doc, m_idx, s_idx, action_bus, notifier);
                render_blend2d_cursor_diamond_doc(pz, doc.blend2d_cursor, notifier);
            },
        )
        .on_view_changed(|| notifier.tag_redraw(PanelId::Animator));
}

fn render_blend2d_mesh_overlay_doc(
    pz: &mut PanZoomScope<'_, '_>,
    controller: &ae_animator::AnimatorControllerAsset,
    compiled: &ae_animator::CompiledAnimatorController,
    m_idx: usize,
    s_idx: usize,
) {
    match compile_preview_blend_space_from(controller, compiled, m_idx, s_idx) {
        None => {}
        Some(bs) => {
            pz.draw_canvas_virtual(
                "Blend2DMeshWireframe",
                ANIMATOR_TAG_BLEND2D_MESH,
                |canvas, tf| {
                    canvas.draw_line(
                        tf.virtual_to_local(Point::new(0.0, BLEND_CENTER)),
                        tf.virtual_to_local(Point::new(BLEND_VIRTUAL_SIZE.width, BLEND_CENTER)),
                        Color::rgba(1.0, 1.0, 1.0, 0.16),
                        1.0,
                    );
                    canvas.draw_line(
                        tf.virtual_to_local(Point::new(BLEND_CENTER, 0.0)),
                        tf.virtual_to_local(Point::new(BLEND_CENTER, BLEND_VIRTUAL_SIZE.height)),
                        Color::rgba(1.0, 1.0, 1.0, 0.16),
                        1.0,
                    );
                    bs.triangles.iter().for_each(|&[i0, i1, i2]| {
                        bs.points
                            .get(i0 as usize)
                            .zip(bs.points.get(i1 as usize))
                            .zip(bs.points.get(i2 as usize))
                            .into_iter()
                            .for_each(|((a, b), c)| {
                                canvas.draw_line(
                                    tf.virtual_to_local(Point::new(
                                        param_to_virtual(a.position)[0],
                                        param_to_virtual(a.position)[1],
                                    )),
                                    tf.virtual_to_local(Point::new(
                                        param_to_virtual(b.position)[0],
                                        param_to_virtual(b.position)[1],
                                    )),
                                    Color::rgba(0.24, 0.78, 0.96, 0.72),
                                    1.6,
                                );
                                canvas.draw_line(
                                    tf.virtual_to_local(Point::new(
                                        param_to_virtual(b.position)[0],
                                        param_to_virtual(b.position)[1],
                                    )),
                                    tf.virtual_to_local(Point::new(
                                        param_to_virtual(c.position)[0],
                                        param_to_virtual(c.position)[1],
                                    )),
                                    Color::rgba(0.24, 0.78, 0.96, 0.72),
                                    1.6,
                                );
                                canvas.draw_line(
                                    tf.virtual_to_local(Point::new(
                                        param_to_virtual(c.position)[0],
                                        param_to_virtual(c.position)[1],
                                    )),
                                    tf.virtual_to_local(Point::new(
                                        param_to_virtual(a.position)[0],
                                        param_to_virtual(a.position)[1],
                                    )),
                                    Color::rgba(0.24, 0.78, 0.96, 0.72),
                                    1.6,
                                );
                            });
                    });
                },
            );
        }
    }
}

fn render_blend2d_points_doc(
    pz: &mut PanZoomScope<'_, '_>,
    doc: &mut Blend2dViewportDoc<'_>,
    m_idx: usize,
    s_idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    (0..point_count_at(doc.controller, m_idx, s_idx)).for_each(|pt_idx| {
        match blend2d_point_pos(doc.controller, m_idx, s_idx, pt_idx) {
            None => {}
            Some(pos) => {
                pz.draw_filled_rect_virtual(
                    [
                        param_to_virtual(pos)[0] - 28.0,
                        param_to_virtual(pos)[1] - 12.0,
                        param_to_virtual(pos)[0] + 28.0,
                        param_to_virtual(pos)[1] + 12.0,
                    ],
                    Color::rgba(0.14, 0.24, 0.34, 0.92),
                    Some(Color::rgba(0.32, 0.85, 1.0, 0.95)),
                    1.4,
                    4.0,
                );
                pz.draw_text_virtual(
                    Point::new(param_to_virtual(pos)[0], param_to_virtual(pos)[1] - 5.0),
                    format!("({:.1},{:.1})", pos[0], pos[1]).as_str(),
                    10.0,
                    Color::WHITE,
                    TextAlign::Center,
                );
                pz.draggable_box(PanZoomBoxSpec::new(
                    "Blend2DPoint",
                    indexed_tag("animator.blend2d.pt", pt_idx as u64),
                    [
                        param_to_virtual(pos)[0] - 28.0,
                        param_to_virtual(pos)[1] - 12.0,
                        param_to_virtual(pos)[0] + 28.0,
                        param_to_virtual(pos)[1] + 12.0,
                    ],
                    false,
                ))
                .on_drag_virtual(|delta| {
                    apply_blend_point_drag(doc, m_idx, s_idx, pt_idx, delta);
                    action_bus.emit(EngineUiAction::Animator(
                        AnimatorUiAction::SyncControllerAsset {
                            guid: ae_plugin_api::AssetGuid::from_raw(u128::from(
                                doc.controller.guid,
                            )),
                            asset: Box::new(doc.controller.clone()),
                        },
                    ));
                    notifier.tag_redraw(PanelId::Animator);
                });
            }
        }
    });
}

fn render_blend2d_cursor_diamond_doc(
    pz: &mut PanZoomScope<'_, '_>,
    cursor: &mut [f32; 2],
    notifier: &mut DeferredNotifier<PanelId>,
) {
    pz.draw_filled_rect_virtual(
        [
            param_to_virtual(*cursor)[0] - 10.0,
            param_to_virtual(*cursor)[1] - 10.0,
            param_to_virtual(*cursor)[0] + 10.0,
            param_to_virtual(*cursor)[1] + 10.0,
        ],
        Color::rgba(0.95, 0.50, 0.16, 0.92),
        Some(Color::rgba(1.0, 0.85, 0.30, 1.0)),
        2.0,
        4.0,
    );
    pz.draw_text_virtual(
        Point::new(
            param_to_virtual(*cursor)[0],
            param_to_virtual(*cursor)[1] - 5.0,
        ),
        "◆",
        10.0,
        Color::WHITE,
        TextAlign::Center,
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        "Blend2DCursor",
        indexed_tag("animator.blend2d.cursor", 1),
        [
            param_to_virtual(*cursor)[0] - 10.0,
            param_to_virtual(*cursor)[1] - 10.0,
            param_to_virtual(*cursor)[0] + 10.0,
            param_to_virtual(*cursor)[1] + 10.0,
        ],
        true,
    ))
    .on_drag_virtual(|delta| {
        cursor[0] = (cursor[0] + param_delta_to_virtual_inv(delta)[0]).clamp(-1.4, 1.4);
        cursor[1] = (cursor[1] + param_delta_to_virtual_inv(delta)[1]).clamp(-1.4, 1.4);
        notifier.tag_redraw(PanelId::Animator);
    });
}

fn point_count_at(
    controller: &ae_animator::AnimatorControllerAsset,
    m_idx: usize,
    s_idx: usize,
) -> usize {
    match &controller.state_machines[m_idx].states[s_idx].motion {
        StateMotionAsset::BlendTree2D { points, .. } => points.len(),
        _ => 0,
    }
}

fn blend2d_point_pos(
    controller: &ae_animator::AnimatorControllerAsset,
    m_idx: usize,
    s_idx: usize,
    pt_idx: usize,
) -> Option<[f32; 2]> {
    match &controller.state_machines[m_idx].states[s_idx].motion {
        StateMotionAsset::BlendTree2D { points, .. } => points.get(pt_idx).map(|p| p.position),
        _ => None,
    }
}

fn apply_blend_point_drag(
    doc: &mut Blend2dViewportDoc<'_>,
    m_idx: usize,
    s_idx: usize,
    pt_idx: usize,
    delta_virtual: Point,
) {
    match &mut doc.controller.state_machines[m_idx].states[s_idx].motion {
        StateMotionAsset::BlendTree2D { points, .. } => points.get_mut(pt_idx),
        _ => None,
    }
    .into_iter()
    .for_each(|pt| {
        pt.position[0] =
            (pt.position[0] + param_delta_to_virtual_inv(delta_virtual)[0]).clamp(-1.5, 1.5);
        pt.position[1] =
            (pt.position[1] + param_delta_to_virtual_inv(delta_virtual)[1]).clamp(-1.5, 1.5);
    });
    doc.compiled_and_diags_update();
}

impl Blend2dViewportDoc<'_> {
    fn compiled_and_diags_update(&mut self) {
        self.apply_res(ae_animator::compile_controller(self.controller));
    }

    fn apply_res(
        &mut self,
        res: (
            ae_animator::CompiledAnimatorController,
            Vec<ae_animator::CompileDiagnostic>,
        ),
    ) {
        *self.compiled = res.0;
        *self.diagnostics = res.1;
    }
}
