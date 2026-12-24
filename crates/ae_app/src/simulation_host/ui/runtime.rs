// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Authoritative Play-session runtime UI state ([`UiRuntimeState`]) owned by
//! [`crate::SimulationHost`]: MVVM bindings, ScreenFlow stack, stylesheets/themes,
//! localization tables, layers, focus, virtualized layout snapshots, animations, and
//! `.aeuiaction` graph execution.

use ae_ecs::World;
use ae_plugin_api::{UiCanvas, UiLayoutDirection, UiRect};
#[cfg(feature = "scripting")]
use ae_scripting::UiScriptEvent;
use ae_ui::core::dirty::UiDirtyTracker;
use ae_ui::core::layout_solver::{SolvedCanvasLayout, UiLayoutSolveContext, UiLayoutSolver};
use ae_ui::core::reflection::UiWidgetRegistry;
use ae_ui::core::text_edit::UiImeEvent;
use ae_ui::core::traits::{MonospaceMockTextMeasurer, UiFeedbackQueue};
use ae_ui::flow::{
    UiActionGraphExecutor, UiFocusManager, UiLayerStack, UiScreenFlowController,
    UiScreenLifecycleEvent,
};
use ae_ui::prelude::register_atomic_widgets;
use ae_ui::reactive::{
    UiAnimClipAsset, UiAnimPlayer, UiBindingEngine, UiLocalizationManager, UiStyleEngine,
    UiThemeAsset,
};
use std::collections::BTreeMap;

/// Cohesive runtime UI subsystem container shared cleanly across editor Play mode and
/// standalone runtime hosts.
pub struct UiRuntimeState {
    /// Active ViewModel store and equality-guarded bindings.
    pub bindings: UiBindingEngine,
    /// Optional ScreenFlow navigation stack controller loaded from `.aeuiflow`.
    pub screen_flow: Option<UiScreenFlowController>,
    /// Active cascade stylesheet & token resolver.
    pub style_engine: UiStyleEngine,
    /// Registered `.aeuitheme` presets keyed by `theme_id` (`"dark"`, `"light"`, `"high_contrast"`).
    pub themes: BTreeMap<String, UiThemeAsset>,
    /// Active `.aeuiloc` String Table localization registry.
    pub localization: UiLocalizationManager,
    /// Per-player focus tracker and modal restore stack.
    pub focus: UiFocusManager,
    /// Layer tier stack (`Game`..`Toast`).
    pub layers: UiLayerStack,
    /// Zero-`unsafe` widget property reflection and semantics registry.
    pub widget_registry: UiWidgetRegistry,
    /// Per-entity granular invalidation tracker.
    pub dirty_tracker: UiDirtyTracker,
    /// Most recent solved UI canvas geometry snapshot used for focus and hit validation.
    pub layout: SolvedCanvasLayout,
    /// Indicates [`Self::layout`] needs re-solving before focus or geometry queries.
    pub layout_dirty: bool,
    /// Taffy-backed UI layout solver.
    pub layout_solver: UiLayoutSolver,
    /// Default CPU text measurer used when solving headless layouts.
    pub text_measurer: MonospaceMockTextMeasurer,
    /// Accessibility / preference flag snapping UI timelines and ScreenFlow transitions.
    pub reduce_motion: bool,
    /// Queued audio/haptic cues produced by action rules.
    pub feedback_queue: UiFeedbackQueue,
    /// Default logical viewport bounds used by headless layout solves when unconfigured.
    pub default_viewport_rect: UiRect,
    /// Platform display metrics driving safe-area insets, fractional DPI, and keyboard shifts.
    pub display: crate::platform_display::PlatformDisplayState,
    /// Per-window HUD surface registry isolating secondary windows and monitor DPI factors.
    pub window_surfaces: crate::platform_display::UiMultiWindowSurfaceRegistry,
    /// Active split-screen viewport topology (`Single`, `Horizontal2`, `Vertical2`, `Grid4`).
    pub split_layout: ae_ui::core::UiSplitScreenLayout,
    /// Audio-synchronized runtime closed-caption overlay host.
    pub subtitles: crate::ui_subtitles::SubtitleOverlayHost,
    /// Whether an OS IME composition session is currently active in Play UI.
    pub ime_active: bool,
    /// Pending platform-independent IME events drained by Play-mode text inputs.
    pub pending_ime_events: Vec<UiImeEvent>,
    /// Registered `.aeuianim` clip assets keyed by clip name.
    pub anim_clips: BTreeMap<String, UiAnimClipAsset>,
    /// Playing animation timeline cursors keyed by `(entity_bits, clip_name)`.
    pub active_anims: BTreeMap<(u64, String), UiAnimPlayer>,
    /// Fired timeline event markers `(entity_bits, event_name, payload)` collected this frame.
    pub recorded_anim_events: Vec<(u64, String, String)>,
    /// Loaded no-code `.aeuiaction` graph executor.
    pub action_executor: UiActionGraphExecutor,
    /// Custom action triggers `(entity_bits, action_name)` recorded this session.
    pub recorded_action_triggers: Vec<(u64, String)>,
    /// Buffered [`UiScriptEvent`] callbacks dispatched to attached UI scripts cleanly.
    #[cfg(feature = "scripting")]
    pub pending_script_events: Vec<UiScriptEvent>,
    /// Named registry host owning sandboxed hot-reloadable WASM UI widgets.
    #[cfg(feature = "script-wasmi")]
    pub wasm_widgets: super::wasm_widgets::WasmWidgetRegistryHost,
    /// Per-frame state machines, springs, shared-element morphs, stagger, and text animators.
    pub motion_fx: super::lifecycle::UiMotionFxState,
    /// Per-entity inertial/rubber-band/snap `UiScrollView` axis state.
    pub scroll_inertia: ae_ui::widgets::UiScrollInertiaState,
    /// Registered `.aeuitemplate` assets resolved against runtime `UiPrefabInstanceLink` nodes.
    pub templates: BTreeMap<ae_plugin_api::AssetGuid, ae_ui::reactive::template::UiTemplateAsset>,
    /// Optional explicit `(template_node_guid -> live_entity)` maps per template instance root.
    pub template_node_maps:
        BTreeMap<ae_ecs::Entity, BTreeMap<ae_plugin_api::EntityGuid, ae_ecs::Entity>>,
    /// Cohesive interaction host (action router, hold, virtual cursor, gestures, drag-drop,
    /// device glyph/cursor policy, IME, and clipboard editing).
    pub interaction: super::interaction::UiInteractionHost,
    /// Shared feedback dispatcher resolving sound GUID/cue maps and retaining haptic pulses.
    pub feedback_dispatcher: crate::ui_platform::UiHostFeedbackDispatcher,
}

impl Default for UiRuntimeState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiRuntimeState {
    /// Initializes runtime UI subsystems with built-in atomic widgets and default theme presets.
    #[must_use]
    pub fn new() -> Self {
        let mut widget_registry = UiWidgetRegistry::new();
        register_atomic_widgets(&mut widget_registry);
        super::widgets::register_app_widgets(&mut widget_registry);

        let mut themes = BTreeMap::new();
        for theme in [
            UiThemeAsset::dark_default(),
            UiThemeAsset::light_default(),
            UiThemeAsset::high_contrast_default(),
        ] {
            themes.insert(theme.theme_id.clone(), theme);
        }

        Self {
            bindings: UiBindingEngine::new(),
            screen_flow: None,
            style_engine: UiStyleEngine::new(),
            themes,
            localization: UiLocalizationManager::new("en-US"),
            focus: UiFocusManager::new(),
            layers: UiLayerStack::new(),
            widget_registry,
            dirty_tracker: UiDirtyTracker::new(),
            layout: SolvedCanvasLayout::default(),
            layout_dirty: true,
            layout_solver: UiLayoutSolver::new(),
            text_measurer: MonospaceMockTextMeasurer::default(),
            reduce_motion: false,
            feedback_queue: UiFeedbackQueue::default(),
            default_viewport_rect: UiRect::new(0.0, 0.0, 1280.0, 720.0),
            display: crate::platform_display::PlatformDisplayState::default(),
            window_surfaces: crate::platform_display::UiMultiWindowSurfaceRegistry::new(),
            split_layout: ae_ui::core::UiSplitScreenLayout::Single,
            subtitles: crate::ui_subtitles::SubtitleOverlayHost::new(),
            ime_active: false,
            pending_ime_events: Vec::new(),
            anim_clips: BTreeMap::new(),
            active_anims: BTreeMap::new(),
            recorded_anim_events: Vec::new(),
            action_executor: UiActionGraphExecutor::new(),
            recorded_action_triggers: Vec::new(),
            #[cfg(feature = "scripting")]
            pending_script_events: Vec::new(),
            #[cfg(feature = "script-wasmi")]
            wasm_widgets: super::wasm_widgets::WasmWidgetRegistryHost::new(),
            motion_fx: super::lifecycle::UiMotionFxState::new(),
            scroll_inertia: ae_ui::widgets::UiScrollInertiaState::new(),
            templates: BTreeMap::new(),
            template_node_maps: BTreeMap::new(),
            interaction: super::interaction::UiInteractionHost::new(),
            feedback_dispatcher: crate::ui_platform::UiHostFeedbackDispatcher::new(),
        }
    }

    /// Evaluates and applies a scroll-driven opacity animation track onto `entity`.
    pub fn apply_scroll_driven_anim(
        &self,
        world: &mut World,
        entity: ae_ecs::Entity,
        track: &ae_ui::reactive::ScrollDrivenAnimTrack,
        scroll_offset: f32,
    ) -> bool {
        UiAnimPlayer::apply_scroll_driven_alpha(
            world,
            entity,
            track,
            scroll_offset,
            self.reduce_motion,
        )
    }

    /// Evaluates and applies a motion-path pose onto `entity`'s `UiRenderTransform`.
    pub fn apply_motion_path_anim(
        &self,
        world: &mut World,
        entity: ae_ecs::Entity,
        sampler: &ae_ui::reactive::UiMotionPathSampler,
        progress: f32,
    ) -> Option<ae_ui::reactive::UiMotionPathPose> {
        UiAnimPlayer::apply_motion_path_transform(
            world,
            entity,
            sampler,
            progress,
            self.reduce_motion,
        )
    }

    /// Registers or replaces a theme preset available to `ui_theme_set`.
    pub fn register_theme(&mut self, theme: UiThemeAsset) {
        self.themes.insert(theme.theme_id.clone(), theme);
    }

    /// Solves the first [`UiCanvas`] found in `world` into [`Self::layout`] when canvases exist.
    pub fn solve_primary_canvas(&mut self, world: &World) {
        let mut canvases: Vec<_> = world
            .query::<(ae_ecs::Entity, &UiCanvas)>()
            .iter()
            .map(|(e, _)| e)
            .collect();
        canvases.sort_by_key(|e| e.to_bits().get());
        let Some(canvas_ent) = canvases.into_iter().next() else {
            self.layout_dirty = false;
            return;
        };
        let ctx = UiLayoutSolveContext {
            viewport_rect: self.default_viewport_rect,
            safe_area: self.display.effective_safe_area(),
            dpi_scale: self.display.effective_scale_factor(),
            default_direction: UiLayoutDirection::Ltr,
            text_measurer: &self.text_measurer,
        };
        self.layout = self.layout_solver.solve_canvas(world, canvas_ent, &ctx);
        self.layout_dirty = false;
    }

    /// Ensures [`Self::layout`] reflects current `world` geometry if empty or invalidated.
    pub fn ensure_layout_solved(&mut self, world: &World) {
        if self.layout.is_empty() || self.layout_dirty {
            self.solve_primary_canvas(world);
        }
    }

    /// Synchronizes active per-entity [`ae_ui::reactive::UiTextAnimator`] stacks and clock from
    /// [`Self::motion_fx`] into `pass` so `Typewriter`/`Wave`/`Shake` execute during rendering.
    pub fn sync_text_animators_to_pass(&self, pass: &mut ae_ui::UnifiedRuntimeUiPass) {
        pass.sync_text_animators(&self.motion_fx.text_animators, self.motion_fx.elapsed_sec);
    }

    /// Configures the active multi-player [`ae_ui::core::UiSplitScreenLayout`] topology.
    pub fn set_split_layout(&mut self, layout: ae_ui::core::UiSplitScreenLayout) {
        self.split_layout = layout;
    }

    /// Binds an input device to a valid local player slot (`0..=3`) on `pass`.
    ///
    /// Returns `false` cleanly if `player.0 > 3`.
    pub fn bind_player_device(
        pass: &mut ae_ui::UnifiedRuntimeUiPass,
        device: ae_ui::flow::UiInputDeviceId,
        player: ae_ui::flow::LocalPlayerId,
    ) -> bool {
        if player.0 > 3 {
            return false;
        }
        pass.player_router_mut().bind_device(device, player);
        true
    }

    /// Synchronizes active split-screen topology (including automatic `Foldable` hinge splits)
    /// and effective safe-area insets (`ConsoleSafeZone`, `Tv10Foot`, OS insets, soft keyboard)
    /// into `pass`.
    pub fn sync_split_and_safe_area_to_pass(&self, pass: &mut ae_ui::UnifiedRuntimeUiPass) {
        let effective_split = if self.split_layout == ae_ui::core::UiSplitScreenLayout::Single {
            self.display
                .recommended_foldable_split()
                .unwrap_or(self.split_layout)
        } else {
            self.split_layout
        };
        pass.set_split_layout(effective_split);
        pass.set_safe_area(self.display.effective_safe_area());
    }

    /// Synchronizes active hardware [`ae_input::InputDeviceKind`], `[action:...]` rich text
    /// prompts, and focused entity transitions for `LocalPlayerId(0)`.
    pub fn sync_device_and_focus(
        &mut self,
        world: &mut World,
        device_kind: ae_input::InputDeviceKind,
        focus_target: Option<ae_ecs::Entity>,
    ) {
        let _ = self.interaction.update_device_from_kind(world, device_kind);
        self.sync_focus_for_player(world, ae_ui::flow::LocalPlayerId(0), focus_target);
    }

    /// Synchronizes focused entity transitions for an individual local player (`0..=3`) without
    /// clobbering sibling players' focus in split-screen sessions.
    pub fn sync_focus_for_player(
        &mut self,
        world: &mut World,
        player: ae_ui::flow::LocalPlayerId,
        focus_target: Option<ae_ecs::Entity>,
    ) {
        if player.0 > 3 {
            return;
        }
        let prev = self.focus.focused_entity(player);
        if prev == focus_target {
            return;
        }
        let triggers = if player.0 == 0 {
            self.interaction.sync_focus(world, prev, focus_target)
        } else {
            let mut list = Vec::new();
            if let Some(p) = prev {
                list.push((p, ae_ui::flow::UiActionTrigger::FocusExit));
            }
            if let Some(n) = focus_target {
                list.push((n, ae_ui::flow::UiActionTrigger::FocusEnter));
            }
            list
        };
        if let Some(target) = focus_target {
            let _ = self
                .focus
                .set_focus(player, Some(target), world, &self.layout, &self.layers);
        } else {
            self.focus.clear_focus(player);
        }
        #[cfg(feature = "scripting")]
        for (ent, trigger) in triggers {
            super::apply::dispatch_ui_trigger_event(world, self, Some(ent), trigger, None);
        }
        #[cfg(not(feature = "scripting"))]
        let _ = triggers;
    }

    /// Checks a pressed physical key code + held modifiers against `pass`'s conflict-checked
    /// shortcut registry and dispatches the matched action ID through `UiActionGraphExecutor`.
    pub fn dispatch_shortcut_key(
        &mut self,
        world: &mut World,
        pass: &ae_ui::UnifiedRuntimeUiPass,
        input: &ae_input::InputManager,
        active_context: u32,
        key_code: u32,
    ) -> Option<u32> {
        let mods = super::interaction::shortcut_modifiers_from_input(input);
        let action_id = pass.dispatch_shortcut_chord(active_context, mods, key_code)?;
        #[cfg(feature = "scripting")]
        {
            let name = format!("shortcut:{action_id}");
            super::apply::dispatch_ui_trigger_event(
                world,
                self,
                self.focus.focused_entity(ae_ui::flow::LocalPlayerId(0)),
                ae_ui::flow::UiActionTrigger::Custom { name: name.clone() },
                Some(name),
            );
        }
        #[cfg(not(feature = "scripting"))]
        let _ = world;
        Some(action_id)
    }

    /// Synchronizes authoritative `self.layers` and camera-projected `UiWorldAnchor` transforms
    /// into `pass` without per-frame heap allocations for matrix flattening.
    pub fn sync_pass_layer_and_anchors(
        &self,
        world: &mut World,
        pass: &mut ae_ui::UnifiedRuntimeUiPass,
        view_proj_cols: [[f32; 4]; 4],
        viewport_rect: ae_plugin_api::UiRect,
    ) -> usize {
        pass.sync_layer_stack(&self.layers);
        let flat = [
            view_proj_cols[0][0],
            view_proj_cols[0][1],
            view_proj_cols[0][2],
            view_proj_cols[0][3],
            view_proj_cols[1][0],
            view_proj_cols[1][1],
            view_proj_cols[1][2],
            view_proj_cols[1][3],
            view_proj_cols[2][0],
            view_proj_cols[2][1],
            view_proj_cols[2][2],
            view_proj_cols[2][3],
            view_proj_cols[3][0],
            view_proj_cols[3][1],
            view_proj_cols[3][2],
            view_proj_cols[3][3],
        ];
        ae_ui::UnifiedRuntimeUiPass::sync_world_anchors(world, flat, viewport_rect)
    }

    /// Registers or replaces a runtime `.aeuitemplate` asset keyed by persistent [`ae_plugin_api::AssetGuid`].
    pub fn register_template(&mut self, template: ae_ui::reactive::template::UiTemplateAsset) {
        self.templates.insert(template.asset_guid, template);
    }

    /// Resolves every `UiPrefabInstanceLink` inside `world` against registered runtime templates.
    #[must_use]
    pub fn resolve_template_instances(
        &self,
        world: &World,
    ) -> Vec<(
        ae_ecs::Entity,
        ae_ui::reactive::template::UiResolvedTemplateState,
    )> {
        super::lifecycle::resolve_world_template_instances(world, &self.templates)
    }

    /// Advances ScreenFlow transitions, stale template instances, active timelines, motion FX
    /// (state machines, springs, morphs, scroll-driven tracks, motion paths, additive offsets,
    /// stagger, text animators), all 16 composite subtrees, scroll inertia, drag-drop liveness,
    /// multi-touch gestures, action prompt refreshes, equality-guarded MVVM bindings, and
    /// lifecycle events for one frame.
    pub fn step_frame(&mut self, world: &mut World, dt_sec: f32) {
        let flow_events = self
            .screen_flow
            .as_mut()
            .map(|flow| flow.step(dt_sec, self.reduce_motion))
            .unwrap_or_default();
        #[cfg(feature = "scripting")]
        let entered_screens: Vec<String> = flow_events
            .iter()
            .filter_map(|ev| match ev {
                UiScreenLifecycleEvent::Activated { screen_id } => Some(screen_id.clone()),
                _ => None,
            })
            .collect();
        self.push_screen_lifecycle_events(world, flow_events);
        #[cfg(feature = "scripting")]
        for screen_id in entered_screens {
            let label = format!("screen_entered:{screen_id}");
            super::apply::dispatch_ui_trigger_event(
                world,
                self,
                None,
                ae_ui::flow::UiActionTrigger::ScreenEntered { screen_id },
                Some(label),
            );
        }
        if !self.templates.is_empty() {
            let _ = super::lifecycle::apply_stale_world_template_instances(
                world,
                &self.templates,
                &self.template_node_maps,
                &self.widget_registry,
                Some(&mut self.dirty_tracker),
            );
        }
        self.step_animations(world, dt_sec);
        self.motion_fx.step(world, dt_sec, self.reduce_motion);
        let refresh_glyphs = self.interaction.prompts_dirty;
        let active_device = self.interaction.device_cursor_policy.active_device;
        let _ = {
            let mut sync_ctx = ae_ui::widgets::CompositeSyncContext {
                layers: &mut self.layers,
                device: active_device,
                glyph_set: &self.interaction.input_glyphs,
                refresh_glyphs,
                dt_sec,
                dirty: Some(&mut self.dirty_tracker),
            };
            ae_ui::widgets::sync_all_composite_subtrees(world, &mut sync_ctx)
        };
        if refresh_glyphs {
            let _ = self.interaction.refresh_action_prompts(world);
        }
        let _ = ae_ui::widgets::step_all_scrollviews_inertia(
            world,
            &mut self.scroll_inertia,
            dt_sec,
            self.reduce_motion,
            Some(&mut self.dirty_tracker),
        );
        self.interaction.drag_drop.reconcile_alive(
            world,
            &mut self.interaction.drag_events,
            &mut self.feedback_queue,
        );
        self.interaction
            .gestures
            .advance_time(dt_sec, &mut self.interaction.gesture_events);
        #[cfg(feature = "script-wasmi")]
        if !self.wasm_widgets.is_empty() {
            let reports = {
                let mut patch_ctx = super::wasm_widgets::WasmPatchContext {
                    world,
                    widget_registry: &self.widget_registry,
                    dirty_tracker: Some(&mut self.dirty_tracker),
                };
                self.wasm_widgets.poll_hot_reloads(&mut patch_ctx, dt_sec)
            };
            for report in reports {
                if let Some(err) = report.error {
                    log::warn!(
                        "WASM widget '{}' hot-reload failed (kept rev {:?}): {err}",
                        report.widget_id,
                        report.revision
                    );
                } else {
                    log::info!(
                        "WASM widget '{}' hot-reloaded to rev {:?} ({} patch op(s))",
                        report.widget_id,
                        report.revision,
                        report.applied_ops
                    );
                }
            }
        }
        #[cfg(feature = "scripting")]
        {
            let focus_ent = self.focus.focused_entity(ae_ui::flow::LocalPlayerId(0));
            for trigger in self.interaction.drain_gesture_triggers() {
                super::apply::dispatch_ui_trigger_event(world, self, focus_ent, trigger, None);
            }
        }
        let _ = self
            .bindings
            .evaluate(world, &self.widget_registry, Some(&mut self.dirty_tracker));
    }

    /// Forwards a live pointer/interaction action targeting `entity` to its owning sandboxed
    /// WASM widget (when registered) and applies the returned [`UiTemplatePatch`] onto `world`.
    #[cfg(feature = "script-wasmi")]
    pub fn dispatch_wasm_widget_pointer_event(
        &mut self,
        world: &mut World,
        entity: ae_ecs::Entity,
        action_name: &str,
    ) -> Option<Result<usize, String>> {
        if self.wasm_widgets.is_empty() {
            return None;
        }
        let event_code = match action_name {
            "click" => 1,
            "pointer_down" => 2,
            "pointer_up" => 3,
            "hover_enter" => 4,
            "hover_exit" => 5,
            "submit" => 6,
            "cancel" => 7,
            _ => 0,
        };
        let mut patch_ctx = super::wasm_widgets::WasmPatchContext {
            world,
            widget_registry: &self.widget_registry,
            dirty_tracker: Some(&mut self.dirty_tracker),
        };
        self.wasm_widgets
            .dispatch_event_for_entity(&mut patch_ctx, entity, event_code, action_name)
    }

    /// Translates ScreenFlow lifecycle transitions into queued script events when scripting is active.
    pub fn push_screen_lifecycle_events(
        &mut self,
        world: &World,
        events: Vec<UiScreenLifecycleEvent>,
    ) {
        #[cfg(not(feature = "scripting"))]
        let _ = (world, events);

        #[cfg(feature = "scripting")]
        {
            if events.is_empty() {
                return;
            }
            let mut listeners: Vec<u64> = world
                .query::<(ae_ecs::Entity, &ae_plugin_api::ScriptStack)>()
                .iter()
                .map(|(e, _)| e.to_bits().get())
                .collect();
            listeners.sort_unstable();
            for ev in events {
                let (route, entered) = match ev {
                    UiScreenLifecycleEvent::Activated { screen_id } => (screen_id, true),
                    UiScreenLifecycleEvent::Deactivated { screen_id } => (screen_id, false),
                    UiScreenLifecycleEvent::PreloadRequested { .. }
                    | UiScreenLifecycleEvent::UnloadRequested { .. } => continue,
                };
                for &listener_entity_bits in &listeners {
                    self.pending_script_events
                        .push(UiScriptEvent::ScreenTransition {
                            listener_entity_bits,
                            route: route.clone(),
                            entered,
                        });
                }
            }
        }
    }

    /// Advances all active UI timeline players by `dt_sec` and prunes completed non-looping clips.
    pub fn step_animations(&mut self, world: &mut World, dt_sec: f32) {
        let reduce_motion = self.reduce_motion;
        let widget_registry = &self.widget_registry;
        let dirty_tracker = &mut self.dirty_tracker;
        let recorded_events = &mut self.recorded_anim_events;
        self.active_anims.retain(|&(entity_bits, _), player| {
            let report = player.step(
                dt_sec,
                reduce_motion,
                world,
                widget_registry,
                Some(dirty_tracker),
            );
            for ev in report.fired_events {
                recorded_events.push((entity_bits, ev.event_name, ev.payload));
            }
            !report.finished
        });
    }

    /// Updates logical viewport bounds and fractional DPI factor from host Play viewport resize.
    pub fn sync_viewport_and_dpi(&mut self, viewport_rect: UiRect, scale_factor: f32) {
        if viewport_rect.min_x.is_finite()
            && viewport_rect.min_y.is_finite()
            && viewport_rect.max_x.is_finite()
            && viewport_rect.max_y.is_finite()
            && viewport_rect.width() > 0.0
            && viewport_rect.height() > 0.0
        {
            let dpi = crate::platform_display::sanitize_dpi_scale(scale_factor);
            let phys_w = (viewport_rect.width() * dpi).round().max(1.0) as u32;
            let phys_h = (viewport_rect.height() * dpi).round().max(1.0) as u32;
            self.default_viewport_rect = viewport_rect;
            self.display.update_metrics([phys_w, phys_h], dpi);
            self.layout_dirty = true;
        }
    }

    /// Enqueues one platform-independent IME lifecycle event for focused Play UI inputs.
    pub fn push_ime_event(&mut self, event: UiImeEvent) {
        match event {
            UiImeEvent::Enabled => self.ime_active = true,
            UiImeEvent::Disabled => self.ime_active = false,
            UiImeEvent::Preedit { .. } | UiImeEvent::Commit(_) => {}
        }
        self.pending_ime_events.push(event);
    }

    /// Resets transient Play-session bindings, focus, layers, timelines, IME, and script events.
    pub fn reset(&mut self) {
        self.bindings = UiBindingEngine::new();
        self.screen_flow = None;
        self.style_engine = UiStyleEngine::new();
        self.localization = UiLocalizationManager::new("en-US");
        self.focus = UiFocusManager::new();
        self.layers = UiLayerStack::new();
        self.dirty_tracker = UiDirtyTracker::new();
        self.layout = SolvedCanvasLayout::default();
        self.layout_dirty = true;
        self.reduce_motion = false;
        self.display.clear_soft_keyboard();
        self.subtitles.reset();
        self.ime_active = false;
        self.pending_ime_events.clear();
        self.feedback_queue = UiFeedbackQueue::default();
        self.active_anims.clear();
        self.recorded_anim_events.clear();
        self.recorded_action_triggers.clear();
        #[cfg(feature = "scripting")]
        self.pending_script_events.clear();
        #[cfg(feature = "script-wasmi")]
        self.wasm_widgets.clear();
        self.motion_fx.clear();
        self.scroll_inertia.clear();
        self.template_node_maps.clear();
        self.interaction.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{UiAnchor, UiCanvas, UiElement};

    #[test]
    fn play_viewport_safe_area_dpi_and_ime_isolation_across_reset() {
        let mut world = World::new();
        let canvas = world.spawn((UiCanvas {
            scale_mode: ae_plugin_api::UiCanvasScaleMode::ConstantPhysicalSize {
                fallback_dpi: 96.0,
            },
            ..UiCanvas::default()
        },));
        let _child = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 20.0], [100.0, 40.0]),
        ));

        let mut rt = UiRuntimeState::new();
        rt.sync_viewport_and_dpi(UiRect::new(100.0, 50.0, 900.0, 550.0), 1.5);
        rt.display.set_soft_keyboard(true, 180.0);
        rt.push_ime_event(UiImeEvent::Enabled);
        rt.push_ime_event(UiImeEvent::Commit("ok".to_string()));
        assert!(rt.ime_active);
        assert_eq!(rt.pending_ime_events.len(), 2);
        assert!((rt.display.effective_scale_factor() - 1.5).abs() < 1e-5);
        assert!((rt.display.effective_safe_area().bottom - 180.0).abs() < 1e-4);

        rt.solve_primary_canvas(&world);
        assert!((rt.layout.canvas_scale_factor - 1.5).abs() < 1e-5);
        assert!(!rt.layout_dirty);

        // Invalid/collapsed viewport is ignored safely without corrupting Play viewport state.
        rt.sync_viewport_and_dpi(UiRect::new(10.0, 10.0, 10.0, 50.0), f32::NAN);
        assert_eq!(rt.default_viewport_rect.width(), 800.0);

        // Exiting Play mode resets IME, soft keyboard, and dirty layout cleanly.
        rt.reset();
        assert!(!rt.ime_active);
        assert!(rt.pending_ime_events.is_empty());
        assert!(!rt.display.soft_keyboard_open);
        assert_eq!(rt.display.soft_keyboard_height_px, 0.0);
        assert!(rt.layout_dirty);
    }

    #[test]
    fn split_screen_two_player_focus_isolation_and_foldable_profile() {
        use crate::platform_display::{FoldableHingeRegion, PlatformUiProfile};
        use ae_ui::core::UiSplitScreenLayout;
        use ae_ui::flow::LocalPlayerId;

        let mut world = World::new();
        let canvas = world.spawn((UiCanvas::default(),));
        let p0_btn = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [100.0, 40.0]),
            ae_plugin_api::UiButton::default(),
        ));
        let p1_btn = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopRight, [-20.0, 20.0], [100.0, 40.0]),
            ae_plugin_api::UiButton::default(),
        ));

        let mut rt = UiRuntimeState::new();
        rt.set_split_layout(UiSplitScreenLayout::Horizontal2);
        rt.solve_primary_canvas(&world);
        rt.sync_focus_for_player(&mut world, LocalPlayerId(0), Some(p0_btn));
        rt.sync_focus_for_player(&mut world, LocalPlayerId(1), Some(p1_btn));
        assert_eq!(rt.focus.focused_entity(LocalPlayerId(0)), Some(p0_btn));
        assert_eq!(rt.focus.focused_entity(LocalPlayerId(1)), Some(p1_btn));

        // Clearing player 0 focus never touches player 1, and out-of-range player 4 is ignored.
        rt.sync_focus_for_player(&mut world, LocalPlayerId(0), None);
        assert_eq!(rt.focus.focused_entity(LocalPlayerId(0)), None);
        assert_eq!(rt.focus.focused_entity(LocalPlayerId(1)), Some(p1_btn));
        rt.sync_focus_for_player(&mut world, LocalPlayerId(4), Some(p0_btn));
        assert_eq!(rt.focus.focused_entity(LocalPlayerId(4)), None);

        // Foldable vertical hinge maps to Horizontal2; horizontal maps to Vertical2; Desktop -> None.
        let mut display = crate::platform_display::PlatformDisplayState::new(
            PlatformUiProfile::Foldable,
            [1800, 1200],
            1.0,
        );
        display.foldable_hinge = Some(FoldableHingeRegion {
            rect: UiRect::new(880.0, 0.0, 920.0, 1200.0),
            vertical: true,
            occluding: true,
        });
        assert_eq!(
            display.recommended_foldable_split(),
            Some(UiSplitScreenLayout::Horizontal2)
        );
        display.foldable_hinge = Some(FoldableHingeRegion {
            rect: UiRect::new(0.0, 580.0, 1800.0, 620.0),
            vertical: false,
            occluding: true,
        });
        assert_eq!(
            display.recommended_foldable_split(),
            Some(UiSplitScreenLayout::Vertical2)
        );
        display.profile = PlatformUiProfile::Desktop;
        assert_eq!(display.recommended_foldable_split(), None);
    }
}
