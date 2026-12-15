// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Trigger zone, sensor pad, and elevating door mechanism subsystem.

use ae_core::events::DynamicEventBus;
use ae_ecs::{Entity, World};
use ae_plugin_api::{Color, Position, Scale, TriggerZone};

/// Processes incoming trigger enter/exit events dispatched by Rapier.
pub fn process_trigger_events(world: &mut World, event_bus: &mut DynamicEventBus) {
    if let Some(events) = event_bus.receive::<ae_core::events::TriggerEnter>() {
        for ev in events {
            if let Ok(zone) = world.get_mut::<TriggerZone>(ev.entity_a) {
                zone.is_triggered = true;
                event_bus.send(ae_core::events::TriggerEvent {
                    trigger: ev.entity_a,
                    activator: ev.entity_b,
                    is_enter: true,
                });
            }
            if let Ok(zone) = world.get_mut::<TriggerZone>(ev.entity_b) {
                zone.is_triggered = true;
                event_bus.send(ae_core::events::TriggerEvent {
                    trigger: ev.entity_b,
                    activator: ev.entity_a,
                    is_enter: true,
                });
            }
        }
    }

    if let Some(events) = event_bus.receive::<ae_core::events::TriggerExit>() {
        for ev in events {
            if let Ok(zone) = world.get_mut::<TriggerZone>(ev.entity_a) {
                zone.is_triggered = false;
                event_bus.send(ae_core::events::TriggerEvent {
                    trigger: ev.entity_a,
                    activator: ev.entity_b,
                    is_enter: false,
                });
            }
            if let Ok(zone) = world.get_mut::<TriggerZone>(ev.entity_b) {
                zone.is_triggered = false;
                event_bus.send(ae_core::events::TriggerEvent {
                    trigger: ev.entity_b,
                    activator: ev.entity_a,
                    is_enter: false,
                });
            }
        }
    }
}

/// Performs continuous spatial AABB volume tests between sensor trigger zones and
/// active character/player entities using real [`Collider`] and [`Scale`] extents.
pub fn test_spatial_sensor_overlaps(world: &mut World) {
    let mut activators = Vec::new();
    for (pos, player_opt, kcc_opt) in world
        .query::<(
            &Position,
            Option<&ae_plugin_api::PlayerTag>,
            Option<&ae_plugin_api::CharacterController>,
        )>()
        .iter()
    {
        if player_opt.is_some() || kcc_opt.is_some() {
            activators.push([pos.x, pos.y, pos.z]);
        }
    }

    for (zone, pos, scale_opt, col_opt) in world
        .query_mut::<(
            &mut TriggerZone,
            &Position,
            Option<&Scale>,
            Option<&ae_plugin_api::Collider>,
        )>()
        .into_iter()
    {
        let is_sensor = col_opt.is_some_and(|c| c.is_sensor);
        if !is_sensor {
            continue;
        }
        if activators.is_empty() {
            zone.is_triggered = false;
            continue;
        }

        let [hx, raw_hy, hz] =
            super::moving_platform::resolve_half_extents(scale_opt, col_opt.copied().as_ref());
        let hy = raw_hy.max(0.25);

        zone.is_triggered = activators.iter().any(|p_pos| {
            (p_pos[0] - pos.x).abs() <= hx
                && (p_pos[2] - pos.z).abs() <= hz
                && (p_pos[1] - pos.y).abs() <= hy
        });
    }
}

/// Updates visual feedback or vertical movement for trigger zones and linked mechanisms.
pub fn update_trigger_zone_mechanisms(
    world: &mut World,
    dt: f32,
    dirty_entities: &mut Vec<Entity>,
) {
    let any_sensor_triggered = world.query::<&TriggerZone>().iter().any(|z| z.is_triggered);

    for (ent, zone, pos_opt, col_opt, color_opt) in world
        .query_mut::<(
            Entity,
            &TriggerZone,
            Option<&mut Position>,
            Option<&ae_plugin_api::Collider>,
            Option<&mut Color>,
        )>()
        .into_iter()
    {
        let is_sensor = col_opt.map(|c| c.is_sensor).unwrap_or(false);

        let is_elevating_mechanism =
            !is_sensor && (zone.original_position[1] - zone.target_position[1]).abs() > 0.05;

        let is_active = if is_elevating_mechanism {
            any_sensor_triggered || zone.is_triggered
        } else {
            zone.is_triggered
        };

        if is_elevating_mechanism {
            let target_y = if is_active {
                zone.target_position[1]
            } else {
                zone.original_position[1]
            };

            if let Some(pos) = pos_opt {
                let diff = target_y - pos.y;
                if diff.abs() > 0.01 {
                    pos.y += diff.signum() * (zone.speed * dt).min(diff.abs());
                    dirty_entities.push(ent);
                }
            }
        } else if let Some(color) = color_opt {
            // Stationary trigger zone pad visual feedback (Component-driven)
            if is_active {
                color.r = 0.2;
                color.g = 1.0;
                color.b = 0.3;
            } else {
                color.r = 0.1;
                color.g = 0.7;
                color.b = 0.2;
            }
        }
    }
}
