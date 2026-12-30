// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::*;
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue, ExtensionReadRegistry};
use crate::symbols::SymbolInterner;
use ae_plugin_api::LineRenderer;

#[test]
fn test_line_sanitizers_and_extension_channel_fifo() {
    assert_eq!(
        sanitize_line_points_3d(
            &[[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]],
            MAX_LINE_POINTS_PER_CALL
        ),
        Some(vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]])
    );
    assert!(sanitize_line_points_3d(&[[f32::NAN, 0.0, 0.0]], 8).is_none());
    assert!(sanitize_line_points_3d(&[[0.0, 0.0, 0.0]; 3], 2).is_none());
    assert!(sanitize_line_points_2d(&[[0.0, 1.0]], f32::INFINITY, 8).is_none());
    assert!(sanitize_line_points_2d(&[[0.0, f32::NEG_INFINITY]], 0.0, 8).is_none());
    assert_eq!(
        sanitize_line_points_2d(&[[1.0, 2.0]], 0.5, 8),
        Some(vec![[1.0, 2.0]])
    );
    assert!(sanitize_line_width(-0.1).is_none());
    assert_eq!(sanitize_line_width(-0.0), Some(0.0));
    assert!(sanitize_line_emissive(f32::NAN).is_none());
    assert!(sanitize_line_tolerance(-1.0).is_none());
    assert!(sanitize_line_uv_scroll([1.0, f32::INFINITY]).is_none());

    let mut reg = ExtensionReadRegistry::new();
    let cache = reg.get_or_default_mut::<LineReadCache>();
    let snap = LineSnapshot::from_component(&LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        width_multiplier: 0.75,
        sorting_layer: 2,
        order_in_layer: -4,
        ..Default::default()
    });
    cache.push_snapshot_unsorted(20, snap);
    cache.push_snapshot_unsorted(10, snap);
    cache.finish_populate();
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.snapshot(10).map(|s| s.point_count), Some(2));
    assert_eq!(cache.snapshot(99), None);

    let mut queue = ExtensionCommandQueue::new();
    let symbols = SymbolInterner::new();
    Box::new(LineScriptCommand::SetPoints2D {
        entity_bits: 10,
        points: vec![[0.0, 0.0], [2.0, 0.0]],
        z: 0.0,
    })
    .push_resolved(&symbols, &mut queue);
    Box::new(LineScriptCommand::BakeToCollider2D {
        entity_bits: 10,
        tolerance: 0.05,
    })
    .push_resolved(&symbols, &mut queue);
    Box::new(LineScriptCommand::BakeToModel {
        entity_bits: 10,
        target_entity_bits: 20,
    })
    .push_resolved(&symbols, &mut queue);

    let drained = queue.drain::<LineScriptCommand>();
    assert_eq!(drained.len(), 3);
    assert!(matches!(drained[0], LineScriptCommand::SetPoints2D { .. }));
    assert!(matches!(
        drained[1],
        LineScriptCommand::BakeToCollider2D { .. }
    ));
    assert!(matches!(drained[2], LineScriptCommand::BakeToModel { .. }));
}
