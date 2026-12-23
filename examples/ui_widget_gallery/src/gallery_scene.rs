// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic showcase assembling the Minimap, `UiWorldAnchor` Nameplate, and Floating Damage
//! Number widgets into a single [`ResolvedUiDrawStream`] for visual Golden-Image regression.

use crate::floating_damage::FloatingDamagePool;
use crate::minimap::{MinimapBlip, MinimapConfig, project_minimap_blips};
use crate::nameplate::{NameplateInput, build_nameplate_placement};
use ae_plugin_api::UiRect;
use ae_ui::reactive::{ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad};
use glam::Mat4;

/// Canonical logical canvas size `[width, height]` used by the gallery showcase.
pub const GALLERY_CANVAS_SIZE: [f32; 2] = [320.0, 200.0];

fn push_quad(
    stream: &mut ResolvedUiDrawStream,
    node_bits: u64,
    z_index: i32,
    rect: UiRect,
    color: [f32; 4],
    corner_radius: f32,
    border_width: f32,
) {
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits,
        guid: None,
        z_index,
        quad: ResolvedUiQuad {
            rect,
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color,
            border_color: if border_width > 0.0 {
                [0.85, 0.90, 0.96, 1.0]
            } else {
                [0.0; 4]
            },
            border_width,
            corner_radius,
            texture_id: None,
        },
    });
}

/// Builds a deterministic showcase [`ResolvedUiDrawStream`] containing all three gallery widgets.
#[must_use]
pub fn build_gallery_draw_stream() -> ResolvedUiDrawStream {
    let mut stream = ResolvedUiDrawStream::default();

    // Dark neutral canvas background.
    push_quad(
        &mut stream,
        1,
        0,
        UiRect::new(0.0, 0.0, GALLERY_CANVAS_SIZE[0], GALLERY_CANVAS_SIZE[1]),
        [0.07, 0.09, 0.13, 1.0],
        0.0,
        0.0,
    );

    // 1. Minimap radar panel + projected blips.
    let map_rect = UiRect::new(16.0, 16.0, 112.0, 112.0);
    push_quad(
        &mut stream,
        2,
        1,
        map_rect,
        [0.10, 0.16, 0.22, 0.95],
        48.0,
        2.0,
    );
    let projected = project_minimap_blips(
        &MinimapConfig {
            center_xz: [0.0, 0.0],
            yaw_rad: 0.0,
            radius_meters: 50.0,
            widget_rect: map_rect,
            circular_clamp: true,
        },
        &[
            MinimapBlip {
                id: 1,
                world_xz: [0.0, 0.0],
                color: [0.25, 0.95, 0.45, 1.0],
                size_px: 4.0,
            },
            MinimapBlip {
                id: 2,
                world_xz: [80.0, -40.0],
                color: [0.95, 0.30, 0.25, 1.0],
                size_px: 4.0,
            },
        ],
    );
    for (i, blip) in projected.iter().enumerate() {
        let s = blip.size_px;
        push_quad(
            &mut stream,
            10 + i as u64,
            2,
            UiRect::new(
                blip.screen_pos[0] - s,
                blip.screen_pos[1] - s,
                blip.screen_pos[0] + s,
                blip.screen_pos[1] + s,
            ),
            blip.color,
            s,
            0.0,
        );
    }

    // 2. WorldAnchor Nameplate (identity view-proj places target at screen center).
    let nameplate = build_nameplate_placement(&NameplateInput {
        view_proj_col_major: Mat4::IDENTITY.to_cols_array(),
        viewport_rect: UiRect::new(0.0, 0.0, GALLERY_CANVAS_SIZE[0], GALLERY_CANVAS_SIZE[1]),
        target_world_pos: [0.25, 0.15, 0.5],
        height_offset_m: 0.1,
        fill_ratio: 0.72,
        size_px: [96.0, 14.0],
    });
    if nameplate.visible {
        push_quad(
            &mut stream,
            30,
            3,
            nameplate.plate_rect,
            [0.12, 0.12, 0.16, 0.95],
            3.0,
            1.0,
        );
        push_quad(
            &mut stream,
            31,
            4,
            nameplate.fill_rect,
            [0.20, 0.85, 0.42, 1.0],
            2.0,
            0.0,
        );
    }

    // 3. Pooled Floating Damage Number badges.
    let mut pool = FloatingDamagePool::new(8);
    let _ = pool.spawn(
        142.0,
        [200.0, 140.0],
        [0.0, -30.0],
        1.0,
        [1.0, 0.82, 0.25, 1.0],
    );
    let _ = pool.spawn(
        37.0,
        [238.0, 152.0],
        [0.0, -24.0],
        1.0,
        [0.95, 0.35, 0.30, 1.0],
    );
    pool.step(0.25, false);
    for (i, entry) in pool.entries().iter().enumerate() {
        let mut c = entry.color;
        c[3] *= entry.alpha();
        push_quad(
            &mut stream,
            50 + i as u64,
            5,
            UiRect::new(
                entry.position[0] - 12.0,
                entry.position[1] - 7.0,
                entry.position[0] + 12.0,
                entry.position[1] + 7.0,
            ),
            c,
            3.0,
            0.0,
        );
    }

    stream
}
