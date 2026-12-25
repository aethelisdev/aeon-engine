// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Camera-projected `UiWorldAnchor` synchronization helper extracted from `runtime_ui_pass.rs`
//! to keep file boundaries focused and under line limits.

use ae_ecs::{Entity, World};
use ae_plugin_api::{UiDirtyFlags, UiElement, UiRect, UiWorldAnchor};
use ae_ui_core::dirty::UiDirtyTracker;
use ae_ui_core::world_anchor::{
    UiWorldAnchorProjectionInput, project_world_anchor, resolve_world_anchor_world_pos,
};

/// Projects ECS [`UiWorldAnchor`] components through `view_proj_col_major` onto `viewport_rect`,
/// updating `UiElement::anchored_position` and behind-camera visibility and marking changed
/// entities dirty on both ECS [`UiDirtyFlags`] and optional [`UiDirtyTracker`].
///
/// Returns the number of anchored entities updated.
pub(crate) fn sync_world_anchors(
    world: &mut World,
    view_proj_col_major: [f32; 16],
    viewport_rect: UiRect,
    mut dirty_tracker: Option<&mut UiDirtyTracker>,
) -> usize {
    let anchors: Vec<(Entity, UiWorldAnchor)> = world
        .query::<(Entity, &UiWorldAnchor)>()
        .iter()
        .map(|(ent, anchor)| (ent, *anchor))
        .collect();
    let mut updated = 0usize;
    for (ent, anchor) in anchors {
        let Some(base_world_pos) = resolve_world_anchor_world_pos(world, &anchor) else {
            continue;
        };
        let out = project_world_anchor(&UiWorldAnchorProjectionInput {
            view_proj_col_major,
            viewport_rect,
            base_world_pos,
            anchor,
        });
        let mut changed = false;
        if world
            .mutate::<UiElement, _>(ent, |el| {
                let pos_changed = (el.anchored_position[0] - out.screen_pos[0]).abs() > 1e-4
                    || (el.anchored_position[1] - out.screen_pos[1]).abs() > 1e-4;
                if pos_changed || el.visible != out.visible {
                    el.anchored_position = out.screen_pos;
                    el.visible = out.visible;
                    changed = true;
                }
            })
            .is_ok()
        {
            if changed {
                let flags = UiDirtyFlags {
                    layout_dirty: true,
                    paint_dirty: true,
                    ..UiDirtyFlags::default()
                };
                if let Some(tracker) = dirty_tracker.as_deref_mut() {
                    let _ = tracker.mark_dirty(
                        world,
                        ent,
                        flags,
                        ae_ui_core::dirty::DirtyReason::TransformChanged,
                    );
                } else {
                    let _ = world.mutate::<UiDirtyFlags, _>(ent, |dirty| {
                        dirty.layout_dirty = true;
                        dirty.paint_dirty = true;
                    });
                }
            }
            updated += 1;
        }
    }
    updated
}

/// Registers `ae_ui` extension ECS components (`UiLayoutFlow`, `UiStyleRef`, `UiLocalizedText`)
/// that sit above `ae_plugin_api` into an existing [`ae_ecs::ComponentRegistry`].
pub fn register_ui_extension_components(registry: &mut ae_ecs::ComponentRegistry) {
    registry.register::<ae_ui_core::UiLayoutFlow>();
    registry.register::<ae_ui_reactive::style::UiStyleRef>();
    registry.register::<ae_ui_reactive::localization::UiLocalizedText>();
}

/// Appends a top-most 24×24 textured cursor quad onto the final canvas stream when a visible
/// [`ae_ui_core::UiCursorShape::Custom`] cursor and pointer position are active.
pub(crate) fn append_custom_cursor_quad(
    active_cursor: ae_ui_core::UiCustomCursorSpec,
    pointer: Option<[f32; 2]>,
    snapshot: &mut crate::unified_renderer::UiFrameSnapshot,
) {
    let ae_ui_core::UiCursorShape::Custom(tex_id) = active_cursor.shape else {
        return;
    };
    if tex_id == 0 || !active_cursor.visible {
        return;
    }
    let (Some(ptr), Some(last_pkt)) = (pointer, snapshot.canvases_mut().last_mut()) else {
        return;
    };
    let x = ptr[0] - active_cursor.hotspot_px[0];
    let y = ptr[1] - active_cursor.hotspot_px[1];
    last_pkt
        .stream
        .items
        .push(ae_ui_reactive::ResolvedUiDrawItem::Quad {
            node_bits: u64::MAX - 1,
            guid: None,
            z_index: i32::MAX,
            quad: ae_ui_reactive::ResolvedUiQuad {
                rect: ae_plugin_api::UiRect::new(x, y, x + 24.0, y + 24.0),
                uv: ae_plugin_api::UiRect::new(0.0, 0.0, 1.0, 1.0),
                color: [1.0, 1.0, 1.0, 1.0],
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius: 0.0,
                texture_id: Some(tex_id),
            },
        });
}

#[cfg(test)]
mod ext_registry_tests {
    use super::*;

    #[test]
    fn extension_components_register_and_anchor_marks_dirty_tracker() {
        let mut reg = ae_ecs::ComponentRegistry::new();
        register_ui_extension_components(&mut reg);
        assert!(reg.get_by_name("UiLayoutFlow").is_some());
        assert!(reg.get_by_name("UiStyleRef").is_some());
        assert!(reg.get_by_name("UiLocalizedText").is_some());

        let mut world = World::new();
        let ent = world.spawn((
            UiElement::default(),
            UiDirtyFlags::default(),
            UiWorldAnchor::default(),
        ));
        let _ = ent;
        let mut tracker = UiDirtyTracker::new();
        let vp = UiRect::new(0.0, 0.0, 800.0, 600.0);
        let id = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        assert_eq!(
            sync_world_anchors(&mut world, id, vp, Some(&mut tracker)),
            1
        );
        assert!(tracker.record_for(ent).is_some());
    }
}
