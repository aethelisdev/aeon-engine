// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Generation-Stamped Flat Entity Set (`EntityStampSet`)
//!
//! Provides hash-free `O(1)` entity membership deduplication with constant-time frame resets
//! (monotonically incrementing `epoch` instead of clearing or reallocating buckets), while safely
//! isolating `Entity::DANGLING` and sparse out-of-range entity slot IDs.

use ae_ecs::Entity;
use std::collections::HashSet;

const MAX_DIRECT_SLOTS: usize = 2_097_152;

/// Generation-checked flat slot set replacing per-frame `HashSet<Entity>` visibility tracking.
pub(crate) struct EntityStampSet {
    slots: Vec<u64>,
    epoch: u64,
    overflow: HashSet<Entity>,
}

impl Default for EntityStampSet {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            epoch: 1,
            overflow: HashSet::new(),
        }
    }
}

impl EntityStampSet {
    /// Resets membership in `O(1)` without zeroing `slots` on steady-state frames.
    #[inline]
    pub(crate) fn clear(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 || self.epoch > u64::from(u32::MAX) {
            self.slots.fill(0);
            self.epoch = 1;
        }
        if !self.overflow.is_empty() {
            self.overflow.clear();
        }
    }

    /// Inserts `entity` into the current epoch and returns `true` if it was not already present.
    ///
    /// Rejects [`Entity::DANGLING`] cleanly (`false`) and routes sparse out-of-bounds indices
    /// (`slot >= MAX_DIRECT_SLOTS`) into a retained fallback set to prevent unbounded growth.
    #[inline]
    pub(crate) fn insert(&mut self, entity: Entity) -> bool {
        if entity == Entity::DANGLING {
            return false;
        }
        let bits = entity.to_bits().get();
        let slot_idx = entity.id() as usize;
        if slot_idx >= MAX_DIRECT_SLOTS {
            return self.overflow.insert(entity);
        }

        if slot_idx >= self.slots.len() {
            let new_len = (slot_idx + 1)
                .next_power_of_two()
                .clamp(64, MAX_DIRECT_SLOTS);
            self.slots.resize(new_len, 0);
        }
        let gen_bits = bits >> 32;
        let expected_stamp = (self.epoch << 32) | gen_bits;
        if self.slots[slot_idx] == expected_stamp {
            return false;
        }
        self.slots[slot_idx] = expected_stamp;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_entity_stamp_set_deduplicates_epochs_generations_and_overflow_bounds() {
        let mut set = EntityStampSet::default();

        // Negative boundary: dangling sentinel must be rejected without panic or allocation.
        assert!(!set.insert(Entity::DANGLING));
        assert!(set.slots.is_empty());

        let ent_gen1 = Entity::from_bits((1_u64 << 32) | 5).expect("valid entity");
        let ent_gen2 = Entity::from_bits((2_u64 << 32) | 5).expect("valid entity");
        let sparse_ent =
            Entity::from_bits((1_u64 << 32) | (MAX_DIRECT_SLOTS as u64 + 99)).expect("sparse");

        assert!(set.insert(ent_gen1));
        assert!(!set.insert(ent_gen1));
        // Same slot index with incremented generation must not collide.
        assert!(set.insert(ent_gen2));
        // Sparse index routes into overflow fallback instead of huge Vec resize.
        assert!(set.insert(sparse_ent));
        assert!(!set.insert(sparse_ent));
        assert!(set.slots.len() <= MAX_DIRECT_SLOTS);

        set.clear();
        assert!(set.insert(ent_gen1));
        assert!(set.insert(sparse_ent));

        // Epoch wrap boundary resets slot stamps safely.
        set.epoch = u64::from(u32::MAX);
        set.clear();
        assert_eq!(set.epoch, 1);
        assert!(set.insert(ent_gen1));
    }
}
