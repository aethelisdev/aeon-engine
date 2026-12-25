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
use ae_ui::CosmicTextMeasurer;
use ae_ui::core::dirty::UiDirtyTracker;
use ae_ui::core::layout_solver::{SolvedCanvasLayout, UiLayoutSolveContext, UiLayoutSolver};
use ae_ui::core::reflection::UiWidgetRegistry;
use ae_ui::core::text_edit::UiImeEvent;
use ae_ui::core::traits::UiFeedbackQueue;
use ae_ui::flow::{
    UiActionGraphExecutor, UiFocusManager, UiLayerStack, UiScreenFlowController,
    UiScreenLifecycleEvent,
};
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
    /// Root entities mapped by `screen_id` for automatic `UiElement::visible` synchronization.
    pub screen_roots: BTreeMap<String, ae_ecs::Entity>,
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
    /// Zero-`unsafe` widget property reflection and semantics registry shared via `Arc`.
    pub widget_registry: std::sync::Arc<UiWidgetRegistry>,
    /// Per-entity granular invalidation tracker.
    pub dirty_tracker: UiDirtyTracker,
    /// Most recent solved UI canvas geometry snapshot used for focus and hit validation.
    pub layout: SolvedCanvasLayout,
    /// Indicates [`Self::layout`] needs re-solving before focus or geometry queries.
    pub layout_dirty: bool,
    /// Taffy-backed UI layout solver.
    pub layout_solver: UiLayoutSolver,
    /// Authoritative CPU text measurer used when solving headless and runtime layouts.
    pub text_measurer: CosmicTextMeasurer,
    /// Accessibility / preference flag snapping UI timelines and ScreenFlow transitions.
    pub reduce_motion: bool,
    /// Active UI quality tier enforcing screen preload VRAM budget checks.
    pub quality_tier: ae_ui::core::UiQualityTier,
    /// Localization QA flag expanding layout/glyph text via pseudo-localization markers.
    pub pseudo_localization: bool,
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
    /// Last applied override/`slot_bindings` digest per template instance entity.
    pub template_link_digests: BTreeMap<ae_ecs::Entity, u64>,
    /// Cohesive interaction host (action router, hold, virtual cursor, gestures, drag-drop,
    /// device glyph/cursor policy, IME, and clipboard editing).
    pub interaction: super::interaction::UiInteractionHost,
    /// Shared feedback dispatcher resolving sound GUID/cue maps and retaining haptic pulses.
    pub feedback_dispatcher: crate::ui_platform::UiHostFeedbackDispatcher,
    /// Loaded static UI atlas/font-subset metadata, preloaded screens, and cascade/binding timings.
    pub assets_meta: crate::ui_vfs_assets::RuntimeUiAssetMeta,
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
        let widget_registry = super::widgets::app_ui_widget_registry();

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
            screen_roots: BTreeMap::new(),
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
            text_measurer: CosmicTextMeasurer::new(),
            reduce_motion: false,
            quality_tier: ae_ui::core::UiQualityTier::High,
            pseudo_localization: false,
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
            template_link_digests: BTreeMap::new(),
            interaction: super::interaction::UiInteractionHost::new(),
            feedback_dispatcher: crate::ui_platform::UiHostFeedbackDispatcher::new(),
            assets_meta: crate::ui_vfs_assets::RuntimeUiAssetMeta::default(),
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
        self.layout_solver
            .set_pseudo_localization(self.pseudo_localization);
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
            super::widget_dispatch::dispatch_ui_trigger_event(
                world,
                self,
                Some(ent),
                trigger,
                None,
            );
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
            super::widget_dispatch::dispatch_ui_trigger_event(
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
        pass.set_world_camera_view_proj(Some(flat));
        ae_ui::UnifiedRuntimeUiPass::sync_world_anchors(world, flat, viewport_rect)
    }

    /// Registers or replaces a runtime `.aeuitemplate` asset keyed by persistent [`ae_plugin_api::AssetGuid`].
    pub fn register_template(&mut self, template: ae_ui::reactive::template::UiTemplateAsset) {
        self.templates.insert(template.asset_guid, template);
    }

    /// Instantiates a registered `.aeuitemplate` into `world`, storing its live node map in
    /// [`Self::template_node_maps`] and recording its initial override digest.
    pub fn instantiate_template(
        &mut self,
        world: &mut World,
        template_guid: ae_plugin_api::AssetGuid,
    ) -> Option<ae_ecs::Entity> {
        let template = self.templates.get(&template_guid)?.clone();
        let (root_ent, _) = super::lifecycle::instantiate_template_into_world(
            world,
            &template,
            &mut self.template_node_maps,
            &mut self.template_link_digests,
            &self.widget_registry,
            Some(&mut self.dirty_tracker),
        )?;
        Some(root_ent)
    }

    /// Binds an external entity root to named `<Slot>` `slot_name` on a live template instance.
    pub fn bind_template_slot(
        &mut self,
        world: &mut World,
        instance_root: ae_ecs::Entity,
        slot_name: &str,
        bound_root_guid: ae_plugin_api::EntityGuid,
    ) -> bool {
        let mut ctx = super::lifecycle::TemplateSyncContext {
            templates: &self.templates,
            node_maps: &self.template_node_maps,
            link_digests: &mut self.template_link_digests,
            registry: &self.widget_registry,
            dirty_tracker: Some(&mut self.dirty_tracker),
        };
        super::lifecycle::bind_template_instance_slot(
            world,
            instance_root,
            slot_name,
            bound_root_guid,
            &mut ctx,
        )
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

    /// Advances ScreenFlow transitions, stale template instances, active timelines, motion FX,
    /// composite subtrees, scroll inertia, gestures, prompts, and MVVM bindings for one frame.
    pub fn step_frame(&mut self, world: &mut World, dt_sec: f32) {
        let flow_events = super::lifecycle::step_screen_flow_and_visibility(
            self.screen_flow.as_mut(),
            &self.screen_roots,
            world,
            dt_sec,
            self.reduce_motion,
        );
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
            super::widget_dispatch::dispatch_ui_trigger_event(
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
                Some(&mut self.template_link_digests),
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
        if !self.interaction.pending_text_submits.is_empty() {
            let submits: Vec<ae_ecs::Entity> =
                std::mem::take(&mut self.interaction.pending_text_submits);
            for ent in submits {
                #[cfg(feature = "scripting")]
                if let Ok(text) =
                    world.inspect::<ae_plugin_api::UiTextInput, _>(ent, |t| t.text.clone())
                {
                    self.pending_script_events.push(UiScriptEvent::Submit {
                        entity_bits: ent.to_bits().get(),
                        text,
                    });
                }
                super::widget_dispatch::dispatch_ui_trigger_event(
                    world,
                    self,
                    Some(ent),
                    ae_ui::flow::UiActionTrigger::Submit,
                    Some("submit".to_owned()),
                );
            }
        }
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
                super::widget_dispatch::dispatch_ui_trigger_event(
                    world, self, focus_ent, trigger, None,
                );
            }
        }
        super::pointer_controls::emit_drag_script_events(self);
        super::pointer_controls::emit_virtual_list_bind_script_events(world, self);
        let b_t0 = std::time::Instant::now();
        let _ = self
            .bindings
            .evaluate(world, &self.widget_registry, Some(&mut self.dirty_tracker));
        self.assets_meta.last_binding_eval_us = b_t0.elapsed().as_secs_f64() * 1_000_000.0;
        let focused_bits = self
            .focus
            .focused_entity(ae_ui::flow::LocalPlayerId(0))
            .map_or(0, |e| e.to_bits().get());
        if self.assets_meta.last_interaction_cascade_bits[2] != focused_bits {
            self.assets_meta.last_interaction_cascade_bits[2] = focused_bits;
            let c_t0 = std::time::Instant::now();
            let dir = ae_ui::core::layout_solver::resolve_primary_canvas_direction(world);
            let _ = self.style_engine.apply_cascade_to_world(
                world,
                &self.widget_registry,
                Some(&mut self.dirty_tracker),
                dir,
            );
            self.assets_meta.last_style_cascade_us = c_t0.elapsed().as_secs_f64() * 1_000_000.0;
        }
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
        if events.is_empty() {
            return;
        }
        #[cfg(feature = "scripting")]
        let listeners: Vec<u64> = {
            let mut list: Vec<u64> = world
                .query::<(ae_ecs::Entity, &ae_plugin_api::ScriptStack)>()
                .iter()
                .map(|(e, _)| e.to_bits().get())
                .collect();
            list.sort_unstable();
            list
        };
        #[cfg(not(feature = "scripting"))]
        let _ = world;
        for ev in events {
            let (route, entered) = match ev {
                UiScreenLifecycleEvent::Activated { screen_id } => (screen_id, true),
                UiScreenLifecycleEvent::Deactivated { screen_id } => (screen_id, false),
                UiScreenLifecycleEvent::PreloadRequested { screen_id, assets } => {
                    self.assets_meta.record_screen_preload_with_budget(
                        self.quality_tier,
                        screen_id,
                        assets,
                    );
                    continue;
                }
                UiScreenLifecycleEvent::UnloadRequested { screen_id, .. } => {
                    self.assets_meta.preloaded_screens.remove(&screen_id);
                    continue;
                }
            };
            #[cfg(feature = "scripting")]
            for &listener_entity_bits in &listeners {
                self.pending_script_events
                    .push(UiScriptEvent::ScreenTransition {
                        listener_entity_bits,
                        route: route.clone(),
                        entered,
                    });
            }
            #[cfg(not(feature = "scripting"))]
            let _ = (route, entered);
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
        self.screen_roots.clear();
        self.style_engine = UiStyleEngine::new();
        self.localization = UiLocalizationManager::new("en-US");
        self.focus = UiFocusManager::new();
        self.layers = UiLayerStack::new();
        self.dirty_tracker = UiDirtyTracker::new();
        self.layout = SolvedCanvasLayout::default();
        self.layout_dirty = true;
        self.reduce_motion = false;
        self.pseudo_localization = false;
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
        self.template_link_digests.clear();
        self.assets_meta.static_atlas = None;
        self.assets_meta.preloaded_screens.clear();
        self.interaction.clear();
    }
}
