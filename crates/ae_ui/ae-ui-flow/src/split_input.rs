// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-local-player device ownership and split-screen input/focus isolation router (`U4.4a`).
//!
//! Ensures gamepads, keyboard/mouse, and touch pointers route strictly to their assigned
//! [`LocalPlayerId`] sub-viewport and focus slot without cross-player leakage.

use std::collections::BTreeMap;

use ae_ecs::{Entity, World};
use ae_plugin_api::UiCanvas;
use ae_ui_core::layout_solver::SolvedCanvasLayout;
use ae_ui_core::split_screen::UiPlayerViewport;
use ae_ui_core::virtual_list::UiVirtualListController;

use crate::layers::{LocalPlayerId, UiFocusManager, UiLayerStack};
use crate::navigation::{
    UiNavDirection, UiNavStepOutcome, UiVirtualListNavHost, step_directional_navigation,
};

/// Physical input source uniquely assignable to a local player slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UiInputDeviceId {
    /// Shared desktop keyboard and mouse pointer.
    KeyboardMouse,
    /// Distinct hardware or virtual gamepad identifier.
    Gamepad(u32),
    /// Distinct touch contact / stylus device slot.
    Touch(u64),
}

/// Resolved pointer target inside a local player's split-screen sub-viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiRoutedPlayerPointer {
    /// Owning local player identifier verified against device bindings.
    pub player: LocalPlayerId,
    /// Pointer coordinates transformed into the player's local sub-viewport space.
    pub local_pos: [f32; 2],
}

/// Borrowed ECS, layout, layer, and focus context for dispatching one player navigation step.
pub struct UiPlayerNavContext<'a> {
    /// ECS world owning `UiCanvas` and focusable UI entities.
    pub world: &'a World,
    /// Solved layout belonging to the target canvas entity.
    pub layout: &'a SolvedCanvasLayout,
    /// Active layer stack enforcing modal focus traps.
    pub layers: &'a UiLayerStack,
    /// Per-player focus manager updated on authorized navigation.
    pub focus: &'a mut UiFocusManager,
    /// Optional virtual-list controller/host pair for boundary scroll handoff.
    pub virtual_list: Option<(
        &'a mut UiVirtualListController,
        &'a mut UiVirtualListNavHost,
    )>,
}

/// Authoritative device-to-[`LocalPlayerId`] ownership map isolating split-screen UI input.
#[derive(Debug, Clone, Default)]
pub struct UiPlayerInputRouter {
    bindings: BTreeMap<UiInputDeviceId, LocalPlayerId>,
}

impl UiPlayerInputRouter {
    /// Creates an empty router with no assigned devices.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bindings: BTreeMap::new(),
        }
    }

    /// Binds `device` exclusively to `player`, replacing any previous owner.
    pub fn bind_device(&mut self, device: UiInputDeviceId, player: LocalPlayerId) {
        self.bindings.insert(device, player);
    }

    /// Convenience helper binding desktop keyboard/mouse input to `player`.
    pub fn bind_keyboard_mouse(&mut self, player: LocalPlayerId) {
        self.bind_device(UiInputDeviceId::KeyboardMouse, player);
    }

    /// Convenience helper binding gamepad `gamepad_id` to `player`.
    pub fn bind_gamepad(&mut self, gamepad_id: u32, player: LocalPlayerId) {
        self.bind_device(UiInputDeviceId::Gamepad(gamepad_id), player);
    }

    /// Removes ownership mapping for `device` and returns its previous owner if present.
    pub fn unbind_device(&mut self, device: UiInputDeviceId) -> Option<LocalPlayerId> {
        self.bindings.remove(&device)
    }

    /// Returns the exclusive [`LocalPlayerId`] owning `device`, if assigned.
    #[must_use]
    pub fn owner_of(&self, device: UiInputDeviceId) -> Option<LocalPlayerId> {
        self.bindings.get(&device).copied()
    }

    /// Returns `true` when `device` is authorized to control `canvas`'s owning player.
    ///
    /// Shared canvases (`player_index == None`) accept any bound device. Per-player canvases
    /// (`Some(p)`) accept **only** devices bound exclusively to `LocalPlayerId(p)`.
    #[must_use]
    pub fn can_device_control_canvas(
        &self,
        device: UiInputDeviceId,
        canvas_player_index: Option<u8>,
    ) -> bool {
        let Some(owner) = self.owner_of(device) else {
            return false;
        };
        match canvas_player_index {
            None => true,
            Some(expected) => owner.0 == expected,
        }
    }

    /// Routes a screen-space pointer event from `device` only if `device` owns a matching
    /// sub-viewport containing `screen_pos`.
    ///
    /// Rejects unbound devices and cross-viewport clicks cleanly by returning `None`.
    #[must_use]
    pub fn route_pointer_to_player(
        &self,
        device: UiInputDeviceId,
        screen_pos: [f32; 2],
        viewports: &[UiPlayerViewport],
    ) -> Option<UiRoutedPlayerPointer> {
        let owner = self.owner_of(device)?;
        let vp = viewports.iter().find(|v| v.player_index == owner.0)?;
        if !vp.contains_point(screen_pos) {
            return None;
        }
        Some(UiRoutedPlayerPointer {
            player: owner,
            local_pos: vp.screen_to_local(screen_pos),
        })
    }

    /// Dispatches a directional navigation command from `device` into `canvas_entity`'s focus state
    /// strictly when `device` owns that canvas.
    ///
    /// Returns `None` if `canvas_entity` lacks a [`UiCanvas`] component, `device` is unbound, or
    /// `device` is assigned to a different local player than `canvas_entity`.
    pub fn dispatch_nav_direction(
        &self,
        device: UiInputDeviceId,
        canvas_entity: Entity,
        direction: UiNavDirection,
        ctx: UiPlayerNavContext<'_>,
    ) -> Option<UiNavStepOutcome> {
        let canvas_player = ctx
            .world
            .get_copied::<UiCanvas>(canvas_entity)
            .ok()?
            .player_index;
        if !self.can_device_control_canvas(device, canvas_player) {
            return None;
        }
        let player = self.owner_of(device)?;
        Some(step_directional_navigation(
            player,
            direction,
            ctx.world,
            ctx.layout,
            ctx.focus,
            ctx.layers,
            ctx.virtual_list,
        ))
    }
}
