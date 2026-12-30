// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{LineRenderer, Position, ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    LineReadCache, LineScriptCommand, LineSnapshot, ScriptManager, ScriptTickInputs,
};
use ae_scripting_rhai::RhaiBackend;

#[test]
fn test_rhai_line_api_write_through_shadow_all_getters_and_bakes() {
    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "line_test.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let src = world.spawn((Position::new(0.0, 0.0, 0.0), LineRenderer::default(), stack));
    let mut bus = DynamicEventBus::new();

    let script = br#"
        fn on_start(self_ent) {
            if line_get_enabled(self_ent) != true { throw "initial enabled mismatch"; }
            if line_get_point_count(self_ent) != 0 { throw "initial point count mismatch"; }

            if !line_set_enabled(self_ent, false) { throw "set_enabled failed"; }
            if line_get_enabled(self_ent) != false { throw "shadow enabled mismatch"; }

            if !line_set_points_2d(self_ent, [[0.0, 0.0], [2.0, 1.0]], 0.5) { throw "set_points_2d failed"; }
            if line_get_point_count(self_ent) != 2 { throw "shadow points_2d count mismatch"; }

            if !line_set_points(self_ent, [vec3(0.0, 0.0, 0.0), vec3(1.0, 2.0, 3.0), vec3(2.0, 0.0, 0.0)]) { throw "set_points failed"; }
            if line_get_point_count(self_ent) != 3 { throw "shadow points count mismatch"; }

            if !line_set_point(self_ent, 1, vec3(4.0, 5.0, 6.0)) { throw "set_point failed"; }
            if line_set_point(self_ent, -1, vec3(0.0, 0.0, 0.0)) { throw "negative index accepted"; }

            if line_set_width_multiplier(self_ent, -1.0) { throw "negative width accepted"; }
            if !line_set_width_multiplier(self_ent, 0.5) { throw "valid width rejected"; }
            if line_get_width_multiplier(self_ent) != 0.5 { throw "shadow width mismatch"; }

            if !line_set_uv_scroll(self_ent, 0.25, -0.5) { throw "set_uv_scroll failed"; }
            let sc = line_get_uv_scroll(self_ent);
            if sc.x != 0.25 || sc.y != -0.5 { throw "shadow uv_scroll mismatch"; }

            if !line_set_emissive_intensity(self_ent, 2.5) { throw "set_emissive failed"; }
            if line_get_emissive_intensity(self_ent) != 2.5 { throw "shadow emissive mismatch"; }

            if !line_set_closed_loop(self_ent, true) { throw "set_closed_loop failed"; }
            if line_get_closed_loop(self_ent) != true { throw "shadow closed_loop mismatch"; }

            if !line_set_sorting(self_ent, 3, -7) { throw "set_sorting failed"; }
            if line_get_sorting_layer(self_ent) != 3 { throw "shadow sorting_layer mismatch"; }
            if line_get_order_in_layer(self_ent) != -7 { throw "shadow order_in_layer mismatch"; }

            if line_bake_to_collider_2d(self_ent, -0.5) { throw "negative tol accepted"; }
            if !line_bake_to_collider_2d(self_ent, 0.05) { throw "valid tol rejected"; }
            if !line_bake_to_model(self_ent, self_ent) { throw "bake_to_model rejected"; }
        }
    "#;

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));
    manager
        .extensions_mut()
        .get_or_default_mut::<LineReadCache>()
        .insert_snapshot(
            src.to_bits().get(),
            LineSnapshot::from_component(&LineRenderer::default()),
        );

    let mut inputs = ScriptTickInputs {
        world: &mut world,
        physics: None,
        input: None,
        event_bus: &mut bus,
        platform: None,
    };
    let mut loader =
        |path: &str, _: ScriptLanguageKind| (path == "line_test.rhai").then(|| script.to_vec());
    manager.step_variable_frame(&mut inputs, &mut loader, 0.016);
    let logs = manager.drain_logs();
    let drained = manager.drain_extension_commands::<LineScriptCommand>();
    assert_eq!(
        drained.len(),
        11,
        "unexpected commands: {drained:?}, logs: {logs:?}"
    );
    assert!(matches!(drained[0], LineScriptCommand::SetEnabled { .. }));
    assert!(matches!(drained[1], LineScriptCommand::SetPoints2D { .. }));
    assert!(matches!(drained[2], LineScriptCommand::SetPoints { .. }));
    assert!(matches!(drained[3], LineScriptCommand::SetPoint { .. }));
    assert!(matches!(
        drained[4],
        LineScriptCommand::SetWidthMultiplier { .. }
    ));
    assert!(matches!(drained[5], LineScriptCommand::SetUvScroll { .. }));
    assert!(matches!(
        drained[6],
        LineScriptCommand::SetEmissiveIntensity { .. }
    ));
    assert!(matches!(
        drained[7],
        LineScriptCommand::SetClosedLoop { .. }
    ));
    assert!(matches!(drained[8], LineScriptCommand::SetSorting { .. }));
    assert!(matches!(
        drained[9],
        LineScriptCommand::BakeToCollider2D { .. }
    ));
    assert!(matches!(drained[10], LineScriptCommand::BakeToModel { .. }));
}
