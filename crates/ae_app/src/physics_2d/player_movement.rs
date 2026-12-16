// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Built-in 2D Play-mode WASD locomotion for [`CharacterController2D`] and fallback [`PlayerTag`] entities.

use ae_2d::physics::Physics2DWorld;
use ae_ecs::{Entity, World};
use ae_input::InputManager;
use ae_physics::glam::Vec2;
use ae_plugin_api::{
    CharacterController2D, GameplayConfig, PlayerTag, Position, RigidBody2D, RigidBodyType2D,
    ScriptStack, TransformDirty,
};
use ae_transform::update_hierarchy_transforms;

#[inline]
fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

#[inline]
fn resolve_planar_step_delta(input: &InputManager, config: &GameplayConfig, dt: f32) -> Vec2 {
    let right = finite_or_zero(input.get_axis(&config.right_axis));
    let forward = finite_or_zero(input.get_axis(&config.forward_axis));
    let raw_dir = Vec2::new(right, forward);
    let dir = if raw_dir.length_squared() > 1.0 {
        raw_dir.normalize()
    } else {
        raw_dir
    };
    let speed = if input.is_action_pressed(&config.sprint_action) {
        finite_or_zero(config.planar_sprint_speed).max(0.0)
    } else {
        finite_or_zero(config.planar_walk_speed).max(0.0)
    };
    dir * (speed * dt)
}

#[inline]
fn has_active_script(stack: Option<&ScriptStack>) -> bool {
    stack.is_some_and(|s| !s.entries.is_empty())
}

/// Steps built-in 2D Play-mode movement from `input` and `GameplayConfig`.
///
/// Entities carrying [`CharacterController2D`] without an active [`ScriptStack`] are swept through
/// [`Physics2DWorld::move_character_2d`]. Fallback [`PlayerTag`] entities lacking both
/// [`CharacterController2D`] and [`RigidBody2D`] translate directly in planar `XY`.
///
/// Reuses `scratch` across ticks for zero steady-state heap allocations.
pub fn step_2d_player_movement(
    input: &InputManager,
    world: &mut World,
    physics_world: &mut Physics2DWorld,
    dt: f32,
    config: Option<&GameplayConfig>,
    scratch: &mut Vec<Entity>,
) {
    let default_cfg = GameplayConfig::default();
    let cfg = config.unwrap_or(&default_cfg);
    if !cfg.enable_builtin_movement || !dt.is_finite() || dt <= 0.0 {
        return;
    }

    let desired = resolve_planar_step_delta(input, cfg, dt);

    scratch.clear();
    for (ent, _, stack_opt) in world
        .query::<(Entity, &CharacterController2D, Option<&ScriptStack>)>()
        .iter()
    {
        if !has_active_script(stack_opt) {
            scratch.push(ent);
        }
    }

    for &ent in scratch.iter() {
        let is_dynamic_body = world
            .inspect::<RigidBody2D, _>(ent, |rb| rb.body_type == RigidBodyType2D::Dynamic)
            .unwrap_or(false);
        if is_dynamic_body
            && desired.y.abs() > 1e-5
            && let Some(rb_h) = physics_world.ecs_sync.body_handle(ent.to_bits().get())
            && let Some(rb) = physics_world.rigid_body_set.get_mut(rb_h)
        {
            let v = rb.linvel();
            rb.set_linvel(Vec2::new(v.x, 0.0), true);
        }
        physics_world.move_character_2d(world, ent, Vec2::new(desired.x, desired.y), dt);
    }

    if desired.length_squared() <= 1e-10 {
        return;
    }

    scratch.clear();
    for (ent, _, kcc_opt, rb_opt, stack_opt) in world
        .query::<(
            Entity,
            &PlayerTag,
            Option<&CharacterController2D>,
            Option<&RigidBody2D>,
            Option<&ScriptStack>,
        )>()
        .iter()
    {
        if kcc_opt.is_none() && rb_opt.is_none() && !has_active_script(stack_opt) {
            scratch.push(ent);
        }
    }

    let mut translated_any = false;
    for &ent in scratch.iter() {
        if let Ok(pos) = world.get_mut::<Position>(ent) {
            pos.x += desired.x;
            pos.y += desired.y;
            pos.z = 0.0;
            let _ = world.insert_one(ent, TransformDirty);
            translated_any = true;
        }
    }
    if translated_any {
        update_hierarchy_transforms(world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_input::{ElementState, KeyCode};
    use ae_plugin_api::{
        Collider2D, ColliderShape2D, Physics2DSettings, Rotation, Scale, ScriptAttachment,
        ScriptLanguageKind,
    };

    #[test]
    fn kcc_2d_moves_on_wasd_and_stops_at_static_wall() {
        let mut world = World::new();
        let mut phys = Physics2DWorld::default();
        let settings = Physics2DSettings::default();
        let mut input = InputManager::new();
        let mut scratch = Vec::new();

        world.spawn((
            Position::new(2.0, 0.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            Collider2D {
                shape: ColliderShape2D::Cuboid {
                    half_extents: [0.5, 2.0],
                    edge_radius: 0.0,
                },
                ..Default::default()
            },
        ));
        let player = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            CharacterController2D::default(),
        ));

        update_hierarchy_transforms(&mut world);
        phys.sync_ecs(&mut world, &settings);

        // Hold D (+X) for several frames until blocked by wall at x = 1.5 - radius (0.3) - skin (0.02).
        input.process_key_event(KeyCode::KeyD, ElementState::Pressed);
        let dt = 1.0 / 60.0;
        for _ in 0..45 {
            step_2d_player_movement(&input, &mut world, &mut phys, dt, None, &mut scratch);
        }
        let pos_after_right = world.get_copied::<Position>(player).expect("player pos");
        assert!(
            pos_after_right.x > 0.5 && pos_after_right.x < 1.25,
            "KCC must slide +X and stop before wall center x=2.0, got {}",
            pos_after_right.x
        );

        // Hold W (+Y) moves vertically along wall cleanly.
        input.process_key_event(KeyCode::KeyD, ElementState::Released);
        input.process_key_event(KeyCode::KeyW, ElementState::Pressed);
        for _ in 0..10 {
            step_2d_player_movement(&input, &mut world, &mut phys, dt, None, &mut scratch);
        }
        let pos_after_up = world.get_copied::<Position>(player).expect("player pos");
        assert!(
            pos_after_up.y > 0.5,
            "KCC must climb +Y on W key, got {}",
            pos_after_up.y
        );
    }

    #[test]
    fn builtin_2d_movement_respects_scripts_disable_flag_and_bad_dt() {
        let mut world = World::new();
        let mut phys = Physics2DWorld::default();
        let mut input = InputManager::new();
        let mut scratch = Vec::new();
        input.process_key_event(KeyCode::KeyD, ElementState::Pressed);

        let scripted = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            CharacterController2D::default(),
            ScriptStack {
                entries: vec![ScriptAttachment::new(
                    1,
                    "Scripts/test.rhai",
                    ScriptLanguageKind::Rhai,
                )],
            },
        ));
        let fallback_player = world.spawn((Position::new(0.0, 0.0, 0.0), PlayerTag));

        // Negative/NaN dt must be safely ignored.
        step_2d_player_movement(&input, &mut world, &mut phys, f32::NAN, None, &mut scratch);
        step_2d_player_movement(&input, &mut world, &mut phys, -0.016, None, &mut scratch);
        assert_eq!(world.get_copied::<Position>(scripted).unwrap().x, 0.0);
        assert_eq!(
            world.get_copied::<Position>(fallback_player).unwrap().x,
            0.0
        );

        // Disabled built-in movement leaves both untouched.
        let disabled_cfg = GameplayConfig {
            enable_builtin_movement: false,
            ..Default::default()
        };
        step_2d_player_movement(
            &input,
            &mut world,
            &mut phys,
            1.0 / 60.0,
            Some(&disabled_cfg),
            &mut scratch,
        );
        assert_eq!(
            world.get_copied::<Position>(fallback_player).unwrap().x,
            0.0
        );

        // Active built-in movement moves PlayerTag fallback without overriding scripted KCC.
        step_2d_player_movement(
            &input,
            &mut world,
            &mut phys,
            0.1,
            Some(&GameplayConfig {
                planar_walk_speed: f32::NAN,
                ..Default::default()
            }),
            &mut scratch,
        );
        assert_eq!(
            world.get_copied::<Position>(fallback_player).unwrap().x,
            0.0,
            "NaN speed must clamp safely to 0"
        );

        step_2d_player_movement(&input, &mut world, &mut phys, 0.1, None, &mut scratch);
        assert_eq!(
            world.get_copied::<Position>(scripted).unwrap().x,
            0.0,
            "Scripted entity must not be overridden by built-in WASD"
        );
        assert!(
            (world.get_copied::<Position>(fallback_player).unwrap().x - 0.5).abs() < 1e-4,
            "PlayerTag fallback must advance 5.0 * 0.1 = 0.5"
        );
    }
}
