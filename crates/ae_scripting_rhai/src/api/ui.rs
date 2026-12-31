// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai bindings for UI ViewModel (`ui_vm_*`), ScreenFlow & Layers (`ui_flow_*`, `ui_layer_*`),
//! focus (`ui_focus_*`), widget properties (`ui_widget_*`), animation (`ui_anim_*`), theme &
//! locale (`ui_theme_*`, `ui_locale_*`), virtual list (`ui_list_*`), and action graph triggers
//! (`ui_action_*`).

use super::helpers::{
    dyn_array_to_rgba, dyn_num_raw, dyn_to_finite_opt, expect_bool, expect_entity, expect_i64,
    expect_opt_bool, expect_opt_f64, expect_opt_vec4_array, expect_string, push_deferred,
    query_host, runtime_err,
};
use crate::bridge::{RhaiDeferredOp, RhaiHostQuery, RhaiHostQueryResult, RhaiUiQuery};
use crate::types::{EntityHandle, RhaiColorRgba};
use ae_scripting::{UiScriptCommand, UiScriptLayerKind, UiScriptValue, sanitize_ui_color};
use rhai::{Array, Dynamic, Engine, EvalAltResult, NativeCallContext};

pub(super) fn register_ui(engine: &mut Engine) {
    register_ui_viewmodel_scalars(engine);
    register_ui_viewmodel_color_and_collections(engine);
    register_ui_flow_and_layers(engine);
    register_ui_focus(engine);
    register_ui_widget_scalars(engine);
    register_ui_widget_color_and_anim(engine);
    register_ui_theme_list_action(engine);
}

fn push_ui(ctx: &NativeCallContext<'_>, cmd: UiScriptCommand) -> Result<bool, Box<EvalAltResult>> {
    push_deferred(ctx, RhaiDeferredOp::Ui(cmd))?;
    Ok(true)
}

fn ui_query(
    ctx: &NativeCallContext<'_>,
    q: RhaiUiQuery,
) -> Result<RhaiHostQueryResult, Box<EvalAltResult>> {
    query_host(ctx, RhaiHostQuery::Ui(q))
}

fn expect_opt_i64(res: RhaiHostQueryResult) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OptInt64(Some(v)) => Ok(Dynamic::from(v)),
        RhaiHostQueryResult::OptInt64(None) => Ok(Dynamic::UNIT),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptInt64)",
        )),
    }
}

fn expect_opt_text(res: RhaiHostQueryResult) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OptText(Some(s)) => Ok(Dynamic::from(s)),
        RhaiHostQueryResult::OptText(None) => Ok(Dynamic::UNIT),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptText)",
        )),
    }
}

fn push_vm_color_sanitized(
    ctx: &NativeCallContext<'_>,
    vm: &str,
    prop: &str,
    raw: [f32; 4],
) -> Result<bool, Box<EvalAltResult>> {
    let Some(clean) = sanitize_ui_color(raw) else {
        return Ok(false);
    };
    push_ui(
        ctx,
        UiScriptCommand::SetViewModelProp {
            vm_name: vm.to_owned(),
            prop_path: prop.to_owned(),
            value: UiScriptValue::Color(clean),
        },
    )
}

fn push_widget_vec2_sanitized(
    ctx: &NativeCallContext<'_>,
    entity_bits: u64,
    widget_type: &str,
    prop: &str,
    raw: [f32; 2],
) -> Result<bool, Box<EvalAltResult>> {
    if entity_bits == 0 || !raw[0].is_finite() || !raw[1].is_finite() {
        return Ok(false);
    }
    push_ui(
        ctx,
        UiScriptCommand::SetWidgetProp {
            entity_bits,
            widget_type: widget_type.to_owned(),
            prop_name: prop.to_owned(),
            value: UiScriptValue::Vec2(raw),
        },
    )
}

fn dyn_array_to_vec2(values: Array) -> Result<Option<[f32; 2]>, Box<EvalAltResult>> {
    let [x, y]: [Dynamic; 2] = match values.try_into() {
        Ok(arr) => arr,
        Err(_) => return Ok(None),
    };
    Ok(Some([dyn_num_raw(x)?, dyn_num_raw(y)?]))
}

fn push_widget_color_sanitized(
    ctx: &NativeCallContext<'_>,
    entity_bits: u64,
    widget_type: &str,
    prop: &str,
    raw: [f32; 4],
) -> Result<bool, Box<EvalAltResult>> {
    if entity_bits == 0 {
        return Ok(false);
    }
    let Some(clean) = sanitize_ui_color(raw) else {
        return Ok(false);
    };
    push_ui(
        ctx,
        UiScriptCommand::SetWidgetProp {
            entity_bits,
            widget_type: widget_type.to_owned(),
            prop_name: prop.to_owned(),
            value: UiScriptValue::Color(clean),
        },
    )
}

fn register_ui_viewmodel_scalars(engine: &mut Engine) {
    engine.register_fn(
        "ui_vm_set_bool",
        |ctx: NativeCallContext, vm: &str, prop: &str, val: bool| {
            push_ui(
                &ctx,
                UiScriptCommand::SetViewModelProp {
                    vm_name: vm.to_owned(),
                    prop_path: prop.to_owned(),
                    value: UiScriptValue::Bool(val),
                },
            )
        },
    );
    engine.register_fn(
        "ui_vm_get_bool",
        |ctx: NativeCallContext, vm: &str, prop: &str| {
            expect_opt_bool(ui_query(
                &ctx,
                RhaiUiQuery::VmGetBool {
                    vm: vm.to_owned(),
                    prop: prop.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "ui_vm_set_int",
        |ctx: NativeCallContext, vm: &str, prop: &str, val: i64| {
            push_ui(
                &ctx,
                UiScriptCommand::SetViewModelProp {
                    vm_name: vm.to_owned(),
                    prop_path: prop.to_owned(),
                    value: UiScriptValue::Int(val),
                },
            )
        },
    );
    engine.register_fn(
        "ui_vm_get_int",
        |ctx: NativeCallContext, vm: &str, prop: &str| {
            expect_opt_i64(ui_query(
                &ctx,
                RhaiUiQuery::VmGetInt {
                    vm: vm.to_owned(),
                    prop: prop.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "ui_vm_set_float",
        |ctx: NativeCallContext, vm: &str, prop: &str, val: Dynamic| {
            let Some(f) = dyn_to_finite_opt(val)? else {
                return Ok(false);
            };
            push_ui(
                &ctx,
                UiScriptCommand::SetViewModelProp {
                    vm_name: vm.to_owned(),
                    prop_path: prop.to_owned(),
                    value: UiScriptValue::Float(f),
                },
            )
        },
    );
    engine.register_fn(
        "ui_vm_get_float",
        |ctx: NativeCallContext, vm: &str, prop: &str| {
            expect_opt_f64(ui_query(
                &ctx,
                RhaiUiQuery::VmGetFloat {
                    vm: vm.to_owned(),
                    prop: prop.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "ui_vm_set_string",
        |ctx: NativeCallContext, vm: &str, prop: &str, val: &str| {
            push_ui(
                &ctx,
                UiScriptCommand::SetViewModelProp {
                    vm_name: vm.to_owned(),
                    prop_path: prop.to_owned(),
                    value: UiScriptValue::Text(val.to_owned()),
                },
            )
        },
    );
    engine.register_fn(
        "ui_vm_get_string",
        |ctx: NativeCallContext, vm: &str, prop: &str| {
            expect_opt_text(ui_query(
                &ctx,
                RhaiUiQuery::VmGetString {
                    vm: vm.to_owned(),
                    prop: prop.to_owned(),
                },
            )?)
        },
    );
}

fn register_ui_viewmodel_color_and_collections(engine: &mut Engine) {
    engine.register_fn(
        "ui_vm_set_color",
        |ctx: NativeCallContext,
         vm: &str,
         prop: &str,
         r: Dynamic,
         g: Dynamic,
         b: Dynamic,
         a: Dynamic| {
            push_vm_color_sanitized(
                &ctx,
                vm,
                prop,
                [
                    dyn_num_raw(r)?,
                    dyn_num_raw(g)?,
                    dyn_num_raw(b)?,
                    dyn_num_raw(a)?,
                ],
            )
        },
    );
    engine.register_fn(
        "ui_vm_set_color",
        |ctx: NativeCallContext, vm: &str, prop: &str, rgba: RhaiColorRgba| {
            push_vm_color_sanitized(&ctx, vm, prop, [rgba.r, rgba.g, rgba.b, rgba.a])
        },
    );
    engine.register_fn(
        "ui_vm_set_color",
        |ctx: NativeCallContext, vm: &str, prop: &str, rgba: Array| {
            let Some(raw) = dyn_array_to_rgba(rgba)? else {
                return Ok(false);
            };
            push_vm_color_sanitized(&ctx, vm, prop, raw)
        },
    );
    engine.register_fn(
        "ui_vm_get_color",
        |ctx: NativeCallContext, vm: &str, prop: &str| {
            expect_opt_vec4_array(ui_query(
                &ctx,
                RhaiUiQuery::VmGetColor {
                    vm: vm.to_owned(),
                    prop: prop.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "ui_vm_collection_len",
        |ctx: NativeCallContext, vm: &str, collection: &str| {
            expect_i64(ui_query(
                &ctx,
                RhaiUiQuery::VmCollectionLen {
                    vm: vm.to_owned(),
                    collection: collection.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "ui_vm_collection_clear",
        |ctx: NativeCallContext, vm: &str, collection: &str| {
            push_ui(
                &ctx,
                UiScriptCommand::ClearCollection {
                    vm_name: vm.to_owned(),
                    collection: collection.to_owned(),
                },
            )
        },
    );
    engine.register_fn(
        "ui_vm_collection_push",
        |ctx: NativeCallContext,
         vm: &str,
         collection: &str,
         key: &str,
         label: &str,
         value: Dynamic| {
            let Some(v) = dyn_to_finite_opt(value)? else {
                return Ok(false);
            };
            push_ui(
                &ctx,
                UiScriptCommand::PushCollectionItem {
                    vm_name: vm.to_owned(),
                    collection: collection.to_owned(),
                    item_key: key.to_owned(),
                    label: label.to_owned(),
                    value: v,
                },
            )
        },
    );
    engine.register_fn(
        "ui_vm_collection_remove",
        |ctx: NativeCallContext, vm: &str, collection: &str, key: &str| {
            push_ui(
                &ctx,
                UiScriptCommand::RemoveCollectionItem {
                    vm_name: vm.to_owned(),
                    collection: collection.to_owned(),
                    item_key: key.to_owned(),
                },
            )
        },
    );
}

fn register_ui_flow_and_layers(engine: &mut Engine) {
    engine.register_fn("ui_flow_push", |ctx: NativeCallContext, route: &str| {
        if route.trim().is_empty() {
            return Ok(false);
        }
        push_ui(
            &ctx,
            UiScriptCommand::PushScreen {
                route: route.to_owned(),
            },
        )
    });
    engine.register_fn("ui_flow_pop", |ctx: NativeCallContext| {
        push_ui(&ctx, UiScriptCommand::PopScreen)
    });
    engine.register_fn("ui_flow_replace", |ctx: NativeCallContext, route: &str| {
        if route.trim().is_empty() {
            return Ok(false);
        }
        push_ui(
            &ctx,
            UiScriptCommand::ReplaceTopScreen {
                route: route.to_owned(),
            },
        )
    });
    engine.register_fn("ui_flow_top", |ctx: NativeCallContext| {
        expect_opt_text(ui_query(&ctx, RhaiUiQuery::FlowTop)?)
    });
    engine.register_fn("ui_flow_depth", |ctx: NativeCallContext| {
        expect_i64(ui_query(&ctx, RhaiUiQuery::FlowDepth)?)
    });
    engine.register_fn("ui_flow_is_open", |ctx: NativeCallContext, route: &str| {
        expect_bool(ui_query(
            &ctx,
            RhaiUiQuery::FlowIsOpen {
                route: route.to_owned(),
            },
        )?)
    });
    engine.register_fn(
        "ui_layer_push",
        |ctx: NativeCallContext, e: EntityHandle, layer_raw: i64, dismiss_outside: bool| {
            let Some(layer) = u32::try_from(layer_raw)
                .ok()
                .and_then(UiScriptLayerKind::from_abi)
            else {
                return Ok(false);
            };
            if e.bits == 0 {
                return Ok(false);
            }
            push_ui(
                &ctx,
                UiScriptCommand::PushLayer {
                    entity_bits: e.bits,
                    layer,
                    dismiss_outside,
                },
            )
        },
    );
    engine.register_fn("ui_layer_pop", |ctx: NativeCallContext, e: EntityHandle| {
        if e.bits == 0 {
            return Ok(false);
        }
        push_ui(
            &ctx,
            UiScriptCommand::PopLayer {
                entity_bits: e.bits,
            },
        )
    });
}

fn register_ui_focus(engine: &mut Engine) {
    engine.register_fn("ui_focus_set", |ctx: NativeCallContext, e: EntityHandle| {
        push_ui(
            &ctx,
            UiScriptCommand::SetFocus {
                player_index: 0,
                entity_bits: e.bits,
            },
        )
    });
    engine.register_fn(
        "ui_focus_set_player",
        |ctx: NativeCallContext, player: i64, e: EntityHandle| {
            let Ok(player_index) = u8::try_from(player) else {
                return Ok(false);
            };
            push_ui(
                &ctx,
                UiScriptCommand::SetFocus {
                    player_index,
                    entity_bits: e.bits,
                },
            )
        },
    );
    engine.register_fn("ui_focus_get", |ctx: NativeCallContext, player: i64| {
        let Ok(p) = usize::try_from(player) else {
            return Ok(EntityHandle::new(0));
        };
        expect_entity(ui_query(&ctx, RhaiUiQuery::FocusGet { player: p })?)
    });
}

fn register_ui_widget_scalars(engine: &mut Engine) {
    engine.register_fn(
        "ui_widget_set_visible",
        |ctx: NativeCallContext, e: EntityHandle, visible: bool| {
            if e.bits == 0 {
                return Ok(false);
            }
            push_ui(
                &ctx,
                UiScriptCommand::SetVisible {
                    entity_bits: e.bits,
                    visible,
                },
            )
        },
    );
    engine.register_fn(
        "ui_widget_set_bool",
        |ctx: NativeCallContext, e: EntityHandle, widget_type: &str, prop: &str, val: bool| {
            if e.bits == 0 {
                return Ok(false);
            }
            push_ui(
                &ctx,
                UiScriptCommand::SetWidgetProp {
                    entity_bits: e.bits,
                    widget_type: widget_type.to_owned(),
                    prop_name: prop.to_owned(),
                    value: UiScriptValue::Bool(val),
                },
            )
        },
    );
    engine.register_fn(
        "ui_widget_get_bool",
        |ctx: NativeCallContext, e: EntityHandle, prop: &str| {
            expect_opt_bool(ui_query(
                &ctx,
                RhaiUiQuery::WidgetGetBool {
                    entity_bits: e.bits,
                    prop: prop.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "ui_widget_set_float",
        |ctx: NativeCallContext, e: EntityHandle, widget_type: &str, prop: &str, val: Dynamic| {
            if e.bits == 0 {
                return Ok(false);
            }
            let Some(f) = dyn_to_finite_opt(val)? else {
                return Ok(false);
            };
            push_ui(
                &ctx,
                UiScriptCommand::SetWidgetProp {
                    entity_bits: e.bits,
                    widget_type: widget_type.to_owned(),
                    prop_name: prop.to_owned(),
                    value: UiScriptValue::Float(f),
                },
            )
        },
    );
    engine.register_fn(
        "ui_widget_get_float",
        |ctx: NativeCallContext, e: EntityHandle, prop: &str| {
            expect_opt_f64(ui_query(
                &ctx,
                RhaiUiQuery::WidgetGetFloat {
                    entity_bits: e.bits,
                    prop: prop.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "ui_widget_set_string",
        |ctx: NativeCallContext, e: EntityHandle, widget_type: &str, prop: &str, val: &str| {
            if e.bits == 0 {
                return Ok(false);
            }
            push_ui(
                &ctx,
                UiScriptCommand::SetWidgetProp {
                    entity_bits: e.bits,
                    widget_type: widget_type.to_owned(),
                    prop_name: prop.to_owned(),
                    value: UiScriptValue::Text(val.to_owned()),
                },
            )
        },
    );
    engine.register_fn(
        "ui_widget_get_string",
        |ctx: NativeCallContext, e: EntityHandle, prop: &str| {
            expect_opt_text(ui_query(
                &ctx,
                RhaiUiQuery::WidgetGetString {
                    entity_bits: e.bits,
                    prop: prop.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "ui_widget_get_color",
        |ctx: NativeCallContext, e: EntityHandle, prop: &str| {
            expect_opt_vec4_array(ui_query(
                &ctx,
                RhaiUiQuery::WidgetGetColor {
                    entity_bits: e.bits,
                    prop: prop.to_owned(),
                },
            )?)
        },
    );
}

fn register_ui_widget_color_and_anim(engine: &mut Engine) {
    engine.register_fn(
        "ui_widget_set_color",
        |ctx: NativeCallContext,
         e: EntityHandle,
         widget_type: &str,
         prop: &str,
         r: Dynamic,
         g: Dynamic,
         b: Dynamic,
         a: Dynamic| {
            push_widget_color_sanitized(
                &ctx,
                e.bits,
                widget_type,
                prop,
                [
                    dyn_num_raw(r)?,
                    dyn_num_raw(g)?,
                    dyn_num_raw(b)?,
                    dyn_num_raw(a)?,
                ],
            )
        },
    );
    engine.register_fn(
        "ui_widget_set_color",
        |ctx: NativeCallContext,
         e: EntityHandle,
         widget_type: &str,
         prop: &str,
         rgba: RhaiColorRgba| {
            push_widget_color_sanitized(
                &ctx,
                e.bits,
                widget_type,
                prop,
                [rgba.r, rgba.g, rgba.b, rgba.a],
            )
        },
    );
    engine.register_fn(
        "ui_widget_set_color",
        |ctx: NativeCallContext, e: EntityHandle, widget_type: &str, prop: &str, rgba: Array| {
            let Some(raw) = dyn_array_to_rgba(rgba)? else {
                return Ok(false);
            };
            push_widget_color_sanitized(&ctx, e.bits, widget_type, prop, raw)
        },
    );
    engine.register_fn(
        "ui_widget_set_vec2",
        |ctx: NativeCallContext,
         e: EntityHandle,
         widget_type: &str,
         prop: &str,
         x: Dynamic,
         y: Dynamic| {
            push_widget_vec2_sanitized(
                &ctx,
                e.bits,
                widget_type,
                prop,
                [dyn_num_raw(x)?, dyn_num_raw(y)?],
            )
        },
    );
    engine.register_fn(
        "ui_widget_set_vec2",
        |ctx: NativeCallContext, e: EntityHandle, widget_type: &str, prop: &str, xy: Array| {
            let Some(raw) = dyn_array_to_vec2(xy)? else {
                return Ok(false);
            };
            push_widget_vec2_sanitized(&ctx, e.bits, widget_type, prop, raw)
        },
    );
    engine.register_fn(
        "ui_anim_play",
        |ctx: NativeCallContext, e: EntityHandle, clip_name: &str| {
            if e.bits == 0 || clip_name.trim().is_empty() {
                return Ok(false);
            }
            push_ui(
                &ctx,
                UiScriptCommand::PlayAnim {
                    entity_bits: e.bits,
                    clip_name: clip_name.to_owned(),
                },
            )
        },
    );
    engine.register_fn(
        "ui_anim_stop",
        |ctx: NativeCallContext, e: EntityHandle, clip_name: &str| {
            if e.bits == 0 || clip_name.trim().is_empty() {
                return Ok(false);
            }
            push_ui(
                &ctx,
                UiScriptCommand::StopAnim {
                    entity_bits: e.bits,
                    clip_name: clip_name.to_owned(),
                },
            )
        },
    );
}

fn register_ui_theme_list_action(engine: &mut Engine) {
    engine.register_fn("ui_theme_set", |ctx: NativeCallContext, theme: &str| {
        if theme.trim().is_empty() {
            return Ok(false);
        }
        push_ui(
            &ctx,
            UiScriptCommand::SetTheme {
                theme_name: theme.to_owned(),
            },
        )
    });
    engine.register_fn("ui_theme_get", |ctx: NativeCallContext| {
        expect_string(ui_query(&ctx, RhaiUiQuery::ThemeGet)?)
    });
    engine.register_fn("ui_locale_set", |ctx: NativeCallContext, locale: &str| {
        if locale.trim().is_empty() {
            return Ok(false);
        }
        push_ui(
            &ctx,
            UiScriptCommand::SetLocale {
                locale_code: locale.to_owned(),
            },
        )
    });
    engine.register_fn("ui_locale_get", |ctx: NativeCallContext| {
        expect_string(ui_query(&ctx, RhaiUiQuery::LocaleGet)?)
    });
    engine.register_fn(
        "ui_list_set_count",
        |ctx: NativeCallContext, e: EntityHandle, count: i64| {
            let Ok(c) = usize::try_from(count) else {
                return Ok(false);
            };
            if e.bits == 0 {
                return Ok(false);
            }
            push_ui(
                &ctx,
                UiScriptCommand::SetVirtualListCount {
                    entity_bits: e.bits,
                    count: c,
                },
            )
        },
    );
    engine.register_fn(
        "ui_list_scroll_to",
        |ctx: NativeCallContext, e: EntityHandle, index: i64| {
            let Ok(i) = usize::try_from(index) else {
                return Ok(false);
            };
            if e.bits == 0 {
                return Ok(false);
            }
            push_ui(
                &ctx,
                UiScriptCommand::ScrollVirtualListTo {
                    entity_bits: e.bits,
                    index: i,
                },
            )
        },
    );
    engine.register_fn(
        "ui_action_trigger",
        |ctx: NativeCallContext, e: EntityHandle, action_name: &str| {
            if action_name.trim().is_empty() {
                return Ok(false);
            }
            push_ui(
                &ctx,
                UiScriptCommand::TriggerAction {
                    entity_bits: e.bits,
                    action_name: action_name.to_owned(),
                },
            )
        },
    );
}
