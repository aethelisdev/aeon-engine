// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous `"aeon"` C-ABI 2D physics write bindings shared across `Wasmi` and `Wasmtime`.

#[doc(hidden)]
#[macro_export]
macro_rules! bind_aeon_sync_physics_2d {
    ($l:expr, $caller_ty:ident, $state_ty:ty) => {{
        let l = $l;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_set_velocity",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             vx: f32,
             vy: f32,
             angular: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_set_velocity(entity_bits, [vx, vy], angular);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_move_position",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, x: f32, y: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_move_position(entity_bits, [x, y]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_move_rotation",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, angle_rad: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_move_rotation(entity_bits, angle_rad);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_move_pose",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             x: f32,
             y: f32,
             angle_rad: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_move_pose(entity_bits, [x, y], angle_rad);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_add_force",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, fx: f32, fy: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_add_force(entity_bits, [fx, fy]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_add_force_at_point",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             fx: f32,
             fy: f32,
             px: f32,
             py: f32| {
                caller.data_mut().host.queue_p2d_add_force_at_point(
                    entity_bits,
                    [fx, fy],
                    [px, py],
                );
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_apply_impulse",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, ix: f32, iy: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_apply_impulse(entity_bits, [ix, iy]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_apply_impulse_at_point",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             ix: f32,
             iy: f32,
             px: f32,
             py: f32| {
                caller.data_mut().host.queue_p2d_apply_impulse_at_point(
                    entity_bits,
                    [ix, iy],
                    [px, py],
                );
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_add_torque",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, torque: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_add_torque(entity_bits, torque);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_apply_angular_impulse",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, impulse: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_apply_angular_impulse(entity_bits, impulse);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_set_target_joint",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, x: f32, y: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_set_target_joint(entity_bits, [x, y]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_ignore_collision",
            |mut caller: $caller_ty<'_, $state_ty>, entity_a: u64, entity_b: u64, ignore: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_ignore_collision(entity_a, entity_b, ignore != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_set_drop_through",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, duration_secs: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_set_drop_through(entity_bits, duration_secs);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_break_joint",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64| {
                caller.data_mut().host.queue_p2d_break_joint(entity_bits);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_sleep",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64| {
                caller.data_mut().host.queue_p2d_sleep(entity_bits);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_wake_up",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64| {
                caller.data_mut().host.queue_p2d_wake_up(entity_bits);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_set_simulated",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, simulated: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_set_simulated(entity_bits, simulated != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_move_character",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, dx: f32, dy: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_move_character(entity_bits, [dx, dy]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_step_manual",
            |mut caller: $caller_ty<'_, $state_ty>, dt: f32| {
                caller.data_mut().host.queue_p2d_step_manual(dt);
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }};
}
