// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Character combat actions, weapon raycast shooting, kinetic impulses, and projectile spawning.

use ae_core::events::{DynamicEventBus, RaycastHitEvent};
use ae_ecs::{Entity, World};
use ae_input::InputManager;
use ae_physics::world::PhysicsWorld;
use ae_plugin_api::{
    CharacterAction, Collider, ColliderShape, Color, EphemeralProjectile, Name, Position,
    RigidBody, RigidBodyType, Rotation, Scale, TransformDirty, Velocity,
};

struct QueuedShooter {
    entity: Entity,
    pos: Position,
    rot: Rotation,
    action: CharacterAction,
}

struct QueuedProjectile {
    pos: ae_physics::glam::Vec3,
    vel: ae_physics::glam::Vec3,
    radius: f32,
    color: [f32; 4],
    gravity_scale: f32,
    lifetime: f32,
}

/// Updates weapon/action firing for [`CharacterAction`] components driven by `fire_action`
/// and each component's configurable parameters (origin offset, aim source, range, damage,
/// impulse, and optional projectile spawning).
pub fn update_character_actions(
    world: &mut World,
    mut physics_world: Option<&mut PhysicsWorld>,
    input: &InputManager,
    event_bus: &mut DynamicEventBus,
    camera_forward: cgmath::Vector3<f32>,
    config: &ae_plugin_api::GameplayConfig,
    dt: f32,
) {
    for (_ent, action) in world.query_mut::<(Entity, &mut CharacterAction)>() {
        action.timer = (action.timer - dt).max(0.0);
    }

    if !config.enable_builtin_actions
        || config.fire_action.is_empty()
        || !input.is_action_just_pressed(&config.fire_action)
    {
        return;
    }

    let mut ready_shooters = Vec::new();
    for (ent, action, pos, rot_opt) in
        world.query_mut::<(Entity, &mut CharacterAction, &Position, Option<&Rotation>)>()
    {
        if action.timer <= 0.0 {
            action.timer = action.cooldown.max(0.0);
            ready_shooters.push(QueuedShooter {
                entity: ent,
                pos: *pos,
                rot: rot_opt.copied().unwrap_or_else(Rotation::identity),
                action: *action,
            });
        }
    }

    if ready_shooters.is_empty() {
        return;
    }

    let mut projectiles_to_spawn = Vec::new();
    for shooter in ready_shooters {
        execute_shooter_action(
            &shooter,
            camera_forward,
            physics_world.as_deref_mut(),
            event_bus,
            &mut projectiles_to_spawn,
        );
    }

    for proj in projectiles_to_spawn {
        let radius = proj.radius.max(0.01);
        let _ = world.spawn((
            Name("Projectile".to_string()),
            Position {
                x: proj.pos.x,
                y: proj.pos.y,
                z: proj.pos.z,
            },
            Velocity {
                x: proj.vel.x,
                y: proj.vel.y,
                z: proj.vel.z,
            },
            Rotation::identity(),
            Scale {
                x: radius,
                y: radius,
                z: radius,
            },
            Color::new(proj.color[0], proj.color[1], proj.color[2], proj.color[3]),
            ae_plugin_api::Shape::Sphere,
            RigidBody {
                body_type: RigidBodyType::Dynamic,
                mass: 0.05,
                gravity_scale: proj.gravity_scale,
            },
            Collider {
                shape: ColliderShape::Sphere { radius },
                friction: 0.0,
                restitution: 0.0,
                is_sensor: true,
            },
            EphemeralProjectile::new(proj.lifetime),
            TransformDirty,
        ));
    }
}

fn resolve_ray_direction(
    shooter: &QueuedShooter,
    camera_forward: cgmath::Vector3<f32>,
) -> ae_physics::glam::Vec3 {
    if shooter.action.use_camera_aim {
        let v = ae_physics::glam::Vec3::new(camera_forward.x, camera_forward.y, camera_forward.z);
        return v.normalize_or_zero();
    }
    let local_axis = ae_physics::glam::Vec3::from_array(shooter.action.axis);
    let q = ae_physics::glam::Quat::from_xyzw(
        shooter.rot.x,
        shooter.rot.y,
        shooter.rot.z,
        shooter.rot.w,
    );
    (q * local_axis).normalize_or_zero()
}

fn execute_shooter_action(
    shooter: &QueuedShooter,
    camera_forward: cgmath::Vector3<f32>,
    physics_world: Option<&mut PhysicsWorld>,
    event_bus: &mut DynamicEventBus,
    projectiles_to_spawn: &mut Vec<QueuedProjectile>,
) {
    let ray_dir = resolve_ray_direction(shooter, camera_forward);
    if ray_dir.length_squared() < 1e-6 {
        return;
    }

    let action = &shooter.action;
    let speed = if action.speed > 0.0 {
        action.speed
    } else {
        50.0
    };
    let ray_origin = ae_physics::glam::Vec3::new(
        shooter.pos.x + action.origin_offset[0],
        shooter.pos.y + action.origin_offset[1],
        shooter.pos.z + action.origin_offset[2],
    );
    let muzzle_offset = (action.projectile_radius.max(0.01) * 4.0).min(0.8);
    let bolt_pos = ray_origin + ray_dir * muzzle_offset;
    let bolt_vel = ray_dir * speed;

    let mut impact_lifetime = action.projectile_lifetime.max(0.01);
    if action.max_range > 0.0
        && let Some(pw) = physics_world
        && let Some(hit) = pw.raycast_filtered(
            ray_origin,
            ray_dir,
            action.max_range,
            Some(shooter.entity),
            true,
        )
    {
        event_bus.send(RaycastHitEvent {
            shooter: Some(shooter.entity),
            target: hit.entity,
            hit_point: hit.point,
            hit_normal: hit.normal,
            damage: action.damage,
        });

        if action.impulse.abs() > 1e-4 {
            let impulse = ray_dir * action.impulse;
            pw.apply_impulse(hit.entity, impulse);
        }

        impact_lifetime = ((hit.distance - muzzle_offset).max(0.02)) / speed;
    }

    if action.spawn_projectile {
        projectiles_to_spawn.push(QueuedProjectile {
            pos: bolt_pos,
            vel: bolt_vel,
            radius: action.projectile_radius,
            color: action.projectile_color,
            gravity_scale: action.projectile_gravity_scale,
            lifetime: impact_lifetime,
        });
    }
}
