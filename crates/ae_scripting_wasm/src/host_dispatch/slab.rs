// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-call `FrameContextSlab` population and raw byte casting for linear-memory injection.

use crate::types::{FrameContextSlab, FrameSlabAxisConfig};
use ae_input::InputManager;
use ae_scripting::ScriptReadView;
use bytemuck::bytes_of;

/// Builds a compact [`FrameContextSlab`] snapshot for direct linear-memory injection before a call.
#[must_use]
pub fn populate_frame_slab(
    read: &ScriptReadView<'_>,
    axes: &FrameSlabAxisConfig,
) -> FrameContextSlab {
    let (move_xy, look_xy, mouse_delta_xy) = match read.input {
        Some(input) => {
            let mx = input.get_axis(axes.move_x_axis);
            let my = input.get_axis(axes.move_y_axis);
            let lx = input.get_axis(axes.look_x_axis);
            let ly = input.get_axis(axes.look_y_axis);
            let (dx, dy) = InputManager::mouse_delta(input);
            ([mx, my], [lx, ly], [dx, dy])
        }
        None => ([0.0, 0.0], [0.0, 0.0], [0.0, 0.0]),
    };

    FrameContextSlab {
        dt: read.delta_time,
        fixed_dt: read.fixed_delta_time,
        elapsed_time: read.total_time,
        _pad0: 0,
        frame_count: read.frame_count,
        move_xy,
        look_xy,
        mouse_delta_xy,
    }
}

/// Returns raw byte view of [`FrameContextSlab`] for single-copy guest injection.
#[must_use]
pub fn frame_slab_bytes(slab: &FrameContextSlab) -> &[u8] {
    bytes_of(slab)
}
