// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Optional `wgpu::QuerySet` GPU timestamp profiler and `UiQualityTier`-aware frame budget
//! warning evaluator for runtime UI rendering.
//!
//! Gracefully becomes a no-op when the active GPU adapter does not advertise
//! [`wgpu::Features::TIMESTAMP_QUERY`], ensuring headless software renderers and mobile drivers
//! never panic.

use ae_ui_core::{UiQualityProfile, UiQualityTier};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// Default maximum timestamped render passes tracked within one UI frame.
pub const DEFAULT_MAX_PROFILED_PASSES: u32 = 32;

const READBACK_SLOTS: usize = 2;
const SLOT_IDLE: u8 = 0;
const SLOT_MAPPING: u8 = 1;
const SLOT_READY_OK: u8 = 2;
const SLOT_READY_ERR: u8 = 3;

/// Converts two GPU timestamp ticks and `timestamp_period_ns` into elapsed milliseconds.
///
/// Returns `0.0` safely when `end_tick < start_tick` or `timestamp_period_ns` is non-finite /
/// non-positive.
#[must_use]
pub fn compute_elapsed_ms(start_tick: u64, end_tick: u64, timestamp_period_ns: f32) -> f64 {
    if !timestamp_period_ns.is_finite() || timestamp_period_ns <= 0.0 || end_tick < start_tick {
        return 0.0;
    }
    let delta_ticks = end_tick - start_tick;
    (delta_ticks as f64) * f64::from(timestamp_period_ns) * 1e-6
}

/// Optional GPU pass timestamp query host backed by `wgpu::QuerySet` when supported.
///
/// Uses a 2-slot ring-buffered staging readback (`MAP_READ | COPY_DST`) so GPU frame durations
/// are measured asynchronously via [`compute_elapsed_ms`] without stalling the GPU pipeline.
pub struct UiGpuTimestampProfiler {
    query_set: Option<wgpu::QuerySet>,
    resolve_buffer: Option<wgpu::Buffer>,
    readback_buffers: [Option<wgpu::Buffer>; READBACK_SLOTS],
    readback_states: [Arc<AtomicU8>; READBACK_SLOTS],
    readback_pass_counts: [u32; READBACK_SLOTS],
    readback_cursor: usize,
    pending_copy_slot: Option<(usize, u32)>,
    last_elapsed_ms: f64,
    timestamp_period_ns: f32,
    max_passes: u32,
    used_passes: u32,
    pass_labels: Vec<&'static str>,
}

impl UiGpuTimestampProfiler {
    /// Initializes a timestamp profiler matching `device` feature support.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, max_passes: u32) -> Self {
        let clamped_passes = max_passes.max(1);
        let supported = device.features().contains(
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
        );
        let readback_states = [
            Arc::new(AtomicU8::new(SLOT_IDLE)),
            Arc::new(AtomicU8::new(SLOT_IDLE)),
        ];
        if !supported {
            return Self {
                query_set: None,
                resolve_buffer: None,
                readback_buffers: [None, None],
                readback_states,
                readback_pass_counts: [0; READBACK_SLOTS],
                readback_cursor: 0,
                pending_copy_slot: None,
                last_elapsed_ms: 0.0,
                timestamp_period_ns: 0.0,
                max_passes: clamped_passes,
                used_passes: 0,
                pass_labels: Vec::new(),
            };
        }
        let query_count = clamped_passes.saturating_mul(2);
        let buf_bytes = u64::from(query_count) * 8;
        let query_set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("ae_ui_timestamp_query_set"),
            ty: wgpu::QueryType::Timestamp,
            count: query_count,
        });
        let resolve_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ae_ui_timestamp_resolve"),
            size: buf_bytes,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let make_readback = |label| {
            Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: buf_bytes,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }))
        };
        Self {
            query_set: Some(query_set),
            resolve_buffer: Some(resolve_buffer),
            readback_buffers: [
                make_readback("ae_ui_timestamp_readback_0"),
                make_readback("ae_ui_timestamp_readback_1"),
            ],
            readback_states,
            readback_pass_counts: [0; READBACK_SLOTS],
            readback_cursor: 0,
            pending_copy_slot: None,
            last_elapsed_ms: 0.0,
            timestamp_period_ns: queue.get_timestamp_period(),
            max_passes: clamped_passes,
            used_passes: 0,
            pass_labels: Vec::with_capacity(clamped_passes as usize),
        }
    }

    /// Returns `true` when hardware timestamp queries are active on the bound device.
    #[must_use]
    pub const fn is_supported(&self) -> bool {
        self.query_set.is_some()
    }

    /// Returns the most recently read-back GPU duration in milliseconds (`0.0` until ready).
    #[must_use]
    pub const fn last_elapsed_ms(&self) -> f64 {
        self.last_elapsed_ms
    }

    /// Returns the adapter's nanosecond duration per timestamp tick.
    #[must_use]
    pub const fn timestamp_period_ns(&self) -> f32 {
        self.timestamp_period_ns
    }

    /// Returns labels recorded during the active frame.
    #[must_use]
    pub fn pass_labels(&self) -> &[&'static str] {
        &self.pass_labels
    }

    /// Polls completed async staging buffers, updating [`Self::last_elapsed_ms`], and resets
    /// per-frame query counters without reallocating GPU resources.
    pub fn reset_frame(&mut self) {
        self.poll_readbacks();
        self.used_passes = 0;
        self.pass_labels.clear();
        self.pending_copy_slot = None;
    }

    /// Reads completed timestamp staging slots without blocking the GPU queue.
    pub fn poll_readbacks(&mut self) {
        for idx in 0..READBACK_SLOTS {
            let state = self.readback_states[idx].load(Ordering::Acquire);
            if state == SLOT_READY_OK {
                if let Some(buf) = self.readback_buffers[idx].as_ref() {
                    let mapped_passes = self.readback_pass_counts[idx].min(self.max_passes);
                    let slice_bytes = (u64::from(mapped_passes.max(1)) * 16).min(buf.size());
                    if let Ok(view) = buf.slice(0..slice_bytes).get_mapped_range() {
                        let pass_count = (view.len() / 16).min(mapped_passes as usize);
                        let mut total_ms = 0.0_f64;
                        for pass_idx in 0..pass_count {
                            let off = pass_idx * 16;
                            if let (Ok(s), Ok(e)) = (
                                view[off..off + 8].try_into(),
                                view[off + 8..off + 16].try_into(),
                            ) {
                                total_ms += compute_elapsed_ms(
                                    u64::from_le_bytes(s),
                                    u64::from_le_bytes(e),
                                    self.timestamp_period_ns,
                                );
                            }
                        }
                        if pass_count > 0 {
                            self.last_elapsed_ms = total_ms;
                        }
                    }
                    buf.unmap();
                }
                self.readback_states[idx].store(SLOT_IDLE, Ordering::Release);
            } else if state == SLOT_READY_ERR {
                self.readback_states[idx].store(SLOT_IDLE, Ordering::Release);
            }
        }
    }

    /// Writes a pass-start timestamp into the next query slot if supported and within capacity.
    ///
    /// Returns the pass slot index to pass into [`Self::end_pass`], or `None` when disabled/full.
    pub fn begin_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        label: &'static str,
    ) -> Option<u32> {
        let query_set = self.query_set.as_ref()?;
        if self.used_passes >= self.max_passes {
            return None;
        }
        let slot = self.used_passes;
        self.used_passes += 1;
        self.pass_labels.push(label);
        encoder.write_timestamp(query_set, slot * 2);
        Some(slot)
    }

    /// Writes the matching pass-end timestamp for `slot`.
    pub fn end_pass(&self, encoder: &mut wgpu::CommandEncoder, slot: u32) {
        if let Some(query_set) = self.query_set.as_ref()
            && slot < self.used_passes
        {
            encoder.write_timestamp(query_set, slot * 2 + 1);
        }
    }

    /// Resolves recorded timestamp pairs and copies the leading span into the next idle readback
    /// buffer when available.
    pub fn resolve(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let (Some(query_set), Some(resolve_buffer)) =
            (self.query_set.as_ref(), self.resolve_buffer.as_ref())
        else {
            return;
        };
        if self.used_passes == 0 {
            return;
        }
        encoder.resolve_query_set(query_set, 0..self.used_passes * 2, resolve_buffer, 0);
        let slot_idx = self.readback_cursor % READBACK_SLOTS;
        if self.readback_states[slot_idx].load(Ordering::Acquire) == SLOT_IDLE
            && let Some(readback) = self.readback_buffers[slot_idx].as_ref()
        {
            let copy_bytes = (u64::from(self.used_passes) * 16).min(readback.size());
            encoder.copy_buffer_to_buffer(resolve_buffer, 0, readback, 0, copy_bytes);
            self.pending_copy_slot = Some((slot_idx, self.used_passes));
            self.readback_cursor = self.readback_cursor.wrapping_add(1);
        }
    }

    /// Starts non-blocking `map_async(Read)` for the staging buffer copied in [`Self::resolve`].
    ///
    /// Must be invoked after the enclosing command buffer is submitted to the GPU queue.
    pub fn begin_async_readback(&mut self) {
        let Some((slot_idx, pass_count)) = self.pending_copy_slot.take() else {
            return;
        };
        let Some(readback) = self.readback_buffers[slot_idx].as_ref() else {
            return;
        };
        let map_bytes = (u64::from(pass_count.max(1)) * 16).min(readback.size());
        self.readback_pass_counts[slot_idx] = pass_count;
        self.readback_states[slot_idx].store(SLOT_MAPPING, Ordering::Release);
        let state_ref = Arc::clone(&self.readback_states[slot_idx]);
        readback
            .slice(0..map_bytes)
            .map_async(wgpu::MapMode::Read, move |res| {
                let next = if res.is_ok() {
                    SLOT_READY_OK
                } else {
                    SLOT_READY_ERR
                };
                state_ref.store(next, Ordering::Release);
            });
    }
}

/// Computes total live UI VRAM footprint across dynamic vertex/index/uniform buffers and both
/// RGBA8 glyph atlases.
pub(crate) fn estimate_renderer_vram_bytes(
    vertex_bytes: u64,
    index_bytes: u64,
    uniform_bytes: u64,
    bitmap_extent: [u32; 2],
    msdf_extent: [u32; 2],
) -> u64 {
    vertex_bytes
        .saturating_add(index_bytes)
        .saturating_add(uniform_bytes)
        .saturating_add(u64::from(bitmap_extent[0]) * u64::from(bitmap_extent[1]) * 4)
        .saturating_add(u64::from(msdf_extent[0]) * u64::from(msdf_extent[1]) * 4)
}

/// Cohesive per-renderer state tracking GPU timestamps, per-frame atlas eviction deltas,
/// VRAM footprint estimates, and [`UiBudgetWarning`] diagnostics.
pub(crate) struct UiFrameBudgetTracker {
    pub(crate) profiler: UiGpuTimestampProfiler,
    pub(crate) warnings: Vec<UiBudgetWarning>,
    pub(crate) last_vram_bytes: u64,
    prev_atlas_evictions: u64,
}

impl UiFrameBudgetTracker {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            profiler: UiGpuTimestampProfiler::new(device, queue, DEFAULT_MAX_PROFILED_PASSES),
            warnings: Vec::new(),
            last_vram_bytes: 0,
            prev_atlas_evictions: 0,
        }
    }

    pub(crate) fn evaluate_frame(
        &mut self,
        tier: UiQualityTier,
        draw_calls: u32,
        total_atlas_evictions: u64,
        vram_bytes: u64,
    ) {
        let delta_evictions = total_atlas_evictions.saturating_sub(self.prev_atlas_evictions);
        self.prev_atlas_evictions = total_atlas_evictions;
        self.last_vram_bytes = vram_bytes;
        let sample = UiBudgetFrameSample {
            tier,
            gpu_frame_ms: self.profiler.last_elapsed_ms(),
            draw_calls,
            atlas_evictions: delta_evictions.min(u64::from(u32::MAX)) as u32,
            vram_bytes,
        };
        let thresholds = UiBudgetThresholds::default_for(tier);
        self.warnings = evaluate_ui_budget(&sample, &thresholds);
        for warning in &self.warnings {
            log::warn!("UI budget warning: {}", warning.message);
        }
    }
}

/// Frame budget ceilings enforced for one [`UiQualityTier`].
///
/// Reuses [`UiQualityProfile::screen_preload_vram_budget_bytes`] so VRAM limits live in one
/// authoritative definition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiBudgetThresholds {
    /// Quality tier associated with these ceilings.
    pub tier: UiQualityTier,
    /// Maximum allowed GPU UI frame duration in milliseconds.
    pub max_gpu_frame_ms: f64,
    /// Maximum allowed UI draw calls per frame.
    pub max_draw_calls: u32,
    /// Maximum tolerated glyph atlas evictions within a single frame.
    pub max_atlas_evictions_per_frame: u32,
    /// Maximum allowed UI VRAM budget in bytes.
    pub max_vram_bytes: u64,
}

impl UiBudgetThresholds {
    /// Returns deterministic built-in budget thresholds for `tier`.
    #[must_use]
    pub const fn default_for(tier: UiQualityTier) -> Self {
        let vram = UiQualityProfile::default_for(tier).screen_preload_vram_budget_bytes;
        match tier {
            UiQualityTier::Low => Self {
                tier,
                max_gpu_frame_ms: 2.5,
                max_draw_calls: 24,
                max_atlas_evictions_per_frame: 4,
                max_vram_bytes: vram,
            },
            UiQualityTier::Medium => Self {
                tier,
                max_gpu_frame_ms: 4.0,
                max_draw_calls: 64,
                max_atlas_evictions_per_frame: 8,
                max_vram_bytes: vram,
            },
            UiQualityTier::High => Self {
                tier,
                max_gpu_frame_ms: 6.0,
                max_draw_calls: 128,
                max_atlas_evictions_per_frame: 16,
                max_vram_bytes: vram,
            },
            UiQualityTier::Ultra => Self {
                tier,
                max_gpu_frame_ms: 8.0,
                max_draw_calls: 256,
                max_atlas_evictions_per_frame: 32,
                max_vram_bytes: vram,
            },
        }
    }
}

/// Measured per-frame UI performance counters fed into [`evaluate_ui_budget`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiBudgetFrameSample {
    /// Active quality tier during measurement.
    pub tier: UiQualityTier,
    /// Measured GPU execution time in milliseconds.
    pub gpu_frame_ms: f64,
    /// Total UI draw calls emitted during the frame.
    pub draw_calls: u32,
    /// Number of glyph atlas evictions performed during the frame.
    pub atlas_evictions: u32,
    /// Total live UI VRAM footprint in bytes.
    pub vram_bytes: u64,
}

/// Category of performance budget violation reported by [`evaluate_ui_budget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiBudgetWarningKind {
    /// GPU frame time exceeded [`UiBudgetThresholds::max_gpu_frame_ms`].
    GpuTimeExceeded,
    /// Draw call count exceeded [`UiBudgetThresholds::max_draw_calls`].
    DrawCallExceeded,
    /// Atlas eviction rate exceeded [`UiBudgetThresholds::max_atlas_evictions_per_frame`].
    AtlasEvictionSpike,
    /// VRAM consumption exceeded [`UiBudgetThresholds::max_vram_bytes`].
    VramBudgetExceeded,
}

/// Actionable warning emitted whenever a UI frame breaches its tier budget.
#[derive(Debug, Clone, PartialEq)]
pub struct UiBudgetWarning {
    /// Specific metric category that breached budget.
    pub kind: UiBudgetWarningKind,
    /// Active quality tier evaluated.
    pub tier: UiQualityTier,
    /// Observed measured value.
    pub observed: f64,
    /// Configured budget limit.
    pub limit: f64,
    /// Human-readable summary message.
    pub message: String,
}

/// Evaluates `sample` against `thresholds`, returning one [`UiBudgetWarning`] per violated metric.
#[must_use]
pub fn evaluate_ui_budget(
    sample: &UiBudgetFrameSample,
    thresholds: &UiBudgetThresholds,
) -> Vec<UiBudgetWarning> {
    let mut warnings = Vec::new();
    if sample.gpu_frame_ms.is_finite()
        && thresholds.max_gpu_frame_ms.is_finite()
        && sample.gpu_frame_ms > thresholds.max_gpu_frame_ms
    {
        warnings.push(UiBudgetWarning {
            kind: UiBudgetWarningKind::GpuTimeExceeded,
            tier: sample.tier,
            observed: sample.gpu_frame_ms,
            limit: thresholds.max_gpu_frame_ms,
            message: format!(
                "UI GPU time {:.2}ms exceeded {:?} budget {:.2}ms",
                sample.gpu_frame_ms, sample.tier, thresholds.max_gpu_frame_ms
            ),
        });
    }
    if sample.draw_calls > thresholds.max_draw_calls {
        warnings.push(UiBudgetWarning {
            kind: UiBudgetWarningKind::DrawCallExceeded,
            tier: sample.tier,
            observed: f64::from(sample.draw_calls),
            limit: f64::from(thresholds.max_draw_calls),
            message: format!(
                "UI draw calls {} exceeded {:?} budget {}",
                sample.draw_calls, sample.tier, thresholds.max_draw_calls
            ),
        });
    }
    if sample.atlas_evictions > thresholds.max_atlas_evictions_per_frame {
        warnings.push(UiBudgetWarning {
            kind: UiBudgetWarningKind::AtlasEvictionSpike,
            tier: sample.tier,
            observed: f64::from(sample.atlas_evictions),
            limit: f64::from(thresholds.max_atlas_evictions_per_frame),
            message: format!(
                "UI atlas evictions {} exceeded {:?} budget {}",
                sample.atlas_evictions, sample.tier, thresholds.max_atlas_evictions_per_frame
            ),
        });
    }
    if sample.vram_bytes > thresholds.max_vram_bytes {
        warnings.push(UiBudgetWarning {
            kind: UiBudgetWarningKind::VramBudgetExceeded,
            tier: sample.tier,
            observed: sample.vram_bytes as f64,
            limit: thresholds.max_vram_bytes as f64,
            message: format!(
                "UI VRAM {} bytes exceeded {:?} budget {} bytes",
                sample.vram_bytes, sample.tier, thresholds.max_vram_bytes
            ),
        });
    }
    warnings
}
