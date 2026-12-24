// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cohesive split-screen viewport partitioning, device-to-player ownership routing, CPU 1-bit
//! alpha hit-mask storage, and live [`hit_test_advanced`] pointer dispatching for
//! [`UnifiedRuntimeUiPass`](crate::runtime_ui_pass::UnifiedRuntimeUiPass).

use std::collections::BTreeMap;

use crate::unified_renderer::UiCanvasProjection;
use ae_ecs::{Entity, World};
use ae_plugin_api::{AssetGuid, UiCanvas, UiRect};
use ae_ui_core::{
    CpuAlphaHitMaskRegistry, SafeAreaInsets, SolvedCanvasLayout, StylusInputState, UiCursorShape,
    UiCustomCursorSpec, UiPlayerViewport, UiShortcutManager, UiShortcutModifiers,
    UiSplitScreenLayout, compute_split_screen_viewports, resolve_canvas_viewport,
};
use ae_ui_flow::{
    LocalPlayerId, UiAdvancedHitContext, UiAdvancedHitOutcome, UiEventControl, UiEventKind,
    UiEventTrace, UiFocusManager, UiInputDeviceId, UiLayerStack, UiPlayerInputRouter,
    compute_hierarchy_transforms_2d, dispatch_dom_event, hit_test_advanced,
};

/// Persistent split-screen layout, layer gating, CPU alpha hit-mask registry, and live pointer
/// hit-test state shared across `ae_runtime` and editor Play hosts.
pub struct RuntimeUiInputState {
    split_layout: UiSplitScreenLayout,
    safe_area: SafeAreaInsets,
    player_router: UiPlayerInputRouter,
    layer_stack: UiLayerStack,
    focus_manager: UiFocusManager,
    alpha_masks: CpuAlphaHitMaskRegistry,
    sprite_asset_guids: BTreeMap<u64, AssetGuid>,
    synced_texture_revisions: BTreeMap<u64, u64>,
    last_viewports: Vec<UiPlayerViewport>,
    last_layouts: BTreeMap<Entity, SolvedCanvasLayout>,
    last_hit_entity: Option<Entity>,
    hovered_entity: Option<Entity>,
    pressed_entity: Option<Entity>,
    last_event_trace: Option<UiEventTrace>,
    pending_events: Vec<(Entity, UiEventKind, u8)>,
    stylus: StylusInputState,
    active_cursor: UiCustomCursorSpec,
    shortcuts: UiShortcutManager,
}

impl Default for RuntimeUiInputState {
    fn default() -> Self {
        Self::new()
    }
}

impl RuntimeUiInputState {
    /// Creates default single-player input state with empty alpha masks and layer stack.
    #[must_use]
    pub fn new() -> Self {
        Self {
            split_layout: UiSplitScreenLayout::Single,
            safe_area: SafeAreaInsets::default(),
            player_router: UiPlayerInputRouter::new(),
            layer_stack: UiLayerStack::new(),
            focus_manager: UiFocusManager::new(),
            alpha_masks: CpuAlphaHitMaskRegistry::new(),
            sprite_asset_guids: BTreeMap::new(),
            synced_texture_revisions: BTreeMap::new(),
            last_viewports: Vec::new(),
            last_layouts: BTreeMap::new(),
            last_hit_entity: None,
            hovered_entity: None,
            pressed_entity: None,
            last_event_trace: None,
            pending_events: Vec::new(),
            stylus: StylusInputState::default(),
            active_cursor: UiCustomCursorSpec::new(UiCursorShape::Default, [0.0, 0.0]),
            shortcuts: UiShortcutManager::new(),
        }
    }

    /// Returns an immutable reference to the per-player device ownership router.
    #[must_use]
    pub const fn player_router(&self) -> &UiPlayerInputRouter {
        &self.player_router
    }

    /// Replaces the internal [`UiLayerStack`] snapshot with the authoritative runtime stack only
    /// when changed (zero clone/allocation on steady frames).
    pub fn sync_layer_stack(&mut self, stack: &UiLayerStack) {
        if self.layer_stack != *stack {
            self.layer_stack = stack.clone();
        }
    }

    /// Borrows the active [`UiLayerStack`] used for hit-test gating and focus traps.
    #[must_use]
    pub const fn layer_stack(&self) -> &UiLayerStack {
        &self.layer_stack
    }

    /// Borrows the per-player [`UiFocusManager`] updated by pointer clicks and keyboard traversal.
    #[must_use]
    pub const fn focus_manager(&self) -> &UiFocusManager {
        &self.focus_manager
    }

    /// Mutably borrows the per-player [`UiFocusManager`].
    pub fn focus_manager_mut(&mut self) -> &mut UiFocusManager {
        &mut self.focus_manager
    }

    /// Updates sanitized stylus/pen pressure telemetry consumed by canvas/slider widgets.
    pub fn record_stylus(&mut self, state: StylusInputState) {
        self.stylus = state;
    }

    /// Returns the most recently recorded [`StylusInputState`].
    #[must_use]
    pub const fn stylus_state(&self) -> StylusInputState {
        self.stylus
    }

    /// Sets the active custom UI cursor descriptor forwarded to platform `winit` hosts.
    pub fn set_custom_cursor(&mut self, spec: UiCustomCursorSpec) {
        self.active_cursor = spec;
    }

    /// Returns the currently requested [`UiCustomCursorSpec`].
    #[must_use]
    pub const fn active_cursor(&self) -> &UiCustomCursorSpec {
        &self.active_cursor
    }

    /// Mutably borrows the conflict-checked [`UiShortcutManager`].
    pub fn shortcuts_mut(&mut self) -> &mut UiShortcutManager {
        &mut self.shortcuts
    }

    /// Dispatches a keyboard chord through [`UiShortcutManager`], returning the matched action ID.
    #[must_use]
    pub fn dispatch_shortcut_chord(
        &self,
        active_context: u32,
        modifiers: UiShortcutModifiers,
        key_code: u32,
    ) -> Option<u32> {
        self.shortcuts.dispatch(active_context, modifiers, key_code)
    }

    /// Configures the active local-multiplayer screen partitioning topology.
    pub fn set_split_layout(&mut self, layout: UiSplitScreenLayout) {
        self.split_layout = layout;
    }

    /// Returns the active [`UiSplitScreenLayout`].
    #[must_use]
    pub const fn split_layout(&self) -> UiSplitScreenLayout {
        self.split_layout
    }

    /// Sets full-screen outer display [`SafeAreaInsets`] clipped along outer split-screen edges.
    pub fn set_safe_area(&mut self, safe_area: SafeAreaInsets) {
        self.safe_area = safe_area;
    }

    /// Returns the last computed per-player [`UiPlayerViewport`] slice.
    #[must_use]
    pub fn last_viewports(&self) -> &[UiPlayerViewport] {
        &self.last_viewports
    }

    /// Mutably borrows the [`UiPlayerInputRouter`] controlling split-screen device ownership.
    pub fn player_router_mut(&mut self) -> &mut UiPlayerInputRouter {
        &mut self.player_router
    }

    /// Mutably borrows the [`UiLayerStack`] gating pointer hits behind modals and menus.
    pub fn layer_stack_mut(&mut self) -> &mut UiLayerStack {
        &mut self.layer_stack
    }

    /// Mutably borrows the CPU 1-bit [`CpuAlphaHitMaskRegistry`] populated from VFS `.hitmask` blobs.
    pub fn alpha_masks_mut(&mut self) -> &mut CpuAlphaHitMaskRegistry {
        &mut self.alpha_masks
    }

    /// Borrows the CPU 1-bit [`CpuAlphaHitMaskRegistry`] for read-only inspection.
    #[must_use]
    pub const fn alpha_masks(&self) -> &CpuAlphaHitMaskRegistry {
        &self.alpha_masks
    }

    /// Associates a runtime `UiImage::sprite_id` with its authoritative texture [`AssetGuid`]
    /// so [`Self::hit_test_pointer`] can sample matching offline `.hitmask` payloads.
    pub fn register_sprite_asset_guid(&mut self, sprite_id: u64, asset_guid: AssetGuid) {
        self.sprite_asset_guids.insert(sprite_id, asset_guid);
    }

    /// Returns `true` and records `(sprite_id, revision)` when the texture needs GPU bind-group
    /// registration or hot-reload refresh.
    pub(crate) fn mark_texture_revision_if_changed(
        &mut self,
        sprite_id: u64,
        revision: u64,
    ) -> bool {
        if self.synced_texture_revisions.get(&sprite_id) == Some(&revision) {
            return false;
        }
        self.synced_texture_revisions.insert(sprite_id, revision);
        true
    }

    /// Returns the winning entity from the most recent [`Self::hit_test_pointer`] invocation.
    #[must_use]
    pub const fn last_hit_entity(&self) -> Option<Entity> {
        self.last_hit_entity
    }

    /// Returns the most recently hovered entity updated by [`Self::dispatch_pointer_event`].
    #[must_use]
    pub const fn hovered_entity(&self) -> Option<Entity> {
        self.hovered_entity
    }

    /// Returns the currently pressed entity awaiting pointer release.
    #[must_use]
    pub const fn pressed_entity(&self) -> Option<Entity> {
        self.pressed_entity
    }

    /// Clears any active pointer press without emitting a [`UiEventKind::Click`] (e.g. cancelled touch).
    pub fn cancel_active_press(&mut self) {
        self.pressed_entity = None;
    }

    /// Drains queued DOM interaction events `(entity, kind, player_index)` produced by
    /// [`Self::dispatch_pointer_event`] so runtime/editor hosts can forward clicks to action graphs.
    pub fn drain_pending_events(&mut self) -> Vec<(Entity, UiEventKind, u8)> {
        std::mem::take(&mut self.pending_events)
    }

    /// Returns the retained [`SolvedCanvasLayout`] for `canvas_entity`, if solved last frame.
    #[must_use]
    pub fn layout_for(&self, canvas_entity: Entity) -> Option<&SolvedCanvasLayout> {
        self.last_layouts.get(&canvas_entity)
    }

    /// Returns the most recent DOM propagation audit trail emitted by [`Self::dispatch_pointer_event`].
    #[must_use]
    pub const fn last_event_trace(&self) -> Option<&UiEventTrace> {
        self.last_event_trace.as_ref()
    }

    /// Resolves `screen_pos` via [`Self::hit_test_pointer`] and dispatches DOM `Capture -> Target
    /// -> Bubble` events through [`dispatch_dom_event`], updating hover/press/click state.
    ///
    /// Returns `(hit_entity, trace)` when a UI entity absorbs the pointer event.
    pub fn dispatch_pointer_event(
        &mut self,
        world: &World,
        canvas_order: &[(i32, u64, Entity, UiCanvas)],
        device: UiInputDeviceId,
        screen_pos: [f32; 2],
        kind: UiEventKind,
    ) -> Option<(Entity, UiEventTrace)> {
        let hit = self.hit_test_pointer(world, canvas_order, device, screen_pos);
        let player = self
            .player_router
            .owner_of(device)
            .unwrap_or(LocalPlayerId(0));
        let Some((hit_canvas, outcome)) = hit else {
            if matches!(kind, UiEventKind::PointerMove) {
                self.hovered_entity = None;
            }
            if matches!(kind, UiEventKind::PointerDown { .. }) {
                let _ = self
                    .layer_stack
                    .dismiss_outside_clicked_layers(world, player, None);
                self.focus_manager.clear_focus(player);
            }
            if matches!(kind, UiEventKind::PointerUp { .. }) {
                self.pressed_entity = None;
            }
            return None;
        };
        let target = outcome.hit_entity?;
        let local_ptr = outcome.local_pointer.unwrap_or(screen_pos);
        let mut trace = dispatch_dom_event(world, target, kind, player, local_ptr, |_| {
            UiEventControl::Continue
        });
        match kind {
            UiEventKind::PointerMove => self.hovered_entity = Some(target),
            UiEventKind::PointerDown { .. } => {
                let _ =
                    self.layer_stack
                        .dismiss_outside_clicked_layers(world, player, Some(target));
                self.hovered_entity = Some(target);
                self.pressed_entity = Some(target);
                if let Some(layout) = self.last_layouts.get(&hit_canvas) {
                    let _ = self.focus_manager.set_focus(
                        player,
                        Some(target),
                        world,
                        layout,
                        &self.layer_stack,
                    );
                }
            }
            UiEventKind::PointerUp { button } => {
                let clicked = self.pressed_entity == Some(target);
                self.pressed_entity = None;
                if clicked {
                    trace = dispatch_dom_event(
                        world,
                        target,
                        UiEventKind::Click { button },
                        player,
                        local_ptr,
                        |_| UiEventControl::Continue,
                    );
                }
            }
            _ => {}
        }
        if !trace.default_prevented
            && !matches!(kind, UiEventKind::PointerMove)
            && self.pending_events.len() < 256
        {
            self.pending_events.push((target, trace.kind, player.0));
        }
        self.last_event_trace = Some(trace.clone());
        Some((target, trace))
    }

    /// Recomputes per-player sub-viewports for the active logical target dimensions.
    pub(crate) fn update_viewports(&mut self, logical_size: [f32; 2]) {
        self.last_viewports =
            compute_split_screen_viewports(self.split_layout, logical_size, self.safe_area);
    }

    /// Resolves `(layout_viewport_rect, safe_area, gpu_projection)` for one canvas entity.
    ///
    /// Emits [`UiCanvasProjection::SubViewportOverlay`] whenever a per-player canvas renders
    /// inside a split-screen topology so hardware scissor strictly isolates player HUDs.
    #[must_use]
    pub(crate) fn resolve_canvas_projection(
        &self,
        canvas_player_index: Option<u8>,
        logical_size: [f32; 2],
    ) -> (UiRect, SafeAreaInsets, UiCanvasProjection) {
        let full_screen = UiRect::new(0.0, 0.0, logical_size[0], logical_size[1]);
        let (vp_rect, vp_safe) = resolve_canvas_viewport(
            canvas_player_index,
            &self.last_viewports,
            full_screen,
            self.safe_area,
        );
        let projection =
            if canvas_player_index.is_some() && self.split_layout != UiSplitScreenLayout::Single {
                UiCanvasProjection::SubViewportOverlay {
                    screen_size: logical_size,
                    viewport_rect: vp_rect,
                }
            } else {
                UiCanvasProjection::ScreenSpaceOverlay { logical_size }
            };
        let local_rect = UiRect::new(
            0.0,
            0.0,
            vp_rect.width().max(0.0),
            vp_rect.height().max(0.0),
        );
        let solve_rect = if matches!(projection, UiCanvasProjection::SubViewportOverlay { .. }) {
            local_rect
        } else {
            vp_rect
        };
        (solve_rect, vp_safe, projection)
    }

    /// Retains the solved layout for `canvas_entity` so pointer hit-testing uses exact frame rects.
    pub(crate) fn store_layout(&mut self, canvas_entity: Entity, layout: SolvedCanvasLayout) {
        self.last_layouts.insert(canvas_entity, layout);
    }

    /// Drops retained layouts for canvases no longer present in `active_canvases`.
    pub(crate) fn retain_layouts(&mut self, active_canvases: &[(i32, u64, Entity, UiCanvas)]) {
        self.last_layouts
            .retain(|ent, _| active_canvases.iter().any(|(_, _, e, _)| e == ent));
    }

    /// Routes a full-screen logical pointer coordinate from `device` through split-screen player
    /// ownership, modal [`UiLayerStack`] occlusion, inverse 2D affine transforms, and CPU 1-bit
    /// [`CpuAlphaHitMaskRegistry`] masks via [`hit_test_advanced`].
    ///
    /// Rejects non-finite coordinates, unbound devices during split-screen play, and cross-viewport
    /// clicks cleanly by returning `None`.
    pub fn hit_test_pointer(
        &mut self,
        world: &World,
        canvas_order: &[(i32, u64, Entity, UiCanvas)],
        device: UiInputDeviceId,
        screen_pos: [f32; 2],
    ) -> Option<(Entity, UiAdvancedHitOutcome)> {
        if !screen_pos[0].is_finite() || !screen_pos[1].is_finite() {
            self.last_hit_entity = None;
            return None;
        }

        let (player, local_pos) = if self.split_layout != UiSplitScreenLayout::Single {
            let routed = self.player_router.route_pointer_to_player(
                device,
                screen_pos,
                &self.last_viewports,
            )?;
            (routed.player, routed.local_pos)
        } else {
            let player = self
                .player_router
                .owner_of(device)
                .unwrap_or(LocalPlayerId(0));
            (player, screen_pos)
        };

        for &(_, _, canvas_entity, canvas) in canvas_order.iter().rev() {
            if let Some(expected_player) = canvas.player_index
                && expected_player != player.0
            {
                continue;
            }
            let Some(layout) = self.last_layouts.get(&canvas_entity) else {
                continue;
            };
            let target_pos = if self.split_layout != UiSplitScreenLayout::Single
                && canvas.player_index.is_none()
            {
                screen_pos
            } else {
                local_pos
            };
            let transforms = compute_hierarchy_transforms_2d(layout);
            let outcome = hit_test_advanced(
                world,
                layout,
                target_pos,
                &UiAdvancedHitContext {
                    player,
                    layers: Some(&self.layer_stack),
                    transforms: Some(&transforms),
                    alpha_masks: Some(&self.alpha_masks),
                    sprite_asset_guids: Some(&self.sprite_asset_guids),
                },
            );
            if outcome.hit_entity.is_some() {
                self.last_hit_entity = outcome.hit_entity;
                return Some((canvas_entity, outcome));
            }
        }

        self.last_hit_entity = None;
        None
    }
}
