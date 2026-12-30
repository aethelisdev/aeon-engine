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
fn test_rhai_line_api_sets_points_reads_cache_and_queues_bakes() {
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
            if line_get_enabled(self_ent) != true { throw "enabled mismatch"; }
            if line_get_point_count(self_ent) != 0 { throw "point count mismatch"; }
            if !line_set_points_2d(self_ent, [[0.0, 0.0], [2.0, 1.0]], 0.5) { throw "set_points_2d failed"; }
            if !line_set_points(self_ent, [vec3(0.0, 0.0, 0.0), vec3(1.0, 2.0, 3.0)]) { throw "set_points failed"; }
            if line_set_width_multiplier(self_ent, -1.0) { throw "negative width accepted"; }
            if !line_set_width_multiplier(self_ent, 0.5) { throw "valid width rejected"; }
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
        5,
        "unexpected commands: {drained:?}, logs: {logs:?}"
    );
    assert!(matches!(drained[0], LineScriptCommand::SetPoints2D { .. }));
    assert!(matches!(drained[1], LineScriptCommand::SetPoints { .. }));
    assert!(matches!(
        drained[2],
        LineScriptCommand::SetWidthMultiplier { .. }
    ));
    assert!(matches!(
        drained[3],
        LineScriptCommand::BakeToCollider2D { .. }
    ));
    assert!(matches!(drained[4], LineScriptCommand::BakeToModel { .. }));
}
