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
use ae_ui::core::traits::{MonospaceMockTextMeasurer, UiFeedbackQueue};
use ae_ui::flow::{
    UiActionGraphExecutor, UiFocusManager, UiLayerStack, UiScreenFlowController,
    UiScreenLifecycleEvent,
};
use ae_ui::prelude::{SafeAreaInsets, register_atomic_widgets};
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
            anim_clips: BTreeMap::new(),
            active_anims: BTreeMap::new(),
            recorded_anim_events: Vec::new(),
            action_executor: UiActionGraphExecutor::new(),
            recorded_action_triggers: Vec::new(),
            #[cfg(feature = "scripting")]
            pending_script_events: Vec::new(),
        }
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
            safe_area: SafeAreaInsets::default(),
            dpi_scale: 1.0,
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

    /// Advances ScreenFlow transitions, active timelines, and lifecycle events for one frame.
    pub fn step_frame(&mut self, world: &mut World, dt_sec: f32) {
        let flow_events = self
            .screen_flow
            .as_mut()
            .map(|flow| flow.step(dt_sec, self.reduce_motion))
            .unwrap_or_default();
        self.push_screen_lifecycle_events(world, flow_events);
        self.step_animations(world, dt_sec);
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

    /// Resets transient Play-session bindings, focus, layers, timelines, and pending script events.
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
        self.feedback_queue = UiFeedbackQueue::default();
        self.active_anims.clear();
        self.recorded_anim_events.clear();
        self.recorded_action_triggers.clear();
        #[cfg(feature = "scripting")]
        self.pending_script_events.clear();
    }
}
