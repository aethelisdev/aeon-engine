// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stable generation-checked free-list slot allocator mapping [`ae_ecs::Entity`] to [`GpuInstanceSlot`].
//!
//! Avoids swap-remove so existing entities retain fixed GPU buffer offsets across spawns/despawns.

use super::types::GpuInstanceSlot;
use ae_ecs::Entity;
use std::collections::HashMap;

const MAX_DIRECT_SLOTS: usize = 2_097_152;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct EntitySlotRecord {
    generation: u32,
    slot: u32,
}

impl Default for EntitySlotRecord {
    #[inline]
    fn default() -> Self {
        Self {
            generation: 0,
            slot: u32::MAX,
        }
    }
}

/// Persistent entity-to-slot allocator with LIFO free-list recycling and generation validation.
///
/// Guarantees `O(1)` lookup on dense entity IDs while protecting against `Entity::DANGLING`,
/// generation aliasing after ECS slot reuse, and out-of-range sparse IDs.
#[derive(Default, Debug)]
pub struct GpuSceneSlotAllocator {
    slots_by_entity: Vec<EntitySlotRecord>,
    overflow_slots: HashMap<Entity, GpuInstanceSlot>,
    slot_owners: Vec<Option<Entity>>,
    free_slots: Vec<GpuInstanceSlot>,
    live_count: usize,
}

impl GpuSceneSlotAllocator {
    /// Returns the active [`GpuInstanceSlot`] for `entity`, or allocates a new/recycled slot if
    /// absent, returning `(slot, is_newly_allocated)`.
    ///
    /// Rejects [`Entity::DANGLING`] cleanly (`None`). If `entity`'s dense index previously belonged
    /// to an older entity generation, the stale slot is automatically reclaimed before allocation.
    pub fn allocate_or_get(&mut self, entity: Entity) -> Option<(GpuInstanceSlot, bool)> {
        if entity == Entity::DANGLING {
            return None;
        }
        let bits = entity.to_bits().get();
        let entity_idx = entity.id() as usize;
        let generation = (bits >> 32) as u32;

        if entity_idx >= MAX_DIRECT_SLOTS {
            if let Some(&existing) = self.overflow_slots.get(&entity) {
                return Some((existing, false));
            }
            let slot = self.acquire_slot(entity);
            self.overflow_slots.insert(entity, slot);
            return Some((slot, true));
        }

        if entity_idx >= self.slots_by_entity.len() {
            let new_len = (entity_idx + 1)
                .next_power_of_two()
                .clamp(64, MAX_DIRECT_SLOTS);
            self.slots_by_entity
                .resize(new_len, EntitySlotRecord::default());
        }

        let existing = self.slots_by_entity[entity_idx];
        if existing.slot != u32::MAX {
            if existing.generation == generation {
                return Some((GpuInstanceSlot(existing.slot), false));
            }
            // Reclaim stale slot owned by a recycled earlier entity generation at this index.
            self.reclaim_slot_only(GpuInstanceSlot(existing.slot));
            self.slots_by_entity[entity_idx] = EntitySlotRecord::default();
        }

        let slot = self.acquire_slot(entity);
        self.slots_by_entity[entity_idx] = EntitySlotRecord {
            generation,
            slot: slot.0,
        };
        Some((slot, true))
    }

    /// Returns the live [`GpuInstanceSlot`] currently assigned to `entity`, if any.
    #[inline]
    #[must_use]
    pub fn slot_of(&self, entity: Entity) -> Option<GpuInstanceSlot> {
        if entity == Entity::DANGLING {
            return None;
        }
        let entity_idx = entity.id() as usize;
        if entity_idx >= MAX_DIRECT_SLOTS {
            return self.overflow_slots.get(&entity).copied();
        }
        let record = self.slots_by_entity.get(entity_idx).copied()?;
        let generation = (entity.to_bits().get() >> 32) as u32;
        (record.slot != u32::MAX && record.generation == generation)
            .then_some(GpuInstanceSlot(record.slot))
    }

    /// Returns the live [`Entity`] currently owning `slot`, or `None` if free or out of bounds.
    #[inline]
    #[must_use]
    pub fn owner_of(&self, slot: GpuInstanceSlot) -> Option<Entity> {
        self.slot_owners.get(slot.index()).copied().flatten()
    }

    /// Returns the slice of slot ownership entries up to [`Self::high_water_mark`].
    #[inline]
    #[must_use]
    pub fn slot_owners(&self) -> &[Option<Entity>] {
        &self.slot_owners
    }

    /// Frees the slot assigned to `entity` and pushes it onto the LIFO free-list without shifting
    /// any other entity's slot.
    pub fn free_entity(&mut self, entity: Entity) -> Option<GpuInstanceSlot> {
        let slot = self.slot_of(entity)?;
        self.clear_entity_mapping(entity);
        self.reclaim_slot_only(slot);
        Some(slot)
    }

    /// Frees `slot` directly by slot handle, returning the previous owning [`Entity`] if occupied.
    pub fn free_slot(&mut self, slot: GpuInstanceSlot) -> Option<Entity> {
        let owner = self.owner_of(slot)?;
        self.clear_entity_mapping(owner);
        self.reclaim_slot_only(slot);
        Some(owner)
    }

    /// Returns the exclusive upper bound (`live_count + free_count`) of slot indices ever handed out.
    #[inline]
    #[must_use]
    pub fn high_water_mark(&self) -> u32 {
        self.slot_owners.len() as u32
    }

    /// Returns the number of currently active entity-owned GPU slots.
    #[inline]
    #[must_use]
    pub const fn live_count(&self) -> usize {
        self.live_count
    }

    /// Returns the number of freed slots waiting in the LIFO free-list for reuse.
    #[inline]
    #[must_use]
    pub fn free_count(&self) -> usize {
        self.free_slots.len()
    }

    /// Clears all live allocations and free-list entries while preserving buffer capacities.
    pub fn clear(&mut self) {
        self.slots_by_entity.fill(EntitySlotRecord::default());
        self.overflow_slots.clear();
        self.slot_owners.clear();
        self.free_slots.clear();
        self.live_count = 0;
    }

    fn acquire_slot(&mut self, entity: Entity) -> GpuInstanceSlot {
        self.live_count += 1;
        if let Some(reused) = self.free_slots.pop() {
            self.slot_owners[reused.index()] = Some(entity);
            return reused;
        }
        let slot = GpuInstanceSlot(self.slot_owners.len() as u32);
        self.slot_owners.push(Some(entity));
        slot
    }

    fn reclaim_slot_only(&mut self, slot: GpuInstanceSlot) {
        let Some(entry) = self.slot_owners.get_mut(slot.index()) else {
            return;
        };
        if entry.take().is_some() {
            self.live_count = self.live_count.saturating_sub(1);
            self.free_slots.push(slot);
        }
    }

    fn clear_entity_mapping(&mut self, entity: Entity) {
        let entity_idx = entity.id() as usize;
        if entity_idx >= MAX_DIRECT_SLOTS {
            self.overflow_slots.remove(&entity);
            return;
        }
        if let Some(record) = self.slots_by_entity.get_mut(entity_idx) {
            let generation = (entity.to_bits().get() >> 32) as u32;
            if record.generation == generation {
                *record = EntitySlotRecord::default();
            }
        }
    }
}
