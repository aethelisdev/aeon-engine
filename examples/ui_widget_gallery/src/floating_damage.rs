// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic fixed-capacity pool of rising/fading Floating Damage Number popups.

/// Single active floating numeric popup tracked inside [`FloatingDamagePool`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageNumberEntry {
    /// Displayed positive numeric value.
    pub value: f32,
    /// Current screen-space position `[x, y]`.
    pub position: [f32; 2],
    /// Current velocity `[vx, vy]` in logical pixels per second.
    pub velocity: [f32; 2],
    /// Elapsed age in seconds.
    pub age_sec: f32,
    /// Total lifetime in seconds before removal.
    pub lifetime_sec: f32,
    /// Straight RGBA tint modulated by fade curve.
    pub color: [f32; 4],
}

impl DamageNumberEntry {
    /// Normalized remaining alpha in `[0.0, 1.0]`.
    #[must_use]
    pub fn alpha(&self) -> f32 {
        if self.lifetime_sec <= 0.0 {
            return 0.0;
        }
        (1.0 - self.age_sec / self.lifetime_sec).clamp(0.0, 1.0)
    }
}

/// Fixed-capacity pool reusing memory across combat popup bursts (`reduce_motion` aware).
#[derive(Debug, Clone)]
pub struct FloatingDamagePool {
    entries: Vec<DamageNumberEntry>,
    capacity: usize,
}

impl FloatingDamagePool {
    /// Creates a pre-allocated pool holding at most `capacity` active entries.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity),
            capacity,
        }
    }

    /// Spawns a popup at `origin`, ignoring non-finite or non-positive values/lifetimes.
    ///
    /// Evicts the oldest entry cleanly when at capacity.
    pub fn spawn(
        &mut self,
        value: f32,
        origin: [f32; 2],
        velocity: [f32; 2],
        lifetime_sec: f32,
        color: [f32; 4],
    ) -> bool {
        if self.capacity == 0
            || !value.is_finite()
            || value <= 0.0
            || !lifetime_sec.is_finite()
            || lifetime_sec <= 0.0
            || origin.iter().any(|v| !v.is_finite())
            || velocity.iter().any(|v| !v.is_finite())
        {
            return false;
        }
        if self.entries.len() >= self.capacity {
            let _ = self.entries.remove(0);
        }
        self.entries.push(DamageNumberEntry {
            value,
            position: origin,
            velocity,
            age_sec: 0.0,
            lifetime_sec,
            color,
        });
        true
    }

    /// Advances all active popups by `dt` seconds, disabling travel when `reduce_motion` is `true`.
    pub fn step(&mut self, dt: f32, reduce_motion: bool) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for entry in &mut self.entries {
            entry.age_sec += dt;
            if !reduce_motion {
                entry.position[0] += entry.velocity[0] * dt;
                entry.position[1] += entry.velocity[1] * dt;
            }
        }
        self.entries.retain(|e| e.age_sec < e.lifetime_sec);
    }

    /// Returns a read-only slice of active damage popups.
    #[must_use]
    pub fn entries(&self) -> &[DamageNumberEntry] {
        &self.entries
    }
}
