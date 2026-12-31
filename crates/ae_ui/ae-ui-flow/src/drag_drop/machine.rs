// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-player UI Drag-and-Drop state machine emitting `DragStart`, `DragOver`, `DragLeave`,
//! `Drop`, and `DragCancel` lifecycle events paired with audio/haptic [`UiFeedbackEvent`]s.

use crate::layers::LocalPlayerId;
use ae_ecs::{Entity, World};
use ae_plugin_api::AssetGuid;
use ae_ui_core::traits::{UiFeedbackEvent, UiFeedbackQueue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Default pointer excursion threshold in logical pixels before press becomes an active drag.
pub const DEFAULT_DRAG_THRESHOLD_PX: f32 = 6.0;

/// Payload kind carried inside [`UiDragPayload`] across inventory slots, windows, or assets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiDragPayloadKind {
    /// Reference to a source ECS entity (e.g., hotbar item slot or window widget).
    EntityRef {
        /// Entity raw bits identifier.
        entity_bits: u64,
    },
    /// Reference to an asset handle (e.g., dragged item template or texture).
    Asset(AssetGuid),
    /// Generic numeric item/entry key scoped by semantic category tag.
    Item {
        /// Domain/inventory tag (e.g., `"equipment"`, `"spell"`, `"card"`).
        category: String,
        /// Application item/record identifier.
        item_id: u64,
    },
    /// UTF-8 plain text snippet dragged from text buffers.
    Text(String),
    /// Arbitrary typed byte payload identified by MIME/schema `tag`.
    Custom {
        /// Type/schema discriminator tag.
        tag: String,
        /// Encoded payload bytes.
        bytes: Vec<u8>,
    },
}

/// Complete drag operation descriptor carried cleanly through `DragStart`/`Over`/`Drop`/`Cancel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiDragPayload {
    /// Origin widget entity that initiated the drag.
    pub source_entity: Entity,
    /// Structured drag payload kind.
    pub kind: UiDragPayloadKind,
    /// Human-readable ghost preview label or MIME category.
    pub label: String,
    /// Tag matched against [`UiDropAcceptance::accepted_tags`] (`""` matches wildcard targets).
    pub tag: String,
}

/// ECS drop-target filter component specifying which drag tags are accepted.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiDropAcceptance {
    /// Permitted payload tags (`empty` accepts every tag unless `reject_self` triggers).
    pub accepted_tags: Vec<String>,
    /// Rejects dropping directly onto the drag source entity itself (default `true`).
    pub reject_self: bool,
}

impl UiDropAcceptance {
    /// Returns `true` if `target` allows accepting `payload` under configured tag and self rules.
    #[must_use]
    pub fn accepts(&self, target: Entity, payload: &UiDragPayload) -> bool {
        if self.reject_self && target == payload.source_entity {
            return false;
        }
        self.accepted_tags.is_empty() || self.accepted_tags.iter().any(|t| t == &payload.tag)
    }
}

/// Cause recorded when an active drag operation aborts via [`UiDragEvent::DragCancel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiDragCancelReason {
    /// User pressed `Escape` or UI `Cancel` mid-drag.
    EscapeOrCancel,
    /// Pointer/touch focus was lost (`TouchPhase::Cancelled` or window blur).
    PointerLost,
    /// Drag source entity despawned or disabled before drop.
    SourceDespawned,
    /// Pointer released over empty space or an unaccepting target slot.
    InvalidDropTarget,
}

/// Lifecycle transition event emitted by [`UiDragDropController`].
#[derive(Debug, Clone, PartialEq)]
pub enum UiDragEvent {
    /// Pointer traveled past `drag_threshold_px`; drag ghost becomes active.
    DragStart {
        /// Owning local player ID.
        player: LocalPlayerId,
        /// Origin widget entity.
        source: Entity,
        /// Starting logical coordinates `[x, y]`.
        pointer: [f32; 2],
    },
    /// Active drag ghost entered or continues hovering `target`.
    DragOver {
        /// Owning local player ID.
        player: LocalPlayerId,
        /// Hovered target entity.
        target: Entity,
        /// Current pointer coordinates `[x, y]`.
        pointer: [f32; 2],
        /// `true` when `target` accepts the dragged payload.
        accepted: bool,
    },
    /// Active drag ghost moved off `previous_target`.
    DragLeave {
        /// Owning local player ID.
        player: LocalPlayerId,
        /// Previously hovered target entity.
        previous_target: Entity,
    },
    /// Pointer released over an accepting `target` slot.
    Drop {
        /// Owning local player ID.
        player: LocalPlayerId,
        /// Source entity that originated the drag.
        source: Entity,
        /// Target slot entity receiving the drop.
        target: Entity,
        /// Drop release coordinates `[x, y]`.
        pointer: [f32; 2],
    },
    /// Drag session terminated without a valid drop.
    DragCancel {
        /// Owning local player ID.
        player: LocalPlayerId,
        /// Source entity that originated the drag.
        source: Entity,
        /// Cancellation cause.
        reason: UiDragCancelReason,
    },
}

/// Active press/drag ghost session tracked per [`LocalPlayerId`].
#[derive(Debug, Clone, PartialEq)]
pub struct UiDragSession {
    /// Dragged item/entity payload.
    pub payload: UiDragPayload,
    /// Logical coordinates where primary press began.
    pub start_pointer: [f32; 2],
    /// Latest pointer coordinates (`ghost` follow position).
    pub current_pointer: [f32; 2],
    /// Minimum pixel excursion before promoting from pending press to active drag.
    pub threshold_px: f32,
    /// `true` once [`UiDragEvent::DragStart`] fired.
    pub started: bool,
    /// Target entity currently hovered underneath the drag ghost, if any.
    pub hovered_target: Option<Entity>,
    /// Whether [`Self::hovered_target`] currently accepts [`Self::payload`].
    pub target_accepted: bool,
}

/// Per-player Drag-and-Drop coordinator emitting `DragStart`/`Over`/`Leave`/`Drop`/`Cancel` and
/// synchronizing audio/haptic cues into [`UiFeedbackQueue`].
#[derive(Debug, Clone, Default)]
pub struct UiDragDropController {
    sessions: BTreeMap<LocalPlayerId, UiDragSession>,
}

impl UiDragDropController {
    /// Creates an empty [`UiDragDropController`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` when `player` currently owns an active drag session.
    #[must_use]
    pub fn has_session(&self, player: LocalPlayerId) -> bool {
        self.sessions.contains_key(&player)
    }

    /// Drops drag sessions whose `source_entity` is despawned and clears `hovered_target` pointers
    /// referencing despawned entities, preserving sessions owned by surviving persistent HUDs.
    pub fn prune_despawned_entities(&mut self, world: &World) -> usize {
        let mut pruned = 0usize;
        let before_sessions = self.sessions.len();
        self.sessions
            .retain(|_, session| world.contains(session.payload.source_entity));
        pruned += before_sessions - self.sessions.len();
        for session in self.sessions.values_mut() {
            if let Some(target) = session.hovered_target
                && !world.contains(target)
            {
                session.hovered_target = None;
                session.target_accepted = false;
                pruned += 1;
            }
        }
        pruned
    }

    /// Borrows the live session (pending threshold or active ghost) for `player`.
    #[must_use]
    pub fn session(&self, player: LocalPlayerId) -> Option<&UiDragSession> {
        self.sessions.get(&player)
    }

    /// Returns `true` when `player` currently has an active ghost drag (`started == true`).
    #[must_use]
    pub fn is_dragging(&self, player: LocalPlayerId) -> bool {
        self.sessions.get(&player).is_some_and(|s| s.started)
    }

    /// Arms a potential drag session on primary pointer press at `pointer`.
    ///
    /// Ignores non-finite coordinates safely.
    pub fn begin_press(
        &mut self,
        player: LocalPlayerId,
        payload: UiDragPayload,
        pointer: [f32; 2],
        threshold_px: Option<f32>,
    ) {
        if !pointer[0].is_finite() || !pointer[1].is_finite() {
            return;
        }
        let threshold = threshold_px
            .filter(|t| t.is_finite() && *t >= 0.0)
            .unwrap_or(DEFAULT_DRAG_THRESHOLD_PX);
        self.sessions.insert(
            player,
            UiDragSession {
                payload,
                start_pointer: pointer,
                current_pointer: pointer,
                threshold_px: threshold,
                started: false,
                hovered_target: None,
                target_accepted: false,
            },
        );
    }

    /// Updates pointer coordinates during an armed/active drag, emitting `DragStart`, `DragLeave`,
    /// `DragOver`, and [`UiFeedbackEvent`] cues cleanly.
    pub fn update_pointer(
        &mut self,
        player: LocalPlayerId,
        pointer: [f32; 2],
        hovered_target: Option<Entity>,
        mut target_accepts: impl FnMut(Entity, &UiDragPayload) -> bool,
        events: &mut Vec<UiDragEvent>,
        feedback: &mut UiFeedbackQueue,
    ) {
        if !pointer[0].is_finite() || !pointer[1].is_finite() {
            return;
        }
        let Some(session) = self.sessions.get_mut(&player) else {
            return;
        };
        session.current_pointer = pointer;

        if !session.started {
            let dx = pointer[0] - session.start_pointer[0];
            let dy = pointer[1] - session.start_pointer[1];
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < session.threshold_px {
                return;
            }
            session.started = true;
            events.push(UiDragEvent::DragStart {
                player,
                source: session.payload.source_entity,
                pointer,
            });
            feedback.push(UiFeedbackEvent::PlaySound {
                asset_guid: None,
                cue: "ui.drag.start".to_string(),
                volume: 0.5,
            });
            feedback.push(UiFeedbackEvent::HapticPulse {
                player_index: player.0,
                intensity: 0.25,
                duration_ms: 20,
            });
        }

        if let Some(prev) = session.hovered_target
            && Some(prev) != hovered_target
        {
            events.push(UiDragEvent::DragLeave {
                player,
                previous_target: prev,
            });
        }

        session.hovered_target = hovered_target;
        if let Some(target) = hovered_target {
            let accepted = target_accepts(target, &session.payload);
            session.target_accepted = accepted;
            events.push(UiDragEvent::DragOver {
                player,
                target,
                pointer,
                accepted,
            });
        } else {
            session.target_accepted = false;
        }
    }

    /// Completes the press/drag on pointer release: returns `Some(UiDragPayload)` on successful
    /// `Drop`, or `None` after clearing pre-threshold presses or emitting `DragCancel`.
    pub fn release_pointer(
        &mut self,
        player: LocalPlayerId,
        mut target_accepts: impl FnMut(Entity, &UiDragPayload) -> bool,
        events: &mut Vec<UiDragEvent>,
        feedback: &mut UiFeedbackQueue,
    ) -> Option<(Entity, UiDragPayload)> {
        let session = self.sessions.remove(&player)?;
        if !session.started {
            return None;
        }

        if let Some(target) = session.hovered_target
            && target_accepts(target, &session.payload)
        {
            events.push(UiDragEvent::Drop {
                player,
                source: session.payload.source_entity,
                target,
                pointer: session.current_pointer,
            });
            feedback.push(UiFeedbackEvent::PlaySound {
                asset_guid: None,
                cue: "ui.drag.drop".to_string(),
                volume: 0.65,
            });
            feedback.push(UiFeedbackEvent::HapticPulse {
                player_index: player.0,
                intensity: 0.5,
                duration_ms: 35,
            });
            return Some((target, session.payload));
        }

        if let Some(prev) = session.hovered_target {
            events.push(UiDragEvent::DragLeave {
                player,
                previous_target: prev,
            });
        }
        events.push(UiDragEvent::DragCancel {
            player,
            source: session.payload.source_entity,
            reason: UiDragCancelReason::InvalidDropTarget,
        });
        feedback.push(UiFeedbackEvent::PlaySound {
            asset_guid: None,
            cue: "ui.drag.cancel".to_string(),
            volume: 0.45,
        });
        None
    }

    /// Cancels an active or armed drag session explicitly (e.g., on `Escape` or focus loss).
    pub fn cancel(
        &mut self,
        player: LocalPlayerId,
        reason: UiDragCancelReason,
        events: &mut Vec<UiDragEvent>,
        feedback: &mut UiFeedbackQueue,
    ) {
        let Some(session) = self.sessions.remove(&player) else {
            return;
        };
        if !session.started {
            return;
        }
        if let Some(prev) = session.hovered_target {
            events.push(UiDragEvent::DragLeave {
                player,
                previous_target: prev,
            });
        }
        events.push(UiDragEvent::DragCancel {
            player,
            source: session.payload.source_entity,
            reason,
        });
        feedback.push(UiFeedbackEvent::PlaySound {
            asset_guid: None,
            cue: "ui.drag.cancel".to_string(),
            volume: 0.45,
        });
    }

    /// Cancels any active drag session whose source entity no longer exists in `world`.
    pub fn reconcile_alive(
        &mut self,
        world: &World,
        events: &mut Vec<UiDragEvent>,
        feedback: &mut UiFeedbackQueue,
    ) {
        let dead_players: Vec<LocalPlayerId> = self
            .sessions
            .iter()
            .filter_map(|(&player, s)| (!world.contains(s.payload.source_entity)).then_some(player))
            .collect();
        for player in dead_players {
            self.cancel(
                player,
                UiDragCancelReason::SourceDespawned,
                events,
                feedback,
            );
        }
    }
}
