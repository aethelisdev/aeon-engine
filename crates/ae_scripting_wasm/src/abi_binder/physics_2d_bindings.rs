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
            "ae_p2d_set_target_joint_slot",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             slot_token: u64,
             x: f32,
             y: f32| {
                caller.data_mut().host.queue_p2d_set_target_joint_slot(
                    entity_bits,
                    slot_token,
                    [x, y],
                );
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_set_collider_enabled",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, enabled: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_set_collider_enabled(entity_bits, enabled != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_set_collider_size",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, w: f32, h: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_set_collider_size(entity_bits, [w, h]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_set_collider_offset",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, x: f32, y: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_set_collider_offset(entity_bits, [x, y]);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_set_gravity_scale",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, scale: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_set_gravity_scale(entity_bits, scale);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_detach_joint",
            |mut caller: $caller_ty<'_, $state_ty>, owner_bits: u64, slot_token: u64| {
                caller
                    .data_mut()
                    .host
                    .queue_p2d_detach_joint(owner_bits, slot_token);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_p2d_set_joint_motor",
            |mut caller: $caller_ty<'_, $state_ty>,
             owner_bits: u64,
             slot_token: u64,
             enabled: i32,
             speed: f32,
             max_force_or_torque: f32| {
                caller.data_mut().host.queue_p2d_set_joint_motor(
                    owner_bits,
                    slot_token,
                    enabled != 0,
                    speed,
                    max_force_or_torque,
                );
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

#[doc(hidden)]
#[macro_export]
macro_rules! impl_wasm_physics_2d_hooks {
    (@arg deref $f:expr) => { *$f };
    (@arg borrow $f:expr) => { $f };
    ($mode:tt $(, $sub:ident)?) => {
        /// Clears per-frame 2D physics write-through shadows once tick flush & cache refresh complete.
        pub fn clear_frame_shadows(&mut self) {
            self$(.$sub)?.store.data_mut().host.clear_frame_shadows();
        }

        /// Returns `true` when this module exports a collision callback matching `phase`.
        #[must_use]
        pub const fn wants_collision_phase(&self, phase: ae_scripting::ContactPhase) -> bool {
            match phase {
                ae_scripting::ContactPhase::Enter => self.exports.on_collision_enter.is_some(),
                ae_scripting::ContactPhase::Stay => self.exports.on_collision_stay.is_some(),
                ae_scripting::ContactPhase::Exit => self.exports.on_collision_exit.is_some(),
            }
        }

        /// Returns `true` when this module exports a trigger callback matching `phase`.
        #[must_use]
        pub const fn wants_trigger_phase(&self, phase: ae_scripting::ContactPhase) -> bool {
            match phase {
                ae_scripting::ContactPhase::Enter => self.exports.on_trigger_enter.is_some(),
                ae_scripting::ContactPhase::Stay => self.exports.on_trigger_stay.is_some(),
                ae_scripting::ContactPhase::Exit => self.exports.on_trigger_exit.is_some(),
            }
        }

        /// Returns `true` when this module exports `ae_on_joint_broken_2d`.
        #[must_use]
        pub const fn wants_joint_broken_2d(&self) -> bool {
            self.exports.on_joint_broken_2d.is_some()
        }

        /// Invokes collision enter/stay/exit callback when exported by this WASM module.
        pub fn invoke_collision(
            &mut self,
            other_bits: u64,
            normal: [f32; 3],
            impulse: f32,
            phase: ae_scripting::ContactPhase,
            ctx: &mut ae_scripting::ScriptHostContext<'_>,
        ) -> Result<(), String> {
            let entity_bits = self$(.$sub)?.entity_bits;
            match phase {
                ae_scripting::ContactPhase::Enter => {
                    if let Some(f) = self.exports.on_collision_enter.as_ref() {
                        let f_arg = $crate::impl_wasm_physics_2d_hooks!(@arg $mode f);
                        self$(.$sub)?.run_resumable(
                            f_arg,
                            (entity_bits, other_bits, normal[0], normal[1], normal[2], impulse),
                            ctx,
                            $crate::abi_contract::EXPORT_ON_COLLISION_ENTER,
                        )?;
                    }
                }
                ae_scripting::ContactPhase::Stay => {
                    if let Some(f) = self.exports.on_collision_stay.as_ref() {
                        let f_arg = $crate::impl_wasm_physics_2d_hooks!(@arg $mode f);
                        self$(.$sub)?.run_resumable(
                            f_arg,
                            (entity_bits, other_bits, normal[0], normal[1], normal[2], impulse),
                            ctx,
                            $crate::abi_contract::EXPORT_ON_COLLISION_STAY,
                        )?;
                    }
                }
                ae_scripting::ContactPhase::Exit => {
                    if let Some(f) = self.exports.on_collision_exit.as_ref() {
                        let f_arg = $crate::impl_wasm_physics_2d_hooks!(@arg $mode f);
                        self$(.$sub)?.run_resumable(
                            f_arg,
                            (entity_bits, other_bits),
                            ctx,
                            $crate::abi_contract::EXPORT_ON_COLLISION_EXIT,
                        )?;
                    }
                }
            }
            Ok(())
        }

        /// Invokes trigger enter/stay/exit callback when exported by this WASM module.
        pub fn invoke_trigger(
            &mut self,
            other_bits: u64,
            phase: ae_scripting::ContactPhase,
            ctx: &mut ae_scripting::ScriptHostContext<'_>,
        ) -> Result<(), String> {
            let entity_bits = self$(.$sub)?.entity_bits;
            let (func_opt, export_name) = match phase {
                ae_scripting::ContactPhase::Enter => (
                    self.exports.on_trigger_enter.as_ref(),
                    $crate::abi_contract::EXPORT_ON_TRIGGER_ENTER,
                ),
                ae_scripting::ContactPhase::Stay => (
                    self.exports.on_trigger_stay.as_ref(),
                    $crate::abi_contract::EXPORT_ON_TRIGGER_STAY,
                ),
                ae_scripting::ContactPhase::Exit => (
                    self.exports.on_trigger_exit.as_ref(),
                    $crate::abi_contract::EXPORT_ON_TRIGGER_EXIT,
                ),
            };
            if let Some(f) = func_opt {
                let f_arg = $crate::impl_wasm_physics_2d_hooks!(@arg $mode f);
                self$(.$sub)?.run_resumable(f_arg, (entity_bits, other_bits), ctx, export_name)?;
            }
            Ok(())
        }
    };
}
