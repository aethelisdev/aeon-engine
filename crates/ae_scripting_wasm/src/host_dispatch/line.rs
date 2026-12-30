// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side `LineRenderer` FIFO command buffering with contiguous `ptr/len` guest memory
//! slice copies shared identically across `Wasmi` and `Wasmtime`.

use super::buffers::HostStateBuffer;
use crate::abi_contract::read_guest_pod_into;
use ae_ecs::Entity;
use ae_scripting::{
    LineScriptCommand, MAX_LINE_POINTS_PER_CALL, MAX_RECYCLED_LINE_POINT_BUFFERS,
    sanitize_line_emissive, sanitize_line_point, sanitize_line_tolerance, sanitize_line_uv_scroll,
    sanitize_line_width, validate_line_points_2d, validate_line_points_3d,
};

impl HostStateBuffer {
    fn take_line_points_2d(&mut self) -> Vec<[f32; 2]> {
        if self.sharded {
            self.line_points_2d_pool.pop().unwrap_or_default()
        } else {
            self.ext_commands.take_buffer::<Vec<[f32; 2]>>()
        }
    }

    fn take_line_points_3d(&mut self) -> Vec<[f32; 3]> {
        if self.sharded {
            self.line_points_3d_pool.pop().unwrap_or_default()
        } else {
            self.ext_commands.take_buffer::<Vec<[f32; 3]>>()
        }
    }

    /// Returns a consumed `SetPoints2D` backing `Vec` to the host extension pool (Direct mode) or
    /// worker-local pool (Sharded mode) so steady-state ticks reuse existing heap allocations.
    ///
    /// Zero-capacity buffers are dropped immediately to avoid wasting pool slots.
    pub fn recycle_line_points_2d(&mut self, mut points: Vec<[f32; 2]>) {
        if points.capacity() == 0 {
            return;
        }
        points.clear();
        if self.sharded {
            if self.line_points_2d_pool.len() < MAX_RECYCLED_LINE_POINT_BUFFERS {
                self.line_points_2d_pool.push(points);
            }
        } else {
            self.ext_commands
                .recycle_buffer(points, MAX_RECYCLED_LINE_POINT_BUFFERS);
        }
    }

    /// Returns a consumed 3D point `Vec` to the host extension pool (Direct mode) or worker-local
    /// pool (Sharded mode) for zero-allocation steady-state reuse.
    ///
    /// Zero-capacity buffers are dropped immediately to avoid wasting pool slots.
    pub fn recycle_line_points_3d(&mut self, mut points: Vec<[f32; 3]>) {
        if points.capacity() == 0 {
            return;
        }
        points.clear();
        if self.sharded {
            if self.line_points_3d_pool.len() < MAX_RECYCLED_LINE_POINT_BUFFERS {
                self.line_points_3d_pool.push(points);
            }
        } else {
            self.ext_commands
                .recycle_buffer(points, MAX_RECYCLED_LINE_POINT_BUFFERS);
        }
    }

    /// Queues `LineScriptCommand::SetEnabled` for a valid entity.
    pub fn queue_line_set_enabled(&mut self, entity_bits: u64, enabled: bool) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_ext_cmd_direct(LineScriptCommand::SetEnabled {
                entity_bits,
                enabled,
            });
        }
    }

    /// Reads a contiguous `[f32; 3]` slice from guest linear memory into a pooled `Vec` and queues
    /// `LineScriptCommand::SetPoints` (`1` = queued, `0` = rejected/invalid).
    ///
    /// Empty slices (`len == 0`) are accepted and clear the ribbon's control points; single-point
    /// slices are accepted so scripts can append sequentially without error.
    pub fn queue_line_set_points(
        &mut self,
        mem: &[u8],
        entity_bits: u64,
        ptr: i32,
        len: i32,
    ) -> i32 {
        if Entity::from_bits(entity_bits).is_none() {
            return 0;
        }
        let mut points = self.take_line_points_3d();
        if read_guest_pod_into::<[f32; 3]>(mem, ptr, len, MAX_LINE_POINTS_PER_CALL, &mut points)
            .is_err()
            || !validate_line_points_3d(&points, MAX_LINE_POINTS_PER_CALL)
        {
            self.recycle_line_points_3d(points);
            return 0;
        }
        self.push_ext_cmd_direct(LineScriptCommand::SetPoints {
            entity_bits,
            points,
        });
        1
    }

    /// Reads a contiguous `[f32; 2]` slice from guest linear memory into a pooled `Vec` (avoiding
    /// dummy `z = 0` guest packing) and queues `LineScriptCommand::SetPoints2D` (`1` / `0`).
    pub fn queue_line_set_points_2d(
        &mut self,
        mem: &[u8],
        entity_bits: u64,
        ptr: i32,
        len: i32,
        z: f32,
    ) -> i32 {
        if Entity::from_bits(entity_bits).is_none() {
            return 0;
        }
        let mut points = self.take_line_points_2d();
        if read_guest_pod_into::<[f32; 2]>(mem, ptr, len, MAX_LINE_POINTS_PER_CALL, &mut points)
            .is_err()
            || !validate_line_points_2d(&points, z, MAX_LINE_POINTS_PER_CALL)
        {
            self.recycle_line_points_2d(points);
            return 0;
        }
        self.push_ext_cmd_direct(LineScriptCommand::SetPoints2D {
            entity_bits,
            points,
            z,
        });
        1
    }

    /// Queues `LineScriptCommand::SetPoint` for one valid index and finite coordinate.
    pub fn queue_line_set_point(&mut self, entity_bits: u64, index: i32, point: [f32; 3]) {
        if index < 0 || Entity::from_bits(entity_bits).is_none() {
            return;
        }
        if let Some(clean) = sanitize_line_point(point) {
            self.push_ext_cmd_direct(LineScriptCommand::SetPoint {
                entity_bits,
                index: index as usize,
                point: clean,
            });
        }
    }

    /// Queues `LineScriptCommand::SetWidthMultiplier` when finite and non-negative.
    pub fn queue_line_set_width_multiplier(&mut self, entity_bits: u64, width: f32) {
        if Entity::from_bits(entity_bits).is_some()
            && let Some(clean) = sanitize_line_width(width)
        {
            self.push_ext_cmd_direct(LineScriptCommand::SetWidthMultiplier {
                entity_bits,
                width: clean,
            });
        }
    }

    /// Queues `LineScriptCommand::SetUvScroll` when finite.
    pub fn queue_line_set_uv_scroll(&mut self, entity_bits: u64, scroll: [f32; 2]) {
        if Entity::from_bits(entity_bits).is_some()
            && let Some(clean) = sanitize_line_uv_scroll(scroll)
        {
            self.push_ext_cmd_direct(LineScriptCommand::SetUvScroll {
                entity_bits,
                scroll: clean,
            });
        }
    }

    /// Queues `LineScriptCommand::SetEmissiveIntensity` when finite and non-negative.
    pub fn queue_line_set_emissive_intensity(&mut self, entity_bits: u64, intensity: f32) {
        if Entity::from_bits(entity_bits).is_some()
            && let Some(clean) = sanitize_line_emissive(intensity)
        {
            self.push_ext_cmd_direct(LineScriptCommand::SetEmissiveIntensity {
                entity_bits,
                intensity: clean,
            });
        }
    }

    /// Queues `LineScriptCommand::SetClosedLoop`.
    pub fn queue_line_set_closed_loop(&mut self, entity_bits: u64, closed: bool) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_ext_cmd_direct(LineScriptCommand::SetClosedLoop {
                entity_bits,
                closed,
            });
        }
    }

    /// Queues `LineScriptCommand::SetSorting`.
    pub fn queue_line_set_sorting(&mut self, entity_bits: u64, layer: i32, order: i32) {
        if Entity::from_bits(entity_bits).is_some() {
            self.push_ext_cmd_direct(LineScriptCommand::SetSorting {
                entity_bits,
                sorting_layer: Some(layer),
                order_in_layer: Some(order),
            });
        }
    }

    /// Queues fire-and-forget `LineScriptCommand::BakeToModel` executed at frame end.
    pub fn queue_line_bake_to_model(&mut self, entity_bits: u64, target_entity_bits: u64) {
        if Entity::from_bits(entity_bits).is_some()
            && Entity::from_bits(target_entity_bits).is_some()
        {
            self.push_ext_cmd_direct(LineScriptCommand::BakeToModel {
                entity_bits,
                target_entity_bits,
            });
        }
    }

    /// Queues fire-and-forget `LineScriptCommand::BakeToCollider2D` executed at frame end.
    pub fn queue_line_bake_to_collider_2d(&mut self, entity_bits: u64, tolerance: f32) {
        if Entity::from_bits(entity_bits).is_some()
            && let Some(clean) = sanitize_line_tolerance(tolerance)
        {
            self.push_ext_cmd_direct(LineScriptCommand::BakeToCollider2D {
                entity_bits,
                tolerance: clean,
            });
        }
    }
}
