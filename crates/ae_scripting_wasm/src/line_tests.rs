// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WebAssembly C-ABI `LineRenderer` tests covering contiguous `ptr/len` (`[f32; 3]`),
//! 2D `[f32; 2]` slices, fire-and-forget bake commands, negative OOB/NaN/limit rejection,
//! and 4-thread `Wasmi` ↔ `Wasmtime` determinism.

#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
use ae_core::events::DynamicEventBus;
#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
use ae_ecs::World;
#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
use ae_plugin_api::{Position, ScriptAttachment, ScriptLanguageKind, ScriptStack};
#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
use ae_scripting::{
    LineScriptCommand, MAX_LINE_POINTS_PER_CALL, ScriptBackend, ScriptManager, ScriptTickInputs,
};

#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
fn build_line_guest_wasm() -> Vec<u8> {
    // 2D points at offset 0 (2 * [f32; 2] = 16 B): (0.0, 0.0), (3.0, 4.0)
    // 3D points at offset 32 (2 * [f32; 3] = 24 B): (1.0, 2.0, 3.0), (4.0, 5.0, 6.0)
    // NaN 3D point at offset 64 (12 B)
    let mut wat = String::from(
        r#"(module
          (import "aeon" "ae_line_set_enabled" (func $enabled (param i64 i32)))
          (import "aeon" "ae_line_set_points" (func $set3 (param i64 i32 i32) (result i32)))
          (import "aeon" "ae_line_set_points_2d" (func $set2 (param i64 i32 i32 f32) (result i32)))
          (import "aeon" "ae_line_set_point" (func $set_pt (param i64 i32 f32 f32 f32)))
          (import "aeon" "ae_line_set_width_multiplier" (func $width (param i64 f32)))
          (import "aeon" "ae_line_set_uv_scroll" (func $scroll (param i64 f32 f32)))
          (import "aeon" "ae_line_set_emissive_intensity" (func $emissive (param i64 f32)))
          (import "aeon" "ae_line_set_closed_loop" (func $closed (param i64 i32)))
          (import "aeon" "ae_line_set_sorting" (func $sorting (param i64 i32 i32)))
          (import "aeon" "ae_line_bake_to_model" (func $bake_model (param i64 i64)))
          (import "aeon" "ae_line_bake_to_collider_2d" (func $bake_col (param i64 f32)))
          (memory (export "memory") 1)
          (func (export "ae_on_start") (param $self i64)
            ;; Rejected calls: OOB ptr, negative len, over limit, NaN point, negative width/emissive/tol
            (drop (call $set3 (local.get $self) (i32.const 65530) (i32.const 2)))
            (drop (call $set3 (local.get $self) (i32.const 32) (i32.const -1)))
            (drop (call $set3 (local.get $self) (i32.const 32) (i32.const "#,
    );
    wat.push_str(&(MAX_LINE_POINTS_PER_CALL + 1).to_string());
    wat.push_str(
        r#")))
            (drop (call $set3 (local.get $self) (i32.const 64) (i32.const 1)))
            (drop (call $set2 (local.get $self) (i32.const 0) (i32.const 2) (f32.const nan)))
            (call $width (local.get $self) (f32.const -0.5))
            (call $emissive (local.get $self) (f32.const -1.0))
            (call $bake_col (local.get $self) (f32.const -0.1))
            (call $set_pt (local.get $self) (i32.const -1) (f32.const 1.0) (f32.const 2.0) (f32.const 3.0))

            ;; Valid contiguous writes & fire-and-forget bakes
            (call $enabled (local.get $self) (i32.const 0))
            (if (i32.ne (call $set2 (local.get $self) (i32.const 0) (i32.const 2) (f32.const 1.5)) (i32.const 1))
              (then (unreachable)))
            (if (i32.ne (call $set3 (local.get $self) (i32.const 32) (i32.const 2)) (i32.const 1))
              (then (unreachable)))
            (call $set_pt (local.get $self) (i32.const 0) (f32.const 9.0) (f32.const 8.0) (f32.const 7.0))
            (call $width (local.get $self) (f32.const 0.75))
            (call $scroll (local.get $self) (f32.const 0.25) (f32.const -0.5))
            (call $emissive (local.get $self) (f32.const 2.5))
            (call $closed (local.get $self) (i32.const 1))
            (call $sorting (local.get $self) (i32.const 3) (i32.const -7))
            (call $bake_col (local.get $self) (f32.const 0.05))
            (call $bake_model (local.get $self) (local.get $self))
          )
          (data (i32.const 0) ""#,
    );
    let mut mem_bytes = Vec::with_capacity(80);
    for v in [0.0f32, 0.0, 3.0, 4.0] {
        mem_bytes.extend_from_slice(&v.to_le_bytes());
    }
    mem_bytes.resize(32, 0);
    for v in [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0] {
        mem_bytes.extend_from_slice(&v.to_le_bytes());
    }
    mem_bytes.resize(64, 0);
    for v in [f32::NAN, 0.0, 0.0] {
        mem_bytes.extend_from_slice(&v.to_le_bytes());
    }
    for b in mem_bytes {
        wat.push_str(&format!("\\{b:02x}"));
    }
    wat.push_str("\"))");
    wat::parse_str(&wat).expect("valid line guest wat")
}

#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
fn run_line_guest_4_threads(backend: Box<dyn ScriptBackend>) -> Vec<Vec<LineScriptCommand>> {
    let wasm = build_line_guest_wasm();
    let mut world = World::new();
    let mut entities = Vec::new();
    for i in 0..4 {
        let mut stack = ScriptStack::new();
        stack.push(
            ScriptAttachment::new((i + 1) as u64, "line_guest.wasm", ScriptLanguageKind::Wasm)
                .with_parallel(true),
        );
        let e = world.spawn((Position::new(i as f32, 0.0, 0.0), stack));
        entities.push(e);
    }

    let mut manager = ScriptManager::new();
    manager.register_backend(backend);
    manager.set_parallel_worker_count(Some(4));
    let mut bus = DynamicEventBus::new();
    let mut inputs = ScriptTickInputs {
        world: &mut world,
        physics: None,
        input: None,
        event_bus: &mut bus,
        platform: None,
    };
    let mut loader =
        |path: &str, _: ScriptLanguageKind| (path == "line_guest.wasm").then(|| wasm.clone());
    manager.step_variable_frame(&mut inputs, &mut loader, 0.016);
    let cmds = manager.drain_extension_commands::<LineScriptCommand>();
    entities
        .into_iter()
        .map(|e| {
            let bits = e.to_bits().get();
            cmds.iter()
                .filter(|c| line_cmd_entity(c) == bits)
                .cloned()
                .collect()
        })
        .collect()
}

#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
fn line_cmd_entity(cmd: &LineScriptCommand) -> u64 {
    match cmd {
        LineScriptCommand::SetEnabled { entity_bits, .. }
        | LineScriptCommand::SetPoints { entity_bits, .. }
        | LineScriptCommand::SetPoints2D { entity_bits, .. }
        | LineScriptCommand::SetPoint { entity_bits, .. }
        | LineScriptCommand::SetWidthMultiplier { entity_bits, .. }
        | LineScriptCommand::SetUvScroll { entity_bits, .. }
        | LineScriptCommand::SetEmissiveIntensity { entity_bits, .. }
        | LineScriptCommand::SetClosedLoop { entity_bits, .. }
        | LineScriptCommand::SetSorting { entity_bits, .. }
        | LineScriptCommand::BakeToModel { entity_bits, .. }
        | LineScriptCommand::BakeToCollider2D { entity_bits, .. } => *entity_bits,
    }
}

#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
#[test]
fn test_line_wasm_4_thread_wasmi_wasmtime_determinism_and_fault_rejection() {
    let wasmi = run_line_guest_4_threads(Box::new(crate::wasmi_backend::WasmiBackend::new()));
    let wasmtime =
        run_line_guest_4_threads(Box::new(crate::wasmtime_backend::WasmtimeBackend::new()));
    assert_eq!(wasmi.len(), 4);
    assert_eq!(wasmi, wasmtime);
    for lane in &wasmi {
        // Exact 11 valid commands; all invalid/NaN/OOB/limit/negative-index calls rejected!
        assert_eq!(lane.len(), 11);
        assert!(matches!(lane[0], LineScriptCommand::SetEnabled { .. }));
        assert!(matches!(lane[1], LineScriptCommand::SetPoints2D { .. }));
        assert!(matches!(lane[2], LineScriptCommand::SetPoints { .. }));
        assert!(matches!(lane[3], LineScriptCommand::SetPoint { .. }));
        assert!(matches!(
            lane[4],
            LineScriptCommand::SetWidthMultiplier { .. }
        ));
        assert!(matches!(lane[5], LineScriptCommand::SetUvScroll { .. }));
        assert!(matches!(
            lane[6],
            LineScriptCommand::SetEmissiveIntensity { .. }
        ));
        assert!(matches!(lane[7], LineScriptCommand::SetClosedLoop { .. }));
        assert!(matches!(lane[8], LineScriptCommand::SetSorting { .. }));
        assert!(matches!(
            lane[9],
            LineScriptCommand::BakeToCollider2D { .. }
        ));
        assert!(matches!(lane[10], LineScriptCommand::BakeToModel { .. }));
    }
}
