// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic FIFO command buffer flushing script mutations cleanly onto ECS, Rapier3D,
//! event bus, and runtime platform executors.

use crate::host_bridge::{AnimatorScriptAction, AnimatorScriptCommand, ScriptCommand};
use crate::symbols::SymbolInterner;
use ae_core::events::{CustomGameplayEvent, DynamicEventBus};
use ae_ecs::{Entity, World};
use ae_light::Light;
use ae_physics::PhysicsWorld;
use ae_plugin_api::{
    CameraRig, Hidden, Name, PbrMaterial, Position, Rotation, Scale, TransformDirty, UiProgressBar,
    UiText, Velocity, VisualDirty,
};
use ae_transform::{
    despawn_entity_recursive, parent_entity_keep_world_transform,
    unparent_entity_keep_world_transform,
};
use ae_world::GuidGenerator;
use glam::Vec3;

/// Optional platform asset/audio/window adapter supplied by `ae_app` at flush time so
/// `ae_scripting` remains completely free of `wgpu`, `rodio`, and window dependencies.
pub trait ScriptPlatformExecutor {
    /// Instantiates prefab `path` onto pre-reserved `reserved_root` entity at world `position`.
    fn spawn_prefab(
        &mut self,
        world: &mut World,
        reserved_root: Entity,
        path: &str,
        position: [f32; 3],
    ) -> Result<(), String>;

    /// Triggers spatial/ambient playback of audio asset `clip_path`.
    fn play_audio(&mut self, clip_path: &str, volume: f32, pitch: f32);

    /// Updates cursor lock state when supported by the runtime window shell.
    fn set_cursor_locked(&mut self, _locked: bool) {}
}

/// Summary descriptor identifying a materialized entity from a deferred spawn command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformSpawnOutcome {
    /// Reserved root entity materialized during command flush.
    pub entity: Entity,
}

/// Summary flags returned by [`flush_script_commands`] so callers can synchronize dirty
/// hierarchy transforms and Rapier collider state lazily without extra passes.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ScriptFlushReport {
    /// `true` when any entity was spawned, despawned, or had components changed.
    pub world_mutated: bool,
    /// `true` when transforms or parenting changed (requires hierarchy + physics sync).
    pub transforms_mutated: bool,
    /// Errors reported while spawning prefabs or platform assets.
    pub platform_errors: Vec<String>,
}

/// Mutable subsystem bundle supplied to [`flush_script_commands`].
pub struct ScriptFlushContext<'a, 'p> {
    /// Active ECS world storage.
    pub world: &'a mut World,
    /// Optional Rapier3D physics world.
    pub physics: Option<&'a mut PhysicsWorld>,
    /// Shared core dynamic event bus.
    pub event_bus: &'a mut DynamicEventBus,
    /// Host symbol table resolving interned asset/event names.
    pub symbols: &'a SymbolInterner,
    /// Optional platform host executing prefab instantiation, audio playback, and cursor lock.
    pub platform: Option<&'a mut (dyn ScriptPlatformExecutor + 'p)>,
    /// Optional host queue receiving resolved animator parameter, montage, and warp mutations.
    pub animator_commands: Option<&'a mut Vec<AnimatorScriptCommand>>,
    /// Delta time passed to KCC sweeps triggered via `ScriptCommand::MoveCharacter`.
    pub delta_time: f32,
}

/// Applies all queued [`ScriptCommand`] items in strict FIFO order so commands operating on
/// reserved entities created earlier in the same frame succeed immediately.
pub fn flush_script_commands(
    commands: &mut Vec<ScriptCommand>,
    ctx: &mut ScriptFlushContext<'_, '_>,
) -> ScriptFlushReport {
    let mut report = ScriptFlushReport::default();
    let mut guid_gen = GuidGenerator::new();
    for cmd in commands.drain(..) {
        apply_command(cmd, ctx, &mut guid_gen, &mut report);
    }
    report
}

fn upsert_transform_component<T: ae_ecs::Component>(
    world: &mut World,
    entity: Entity,
    value: T,
    report: &mut ScriptFlushReport,
) {
    let _ = world.insert_one(entity, value);
    let _ = world.insert_one(entity, TransformDirty);
    report.world_mutated = true;
    report.transforms_mutated = true;
}

fn apply_command(
    cmd: ScriptCommand,
    ctx: &mut ScriptFlushContext<'_, '_>,
    guid_gen: &mut GuidGenerator,
    report: &mut ScriptFlushReport,
) {
    match cmd {
        ScriptCommand::SpawnEmpty { entity } => {
            let fresh_guid = guid_gen.next_entity_guid();
            let _ = ctx.world.insert(
                entity,
                (
                    Name("ScriptEntity".to_string()),
                    fresh_guid,
                    Position::zero(),
                    Rotation::identity(),
                    Scale::one(),
                    TransformDirty,
                ),
            );
            report.world_mutated = true;
            report.transforms_mutated = true;
        }
        ScriptCommand::SpawnPrefab {
            entity,
            path_sym,
            position,
            rotation,
        } => apply_spawn_prefab(entity, path_sym, position, rotation, ctx, report),
        ScriptCommand::Despawn { entity } => {
            if despawn_entity_recursive(ctx.world, entity) > 0 {
                report.world_mutated = true;
                report.transforms_mutated = true;
            }
        }
        ScriptCommand::SetPosition { entity, pos } if ctx.world.contains(entity) => {
            upsert_transform_component(
                ctx.world,
                entity,
                Position::new(pos[0], pos[1], pos[2]),
                report,
            );
        }
        ScriptCommand::Translate { entity, delta } if ctx.world.contains(entity) => {
            let cur = ctx.world.get_copied::<Position>(entity).unwrap_or_default();
            upsert_transform_component(
                ctx.world,
                entity,
                Position::new(cur.x + delta[0], cur.y + delta[1], cur.z + delta[2]),
                report,
            );
        }
        ScriptCommand::SetPosition { .. } | ScriptCommand::Translate { .. } => {}
        other => apply_spatial_and_subsystem_command(other, ctx, report),
    }
}

fn apply_spawn_prefab(
    entity: Entity,
    path_sym: crate::symbols::SymbolId,
    position: [f32; 3],
    rotation: Option<[f32; 4]>,
    ctx: &mut ScriptFlushContext<'_, '_>,
    report: &mut ScriptFlushReport,
) {
    let Some(path) = ctx.symbols.resolve(path_sym) else {
        report
            .platform_errors
            .push("Attempted SpawnPrefab with invalid path symbol".to_string());
        return;
    };
    let Some(platform) = ctx.platform.as_deref_mut() else {
        report.platform_errors.push(format!(
            "SpawnPrefab('{path}') ignored: no ScriptPlatformExecutor attached"
        ));
        return;
    };
    match platform.spawn_prefab(ctx.world, entity, path, position) {
        Ok(()) => {
            if let Some(rot) = rotation {
                upsert_transform_component(
                    ctx.world,
                    entity,
                    Rotation {
                        x: rot[0],
                        y: rot[1],
                        z: rot[2],
                        w: rot[3],
                    },
                    report,
                );
            }
            report.world_mutated = true;
            report.transforms_mutated = true;
        }
        Err(err) => report.platform_errors.push(err),
    }
}

fn apply_spatial_and_subsystem_command(
    cmd: ScriptCommand,
    ctx: &mut ScriptFlushContext<'_, '_>,
    report: &mut ScriptFlushReport,
) {
    match cmd {
        ScriptCommand::SetRotationQuat { entity, quat } if ctx.world.contains(entity) => {
            upsert_transform_component(
                ctx.world,
                entity,
                Rotation {
                    x: quat[0],
                    y: quat[1],
                    z: quat[2],
                    w: quat[3],
                },
                report,
            );
        }
        ScriptCommand::SetScale { entity, scale } if ctx.world.contains(entity) => {
            upsert_transform_component(
                ctx.world,
                entity,
                Scale::new(scale[0], scale[1], scale[2]),
                report,
            );
        }
        ScriptCommand::SetParent { child, parent } => {
            if parent_entity_keep_world_transform(ctx.world, child, parent) {
                report.world_mutated = true;
                report.transforms_mutated = true;
            }
        }
        ScriptCommand::Unparent { child } => {
            if unparent_entity_keep_world_transform(ctx.world, child) {
                report.world_mutated = true;
                report.transforms_mutated = true;
            }
        }
        ScriptCommand::SetVelocity { entity, vel } if ctx.world.contains(entity) => {
            let _ = ctx.world.insert_one(
                entity,
                Velocity {
                    x: vel[0],
                    y: vel[1],
                    z: vel[2],
                },
            );
            if let Some(physics) = ctx.physics.as_deref_mut() {
                physics.set_linear_velocity(entity, Vec3::from_array(vel));
            }
            report.world_mutated = true;
        }
        ScriptCommand::AddForce { entity, force } => {
            if let Some(physics) = ctx.physics.as_deref_mut() {
                physics.add_force(entity, Vec3::from_array(force));
            }
        }
        ScriptCommand::ApplyImpulse { entity, impulse } => {
            if let Some(physics) = ctx.physics.as_deref_mut() {
                physics.apply_impulse(entity, Vec3::from_array(impulse));
            }
        }
        ScriptCommand::SetAngularVelocity { entity, ang_vel } => {
            if let Some(physics) = ctx.physics.as_deref_mut() {
                physics.set_angular_velocity(entity, Vec3::from_array(ang_vel));
            }
        }
        ScriptCommand::MoveCharacter {
            entity,
            desired_translation,
        } => {
            if let Some(physics) = ctx.physics.as_deref_mut() {
                let _ = physics.move_character(
                    ctx.world,
                    entity,
                    Vec3::from_array(desired_translation),
                    ctx.delta_time,
                );
                report.transforms_mutated = true;
            }
        }
        other => apply_component_and_platform_command(other, ctx, report),
    }
}

fn apply_component_and_platform_command(
    cmd: ScriptCommand,
    ctx: &mut ScriptFlushContext<'_, '_>,
    report: &mut ScriptFlushReport,
) {
    match cmd {
        ScriptCommand::SetVisible { entity, visible } if ctx.world.contains(entity) => {
            if visible {
                let _ = ctx.world.remove_one::<Hidden>(entity);
            } else {
                let _ = ctx.world.insert_one(entity, Hidden);
            }
            report.world_mutated = true;
        }
        ScriptCommand::SetLightParams {
            entity,
            color,
            intensity,
        } if ctx.world.contains(entity) => {
            let _ = ctx.world.mutate::<Light, _>(entity, |light| {
                light.color = color;
                light.intensity = intensity;
            });
            report.world_mutated = true;
        }
        ScriptCommand::SetPbrScalarParams {
            entity,
            base_color,
            metallic,
            roughness,
            emissive_color,
            emissive_intensity,
        } if ctx.world.contains(entity) => {
            let _ = ctx.world.mutate::<PbrMaterial, _>(entity, |mat| {
                mat.base_color = base_color;
                mat.metallic = metallic;
                mat.roughness = roughness;
                mat.emissive_color = emissive_color;
                mat.emissive_intensity = emissive_intensity;
            });
            let _ = ctx.world.insert_one(entity, VisualDirty);
            report.world_mutated = true;
        }
        ScriptCommand::SetCameraFov { entity, fov_y } if ctx.world.contains(entity) => {
            let _ = ctx
                .world
                .mutate::<CameraRig, _>(entity, |rig| rig.fov_y = fov_y);
            report.world_mutated = true;
        }
        ScriptCommand::SetUiText { entity, text } if ctx.world.contains(entity) => {
            let _ = ctx.world.mutate::<UiText, _>(entity, |ui| ui.text = text);
            report.world_mutated = true;
        }
        ScriptCommand::SetUiProgress { entity, value } if ctx.world.contains(entity) => {
            let _ = ctx
                .world
                .mutate::<UiProgressBar, _>(entity, |bar| bar.value = value);
            report.world_mutated = true;
        }
        ScriptCommand::PlayAudio {
            clip_sym,
            volume,
            pitch,
        } => {
            if let (Some(path), Some(platform)) =
                (ctx.symbols.resolve(clip_sym), ctx.platform.as_deref_mut())
            {
                platform.play_audio(path, volume, pitch);
            }
        }
        ScriptCommand::EmitNamedEvent {
            event_sym,
            payload_f32,
        } => {
            if let Some(event_name) = ctx.symbols.resolve(event_sym) {
                ctx.event_bus.send(CustomGameplayEvent {
                    name: event_name.to_string(),
                    value: payload_f32,
                });
            }
        }
        ScriptCommand::SetCursorLocked(locked) => {
            if let Some(platform) = ctx.platform.as_deref_mut() {
                platform.set_cursor_locked(locked);
            }
        }
        other => flush_animator_command(other, ctx),
    }
}

fn flush_animator_command(cmd: ScriptCommand, ctx: &mut ScriptFlushContext<'_, '_>) {
    let Some(out) = ctx.animator_commands.as_deref_mut() else {
        return;
    };
    let resolve_opt = |sym: crate::symbols::SymbolId| -> Option<String> {
        (!sym.is_invalid())
            .then(|| ctx.symbols.resolve(sym).map(str::to_owned))
            .flatten()
    };
    match cmd {
        ScriptCommand::AnimSetBool {
            entity,
            param_sym,
            value,
        } => {
            if let Some(param) = resolve_opt(param_sym) {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::SetBool { param, value },
                });
            }
        }
        ScriptCommand::AnimSetInt {
            entity,
            param_sym,
            value,
        } => {
            if let Some(param) = resolve_opt(param_sym) {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::SetInt { param, value },
                });
            }
        }
        ScriptCommand::AnimSetFloat {
            entity,
            param_sym,
            value,
        } => {
            if let Some(param) = resolve_opt(param_sym) {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::SetFloat { param, value },
                });
            }
        }
        ScriptCommand::AnimSetTrigger { entity, param_sym } => {
            if let Some(param) = resolve_opt(param_sym) {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::SetTrigger { param },
                });
            }
        }
        ScriptCommand::AnimResetTrigger { entity, param_sym } => {
            if let Some(param) = resolve_opt(param_sym) {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::ResetTrigger { param },
                });
            }
        }
        ScriptCommand::MontagePlay {
            entity,
            montage_sym,
            section_sym,
            play_rate,
        } => {
            if let Some(montage) = resolve_opt(montage_sym) {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::MontagePlay {
                        montage,
                        section: resolve_opt(section_sym),
                        play_rate,
                    },
                });
            }
        }
        ScriptCommand::MontageJumpToSection {
            entity,
            montage_sym,
            section_sym,
        } => {
            if let (Some(montage), Some(section)) =
                (resolve_opt(montage_sym), resolve_opt(section_sym))
            {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::MontageJumpToSection { montage, section },
                });
            }
        }
        ScriptCommand::MontageSetNextSection {
            entity,
            montage_sym,
            from_sym,
            next_sym,
        } => {
            if let (Some(montage), Some(from_section)) =
                (resolve_opt(montage_sym), resolve_opt(from_sym))
            {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::MontageSetNextSection {
                        montage,
                        from_section,
                        next_section: resolve_opt(next_sym),
                    },
                });
            }
        }
        ScriptCommand::MontageStop {
            entity,
            montage_sym,
            blend_out,
        } => {
            if let Some(montage) = resolve_opt(montage_sym) {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::MontageStop { montage, blend_out },
                });
            }
        }
        ScriptCommand::AnimSetWarpTarget {
            entity,
            target_sym,
            position,
            rotation,
        } => {
            if let Some(target) = resolve_opt(target_sym) {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::SetWarpTarget {
                        target,
                        position,
                        rotation,
                    },
                });
            }
        }
        ScriptCommand::AnimClearWarpTarget { entity, target_sym } => {
            if let Some(target) = resolve_opt(target_sym) {
                out.push(AnimatorScriptCommand {
                    entity,
                    action: AnimatorScriptAction::ClearWarpTarget { target },
                });
            }
        }
        _ => {}
    }
}