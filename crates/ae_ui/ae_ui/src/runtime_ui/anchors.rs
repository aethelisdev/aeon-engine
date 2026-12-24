// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Camera-projected `UiWorldAnchor` synchronization helper extracted from `runtime_ui_pass.rs`
//! to keep file boundaries focused and under line limits.

use ae_ecs::{Entity, World};
use ae_plugin_api::{UiElement, UiRect, UiWorldAnchor};
use ae_ui_core::world_anchor::{
    UiWorldAnchorProjectionInput, project_world_anchor, resolve_world_anchor_world_pos,
};

/// Projects ECS [`UiWorldAnchor`] components through `view_proj_col_major` onto `viewport_rect`,
/// updating `UiElement::anchored_position` and behind-camera visibility.
///
/// Returns the number of anchored entities updated.
pub(crate) fn sync_world_anchors(
    world: &mut World,
    view_proj_col_major: [f32; 16],
    viewport_rect: UiRect,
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
        if world
            .mutate::<UiElement, _>(ent, |el| {
                el.anchored_position = out.screen_pos;
                el.visible = out.visible;
            })
            .is_ok()
        {
            updated += 1;
        }
    }
    updated
}
