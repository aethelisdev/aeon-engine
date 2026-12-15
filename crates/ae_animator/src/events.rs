// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Chronological animation event sweep, open-window tracking, curve accumulation, and warp checks.

use crate::compiled::{CompiledAnimEvent, CompiledAnimEventWindow};
use crate::curves::{CompiledFloatCurve, CompiledWarpWindow};
use crate::output::{ActiveWarpWindow, CurveSample, EventDispatch, EventPhase};

const MAX_SWEEP_LOOPS_PER_TICK: usize = 8;

/// Input descriptor governing a chronological event and window sweep step.
#[derive(Debug, Clone, Copy)]
pub struct EventSweepSpec<'a> {
    /// Compiled point events sorted ascending by `normalized_time`.
    pub events: &'a [CompiledAnimEvent],
    /// Compiled event windows sorted ascending by `start_norm`.
    pub windows: &'a [CompiledAnimEventWindow],
    /// Normalized clip timestamp at step start (`[0.0, 1.0]`).
    pub prev_norm: f32,
    /// Non-negative normalized playback advance during this step.
    pub delta_norm: f32,
    /// Whether playback wraps back to `0.0` at `1.0`.
    pub looping: bool,
    /// When `true`, boundary events at `prev_norm` fire inclusively.
    pub is_first_tick: bool,
}

/// Emits `WindowEnd` for every currently open event window and resets `open_flags`.
pub fn close_open_windows(
    windows: &[CompiledAnimEventWindow],
    open_flags: &mut [bool],
    out_events: &mut Vec<EventDispatch>,
) {
    for (win, open) in windows.iter().zip(open_flags.iter_mut()) {
        if *open {
            out_events.push(EventDispatch {
                event_id: win.event_id,
                phase: EventPhase::WindowEnd,
                float_val: win.float_val,
                int_val: win.int_val,
            });
            *open = false;
        }
    }
}

/// Sweeps point events and windowed events chronologically across `[prev_norm, prev_norm + delta_norm]`
/// for forward or backward (`delta_norm < 0.0`) playback.
///
/// Guarantees that even under LOD frame skipping (`update_interval > 1`) or multi-loop deltas,
/// events and `WindowStart` / `WindowTick` / `WindowEnd` transitions fire in playback order
/// without unbounded iteration on pathological `dt`.
pub fn sweep_events_and_windows(
    spec: &EventSweepSpec<'_>,
    open_flags: &mut Vec<bool>,
    out_events: &mut Vec<EventDispatch>,
) {
    let events = spec.events;
    let windows = spec.windows;
    if open_flags.len() != windows.len() {
        open_flags.resize(windows.len(), false);
    }
    let start = if spec.prev_norm.is_finite() {
        spec.prev_norm.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let signed_delta = if spec.delta_norm.is_finite() {
        spec.delta_norm
    } else {
        0.0
    };
    if signed_delta < 0.0 {
        sweep_events_and_windows_reverse(spec, start, -signed_delta, open_flags, out_events);
        return;
    }
    let delta = signed_delta;
    if delta == 0.0 && !spec.is_first_tick {
        emit_active_window_ticks(windows, open_flags, out_events);
        return;
    }

    let raw_end = start + delta;
    if !spec.looping || raw_end < 1.0 {
        let clamped_end = raw_end.min(1.0);
        sweep_single_interval(
            events,
            windows,
            start,
            clamped_end,
            spec.is_first_tick,
            open_flags,
            out_events,
        );
        return;
    }

    // Complete tail of the current loop [start, 1.0].
    sweep_single_interval(
        events,
        windows,
        start,
        1.0,
        spec.is_first_tick,
        open_flags,
        out_events,
    );
    close_open_windows(windows, open_flags, out_events);

    let remaining = raw_end - 1.0;
    let whole_wraps = (remaining.floor() as usize).min(MAX_SWEEP_LOOPS_PER_TICK);
    for _ in 0..whole_wraps {
        sweep_single_interval(events, windows, 0.0, 1.0, true, open_flags, out_events);
        close_open_windows(windows, open_flags, out_events);
    }

    let final_norm = remaining.fract();
    sweep_single_interval(
        events, windows, 0.0, final_norm, true, open_flags, out_events,
    );
}

fn emit_active_window_ticks(
    windows: &[CompiledAnimEventWindow],
    open_flags: &[bool],
    out_events: &mut Vec<EventDispatch>,
) {
    for (win, &open) in windows.iter().zip(open_flags.iter()) {
        if open {
            out_events.push(EventDispatch {
                event_id: win.event_id,
                phase: EventPhase::WindowTick,
                float_val: win.float_val,
                int_val: win.int_val,
            });
        }
    }
}

fn sweep_single_interval(
    events: &[CompiledAnimEvent],
    windows: &[CompiledAnimEventWindow],
    from: f32,
    to: f32,
    inclusive_start: bool,
    open_flags: &mut [bool],
    out_events: &mut Vec<EventDispatch>,
) {
    let mut ev_idx = 0usize;
    let mut win_idx = 0usize;

    // Emit window ends and starts interleaved with point events sorted chronologically.
    while ev_idx < events.len() || win_idx < windows.len() {
        let next_ev_t = events
            .get(ev_idx)
            .map_or(f32::INFINITY, |e| e.normalized_time);
        let next_win_t = windows.get(win_idx).map_or(f32::INFINITY, |w| w.start_norm);

        if next_ev_t <= next_win_t {
            let ev = events[ev_idx];
            ev_idx += 1;
            let crossed = if inclusive_start {
                ev.normalized_time >= from && ev.normalized_time <= to
            } else {
                ev.normalized_time > from && ev.normalized_time <= to
            };
            if crossed {
                out_events.push(EventDispatch {
                    event_id: ev.event_id,
                    phase: EventPhase::Point,
                    float_val: ev.float_val,
                    int_val: ev.int_val,
                });
            }
        } else {
            let win = windows[win_idx];
            let open = &mut open_flags[win_idx];
            win_idx += 1;
            step_single_window(&win, from, to, inclusive_start, open, out_events);
        }
    }
}

fn step_single_window(
    win: &CompiledAnimEventWindow,
    from: f32,
    to: f32,
    inclusive_start: bool,
    is_open: &mut bool,
    out_events: &mut Vec<EventDispatch>,
) {
    if *is_open {
        if to >= win.end_norm {
            out_events.push(EventDispatch {
                event_id: win.event_id,
                phase: EventPhase::WindowEnd,
                float_val: win.float_val,
                int_val: win.int_val,
            });
            *is_open = false;
        } else {
            out_events.push(EventDispatch {
                event_id: win.event_id,
                phase: EventPhase::WindowTick,
                float_val: win.float_val,
                int_val: win.int_val,
            });
        }
        return;
    }

    let entered = if inclusive_start {
        win.start_norm <= to && from < win.end_norm
    } else {
        win.start_norm > from && win.start_norm <= to
    };
    if !entered {
        return;
    }

    out_events.push(EventDispatch {
        event_id: win.event_id,
        phase: EventPhase::WindowStart,
        float_val: win.float_val,
        int_val: win.int_val,
    });
    out_events.push(EventDispatch {
        event_id: win.event_id,
        phase: EventPhase::WindowTick,
        float_val: win.float_val,
        int_val: win.int_val,
    });

    if to >= win.end_norm {
        out_events.push(EventDispatch {
            event_id: win.event_id,
            phase: EventPhase::WindowEnd,
            float_val: win.float_val,
            int_val: win.int_val,
        });
    } else {
        *is_open = true;
    }
}

fn sweep_events_and_windows_reverse(
    spec: &EventSweepSpec<'_>,
    start: f32,
    neg_delta: f32,
    open_flags: &mut [bool],
    out_events: &mut Vec<EventDispatch>,
) {
    let raw_end = start - neg_delta;
    if !spec.looping || raw_end > 0.0 {
        let clamped_end = raw_end.max(0.0);
        sweep_single_interval_reverse(
            spec.events,
            spec.windows,
            start,
            clamped_end,
            spec.is_first_tick,
            open_flags,
            out_events,
        );
        return;
    }

    sweep_single_interval_reverse(
        spec.events,
        spec.windows,
        start,
        0.0,
        spec.is_first_tick,
        open_flags,
        out_events,
    );
    close_open_windows(spec.windows, open_flags, out_events);

    let overshoot = -raw_end;
    let whole_wraps = (overshoot.floor() as usize).min(MAX_SWEEP_LOOPS_PER_TICK);
    for _ in 0..whole_wraps {
        sweep_single_interval_reverse(
            spec.events,
            spec.windows,
            1.0,
            0.0,
            true,
            open_flags,
            out_events,
        );
        close_open_windows(spec.windows, open_flags, out_events);
    }

    let final_norm = (1.0 - overshoot.fract()).clamp(0.0, 1.0);
    sweep_single_interval_reverse(
        spec.events,
        spec.windows,
        1.0,
        final_norm,
        true,
        open_flags,
        out_events,
    );
}

fn sweep_single_interval_reverse(
    events: &[CompiledAnimEvent],
    windows: &[CompiledAnimEventWindow],
    from: f32,
    to: f32,
    inclusive_start: bool,
    open_flags: &mut [bool],
    out_events: &mut Vec<EventDispatch>,
) {
    // Emit point events in descending chronological playback order [from -> to].
    for ev in events.iter().rev() {
        let crossed = if inclusive_start {
            ev.normalized_time <= from && ev.normalized_time >= to
        } else {
            ev.normalized_time < from && ev.normalized_time >= to
        };
        if crossed {
            out_events.push(EventDispatch {
                event_id: ev.event_id,
                phase: EventPhase::Point,
                float_val: ev.float_val,
                int_val: ev.int_val,
            });
        }
    }

    for (win, open) in windows.iter().zip(open_flags.iter_mut()) {
        if *open {
            if to <= win.start_norm {
                out_events.push(EventDispatch {
                    event_id: win.event_id,
                    phase: EventPhase::WindowEnd,
                    float_val: win.float_val,
                    int_val: win.int_val,
                });
                *open = false;
            } else {
                out_events.push(EventDispatch {
                    event_id: win.event_id,
                    phase: EventPhase::WindowTick,
                    float_val: win.float_val,
                    int_val: win.int_val,
                });
            }
            continue;
        }

        let entered_rev = if inclusive_start {
            win.end_norm >= to && from > win.start_norm && from >= to
        } else {
            win.end_norm < from && win.end_norm >= to
        };
        if !entered_rev {
            continue;
        }
        out_events.push(EventDispatch {
            event_id: win.event_id,
            phase: EventPhase::WindowStart,
            float_val: win.float_val,
            int_val: win.int_val,
        });
        out_events.push(EventDispatch {
            event_id: win.event_id,
            phase: EventPhase::WindowTick,
            float_val: win.float_val,
            int_val: win.int_val,
        });
        if to <= win.start_norm {
            out_events.push(EventDispatch {
                event_id: win.event_id,
                phase: EventPhase::WindowEnd,
                float_val: win.float_val,
                int_val: win.int_val,
            });
        } else {
            *open = true;
        }
    }
}

/// Samples all `curves` at `norm_time`, accumulating weighted values into `out_curves`.
pub fn accumulate_curves(
    curves: &[CompiledFloatCurve],
    norm_time: f32,
    weight: f32,
    out_curves: &mut Vec<CurveSample>,
) {
    if weight <= 0.0 || !weight.is_finite() {
        return;
    }
    for curve in curves {
        let val = curve.sample(norm_time) * weight;
        if let Some(existing) = out_curves.iter_mut().find(|c| c.curve_id == curve.curve_id) {
            existing.value += val;
        } else {
            out_curves.push(CurveSample {
                curve_id: curve.curve_id,
                value: val,
            });
        }
    }
}

/// Emits active [`ActiveWarpWindow`] descriptors overlapping `norm_time`.
pub fn emit_active_warps(
    warps: &[CompiledWarpWindow],
    norm_time: f32,
    out_warps: &mut Vec<ActiveWarpWindow>,
) {
    for w in warps {
        if norm_time >= w.start_norm && norm_time <= w.end_norm {
            out_warps.push(ActiveWarpWindow {
                target_id: w.target_id,
                start_norm: w.start_norm,
                end_norm: w.end_norm,
                cur_norm: norm_time,
                warp_translation: w.warp_translation,
                warp_rotation: w.warp_rotation,
            });
        }
    }
}
