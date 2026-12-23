// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless deterministic 2D UI particle simulation pool shared with draw-stream emitters.
//!
//! Uses a fixed-seed `xorshift64*` PRNG and swap-remove storage so stepping allocates zero heap
//! bytes once reserved up to `capacity` and obeys [`crate::quality::UiQualityProfile`] budgets.

use ae_plugin_api::UiParticleEmitter;

/// Single live particle simulated inside [`UiParticlePool`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiParticleInstance {
    /// Logical particle center position `[x, y]`.
    pub pos: [f32; 2],
    /// Linear velocity `[vx, vy]` in logical pixels per second.
    pub vel: [f32; 2],
    /// Elapsed lifetime in seconds.
    pub age: f32,
    /// Total lifetime duration in seconds (`> 0.0`).
    pub lifetime: f32,
    /// Interpolated square extent in logical pixels.
    pub size: f32,
    /// Interpolated linear RGBA color.
    pub color: [f32; 4],
}

/// Deterministic, zero-allocation-per-step particle pool driven by [`UiParticleEmitter`].
#[derive(Debug, Clone)]
pub struct UiParticlePool {
    particles: Vec<UiParticleInstance>,
    rng_state: u64,
    emit_accumulator: f32,
    initialized_seed: Option<u64>,
}

impl Default for UiParticlePool {
    fn default() -> Self {
        Self::new()
    }
}

impl UiParticlePool {
    /// Creates an empty particle pool with zero initial heap allocations.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            particles: Vec::new(),
            rng_state: 1,
            emit_accumulator: 0.0,
            initialized_seed: None,
        }
    }

    /// Pre-allocates backing storage for `capacity` live particles to keep stepping allocation-free.
    pub fn reserve(&mut self, capacity: usize) {
        self.particles
            .reserve(capacity.saturating_sub(self.particles.len()));
    }

    /// Clears all live particles and resets the accumulator while preserving backing capacity.
    pub fn clear(&mut self) {
        self.particles.clear();
        self.emit_accumulator = 0.0;
        self.initialized_seed = None;
    }

    /// Advances simulation by `dt` seconds at `origin`, clamping live count to both
    /// `emitter.max_particles` and `global_budget_limit`.
    ///
    /// Non-finite or non-positive `dt` values safely advance zero seconds without mutating state.
    /// Returns the number of live particles after stepping.
    pub fn step(
        &mut self,
        dt: f32,
        emitter: &UiParticleEmitter,
        origin: [f32; 2],
        global_budget_limit: u32,
    ) -> u32 {
        let cfg = emitter.sanitized();
        if self.initialized_seed != Some(cfg.seed) {
            self.rng_state = cfg.seed;
            self.initialized_seed = Some(cfg.seed);
        }
        let max_live = cfg.max_particles.min(global_budget_limit) as usize;
        if self.particles.len() > max_live {
            self.particles.truncate(max_live);
        }
        if !dt.is_finite() || dt <= 0.0 {
            return self.active_count();
        }
        let safe_dt = dt.min(0.25);

        self.integrate_and_reap(safe_dt, &cfg);

        if cfg.enabled && max_live > self.particles.len() && cfg.emission_rate > 0.0 {
            self.emit_accumulator += cfg.emission_rate * safe_dt;
            let to_spawn = self.emit_accumulator.floor().max(0.0) as usize;
            self.emit_accumulator -= to_spawn as f32;
            let allowed = to_spawn.min(max_live.saturating_sub(self.particles.len()));
            let safe_origin = [
                if origin[0].is_finite() {
                    origin[0]
                } else {
                    0.0
                },
                if origin[1].is_finite() {
                    origin[1]
                } else {
                    0.0
                },
            ];
            for _ in 0..allowed {
                let p = self.spawn_one(&cfg, safe_origin);
                self.particles.push(p);
            }
        } else if !cfg.enabled {
            self.emit_accumulator = 0.0;
        }
        self.active_count()
    }

    /// Returns a read-only slice of all currently alive particles.
    #[must_use]
    pub fn particles(&self) -> &[UiParticleInstance] {
        &self.particles
    }

    /// Returns the number of currently alive particles.
    #[must_use]
    pub fn active_count(&self) -> u32 {
        u32::try_from(self.particles.len()).unwrap_or(u32::MAX)
    }

    fn integrate_and_reap(&mut self, dt: f32, cfg: &UiParticleEmitter) {
        let mut idx = 0;
        while idx < self.particles.len() {
            let p = &mut self.particles[idx];
            p.age += dt;
            if p.age >= p.lifetime || p.lifetime <= 0.0 {
                self.particles.swap_remove(idx);
                continue;
            }
            p.vel[0] += cfg.gravity[0] * dt;
            p.vel[1] += cfg.gravity[1] * dt;
            p.pos[0] += p.vel[0] * dt;
            p.pos[1] += p.vel[1] * dt;
            let t = (p.age / p.lifetime).clamp(0.0, 1.0);
            p.size = lerp(cfg.size_range[0], cfg.size_range[1], t);
            p.color = [
                lerp(cfg.start_color[0], cfg.end_color[0], t),
                lerp(cfg.start_color[1], cfg.end_color[1], t),
                lerp(cfg.start_color[2], cfg.end_color[2], t),
                lerp(cfg.start_color[3], cfg.end_color[3], t).clamp(0.0, 1.0),
            ];
            idx += 1;
        }
    }

    fn spawn_one(&mut self, cfg: &UiParticleEmitter, origin: [f32; 2]) -> UiParticleInstance {
        let r_angle = self.next_unit_f32() - 0.5;
        let r_speed = self.next_unit_f32();
        let r_life = self.next_unit_f32();
        let angle_rad = (cfg.direction_deg + r_angle * cfg.spread_angle_deg).to_radians();
        let speed = lerp(
            cfg.initial_speed_range[0],
            cfg.initial_speed_range[1],
            r_speed,
        );
        let lifetime = lerp(cfg.lifetime_range[0], cfg.lifetime_range[1], r_life).max(0.01);
        UiParticleInstance {
            pos: origin,
            vel: [angle_rad.cos() * speed, angle_rad.sin() * speed],
            age: 0.0,
            lifetime,
            size: cfg.size_range[0],
            color: cfg.start_color,
        }
    }

    fn next_unit_f32(&mut self) -> f32 {
        // Deterministic xorshift64* generator (non-zero state invariant enforced on seed load).
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = if x == 0 { 1 } else { x };
        let val = self.rng_state.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((val >> 40) as f32) * (1.0 / 16_777_216.0)
    }
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_pool_is_deterministic_and_obeys_quality_budget() {
        let emitter = UiParticleEmitter {
            emission_rate: 100.0,
            max_particles: 32,
            lifetime_range: [0.5, 0.5],
            seed: 99,
            ..Default::default()
        };
        let mut a = UiParticlePool::new();
        let mut b = UiParticlePool::new();
        a.reserve(32);
        b.reserve(32);

        for _ in 0..10 {
            a.step(0.05, &emitter, [10.0, 20.0], 16);
            b.step(0.05, &emitter, [10.0, 20.0], 16);
        }
        assert_eq!(a.active_count(), 16);
        assert_eq!(a.particles(), b.particles());

        // Low-tier zero budget trims immediately and prevents spawning.
        assert_eq!(a.step(0.05, &emitter, [10.0, 20.0], 0), 0);

        // Non-finite and negative delta times are safely ignored.
        let mut c = UiParticlePool::new();
        assert_eq!(c.step(f32::NAN, &emitter, [0.0, 0.0], 10), 0);
        assert_eq!(c.step(-1.0, &emitter, [0.0, 0.0], 10), 0);
    }

    #[test]
    fn particle_pool_expires_dead_particles_when_disabled() {
        let mut emitter = UiParticleEmitter {
            emission_rate: 60.0,
            lifetime_range: [0.1, 0.1],
            max_particles: 10,
            ..Default::default()
        };
        let mut pool = UiParticlePool::new();
        assert!(pool.step(0.05, &emitter, [0.0, 0.0], 10) > 0);
        emitter.enabled = false;
        assert_eq!(pool.step(0.2, &emitter, [0.0, 0.0], 10), 0);
    }
}
