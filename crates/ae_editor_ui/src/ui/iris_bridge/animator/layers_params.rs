// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator Layers, Live Parameters & Diagnostics Left Sidebar
//!
//! Renders the 250px left sidebar containing interactive layer stack configuration
//! (`LayerBlendMode`, weights, `JointMask` assignment), live `Parameters` triggers/scrubbers
//! (driving [`ae_animator::AnimatorInstance`] during Play Live Link or default assets in Edit
//! mode), and active [`ae_animator::CompileDiagnostic`] warnings cleanly with zero `let`.

use super::toolbar::emit_controller_sync;
use super::types::{AnimatorPanelState, AnimatorUiAction, indexed_tag};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_animator::{
    AdditiveSpace, DiagnosticSeverity, LayerAsset, LayerBlendMode, ParameterAsset,
    ParameterDefault, StableLayerId, StableMachineId, StableParamId, StateMachineAsset,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const LAYER_LABEL_W: f32 = 80.0;
const PARAM_CTRL_W: f32 = 80.0;
const BLEND_MODE_OPTIONS: [&str; 3] = ["Override", "Additive (Local)", "Additive (Mesh)"];

pub(super) fn section_card_style(theme: Theme) -> Style {
    Style::new()
        .flex_col()
        .gap(8.0)
        .padding(10.0)
        .border_radius(6.0)
        .background(theme.card_bg)
        .border(1.0, theme.card_border)
}

pub(super) fn param_row_style(stripe: bool) -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(6.0)
        .min_height(26.0)
        .padding_insets(Insets::new(2.0, 6.0, 2.0, 6.0))
        .border_radius(4.0)
        .background(if stripe {
            Color::rgba(1.0, 1.0, 1.0, 0.03)
        } else {
            Color::TRANSPARENT
        })
}

fn param_type_badge(scope: &mut UiScope<'_>, code: &'static str, color: Color) {
    scope.container(
        Style::new()
            .width(16.0)
            .height(16.0)
            .flex_shrink(0.0)
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::Center)
            .border_radius(3.0)
            .background(Color::rgba(color.r, color.g, color.b, 0.16))
            .border(1.0, Color::rgba(color.r, color.g, color.b, 0.45)),
        |b| {
            b.label_styled_passive(
                "ParamTypeCode",
                code,
                9.5,
                color,
                TextAlign::Center,
                Style::new(),
            );
        },
    );
}

#[inline]
const fn layer_blend_index(mode: LayerBlendMode) -> usize {
    match mode {
        LayerBlendMode::Override => 0,
        LayerBlendMode::Additive(AdditiveSpace::Local) => 1,
        LayerBlendMode::Additive(AdditiveSpace::Mesh) => 2,
    }
}

#[inline]
const fn index_to_layer_blend(idx: usize) -> LayerBlendMode {
    match idx {
        1 => LayerBlendMode::Additive(AdditiveSpace::Local),
        2 => LayerBlendMode::Additive(AdditiveSpace::Mesh),
        _ => LayerBlendMode::Override,
    }
}

/// Renders the left Animator sidebar with Layers, Live Parameters, and Diagnostics cleanly without `let`.
pub fn build_layers_params_sidebar(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    live_entity: Option<ae_ecs::Entity>,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.when(state.show_layers_panel, |sidebar| {
        sidebar.container_tagged(
            "AnimatorLeftSidebar",
            Style::new()
                .width(state.layers_sidebar_width)
                .flex_shrink(0.0)
                .min_height(0.0)
                .flex_col()
                .gap(8.0)
                .padding(8.0)
                .clip_children(true)
                .background(sidebar.theme().panel_bg)
                .border(1.0, sidebar.theme().card_border),
            WidgetRole::Default,
            indexed_tag("animator.sidebar.left", 1),
            |side| {
                ScrollAreaView::new("AnimatorLeftScroll")
                    .scroll_key(indexed_tag("animator.sidebar.scroll", 1))
                    .show_scrolled(side, |col| {
                        col.container(section_card_style(col.theme()), |card| {
                            render_layers_section(card, state, action_bus, notifier);
                        });
                        col.container(section_card_style(col.theme()), |card| {
                            render_parameters_section(
                                card,
                                state,
                                live_entity,
                                live_anim,
                                is_editing,
                                action_bus,
                                notifier,
                            );
                        });
                        col.when(!state.diagnostics.is_empty(), |diag_col| {
                            diag_col.container(section_card_style(diag_col.theme()), |card| {
                                render_diagnostics_section(card, state);
                            });
                        });
                    });
            },
        );
    });
}

fn render_layers_section(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.row(|r| {
        r.heading("Layers");
        r.empty_box(Style::new().flex_grow(1.0));
        r.add(
            ToolbarButton::new("+ Layer")
                .tag(indexed_tag("animator.layer.add", 1))
                .tooltip("Append a new animation layer"),
        )
        .on_click(|| {
            state.push_generated_layer();
            state.recompile();
            emit_controller_sync(state, action_bus);
            notifier.tag_redraw(PanelId::Animator);
        });
    });

    (0..state.controller.layers.len()).for_each(|idx| {
        scope.with_id(idx as u64 + 1, |row_s| {
            row_s.row(|r| {
                r.add(
                    ToolbarButton::new(state.controller.layers[idx].name.as_str())
                        .active(state.selected_layer_idx == idx)
                        .tag(indexed_tag("animator.layer.select", idx as u64)),
                )
                .on_click(|| {
                    state.select_layer(idx);
                    notifier.tag_redraw(PanelId::Animator);
                });
                r.empty_box(Style::new().flex_grow(1.0));
                r.status_badge(
                    BLEND_MODE_OPTIONS[layer_blend_index(state.controller.layers[idx].blend_mode)],
                    r.theme().accent,
                );
            });
        });
    });

    scope.when(
        state.selected_layer_idx < state.controller.layers.len(),
        |s| {
            s.divider_themed();
            s.on_any_change_with(
                state,
                |inner, st| {
                    inner.prop_text_with_options(
                        "Name",
                        &mut st.controller.layers[st.selected_layer_idx].name,
                        PropertyTextOptions::new()
                            .with_label_width(LAYER_LABEL_W)
                            .with_placeholder("Layer name..."),
                    );
                    inner.prop_f32_styled(
                        "Weight",
                        &mut st.controller.layers[st.selected_layer_idx].default_weight,
                        0.0..=1.0,
                        0.01,
                        Some(LAYER_LABEL_W),
                        Some(72.0),
                    );
                    inner.segmented_bar(&[(
                        st.controller.layers[st.selected_layer_idx]
                            .default_weight
                            .clamp(0.0, 1.0),
                        inner.theme().accent,
                    )]);
                    inner.enum_combobox(
                        ComboBoxMapConfig::new(
                            "Blend",
                            layer_blend_index(
                                st.controller.layers[st.selected_layer_idx].blend_mode,
                            ),
                            &BLEND_MODE_OPTIONS,
                        )
                        .with_layout(ComboRowLayout::new(LAYER_LABEL_W, 148.0)),
                        index_to_layer_blend,
                        |next_mode| {
                            st.controller.layers[st.selected_layer_idx].blend_mode = next_mode;
                        },
                    );
                    render_layer_mask_picker(inner, st);
                },
                |st| {
                    st.controller.layers[st.selected_layer_idx].default_weight =
                        st.controller.layers[st.selected_layer_idx]
                            .default_weight
                            .clamp(0.0, 1.0);
                    st.recompile();
                    emit_controller_sync(st, action_bus);
                    notifier.tag_redraw(PanelId::Animator);
                },
            );
        },
    );
}

fn render_layer_mask_picker(scope: &mut UiScope<'_>, state: &mut AnimatorPanelState) {
    scope.row(|r| {
        r.label_fixed(
            "Mask",
            11.0,
            r.theme().text_muted,
            LAYER_LABEL_W,
            TextAlign::Left,
        );
        r.add(
            ToolbarButton::new(
                state.controller.layers[state.selected_layer_idx]
                    .mask_name
                    .as_deref()
                    .unwrap_or("None (Full)"),
            )
            .tag(indexed_tag("animator.layer.mask_cycle", 1))
            .tooltip("Cycle authored JointMask for partial-skeleton blending"),
        )
        .on_click(|| {
            state.cycle_active_layer_mask();
        });
    });
}

fn render_parameters_section(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    live_entity: Option<ae_ecs::Entity>,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.row(|r| {
        r.heading("Parameters");
        r.empty_box(Style::new().flex_grow(1.0));
        r.add(
            ToolbarButton::new("+F")
                .tag(indexed_tag("animator.param.add_f", 1))
                .tooltip("Add Float Parameter"),
        )
        .on_click(|| {
            state.push_generated_param(ParameterDefault::Float {
                default: 0.0,
                damp_time: 0.05,
            });
            state.recompile();
            emit_controller_sync(state, action_bus);
            notifier.tag_redraw(PanelId::Animator);
        });
        r.add(
            ToolbarButton::new("+B")
                .tag(indexed_tag("animator.param.add_b", 1))
                .tooltip("Add Bool Parameter"),
        )
        .on_click(|| {
            state.push_generated_param(ParameterDefault::Bool(false));
            state.recompile();
            emit_controller_sync(state, action_bus);
            notifier.tag_redraw(PanelId::Animator);
        });
        r.add(
            ToolbarButton::new("+I")
                .tag(indexed_tag("animator.param.add_i", 1))
                .tooltip("Add Int Parameter"),
        )
        .on_click(|| {
            state.push_generated_param(ParameterDefault::Int(0));
            state.recompile();
            emit_controller_sync(state, action_bus);
            notifier.tag_redraw(PanelId::Animator);
        });
        r.add(
            ToolbarButton::new("+T")
                .tag(indexed_tag("animator.param.add_t", 1))
                .tooltip("Add Trigger Parameter"),
        )
        .on_click(|| {
            state.push_generated_param(ParameterDefault::Trigger);
            state.recompile();
            emit_controller_sync(state, action_bus);
            notifier.tag_redraw(PanelId::Animator);
        });
    });

    scope.when(state.controller.parameters.is_empty(), |s| {
        s.empty_notice("NoParamsNotice", "No parameters authored.");
    });

    (0..state.controller.parameters.len()).for_each(|idx| {
        scope.with_id(idx as u64 + 100, |ps| {
            render_single_parameter_row(
                ps,
                state,
                idx,
                &mut ParamUiCtx {
                    live_entity,
                    live_anim,
                    is_editing,
                    action_bus,
                    notifier,
                },
            );
        });
    });
}

struct ParamUiCtx<'a> {
    live_entity: Option<ae_ecs::Entity>,
    live_anim: Option<&'a ae_plugin_api::Animator>,
    is_editing: bool,
    action_bus: &'a mut ActionBus<EngineUiAction>,
    notifier: &'a mut DeferredNotifier<PanelId>,
}

fn render_single_parameter_row(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    idx: usize,
    ctx: &mut ParamUiCtx<'_>,
) {
    match &state.controller.parameters[idx].default_value.clone() {
        ParameterDefault::Bool(default_val) => {
            render_bool_param(
                scope,
                state,
                idx,
                resolve_live_bool(state, ctx.live_anim, ctx.is_editing, idx, *default_val),
                ctx,
            );
        }
        ParameterDefault::Int(default_val) => {
            render_int_param(
                scope,
                state,
                idx,
                resolve_live_int(state, ctx.live_anim, ctx.is_editing, idx, *default_val),
                ctx,
            );
        }
        ParameterDefault::Float { default, damp_time } => {
            render_float_param(
                scope,
                state,
                idx,
                resolve_live_float(state, ctx.live_anim, ctx.is_editing, idx, *default),
                *damp_time,
                ctx,
            );
        }
        ParameterDefault::Trigger => {
            scope.container(param_row_style(idx % 2 == 1), |r| {
                param_type_badge(r, "T", r.theme().warning);
                r.label_styled_passive(
                    "ParamName",
                    state.controller.parameters[idx].name.as_str(),
                    11.0,
                    r.theme().text_primary,
                    TextAlign::Left,
                    Style::new().flex_grow(1.0).min_width(0.0),
                );
                r.add(
                    Button::new("Fire")
                        .small()
                        .width(PARAM_CTRL_W - 4.0)
                        .fill(Color::rgba(
                            r.theme().warning.r,
                            r.theme().warning.g,
                            r.theme().warning.b,
                            0.22,
                        ))
                        .text_color(r.theme().warning)
                        .tag(indexed_tag("animator.param.trigger", idx as u64)),
                )
                .on_click(|| {
                    ctx.live_entity
                        .filter(|_| !ctx.is_editing && state.play_live_link)
                        .into_iter()
                        .for_each(|ent| {
                            ctx.action_bus.emit(EngineUiAction::Animator(
                                AnimatorUiAction::FireRuntimeTrigger {
                                    entity: ent,
                                    param_guid: state.controller.parameters[idx].guid,
                                },
                            ));
                        });
                    ctx.notifier.tag_redraw(PanelId::Animator);
                });
            });
        }
    }
}

fn resolve_live_bool(
    state: &AnimatorPanelState,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    idx: usize,
    fallback: bool,
) -> bool {
    if is_editing || !state.play_live_link {
        return fallback;
    }
    match (
        live_anim.and_then(|a| a.runtime.as_ref()),
        state
            .compiled
            .find_param_by_guid(state.controller.parameters[idx].guid),
    ) {
        (Some(rt), Some(pid)) => rt.get_bool(pid),
        _ => fallback,
    }
}

fn resolve_live_int(
    state: &AnimatorPanelState,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    idx: usize,
    fallback: i32,
) -> i32 {
    if is_editing || !state.play_live_link {
        return fallback;
    }
    match (
        live_anim.and_then(|a| a.runtime.as_ref()),
        state
            .compiled
            .find_param_by_guid(state.controller.parameters[idx].guid),
    ) {
        (Some(rt), Some(pid)) => rt.get_int(pid),
        _ => fallback,
    }
}

fn resolve_live_float(
    state: &AnimatorPanelState,
    live_anim: Option<&ae_plugin_api::Animator>,
    is_editing: bool,
    idx: usize,
    fallback: f32,
) -> f32 {
    if is_editing || !state.play_live_link {
        return fallback;
    }
    match (
        live_anim.and_then(|a| a.runtime.as_ref()),
        state
            .compiled
            .find_param_by_guid(state.controller.parameters[idx].guid),
    ) {
        (Some(rt), Some(pid)) => rt.get_float(pid),
        _ => fallback,
    }
}

fn render_bool_param(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    idx: usize,
    val: bool,
    ctx: &mut ParamUiCtx<'_>,
) {
    scope.container(param_row_style(idx % 2 == 1), |r| {
        param_type_badge(r, "B", r.theme().success);
        r.label_styled_passive(
            "ParamName",
            state.controller.parameters[idx].name.as_str(),
            11.0,
            r.theme().text_primary,
            TextAlign::Left,
            Style::new().flex_grow(1.0).min_width(0.0),
        );
        r.container(
            Style::new()
                .width(PARAM_CTRL_W - 4.0)
                .flex_shrink(0.0)
                .justify_content(JustifyContent::FlexEnd)
                .align_items(AlignItems::Center),
            |slot| {
                slot.add(
                    Checkbox::new("", val).tag(indexed_tag("animator.param.bool", idx as u64)),
                )
                .on_click(|| {
                    state.controller.parameters[idx].default_value = ParameterDefault::Bool(!val);
                    match (ctx.live_entity, !ctx.is_editing && state.play_live_link) {
                        (Some(ent), true) => {
                            ctx.action_bus.emit(EngineUiAction::Animator(
                                AnimatorUiAction::SetRuntimeBool {
                                    entity: ent,
                                    param_guid: state.controller.parameters[idx].guid,
                                    value: !val,
                                },
                            ));
                        }
                        _ => {
                            state.recompile();
                            emit_controller_sync(state, ctx.action_bus);
                        }
                    }
                    ctx.notifier.tag_redraw(PanelId::Animator);
                });
            },
        );
    });
}

fn render_int_param(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    idx: usize,
    val: i32,
    ctx: &mut ParamUiCtx<'_>,
) {
    scope.container(param_row_style(idx % 2 == 1), |r| {
        param_type_badge(r, "I", Color::rgba(0.45, 0.72, 1.0, 1.0));
        r.label_styled_passive(
            "ParamName",
            state.controller.parameters[idx].name.as_str(),
            11.0,
            r.theme().text_primary,
            TextAlign::Left,
            Style::new().flex_grow(1.0).min_width(0.0),
        );
        r.edit_snapshot_with(
            state,
            &val,
            |s, _st, draft| {
                s.prop_i32("", draft, i32::MIN..=i32::MAX);
            },
            |st, _old, next| {
                st.controller.parameters[idx].default_value = ParameterDefault::Int(next);
                match (ctx.live_entity, !ctx.is_editing && st.play_live_link) {
                    (Some(ent), true) => {
                        ctx.action_bus.emit(EngineUiAction::Animator(
                            AnimatorUiAction::SetRuntimeInt {
                                entity: ent,
                                param_guid: st.controller.parameters[idx].guid,
                                value: next,
                            },
                        ));
                    }
                    _ => {
                        st.recompile();
                        emit_controller_sync(st, ctx.action_bus);
                    }
                }
                ctx.notifier.tag_redraw(PanelId::Animator);
            },
        );
    });
}

fn render_float_param(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    idx: usize,
    val: f32,
    damp_time: f32,
    ctx: &mut ParamUiCtx<'_>,
) {
    scope.container(param_row_style(idx % 2 == 1), |r| {
        param_type_badge(r, "F", r.theme().accent);
        r.label_styled_passive(
            "ParamName",
            state.controller.parameters[idx].name.as_str(),
            11.0,
            r.theme().text_primary,
            TextAlign::Left,
            Style::new().flex_grow(1.0).min_width(0.0),
        );
        r.container(
            Style::new()
                .width(PARAM_CTRL_W)
                .flex_shrink(0.0)
                .justify_content(JustifyContent::FlexEnd),
            |slot| {
                slot.edit_snapshot_with(
                    state,
                    &val,
                    |s, _st, draft| {
                        s.prop_f32_styled(
                            "",
                            draft,
                            -100.0..=100.0,
                            0.02,
                            Some(0.0),
                            Some(PARAM_CTRL_W - 4.0),
                        );
                    },
                    |st, _old, next| {
                        st.controller.parameters[idx].default_value = ParameterDefault::Float {
                            default: next,
                            damp_time,
                        };
                        match (ctx.live_entity, !ctx.is_editing && st.play_live_link) {
                            (Some(ent), true) => {
                                ctx.action_bus.emit(EngineUiAction::Animator(
                                    AnimatorUiAction::SetRuntimeFloat {
                                        entity: ent,
                                        param_guid: st.controller.parameters[idx].guid,
                                        value: next,
                                    },
                                ));
                            }
                            _ => {
                                st.recompile();
                                emit_controller_sync(st, ctx.action_bus);
                            }
                        }
                        ctx.notifier.tag_redraw(PanelId::Animator);
                    },
                );
            },
        );
    });
}

fn render_diagnostics_section(scope: &mut UiScope<'_>, state: &AnimatorPanelState) {
    scope.heading("Diagnostics");
    state
        .diagnostics
        .iter()
        .take(6)
        .enumerate()
        .for_each(|(idx, diag)| {
            scope.with_id(idx as u64 + 500, |ds| {
                ds.card_description(diag.message.as_str());
                ds.status_badge(
                    match diag.severity {
                        DiagnosticSeverity::Warning => "Warning",
                        DiagnosticSeverity::Error => "Error",
                    },
                    match diag.severity {
                        DiagnosticSeverity::Warning => ds.theme().warning,
                        DiagnosticSeverity::Error => ds.theme().danger,
                    },
                );
            });
        });
}

impl AnimatorPanelState {
    fn push_generated_layer(&mut self) {
        self.next_guid_counter = self.next_guid_counter.wrapping_add(2).max(2);
        self.push_layer_with_ids(
            StableLayerId(0xAE00_0000_0000_0000 ^ self.next_guid_counter.wrapping_sub(1)),
            StableMachineId(0xAE00_0000_0000_0000 ^ self.next_guid_counter),
        );
    }

    fn push_layer_with_ids(&mut self, layer_guid: StableLayerId, machine_guid: StableMachineId) {
        self.controller.state_machines.push(StateMachineAsset {
            guid: machine_guid,
            name: format!("LayerMachine_{}", layer_guid.0 & 0xFF),
            entry_state_guid: None,
            states: Vec::new(),
            transitions: Vec::new(),
        });
        self.controller.layers.push(LayerAsset {
            guid: layer_guid,
            name: format!("Layer {}", self.controller.layers.len()),
            root_machine_guid: machine_guid,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        });
        self.select_layer(self.controller.layers.len() - 1);
    }

    fn push_generated_param(&mut self, default_value: ParameterDefault) {
        self.next_guid_counter = self.next_guid_counter.wrapping_add(1).max(1);
        self.push_param_with_id(
            StableParamId(0xAE00_0000_0000_0000 ^ self.next_guid_counter),
            default_value,
        );
    }

    fn push_param_with_id(&mut self, guid: StableParamId, default_value: ParameterDefault) {
        self.controller.parameters.push(ParameterAsset {
            guid,
            name: format!("Param_{}", guid.0 & 0xFF),
            default_value,
        });
    }

    fn cycle_active_layer_mask(&mut self) {
        if self.joint_masks.is_empty() || self.selected_layer_idx >= self.controller.layers.len() {
            return;
        }
        self.controller.layers[self.selected_layer_idx].mask_name =
            match &self.controller.layers[self.selected_layer_idx].mask_name {
                None => self.joint_masks.first().map(|(n, _)| n.clone()),
                Some(cur) => self
                    .joint_masks
                    .iter()
                    .position(|(n, _)| n == cur)
                    .and_then(|pos| self.joint_masks.get(pos + 1))
                    .map(|(n, _)| n.clone()),
            };
    }
}
