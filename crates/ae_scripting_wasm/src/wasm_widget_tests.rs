// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit and hot-reload state-preservation tests for [`WasmWidgetHost`] using inline WAT modules.

use crate::types::WasmSandboxLimits;
use crate::wasm_widget::{WasmWidgetError, WasmWidgetHost};
use ae_ui_core::reflection::UiWidgetStateEnvelope;
use ae_ui_core::template_patch::{UiTemplatePatchError, UiTemplatePatchOp};

/// Builds a minimal guest WASM module representing a stateful counter widget emitting a
/// `UiTemplatePatch` containing `SetText` with its current ASCII digit count (`0..=9`).
fn build_counter_wat(
    schema_version: u32,
    primitive_name: &str,
    prefix: &str,
    reject_restore: bool,
) -> String {
    let patch_template = format!(
        r#"{{"schema_version":1,"root_key":"root","ops":[{{"SpawnPrimitive":{{"parent_key":"root","child_key":"lbl","widget_type":"{primitive_name}"}}}},{{"SetText":{{"target_key":"lbl","text":"{prefix}0"}}}}]}}"#
    );
    let digit_offset = patch_template.find("0\"}}]").expect("digit placeholder");
    let state_template = format!(
        r#"{{"schema_version":{schema_version},"widget_type":"Counter","payload_json":"0"}}"#
    );
    let state_digit_offset = state_template.find("0\"}").expect("state placeholder");

    let patch_len = patch_template.len();
    let state_len = state_template.len();
    let escaped_patch = patch_template.replace('\\', "\\\\").replace('"', "\\\"");
    let escaped_state = state_template.replace('\\', "\\\\").replace('"', "\\\"");

    let restore_body = if reject_restore {
        "(i32.const -1)".to_string()
    } else {
        r#"(local $i i32)
        (local $end i32)
        (local.set $i (local.get $in_ptr))
        (local.set $end (i32.add (local.get $in_ptr) (local.get $in_len)))
        (block $done
            (loop $scan
                (br_if $done (i32.ge_u (local.get $i) (local.get $end)))
                (if (i32.and
                        (i32.ge_u (i32.load8_u (local.get $i)) (i32.const 48))
                        (i32.le_u (i32.load8_u (local.get $i)) (i32.const 57)))
                    (then
                        (global.set $count (i32.sub (i32.load8_u (local.get $i)) (i32.const 48)))
                    )
                )
                (local.set $i (i32.add (local.get $i) (i32.const 1)))
                (br $scan)
            )
        )
        (i32.const 0)"#
            .to_string()
    };

    format!(
        r#"(module
    (memory (export "memory") 1)
    (global $count (mut i32) (i32.const 0))
    (data (i32.const 32768) "{escaped_patch}")
    (data (i32.const 40960) "{escaped_state}")

    (func (export "ae_ui_widget_render_patch") (param $out_ptr i32) (param $out_cap i32) (result i32)
        (memory.copy (local.get $out_ptr) (i32.const 32768) (i32.const {patch_len}))
        (i32.store8
            (i32.add (local.get $out_ptr) (i32.const {digit_offset}))
            (i32.add (i32.const 48) (global.get $count)))
        (i32.const {patch_len})
    )

    (func (export "ae_ui_widget_on_event") (param $code i32) (param $in_ptr i32) (param $in_len i32) (param $out_ptr i32) (param $out_cap i32) (result i32)
        (global.set $count (i32.rem_u (i32.add (global.get $count) (i32.const 1)) (i32.const 10)))
        (memory.copy (local.get $out_ptr) (i32.const 32768) (i32.const {patch_len}))
        (i32.store8
            (i32.add (local.get $out_ptr) (i32.const {digit_offset}))
            (i32.add (i32.const 48) (global.get $count)))
        (i32.const {patch_len})
    )

    (func (export "ae_ui_widget_save_state") (param $out_ptr i32) (param $out_cap i32) (result i32)
        (memory.copy (local.get $out_ptr) (i32.const 40960) (i32.const {state_len}))
        (i32.store8
            (i32.add (local.get $out_ptr) (i32.const {state_digit_offset}))
            (i32.add (i32.const 48) (global.get $count)))
        (i32.const {state_len})
    )

    (func (export "ae_ui_widget_restore_state") (param $in_ptr i32) (param $in_len i32) (result i32)
        {restore_body}
    )
)"#
    )
}

#[test]
fn test_wasm_widget_composition_hot_reload_preserves_state_and_rolls_back_errors() {
    let v1_bytes = wat::parse_str(build_counter_wat(1, "UiText", "v1:", false)).expect("v1 wat");
    let v2_bytes = wat::parse_str(build_counter_wat(1, "UiText", "v2:", false)).expect("v2 wat");
    let v_bad_schema =
        wat::parse_str(build_counter_wat(2, "UiText", "v3:", false)).expect("bad schema wat");
    let v_bad_prim =
        wat::parse_str(build_counter_wat(1, "ArbitraryDraw", "x:", false)).expect("bad prim wat");
    let v_reject_restore =
        wat::parse_str(build_counter_wat(1, "UiText", "r:", true)).expect("reject restore wat");

    let mut host = WasmWidgetHost::load(
        &v1_bytes,
        vec!["UiPanel", "UiText"],
        WasmSandboxLimits::default(),
    )
    .expect("load v1");

    let p0 = host.render_patch().expect("initial patch");
    assert_eq!(
        p0.ops[1],
        UiTemplatePatchOp::SetText {
            target_key: "lbl".to_string(),
            text: "v1:0".to_string(),
        }
    );

    // Three events advance guest counter state to 3.
    let _ = host.on_event(1, "click").expect("ev1");
    let _ = host.on_event(1, "click").expect("ev2");
    let p3 = host.on_event(1, "click").expect("ev3");
    assert_eq!(
        p3.ops[1],
        UiTemplatePatchOp::SetText {
            target_key: "lbl".to_string(),
            text: "v1:3".to_string(),
        }
    );

    // Live hot-reload into v2 preserves counter=3 while switching template text prefix!
    let p_reloaded = host.reload_module(&v2_bytes).expect("hot reload v2");
    assert_eq!(host.module_revision(), 2);
    assert_eq!(
        p_reloaded.ops[1],
        UiTemplatePatchOp::SetText {
            target_key: "lbl".to_string(),
            text: "v2:3".to_string(),
        }
    );

    // Negative cases: corrupt bytes, schema mismatch, disallowed primitive, rejected restore
    // all fail cleanly AND leave the active v2 instance + state untouched!
    assert!(matches!(
        host.reload_module(b"not-valid-wasm"),
        Err(WasmWidgetError::WasmRuntime(_))
    ));
    assert!(matches!(
        host.reload_module(&v_bad_schema),
        Err(WasmWidgetError::SchemaVersionMismatch {
            saved: 1,
            module: 2
        })
    ));
    assert!(matches!(
        host.reload_module(&v_bad_prim),
        Err(WasmWidgetError::InvalidPatch(
            UiTemplatePatchError::DisallowedPrimitive { .. }
        ))
    ));
    assert!(matches!(
        host.reload_module(&v_reject_restore),
        Err(WasmWidgetError::GuestRejected { code: -1, .. })
    ));

    assert_eq!(host.module_revision(), 2);
    let intact = host.render_patch().expect("intact patch");
    assert_eq!(
        intact.ops[1],
        UiTemplatePatchOp::SetText {
            target_key: "lbl".to_string(),
            text: "v2:3".to_string(),
        }
    );

    // Explicit save/restore round-trip works standalone as well.
    let saved: UiWidgetStateEnvelope = host.save_state().expect("save");
    assert_eq!(saved.schema_version, 1);
    assert_eq!(saved.payload_json, "3");
}
