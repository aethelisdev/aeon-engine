// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-world 2D physics simulation container (`PhysicsWorld2DId`, `PhysicsWorld2DSet`)
//! with per-world fixed-timestep accumulator, `max_steps_per_frame` cap, and `substeps` orchestration.

use std::collections::BTreeMap;

use ae_ecs::World;
use ae_plugin_api::{Physics2DSettings, PhysicsSimulationMode2D};
use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::world::Physics2DWorld;

/// Deterministic identifier distinguishing isolated 2D physics simulation worlds.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct PhysicsWorld2DId(pub u32);

impl PhysicsWorld2DId {
    /// Primary gameplay/editor 2D physics world (`id = 0`).
    pub const MAIN: Self = Self(0);
}

/// Summary returned by [`PhysicsWorld2DSet::step_fixed_accumulated`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StepAccumulationOutcome2D {
    /// Number of fixed simulation ticks executed during this frame.
    pub steps_executed: u32,
    /// Normalized interpolation factor in `[0.0, 1.0]` for `Physics2DWorld::sync_physics_to_ecs`.
    pub render_alpha: f32,
    /// Residual accumulated seconds available for pose extrapolation.
    pub extrapolate_dt: f32,
    /// True when the accumulator hit `settings.max_steps_per_frame` and clamped overflow.
    pub capped_by_max_steps: bool,
}

/// Isolated simulation slot storing a [`Physics2DWorld`] alongside its fixed-step accumulator.
pub struct PhysicsWorld2DSlot {
    /// Active 2D physics simulation world.
    pub world: Physics2DWorld,
    /// Unconsumed fractional frame delta awaiting the next fixed timestep.
    pub accumulator_secs: f32,
    /// Pauses automatic stepping when true (snapshots and manual steps remain allowed).
    pub paused: bool,
}

impl Default for PhysicsWorld2DSlot {
    fn default() -> Self {
        Self {
            world: Physics2DWorld::default(),
            accumulator_secs: 0.0,
            paused: false,
        }
    }
}

/// Multi-world 2D physics manager supporting editor preview scenes, mini-worlds, and isolated ticks.
pub struct PhysicsWorld2DSet {
    worlds: BTreeMap<PhysicsWorld2DId, PhysicsWorld2DSlot>,
}

impl Default for PhysicsWorld2DSet {
    fn default() -> Self {
        let mut worlds = BTreeMap::new();
        worlds.insert(PhysicsWorld2DId::MAIN, PhysicsWorld2DSlot::default());
        Self { worlds }
    }
}

impl PhysicsWorld2DSet {
    /// Creates an empty multi-world set pre-seeded with [`PhysicsWorld2DId::MAIN`].
    #[must_use]
    pub fn new(main_gravity: Vec2) -> Self {
        let mut worlds = BTreeMap::new();
        worlds.insert(
            PhysicsWorld2DId::MAIN,
            PhysicsWorld2DSlot {
                world: Physics2DWorld::new(main_gravity),
                accumulator_secs: 0.0,
                paused: false,
            },
        );
        Self { worlds }
    }

    /// Ensures a secondary or main world identified by `id` exists, returning a mutable handle.
    pub fn ensure_world(&mut self, id: PhysicsWorld2DId, gravity: Vec2) -> &mut Physics2DWorld {
        &mut self
            .worlds
            .entry(id)
            .or_insert_with(|| PhysicsWorld2DSlot {
                world: Physics2DWorld::new(gravity),
                accumulator_secs: 0.0,
                paused: false,
            })
            .world
    }

    /// Removes a secondary physics world cleanly; preserves [`PhysicsWorld2DId::MAIN`] unless reset.
    pub fn remove_world(&mut self, id: PhysicsWorld2DId) -> bool {
        if id == PhysicsWorld2DId::MAIN {
            return false;
        }
        self.worlds.remove(&id).is_some()
    }

    /// Returns a shared reference to world `id`, if present.
    #[must_use]
    pub fn world(&self, id: PhysicsWorld2DId) -> Option<&Physics2DWorld> {
        self.worlds.get(&id).map(|slot| &slot.world)
    }

    /// Returns a mutable reference to world `id`, if present.
    pub fn world_mut(&mut self, id: PhysicsWorld2DId) -> Option<&mut Physics2DWorld> {
        self.worlds.get_mut(&id).map(|slot| &mut slot.world)
    }

    /// Returns a shared reference to the primary [`PhysicsWorld2DId::MAIN`] world.
    #[must_use]
    pub fn main(&self) -> &Physics2DWorld {
        &self
            .worlds
            .get(&PhysicsWorld2DId::MAIN)
            .expect("main 2D physics world must always exist")
            .world
    }

    /// Returns a mutable reference to the primary [`PhysicsWorld2DId::MAIN`] world.
    pub fn main_mut(&mut self) -> &mut Physics2DWorld {
        &mut self
            .worlds
            .get_mut(&PhysicsWorld2DId::MAIN)
            .expect("main 2D physics world must always exist")
            .world
    }

    /// Incrementally removes despawned entities across every physics world in this set (both
    /// [`PhysicsWorld2DId::MAIN`] and any secondary additive/mini worlds).
    pub fn remove_despawned_entities_all(&mut self, despawned: &[ae_ecs::Entity]) -> usize {
        let mut total = 0usize;
        for slot in self.worlds.values_mut() {
            total += slot.world.remove_despawned_entities(despawned);
        }
        total
    }

    /// Replaces world `id` with an explicitly restored world instance (zeroing stale accumulator).
    pub fn replace_world(&mut self, id: PhysicsWorld2DId, world: Physics2DWorld) {
        self.worlds.insert(
            id,
            PhysicsWorld2DSlot {
                world,
                accumulator_secs: 0.0,
                paused: false,
            },
        );
    }

    /// Sets paused state on world `id`, returning `false` if `id` does not exist.
    pub fn set_paused(&mut self, id: PhysicsWorld2DId, paused: bool) -> bool {
        let Some(slot) = self.worlds.get_mut(&id) else {
            return false;
        };
        slot.paused = paused;
        true
    }

    /// Iterates active world IDs in deterministic ascending order.
    pub fn world_ids(&self) -> impl Iterator<Item = PhysicsWorld2DId> + '_ {
        self.worlds.keys().copied()
    }

    /// Advances world `id` using fixed-timestep accumulation capped by `settings.max_steps_per_frame`
    /// and outer `settings.substeps`, returning normalized interpolation timing.
    pub fn step_fixed_accumulated(
        &mut self,
        id: PhysicsWorld2DId,
        ecs: &mut World,
        settings: &Physics2DSettings,
        frame_dt: f32,
        fixed_dt: f32,
    ) -> StepAccumulationOutcome2D {
        let Some(slot) = self.worlds.get_mut(&id) else {
            return StepAccumulationOutcome2D::default();
        };
        if slot.paused
            || matches!(
                settings.simulation_mode,
                PhysicsSimulationMode2D::ScriptManual
            )
            || !frame_dt.is_finite()
            || !fixed_dt.is_finite()
            || frame_dt < 0.0
            || fixed_dt <= 1e-6
        {
            let alpha = if fixed_dt.is_finite() && fixed_dt > 1e-6 {
                (slot.accumulator_secs / fixed_dt).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return StepAccumulationOutcome2D {
                steps_executed: 0,
                render_alpha: alpha,
                extrapolate_dt: slot.accumulator_secs.max(0.0),
                capped_by_max_steps: false,
            };
        }

        let max_steps = settings.max_steps_per_frame.max(1);
        slot.accumulator_secs += frame_dt;

        let mut steps_executed = 0_u32;
        while slot.accumulator_secs + 1e-7 >= fixed_dt && steps_executed < max_steps {
            slot.accumulator_secs = (slot.accumulator_secs - fixed_dt).max(0.0);
            slot.world.sync_ecs(ecs, settings);
            slot.world.step_ecs(ecs, settings, fixed_dt);
            steps_executed += 1;
        }

        let capped_by_max_steps = slot.accumulator_secs >= fixed_dt && steps_executed == max_steps;
        if capped_by_max_steps {
            // Clamp spiral-of-death backlog cleanly to one sub-step residual.
            slot.accumulator_secs %= fixed_dt;
        }

        let render_alpha = (slot.accumulator_secs / fixed_dt).clamp(0.0, 1.0);
        slot.world
            .sync_physics_to_ecs(ecs, render_alpha, slot.accumulator_secs);

        StepAccumulationOutcome2D {
            steps_executed,
            render_alpha,
            extrapolate_dt: slot.accumulator_secs,
            capped_by_max_steps,
        }
    }

    /// Executes an explicit manual step on world `id` (intended for `ScriptManual` stepping).
    pub fn step_manual(
        &mut self,
        id: PhysicsWorld2DId,
        ecs: &mut World,
        settings: &Physics2DSettings,
        dt: f32,
    ) -> bool {
        let Some(slot) = self.worlds.get_mut(&id) else {
            return false;
        };
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        slot.world.sync_ecs(ecs, settings);
        slot.world.step_ecs(ecs, settings, dt);
        slot.world.sync_physics_to_ecs(ecs, 1.0, 0.0);
        true
    }
}
