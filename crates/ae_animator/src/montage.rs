// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! First-class Montage system supporting named combo sections, layer slot injection, conflict
//! overlap policies, internal event windows, curves, and motion warping tracks.

use crate::asset::{AnimEventDef, AnimEventWindowDef, BlendCurve, RootMotionMode};
use crate::compiled::{CompiledAnimEvent, CompiledAnimEventWindow, CompiledAnimatorController};
use crate::curves::{
    CompiledFloatCurve, CompiledWarpWindow, FloatCurveAsset, WarpWindowAsset, evaluate_blend_curve,
};
use crate::diagnostics::{CompileDiagnostic, DiagnosticCode, DiagnosticLocation};
use crate::events::{
    EventSweepSpec, accumulate_curves, close_open_windows, emit_active_warps,
    sweep_events_and_windows,
};
use crate::ids::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, ClipSlotId, MontageId, SectionId, SlotGroupId,
    SlotId, StableClipId, StableEventId, StableMontageId, stable_guid_from_bytes,
};
use crate::output::{AnimatorEvalOutput, ClipSample, EventDispatch};
use serde::{Deserialize, Serialize};

/// Governs how a newly played montage resolves conflicts with an already-active montage on the
/// same [`SlotId`] or [`SlotGroupId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SlotOverlapPolicy {
    /// Immediately stops/blends out the active montage (emitting `WindowEnd`) and starts the new one.
    #[default]
    ReplaceAndBlendOut,
    /// Keeps the currently playing montage uninterrupted and ignores the new request.
    IgnoreIfPlaying,
    /// Enqueues the incoming montage behind the active one in FIFO order.
    Queue,
}

/// Named playback segment inside a [`MontageAsset`] (e.g. `"Attack_1"`, `"Attack_2"`, `"Recovery"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MontageSectionAsset {
    /// Human-readable section identifier.
    pub name: String,
    /// Normalized start timestamp within the montage clip `[0.0, 1.0]`.
    pub start_norm: f32,
    /// Normalized end timestamp within the montage clip `(start_norm, 1.0]`.
    pub end_norm: f32,
    /// Default section jumped to automatically when reaching `end_norm`, or `None` to end.
    pub next_section: Option<String>,
}

/// Serializable one-shot/combo montage asset compiled against a base controller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MontageAsset {
    /// Asset schema version (`<= ANIMATOR_FORMAT_VERSION`).
    pub format_version: u32,
    /// Codec discriminant.
    pub codec_id: AnimationCodecId,
    /// Persistent montage GUID.
    pub guid: StableMontageId,
    /// Editor display name.
    pub name: String,
    /// Logical clip slot GUID played by this montage.
    pub clip_slot_guid: StableClipId,
    /// Nominal montage duration in seconds (`>= 0.01`).
    pub duration_secs: f32,
    /// Layer injection slot name (e.g., `"DefaultSlot"`, `"UpperBodySlot"`).
    pub slot_name: String,
    /// Optional conflict group name shared across slots.
    pub slot_group: Option<String>,
    /// Behavior when another montage already occupies the same slot/group.
    pub overlap_policy: SlotOverlapPolicy,
    /// Default blend-in duration in seconds.
    pub blend_in_duration: f32,
    /// Blend-in easing curve.
    pub blend_in_curve: BlendCurve,
    /// Default blend-out duration in seconds.
    pub blend_out_duration: f32,
    /// Blend-out easing curve.
    pub blend_out_curve: BlendCurve,
    /// Root motion axis extraction policy.
    pub root_motion_mode: RootMotionMode,
    /// Ordered combo/branching sections.
    pub sections: Vec<MontageSectionAsset>,
    /// Point events carried inside this montage.
    pub events: Vec<AnimEventDef>,
    /// Windowed events carried inside this montage (auto-closed on cut/stop).
    pub event_windows: Vec<AnimEventWindowDef>,
    /// Custom float curves carried inside this montage.
    pub curves: Vec<FloatCurveAsset>,
    /// Motion warping windows carried inside this montage.
    pub warp_windows: Vec<WarpWindowAsset>,
}

/// Compiled section metadata inside [`CompiledMontage`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledMontageSection {
    /// Hash of the section name (`stable_guid_from_bytes`).
    pub name_hash: u64,
    /// Normalized start timestamp `[0.0, 1.0]`.
    pub start_norm: f32,
    /// Normalized end timestamp `[start_norm, 1.0]`.
    pub end_norm: f32,
    /// Next section jumped to when `end_norm` is reached, if any.
    pub next_section: Option<SectionId>,
}

/// Compiled string-free montage asset evaluated directly by [`MontagePlayer`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledMontage {
    /// Persistent montage GUID.
    pub guid: StableMontageId,
    /// Target logical clip slot index (`ClipSlotId::INVALID` when missing fallback applies).
    pub clip_slot: ClipSlotId,
    /// Montage duration in seconds.
    pub duration_secs: f32,
    /// Target layer injection slot index.
    pub slot_id: SlotId,
    /// Optional shared conflict group index.
    pub slot_group: Option<SlotGroupId>,
    /// Conflict resolution policy.
    pub overlap_policy: SlotOverlapPolicy,
    /// Default blend-in duration in seconds.
    pub blend_in_duration: f32,
    /// Blend-in curve.
    pub blend_in_curve: BlendCurve,
    /// Default blend-out duration in seconds.
    pub blend_out_duration: f32,
    /// Blend-out curve.
    pub blend_out_curve: BlendCurve,
    /// Root motion axis extraction mode.
    pub root_motion_mode: RootMotionMode,
    /// Compiled named sections.
    pub sections: Vec<CompiledMontageSection>,
    /// Sorted name-hash-to-section lookup table.
    pub section_name_hashes: Vec<(u64, SectionId)>,
    /// Compiled point events.
    pub events: Vec<CompiledAnimEvent>,
    /// Compiled windowed events.
    pub event_windows: Vec<CompiledAnimEventWindow>,
    /// Compiled float curves.
    pub curves: Vec<CompiledFloatCurve>,
    /// Compiled warp windows.
    pub warp_windows: Vec<CompiledWarpWindow>,
}

impl CompiledMontage {
    /// Compiles a [`MontageAsset`] against a base [`CompiledAnimatorController`] without panicking.
    #[must_use]
    pub fn compile(
        asset: &MontageAsset,
        controller: &CompiledAnimatorController,
    ) -> (Self, Vec<CompileDiagnostic>) {
        let mut diags = Vec::new();
        if asset.format_version > ANIMATOR_FORMAT_VERSION {
            diags.push(CompileDiagnostic::error(
                DiagnosticCode::UnsupportedFormatVersion,
                DiagnosticLocation::default(),
                format!(
                    "Montage format_version {} exceeds max",
                    asset.format_version
                ),
            ));
        }

        let clip_slot = controller
            .clip_guid_map
            .binary_search_by_key(&asset.clip_slot_guid, |(g, _)| *g)
            .ok()
            .map(|idx| controller.clip_guid_map[idx].1)
            .unwrap_or(ClipSlotId::INVALID);
        if !clip_slot.is_valid() {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::MissingClipSlot,
                DiagnosticLocation::default(),
                "Montage clip GUID missing in base controller; using fallback",
            ));
        }

        let slot_id = controller
            .find_slot_by_name(&asset.slot_name)
            .unwrap_or(SlotId(0));
        let slot_group = asset
            .slot_group
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| SlotGroupId((stable_guid_from_bytes(s.as_bytes()) & 0xFFFF_FFFF) as u32));

        let mut sections = Vec::with_capacity(asset.sections.len());
        let mut section_hashes = Vec::with_capacity(asset.sections.len());
        for (idx, sec) in asset.sections.iter().enumerate() {
            let start = sanitize_num(sec.start_norm, 0.0, &mut diags).clamp(0.0, 1.0);
            let end = sanitize_num(sec.end_norm, 1.0, &mut diags).clamp(start, 1.0);
            let name_hash = stable_guid_from_bytes(sec.name.as_bytes());
            section_hashes.push((name_hash, SectionId(idx as u32)));
            sections.push(CompiledMontageSection {
                name_hash,
                start_norm: start,
                end_norm: end,
                next_section: None,
            });
        }
        section_hashes.sort_by_key(|(h, _)| *h);
        for (idx, sec) in asset.sections.iter().enumerate() {
            if let Some(ref next_name) = sec.next_section {
                let h = stable_guid_from_bytes(next_name.as_bytes());
                if let Ok(found) = section_hashes.binary_search_by_key(&h, |(k, _)| *k) {
                    sections[idx].next_section = Some(section_hashes[found].1);
                }
            }
        }

        let mut events: Vec<CompiledAnimEvent> = asset
            .events
            .iter()
            .map(|ev| CompiledAnimEvent {
                event_id: resolve_or_hash_event(ev.guid, &ev.name, controller),
                normalized_time: sanitize_num(ev.normalized_time, 0.0, &mut diags).clamp(0.0, 1.0),
                float_val: sanitize_num(ev.float_val, 0.0, &mut diags),
                int_val: ev.int_val,
            })
            .collect();
        events.sort_by(|a, b| a.normalized_time.total_cmp(&b.normalized_time));

        let mut event_windows: Vec<CompiledAnimEventWindow> = asset
            .event_windows
            .iter()
            .map(|w| {
                let start = sanitize_num(w.start_norm, 0.0, &mut diags).clamp(0.0, 1.0);
                let end = sanitize_num(w.end_norm, start, &mut diags).clamp(start, 1.0);
                CompiledAnimEventWindow {
                    event_id: resolve_or_hash_event(w.guid, &w.name, controller),
                    start_norm: start,
                    end_norm: end,
                    float_val: sanitize_num(w.float_val, 0.0, &mut diags),
                    int_val: w.int_val,
                }
            })
            .collect();
        event_windows.sort_by(|a, b| a.start_norm.total_cmp(&b.start_norm));

        let curves = asset
            .curves
            .iter()
            .map(|c| {
                let curve_id = controller.find_curve_by_name(&c.name).unwrap_or_else(|| {
                    crate::ids::CurveId(
                        (stable_guid_from_bytes(c.name.as_bytes()) & 0xFFFF_FFFF) as u32,
                    )
                });
                let mut keys = c.keys.clone();
                keys.sort_by(|a, b| a.time_norm.total_cmp(&b.time_norm));
                CompiledFloatCurve { curve_id, keys }
            })
            .collect();

        let warp_windows = asset
            .warp_windows
            .iter()
            .map(|w| {
                let target_id = controller
                    .find_warp_target_by_name(&w.target_name)
                    .unwrap_or_else(|| {
                        crate::ids::WarpTargetId(
                            (stable_guid_from_bytes(w.target_name.as_bytes()) & 0xFFFF_FFFF) as u32,
                        )
                    });
                let start = sanitize_num(w.start_norm, 0.0, &mut diags).clamp(0.0, 1.0);
                let end = sanitize_num(w.end_norm, start, &mut diags).clamp(start, 1.0);
                CompiledWarpWindow {
                    target_id,
                    start_norm: start,
                    end_norm: end,
                    warp_translation: w.warp_translation,
                    warp_rotation: w.warp_rotation,
                }
            })
            .collect();

        let compiled = Self {
            guid: asset.guid,
            clip_slot,
            duration_secs: sanitize_num(asset.duration_secs, 1.0, &mut diags).max(0.01),
            slot_id,
            slot_group,
            overlap_policy: asset.overlap_policy,
            blend_in_duration: sanitize_num(asset.blend_in_duration, 0.1, &mut diags).max(0.0),
            blend_in_curve: asset.blend_in_curve,
            blend_out_duration: sanitize_num(asset.blend_out_duration, 0.15, &mut diags).max(0.0),
            blend_out_curve: asset.blend_out_curve,
            root_motion_mode: asset.root_motion_mode,
            sections,
            section_name_hashes: section_hashes,
            events,
            event_windows,
            curves,
            warp_windows,
        };
        (compiled, diags)
    }

    /// Resolves a [`SectionId`] by section name hash without heap allocation.
    #[must_use]
    pub fn find_section(&self, name: &str) -> Option<SectionId> {
        let h = stable_guid_from_bytes(name.as_bytes());
        let idx = self
            .section_name_hashes
            .binary_search_by_key(&h, |(k, _)| *k)
            .ok()?;
        Some(self.section_name_hashes[idx].1)
    }
}

/// Play request passed to [`MontagePlayer::play`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MontagePlayRequest {
    /// Compiled montage index into the caller's montage slice.
    pub montage_id: MontageId,
    /// Optional initial section index (defaults to start of montage `[0.0, 1.0]`).
    pub start_section: Option<SectionId>,
    /// Playback rate multiplier (`1.0` normal).
    pub play_rate: f32,
}

/// Serializable active or blending montage instance state (included in [`crate::AnimatorSnapshot`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveMontageState {
    /// Compiled montage index.
    pub montage_id: MontageId,
    /// Target slot where this montage injects.
    pub slot_id: SlotId,
    /// Optional conflict group.
    pub slot_group: Option<SlotGroupId>,
    /// Normalized clip playback position `[0.0, 1.0]`.
    pub normalized_time: f32,
    /// Playback speed multiplier.
    pub play_rate: f32,
    /// Current section index, if executing a named section.
    pub current_section: Option<SectionId>,
    /// Dynamic override map (`section_next_overrides[sec_idx]`) updated via `set_next_section`.
    pub section_next_overrides: Vec<Option<SectionId>>,
    /// Blend-in elapsed time in seconds.
    pub blend_in_elapsed: f32,
    /// Whether this montage is currently blending out.
    pub blending_out: bool,
    /// Blend-out elapsed time in seconds.
    pub blend_out_elapsed: f32,
    /// Configured blend-out duration in seconds.
    pub blend_out_duration: f32,
    /// Active open event window flags matching `CompiledMontage::event_windows`.
    pub open_windows: Vec<bool>,
    /// Tracks first evaluation frame for inclusive start sweeps.
    pub is_first_tick: bool,
}

/// Manages active, blending-out, and queued montages across layer slots.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MontagePlayer {
    /// Active and blending-out montages.
    pub active: Vec<ActiveMontageState>,
    /// FIFO queued play requests for [`SlotOverlapPolicy::Queue`].
    pub queued: Vec<MontagePlayRequest>,
}

impl MontagePlayer {
    /// Initiates playback of `req`, applying `montages[req.montage_id].overlap_policy` and closing
    /// any open event windows on interrupted montages immediately.
    pub fn play(
        &mut self,
        req: MontagePlayRequest,
        montages: &[CompiledMontage],
        out_events: &mut Vec<EventDispatch>,
    ) {
        let Some(idx) = req.montage_id.index() else {
            return;
        };
        let Some(montage) = montages.get(idx) else {
            return;
        };
        let conflict_idx = self.active.iter().position(|m| {
            !m.blending_out
                && (m.slot_id == montage.slot_id
                    || (m.slot_group.is_some() && m.slot_group == montage.slot_group))
        });

        if let Some(c_idx) = conflict_idx {
            match montage.overlap_policy {
                SlotOverlapPolicy::IgnoreIfPlaying => return,
                SlotOverlapPolicy::Queue => {
                    self.queued.push(req);
                    return;
                }
                SlotOverlapPolicy::ReplaceAndBlendOut => {
                    let prev = &mut self.active[c_idx];
                    if let Some(prev_idx) = prev.montage_id.index()
                        && let Some(prev_m) = montages.get(prev_idx)
                    {
                        close_open_windows(
                            &prev_m.event_windows,
                            &mut prev.open_windows,
                            out_events,
                        );
                    }
                    prev.blending_out = true;
                    prev.blend_out_elapsed = 0.0;
                }
            }
        }

        self.start_montage_now(req, montage);
    }

    /// Jumps active `montage_id` playback directly to `section`, closing any open event windows on
    /// the same frame via `WindowEnd`.
    pub fn jump_to_section(
        &mut self,
        montage_id: MontageId,
        section: SectionId,
        montages: &[CompiledMontage],
        out_events: &mut Vec<EventDispatch>,
    ) -> bool {
        let Some(m_idx) = montage_id.index() else {
            return false;
        };
        let Some(montage) = montages.get(m_idx) else {
            return false;
        };
        let Some(s_idx) = section.index() else {
            return false;
        };
        let Some(sec_def) = montage.sections.get(s_idx) else {
            return false;
        };
        let Some(inst) = self
            .active
            .iter_mut()
            .find(|m| m.montage_id == montage_id && !m.blending_out)
        else {
            return false;
        };

        close_open_windows(&montage.event_windows, &mut inst.open_windows, out_events);
        inst.current_section = Some(section);
        inst.normalized_time = sec_def.start_norm;
        inst.is_first_tick = true;
        true
    }

    /// Redirects which section runs after `from_section` finishes (enables combo branching).
    pub fn set_next_section(
        &mut self,
        montage_id: MontageId,
        from_section: SectionId,
        next_section: Option<SectionId>,
    ) -> bool {
        let Some(from_idx) = from_section.index() else {
            return false;
        };
        let Some(inst) = self
            .active
            .iter_mut()
            .find(|m| m.montage_id == montage_id && !m.blending_out)
        else {
            return false;
        };
        if from_idx >= inst.section_next_overrides.len() {
            return false;
        }
        inst.section_next_overrides[from_idx] = next_section;
        true
    }

    /// Stops an active montage (or starts `blend_out > 0.0`), firing `WindowEnd` for open windows.
    pub fn stop(
        &mut self,
        montage_id: MontageId,
        blend_out_override: Option<f32>,
        montages: &[CompiledMontage],
        out_events: &mut Vec<EventDispatch>,
    ) {
        for inst in &mut self.active {
            if inst.montage_id != montage_id {
                continue;
            }
            if let Some(m_idx) = inst.montage_id.index()
                && let Some(m) = montages.get(m_idx)
            {
                close_open_windows(&m.event_windows, &mut inst.open_windows, out_events);
            }
            let dur = blend_out_override
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(inst.blend_out_duration);
            inst.blend_out_duration = dur;
            inst.blending_out = true;
            inst.blend_out_elapsed = 0.0;
        }
        if let Some(pos) = self.queued.iter().position(|q| q.montage_id == montage_id) {
            self.queued.remove(pos);
        }
    }

    /// Steps all active montages targeting `filter_slot` by `dt` seconds into `out`.
    pub fn step_and_emit(
        &mut self,
        dt: f32,
        montages: &[CompiledMontage],
        layer_id: crate::ids::LayerId,
        filter_slot: SlotId,
        out: &mut AnimatorEvalOutput,
    ) -> f32 {
        let mut total_slot_weight = 0.0f32;
        let mut finished_indices = Vec::new();

        for (idx, inst) in self.active.iter_mut().enumerate() {
            if inst.slot_id != filter_slot {
                continue;
            }
            let Some(m_idx) = inst.montage_id.index() else {
                finished_indices.push(idx);
                continue;
            };
            let Some(montage) = montages.get(m_idx) else {
                finished_indices.push(idx);
                continue;
            };

            let weight = step_montage_instance(inst, montage, dt, out);
            if weight <= 0.0 && inst.blending_out {
                close_open_windows(
                    &montage.event_windows,
                    &mut inst.open_windows,
                    &mut out.events,
                );
                finished_indices.push(idx);
                continue;
            }
            if montage.clip_slot.is_valid() && weight > 0.0 {
                out.samples.push(ClipSample {
                    clip_slot: montage.clip_slot,
                    layer_id,
                    normalized_time: inst.normalized_time,
                    weight,
                    slot_id: Some(inst.slot_id),
                    root_motion_mode: montage.root_motion_mode,
                    mirror: false,
                });
                total_slot_weight += weight;
            }
        }

        for idx in finished_indices.into_iter().rev() {
            let removed_slot = self.active[idx].slot_id;
            let removed_group = self.active[idx].slot_group;
            self.active.remove(idx);

            // Launch next queued montage targeting this slot/group if any.
            if let Some(q_pos) = self.queued.iter().position(|q| {
                q.montage_id
                    .index()
                    .and_then(|mi| montages.get(mi))
                    .is_some_and(|m| {
                        m.slot_id == removed_slot
                            || (m.slot_group.is_some() && m.slot_group == removed_group)
                    })
            }) {
                let next_req = self.queued.remove(q_pos);
                if let Some(mi) = next_req.montage_id.index()
                    && let Some(m) = montages.get(mi)
                {
                    self.start_montage_now(next_req, m);
                }
            }
        }

        total_slot_weight.clamp(0.0, 1.0)
    }

    fn start_montage_now(&mut self, req: MontagePlayRequest, montage: &CompiledMontage) {
        let start_norm = req
            .start_section
            .and_then(|s| s.index())
            .and_then(|i| montage.sections.get(i))
            .map_or(0.0, |s| s.start_norm);
        let rate = if req.play_rate.is_finite() && req.play_rate > 0.0 {
            req.play_rate
        } else {
            1.0
        };
        let overrides = montage.sections.iter().map(|s| s.next_section).collect();
        self.active.push(ActiveMontageState {
            montage_id: req.montage_id,
            slot_id: montage.slot_id,
            slot_group: montage.slot_group,
            normalized_time: start_norm,
            play_rate: rate,
            current_section: req.start_section,
            section_next_overrides: overrides,
            blend_in_elapsed: 0.0,
            blending_out: false,
            blend_out_elapsed: 0.0,
            blend_out_duration: montage.blend_out_duration,
            open_windows: vec![false; montage.event_windows.len()],
            is_first_tick: true,
        });
    }
}

fn step_montage_instance(
    inst: &mut ActiveMontageState,
    montage: &CompiledMontage,
    dt: f32,
    out: &mut AnimatorEvalOutput,
) -> f32 {
    let safe_dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
    let delta_norm = (safe_dt * inst.play_rate) / montage.duration_secs.max(0.01);
    let prev = inst.normalized_time;

    let (sec_end, next_sec) = inst
        .current_section
        .and_then(|s| s.index())
        .and_then(|i| {
            let def = montage.sections.get(i)?;
            let next = inst.section_next_overrides.get(i).copied().flatten();
            Some((def.end_norm, next))
        })
        .unwrap_or((1.0, None));

    let raw_next = prev + delta_norm;
    if raw_next >= sec_end {
        sweep_events_and_windows(
            &EventSweepSpec {
                events: &montage.events,
                windows: &montage.event_windows,
                prev_norm: prev,
                delta_norm: (sec_end - prev).max(0.0),
                looping: false,
                is_first_tick: inst.is_first_tick,
            },
            &mut inst.open_windows,
            &mut out.events,
        );
        inst.is_first_tick = false;

        if let Some(target_sec) = next_sec
            && let Some(ts_idx) = target_sec.index()
            && let Some(ts_def) = montage.sections.get(ts_idx)
        {
            close_open_windows(
                &montage.event_windows,
                &mut inst.open_windows,
                &mut out.events,
            );
            inst.current_section = Some(target_sec);
            inst.normalized_time = ts_def.start_norm;
            inst.is_first_tick = true;
        } else {
            close_open_windows(
                &montage.event_windows,
                &mut inst.open_windows,
                &mut out.events,
            );
            inst.normalized_time = sec_end;
            inst.blending_out = true;
        }
    } else {
        sweep_events_and_windows(
            &EventSweepSpec {
                events: &montage.events,
                windows: &montage.event_windows,
                prev_norm: prev,
                delta_norm,
                looping: false,
                is_first_tick: inst.is_first_tick,
            },
            &mut inst.open_windows,
            &mut out.events,
        );
        inst.is_first_tick = false;
        inst.normalized_time = raw_next;
    }

    inst.blend_in_elapsed += safe_dt;
    let in_factor = if montage.blend_in_duration <= 1e-5 {
        1.0
    } else {
        evaluate_blend_curve(
            montage.blend_in_curve,
            (inst.blend_in_elapsed / montage.blend_in_duration).clamp(0.0, 1.0),
        )
    };

    let out_factor = if inst.blending_out {
        inst.blend_out_elapsed += safe_dt;
        if inst.blend_out_duration <= 1e-5 {
            0.0
        } else {
            1.0 - evaluate_blend_curve(
                montage.blend_out_curve,
                (inst.blend_out_elapsed / inst.blend_out_duration).clamp(0.0, 1.0),
            )
        }
    } else {
        1.0
    };

    let weight = (in_factor * out_factor).clamp(0.0, 1.0);
    if weight > 0.0 {
        accumulate_curves(
            &montage.curves,
            inst.normalized_time,
            weight,
            &mut out.curves,
        );
        emit_active_warps(
            &montage.warp_windows,
            inst.normalized_time,
            &mut out.warp_windows,
        );
    }
    weight
}

fn resolve_or_hash_event(
    guid: StableEventId,
    name: &str,
    controller: &CompiledAnimatorController,
) -> crate::ids::EventId {
    if let Some(found) = controller.find_event_by_name(name) {
        return found;
    }
    let raw = if guid.is_valid() {
        guid.0
    } else {
        stable_guid_from_bytes(name.as_bytes())
    };
    crate::ids::EventId((raw & 0xFFFF_FFFF) as u32)
}

fn sanitize_num(value: f32, fallback: f32, diags: &mut Vec<CompileDiagnostic>) -> f32 {
    if value.is_finite() {
        value
    } else {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::NonFiniteNumericValue,
            DiagnosticLocation::default(),
            "Non-finite numeric value inside MontageAsset; clamped",
        ));
        fallback
    }
}
