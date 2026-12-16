// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Navigation direction primitives, `Explicit`/`Automatic` link descriptors, shoulder/tab
//! directions, and analog stick `UiVirtualCursor` state.

use crate::input_routing::UiLogicalAction;
use crate::layers::{LocalPlayerId, UiLayerStack, is_node_focusable};
use ae_ecs::{Entity, World};
use ae_plugin_api::UiRect;
use ae_ui_core::layout_solver::SolvedCanvasLayout;
use serde::{Deserialize, Serialize};

/// Cardinal focus traversal direction driven by D-pad, left thumbstick, or arrow keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiNavDirection {
    /// Negative screen Y (`-Y`).
    Up,
    /// Positive screen Y (`+Y`).
    Down,
    /// Negative screen X (`-X`).
    Left,
    /// Positive screen X (`+X`).
    Right,
}

impl UiNavDirection {
    /// Returns normalized unit vector `[dx, dy]` in UI logical screen coordinates (`+Y` down).
    #[must_use]
    pub const fn unit_vector(self) -> [f32; 2] {
        match self {
            Self::Up => [0.0, -1.0],
            Self::Down => [0.0, 1.0],
            Self::Left => [-1.0, 0.0],
            Self::Right => [1.0, 0.0],
        }
    }

    /// Returns the matching [`UiLogicalAction`] for routing.
    #[must_use]
    pub const fn to_logical_action(self) -> UiLogicalAction {
        match self {
            Self::Up => UiLogicalAction::NavUp,
            Self::Down => UiLogicalAction::NavDown,
            Self::Left => UiLogicalAction::NavLeft,
            Self::Right => UiLogicalAction::NavRight,
        }
    }
}

/// Strategy governing how next directional focus candidates are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiNavMode {
    /// Ignores manual links and navigates strictly by geometric nearest-neighbor scoring.
    Automatic,
    /// Follows only explicit [`UiNavLinks`] edges; dead-ends stay on current focus.
    Explicit,
    /// Uses an explicit link when defined for that direction, falling back to geometric scan.
    #[default]
    ExplicitOrAutomatic,
}

/// Per-entity directional navigation overrides and wrapping settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiNavLinks {
    /// Resolution strategy combining explicit links and geometric search.
    pub mode: UiNavMode,
    /// Explicit focus target when pressing `Up`.
    pub up: Option<Entity>,
    /// Explicit focus target when pressing `Down`.
    pub down: Option<Entity>,
    /// Explicit focus target when pressing `Left`.
    pub left: Option<Entity>,
    /// Explicit focus target when pressing `Right`.
    pub right: Option<Entity>,
    /// Enables wrap-around across list edges when handled inside containers.
    pub wrap_around: bool,
}

impl UiNavLinks {
    /// Looks up the explicitly authored neighbor entity for `dir`, if any.
    #[must_use]
    pub const fn target_for(self, dir: UiNavDirection) -> Option<Entity> {
        match dir {
            UiNavDirection::Up => self.up,
            UiNavDirection::Down => self.down,
            UiNavDirection::Left => self.left,
            UiNavDirection::Right => self.right,
        }
    }
}

/// Shoulder/Tab navigation direction (`LB` / `Shift+Tab` vs `RB` / `Tab`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiShoulderDirection {
    /// Previous tab or preceding focusable element.
    Prev,
    /// Next tab or following focusable element.
    Next,
}

/// Outcome returned by [`step_directional_navigation`](super::step_directional_navigation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiNavStepOutcome {
    /// Focus moved cleanly onto a sibling/explicit widget entity.
    Moved(Entity),
    /// Focus was preserved unchanged (no valid candidate in that direction).
    Unchanged,
    /// Active [`UiVirtualListController`](ae_ui_core::virtual_list::UiVirtualListController) absorbed
    /// boundary overflow, scrolled item into view, rebound pooled slot, and updated focus.
    VirtualListHandled {
        /// Owning virtual list container entity.
        list_entity: Entity,
        /// Newly focused dataset item index.
        item_index: usize,
        /// Pooled visual slot entity now carrying focus.
        slot_entity: Entity,
        /// `true` when `scroll_offset` changed to bring `item_index` into view.
        scrolled: bool,
    },
}

/// Analog stick-driven virtual cursor for controller pointer emulation with radial deadzone,
/// target magnetism slowdown, and viewport bounds clamping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiVirtualCursor {
    /// Current screen-space cursor coordinates `[x, y]` in logical pixels.
    pub pos: [f32; 2],
    /// Nominal travel speed in logical pixels per second at full deflection (`550.0` default).
    pub speed_px_per_sec: f32,
    /// Radial analog stick deadzone `[0.0..0.9]` (`0.15` default).
    pub radial_deadzone: f32,
    /// Speed multiplier applied while hovering a valid focusable target (`0.45` default).
    pub hover_magnet_scale: f32,
    /// Currently hovered focusable widget underneath the virtual cursor, if any.
    pub hovered_target: Option<Entity>,
    /// Whether the virtual cursor is currently shown/active.
    pub active: bool,
}

impl Default for UiVirtualCursor {
    fn default() -> Self {
        Self {
            pos: [0.0, 0.0],
            speed_px_per_sec: 550.0,
            radial_deadzone: 0.15,
            hover_magnet_scale: 0.45,
            hovered_target: None,
            active: false,
        }
    }
}

impl UiVirtualCursor {
    /// Creates an active virtual cursor centered inside `viewport`.
    #[must_use]
    pub fn centered_in(viewport: UiRect) -> Self {
        let cx = if viewport.min_x.is_finite() && viewport.max_x.is_finite() {
            (viewport.min_x + viewport.max_x) * 0.5
        } else {
            0.0
        };
        let cy = if viewport.min_y.is_finite() && viewport.max_y.is_finite() {
            (viewport.min_y + viewport.max_y) * 0.5
        } else {
            0.0
        };
        Self {
            pos: [cx, cy],
            active: true,
            ..Default::default()
        }
    }

    /// Advances virtual cursor position using analog `stick_xy` (`[-1.0..1.0]`, `+Y` down) over
    /// `dt_sec`, clamped inside `viewport`, applying optional hover magnetism over focusables.
    pub fn step(
        &mut self,
        stick_xy: [f32; 2],
        dt_sec: f32,
        viewport: UiRect,
        hover_ctx: Option<(&World, &SolvedCanvasLayout, &UiLayerStack, LocalPlayerId)>,
    ) -> [f32; 2] {
        let dt = if dt_sec.is_finite() && dt_sec > 0.0 {
            dt_sec
        } else {
            0.0
        };
        let min_x = if viewport.min_x.is_finite() {
            viewport.min_x
        } else {
            0.0
        };
        let min_y = if viewport.min_y.is_finite() {
            viewport.min_y
        } else {
            0.0
        };
        let max_x = if viewport.max_x.is_finite() {
            viewport.max_x.max(min_x)
        } else {
            min_x
        };
        let max_y = if viewport.max_y.is_finite() {
            viewport.max_y.max(min_y)
        } else {
            min_y
        };

        let raw_x = if stick_xy[0].is_finite() {
            stick_xy[0]
        } else {
            0.0
        };
        let raw_y = if stick_xy[1].is_finite() {
            stick_xy[1]
        } else {
            0.0
        };
        let mag = (raw_x * raw_x + raw_y * raw_y).sqrt();
        let deadzone = self.radial_deadzone.clamp(0.0, 0.9);

        if mag > deadzone && mag > 1e-6 && dt > 0.0 {
            let rescaled = ((mag - deadzone) / (1.0 - deadzone)).clamp(0.0, 1.0);
            let dir_x = raw_x / mag;
            let dir_y = raw_y / mag;
            let speed = if self.speed_px_per_sec.is_finite() && self.speed_px_per_sec > 0.0 {
                self.speed_px_per_sec
            } else {
                0.0
            };
            let magnet = if self.hovered_target.is_some() {
                self.hover_magnet_scale.clamp(0.1, 1.0)
            } else {
                1.0
            };
            self.pos[0] += dir_x * rescaled * speed * magnet * dt;
            self.pos[1] += dir_y * rescaled * speed * magnet * dt;
        }

        if !self.pos[0].is_finite() {
            self.pos[0] = min_x;
        }
        if !self.pos[1].is_finite() {
            self.pos[1] = min_y;
        }
        self.pos[0] = self.pos[0].clamp(min_x, max_x);
        self.pos[1] = self.pos[1].clamp(min_y, max_y);

        self.hovered_target = match hover_ctx {
            Some((w, l, layer_stack, player)) => {
                l.ordered_entities().iter().rev().find_map(|&entity| {
                    if !layer_stack.is_entity_unblocked_for_player(w, player, entity) {
                        return None;
                    }
                    let node = l.get(entity)?;
                    (node.visible
                        && is_node_focusable(w, entity)
                        && node.hit_test_rect.contains(self.pos))
                    .then_some(entity)
                })
            }
            None => None,
        };

        self.pos
    }
}
