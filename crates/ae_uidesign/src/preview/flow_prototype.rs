// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! In-editor clickable `.aeuiflow` live prototype runner executing `Push`, `Pop`, and `Replace`
//! transitions directly inside the UI Designer without entering Play mode.
//!
//! Delegates all stack transitions, transition input gating, and lifecycle notifications strictly
//! to [`UiScreenFlowController`].

use ae_plugin_api::EntityGuid;
use ae_ui_flow::action_graph::{UiActionGraphAsset, UiActionTrigger, UiNoCodeAction};
use ae_ui_flow::layers::UiLayerKind;
use ae_ui_flow::screen_flow::{
    TransitionInputPolicy, UiFlowAsset, UiFlowError, UiFlowNavMode, UiFlowOpOutcome, UiFlowRoute,
    UiFlowTransitionSpec, UiScreenDescriptor, UiScreenFlowController, UiScreenLifecycleEvent,
};

/// Maximum lifecycle events retained inside [`UiFlowPrototypeState::recent_events`].
pub const MAX_PROTOTYPE_EVENTS: usize = 16;

/// Resolved drawable wireframe rectangle produced for a live prototype screen preview node.
#[derive(Debug, Clone, PartialEq)]
pub struct PrototypePreviewNode {
    /// Display name or text caption rendered inside the node box.
    pub label: String,
    /// Resolved virtual-canvas rectangle `[min_x, min_y, max_x, max_y]`.
    pub bounds: [f32; 4],
    /// Optional fill RGBA color extracted from `UiPanel` component defaults.
    pub fill: Option<[f32; 4]>,
}

/// Resolves the active prototype screen's `.aeuitemplate`/`.aeuitree` nodes into drawable
/// virtual-canvas rectangles without touching disk or entering Play mode.
#[must_use]
pub fn resolve_active_prototype_preview(
    flow_proto: &UiFlowPrototypeState,
    template_catalog: &crate::UiTemplateCatalogState,
    canvas_w: f32,
    canvas_h: f32,
) -> Option<(
    String,
    Option<ae_plugin_api::AssetGuid>,
    Vec<PrototypePreviewNode>,
)> {
    if !flow_proto.active {
        return None;
    }
    let screen_id = flow_proto.current_screen()?.to_owned();
    let tpl_guid = flow_proto
        .flow
        .screens
        .iter()
        .find(|s| s.screen_id == screen_id)
        .and_then(|s| s.template_asset);
    let mut nodes_out = Vec::new();
    if let Some(guid) = tpl_guid
        && let Some(entry) = template_catalog
            .entries
            .iter()
            .find(|e| e.asset.asset_guid == guid)
        && let Ok(resolved) = entry.resolve_preview()
    {
        for (idx, (_, node)) in resolved.nodes.iter().enumerate() {
            let elem_props = node.components.get("UiElement");
            let pos = elem_props
                .and_then(|m| m.get("anchored_position"))
                .and_then(|v| match v {
                    ae_ui_core::reflection::UiPropertyValue::Vec2(p) => Some(*p),
                    _ => None,
                })
                .unwrap_or([24.0 + (idx as f32) * 18.0, 56.0 + (idx as f32) * 44.0]);
            let sz = elem_props
                .and_then(|m| m.get("size_delta"))
                .and_then(|v| match v {
                    ae_ui_core::reflection::UiPropertyValue::Vec2(s) => Some(*s),
                    _ => None,
                })
                .unwrap_or([180.0_f32.min(canvas_w * 0.4), 36.0_f32.min(canvas_h * 0.2)]);
            let x0 = pos[0].clamp(0.0, canvas_w.max(1.0));
            let y0 = pos[1].clamp(0.0, canvas_h.max(1.0));
            let x1 = (x0 + sz[0].max(24.0)).min(canvas_w.max(x0 + 24.0));
            let y1 = (y0 + sz[1].max(20.0)).min(canvas_h.max(y0 + 20.0));
            let label = node
                .components
                .get("UiText")
                .and_then(|m| m.get("text"))
                .and_then(|v| match v {
                    ae_ui_core::reflection::UiPropertyValue::Text(t) if !t.is_empty() => {
                        Some(t.clone())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| format!("Node {:04x}", node.guid.0 & 0xFFFF));
            let fill = node
                .components
                .get("UiPanel")
                .and_then(|m| m.get("background_color"))
                .and_then(|v| match v {
                    ae_ui_core::reflection::UiPropertyValue::Color(c) => Some(*c),
                    _ => None,
                });
            nodes_out.push(PrototypePreviewNode {
                label,
                bounds: [x0, y0, x1, y1],
                fill,
            });
        }
    }
    Some((screen_id, tpl_guid, nodes_out))
}

/// Persistent in-editor live Screen Flow prototype session state.
#[derive(Debug, Clone)]
pub struct UiFlowPrototypeState {
    /// Whether clickable prototype preview mode is currently active.
    pub active: bool,
    /// Flow asset graph driving prototype screens and clickable routes.
    pub flow: UiFlowAsset,
    /// All workspace `.aeuiflow` assets discovered during catalog scanning (`(label, asset)`).
    pub catalog: Vec<(String, UiFlowAsset)>,
    /// Selected index inside [`Self::catalog`].
    pub active_catalog_idx: usize,
    controller: Option<UiScreenFlowController>,
    /// Result of the latest navigation action executed in prototype mode.
    pub last_outcome: Option<UiFlowOpOutcome>,
    /// Bounded recent lifecycle events emitted during prototyping.
    pub recent_events: Vec<UiScreenLifecycleEvent>,
    /// Bounded recent `.aeuiaction` execution trace entries produced without Play mode.
    pub action_log: Vec<String>,
}

impl Default for UiFlowPrototypeState {
    fn default() -> Self {
        Self::new(default_demo_flow())
    }
}

impl UiFlowPrototypeState {
    /// Constructs an inactive prototype state backed by `flow`.
    #[must_use]
    pub const fn new(flow: UiFlowAsset) -> Self {
        Self {
            active: false,
            flow,
            catalog: Vec::new(),
            active_catalog_idx: 0,
            controller: None,
            last_outcome: None,
            recent_events: Vec::new(),
            action_log: Vec::new(),
        }
    }

    /// Initializes the live flow controller and activates clickable preview mode.
    ///
    /// # Errors
    /// Returns [`UiFlowError`] when [`Self::flow`] fails validation.
    pub fn enter(&mut self) -> Result<(), UiFlowError> {
        let mut controller = UiScreenFlowController::from_asset(self.flow.clone())?;
        self.recent_events.clear();
        self.action_log.clear();
        self.record_events(controller.drain_events());
        self.controller = Some(controller);
        self.active = true;
        self.last_outcome = Some(UiFlowOpOutcome::Executed);
        Ok(())
    }

    /// Stops prototype preview mode and drops the transient screen stack controller.
    pub fn exit(&mut self) {
        self.active = false;
        self.controller = None;
        self.last_outcome = None;
        self.recent_events.clear();
        self.action_log.clear();
    }

    /// Rebuilds the active prototype stack back to `flow.initial_screen`.
    pub fn reset(&mut self) -> Result<(), UiFlowError> {
        self.enter()
    }

    /// Validates and replaces [`Self::flow`], restarting the live stack if preview mode is active.
    pub fn set_flow_asset(&mut self, asset: UiFlowAsset) -> Result<(), UiFlowError> {
        let ctrl = UiScreenFlowController::from_asset(asset.clone())?;
        self.flow = asset;
        if self.active {
            self.controller = Some(ctrl);
            self.recent_events.clear();
            self.last_outcome = Some(UiFlowOpOutcome::Executed);
        }
        Ok(())
    }

    /// Replaces [`Self::catalog`] with all discovered workspace flows and activates index `0`
    /// when non-empty.
    pub fn set_catalog(&mut self, flows: Vec<(String, UiFlowAsset)>) {
        self.catalog = flows;
        self.active_catalog_idx = 0;
        if let Some((_, first)) = self.catalog.first() {
            let _ = self.set_flow_asset(first.clone());
        }
    }

    /// Activates the cataloged `.aeuiflow` entry at `idx` when valid.
    pub fn select_catalog_index(&mut self, idx: usize) -> Result<(), UiFlowError> {
        let Some((_, asset)) = self.catalog.get(idx) else {
            return Ok(());
        };
        let cloned = asset.clone();
        self.set_flow_asset(cloned)?;
        self.active_catalog_idx = idx;
        Ok(())
    }

    /// Serializes and writes [`Self::flow`] as `.aeuiflow` JSON to `path`.
    pub fn save_to_path(&self, path: &std::path::Path) -> Result<(), String> {
        let json = self.flow.to_json().map_err(|e| e.to_string())?;
        crate::editors::io::write_text_file(path, &json)
    }

    /// Reads, validates, and loads a `.aeuiflow` JSON asset from `path` without clobbering state on failure.
    pub fn load_from_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        let raw = crate::editors::io::read_text_file(path)?;
        let upgraded = ae_ui_reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
            &raw,
            Some(ae_plugin_api::UiAssetKind::Flow),
        )
        .map_err(|e| e.to_string())?;
        let asset = UiFlowAsset::from_json(&upgraded).map_err(|e| e.to_string())?;
        self.set_flow_asset(asset).map_err(|e| e.to_string())
    }

    /// Returns the active topmost screen ID while prototype mode is running.
    #[must_use]
    pub fn current_screen(&self) -> Option<&str> {
        self.controller.as_ref()?.current_screen()
    }

    /// Returns the ordered bottom-to-top screen stack IDs during preview mode.
    #[must_use]
    pub fn stack_screen_ids(&self) -> Vec<String> {
        self.controller.as_ref().map_or_else(Vec::new, |ctrl| {
            ctrl.stack().iter().map(|e| e.screen_id.clone()).collect()
        })
    }

    /// Returns routes originating from the active top screen for clickable button generation.
    #[must_use]
    pub fn available_routes(&self) -> Vec<UiFlowRoute> {
        let Some(current) = self.current_screen() else {
            return Vec::new();
        };
        self.flow
            .routes
            .iter()
            .filter(|route| route.from_screen == current)
            .cloned()
            .collect()
    }

    /// Fires a named route trigger on the active prototype stack without entering Play mode.
    ///
    /// Instant preview mode steps transitions to completion immediately when `instant_step` is
    /// `true`, keeping editor button clicks crisp.
    pub fn trigger_route(&mut self, trigger: &str, instant_step: bool) -> UiFlowOpOutcome {
        let Some(controller) = self.controller.as_mut() else {
            self.last_outcome = Some(UiFlowOpOutcome::RejectedUnknownScreen);
            return UiFlowOpOutcome::RejectedUnknownScreen;
        };
        let outcome = controller.trigger_route(trigger);
        let mut events = controller.drain_events();
        if instant_step {
            events.extend(controller.step(0.0, true));
        }
        self.record_events(events);
        self.last_outcome = Some(outcome);
        outcome
    }

    /// Pops the topmost prototype screen respecting `allow_back`.
    pub fn back(&mut self, instant_step: bool) -> UiFlowOpOutcome {
        let Some(controller) = self.controller.as_mut() else {
            self.last_outcome = Some(UiFlowOpOutcome::RejectedRootPop);
            return UiFlowOpOutcome::RejectedRootPop;
        };
        let outcome = controller.back(None);
        let mut events = controller.drain_events();
        if instant_step {
            events.extend(controller.step(0.0, true));
        }
        self.record_events(events);
        self.last_outcome = Some(outcome);
        outcome
    }

    /// Advances an in-flight prototype transition by `dt_sec`.
    pub fn advance(&mut self, dt_sec: f32) {
        let Some(controller) = self.controller.as_mut() else {
            return;
        };
        let events = controller.step(dt_sec, false);
        self.record_events(events);
    }

    /// Evaluates enabled rules in `graph` matching `trigger` against the live prototype flow
    /// controller without entering Play mode, returning the number of executed actions.
    pub fn fire_action_graph(
        &mut self,
        graph: &UiActionGraphAsset,
        trigger: &UiActionTrigger,
        source_guid: Option<EntityGuid>,
        instant_step: bool,
    ) -> usize {
        if !self.active || self.controller.is_none() {
            return 0;
        }
        let mut executed = 0_usize;
        for rule in &graph.rules {
            if !rule.enabled || &rule.trigger != trigger {
                continue;
            }
            if rule.source_guid.is_some()
                && source_guid.is_some()
                && rule.source_guid != source_guid
            {
                continue;
            }
            for action in &rule.actions {
                self.apply_prototype_action(&rule.id, action, instant_step);
                executed += 1;
            }
        }
        executed
    }

    fn apply_prototype_action(
        &mut self,
        rule_id: &str,
        action: &UiNoCodeAction,
        instant_step: bool,
    ) {
        let mut events = Vec::new();
        let summary = match action {
            UiNoCodeAction::PushScreen {
                screen_id,
                transition,
            } => {
                if let Some(ctrl) = self.controller.as_mut() {
                    let out = ctrl.push(screen_id, *transition);
                    events.extend(ctrl.drain_events());
                    if instant_step {
                        events.extend(ctrl.step(0.0, true));
                    }
                    self.last_outcome = Some(out);
                }
                format!("[{rule_id}] PushScreen({screen_id})")
            }
            UiNoCodeAction::PopScreen { transition } => {
                if let Some(ctrl) = self.controller.as_mut() {
                    let out = ctrl.pop(*transition);
                    events.extend(ctrl.drain_events());
                    if instant_step {
                        events.extend(ctrl.step(0.0, true));
                    }
                    self.last_outcome = Some(out);
                }
                format!("[{rule_id}] PopScreen")
            }
            UiNoCodeAction::PlayUiAnim { clip_name, .. } => {
                format!("[{rule_id}] PlayUiAnim({clip_name})")
            }
            UiNoCodeAction::PlayAudio { cue, .. } => format!("[{rule_id}] PlayAudio({cue})"),
            UiNoCodeAction::SetViewModelProp {
                view_model,
                property_path,
                ..
            } => format!("[{rule_id}] SetVM({view_model}.{property_path})"),
            UiNoCodeAction::SetFocus { player_index, .. } => {
                format!("[{rule_id}] SetFocus(P{player_index})")
            }
            UiNoCodeAction::ToggleVisible { mode, .. } => {
                format!("[{rule_id}] ToggleVisible({mode:?})")
            }
        };
        if !events.is_empty() {
            self.record_events(events);
        }
        self.action_log.push(summary);
        cap_prototype_vec(&mut self.action_log);
    }

    fn record_events(&mut self, events: Vec<UiScreenLifecycleEvent>) {
        self.recent_events.extend(events);
        cap_prototype_vec(&mut self.recent_events);
    }
}

fn cap_prototype_vec<T>(buf: &mut Vec<T>) {
    if buf.len() > MAX_PROTOTYPE_EVENTS {
        let drop_count = buf.len() - MAX_PROTOTYPE_EVENTS;
        buf.drain(..drop_count);
    }
}

/// Returns a human-readable static label for a [`UiFlowNavMode`].
#[must_use]
pub const fn nav_mode_label(mode: UiFlowNavMode) -> &'static str {
    match mode {
        UiFlowNavMode::Push => "Push",
        UiFlowNavMode::Replace => "Replace",
        UiFlowNavMode::Pop => "Pop",
    }
}

/// Returns a human-readable static label for a [`UiFlowOpOutcome`].
#[must_use]
pub const fn flow_outcome_label(outcome: UiFlowOpOutcome) -> &'static str {
    match outcome {
        UiFlowOpOutcome::Executed => "Executed",
        UiFlowOpOutcome::ReversedMidTransition => "Reversed",
        UiFlowOpOutcome::Queued => "Queued",
        UiFlowOpOutcome::RejectedBlockedByTransition => "Blocked (Transitioning)",
        UiFlowOpOutcome::RejectedQueueFull => "Rejected (Queue Full)",
        UiFlowOpOutcome::RejectedUnknownScreen => "Rejected (Unknown Screen)",
        UiFlowOpOutcome::RejectedRootPop => "Rejected (Root Screen)",
        UiFlowOpOutcome::RejectedBackDisallowed => "Rejected (Back Disallowed)",
    }
}

/// Builds a concise 3-screen demo `.aeuiflow` demonstrating `Push`, `Replace`, and `Pop`.
#[must_use]
pub fn default_demo_flow() -> UiFlowAsset {
    let mut main_menu = UiScreenDescriptor::new("main_menu", UiLayerKind::Menu);
    main_menu.allow_back = false;
    let settings = UiScreenDescriptor::new("settings", UiLayerKind::Menu);
    let confirm = UiScreenDescriptor::new("confirm_reset", UiLayerKind::Modal);
    let mut flow = UiFlowAsset::new(
        "main_menu",
        vec![main_menu, settings, confirm],
        vec![
            UiFlowRoute {
                from_screen: "main_menu".to_string(),
                trigger: "open_settings".to_string(),
                to_screen: "settings".to_string(),
                mode: UiFlowNavMode::Push,
                transition: None,
            },
            UiFlowRoute {
                from_screen: "settings".to_string(),
                trigger: "open_confirm".to_string(),
                to_screen: "confirm_reset".to_string(),
                mode: UiFlowNavMode::Push,
                transition: None,
            },
            UiFlowRoute {
                from_screen: "settings".to_string(),
                trigger: "switch_to_confirm".to_string(),
                to_screen: "confirm_reset".to_string(),
                mode: UiFlowNavMode::Replace,
                transition: None,
            },
            UiFlowRoute {
                from_screen: "confirm_reset".to_string(),
                trigger: "close".to_string(),
                to_screen: "settings".to_string(),
                mode: UiFlowNavMode::Pop,
                transition: None,
            },
        ],
    );
    flow.default_transition = UiFlowTransitionSpec {
        duration_sec: 0.2,
        input_policy: TransitionInputPolicy::BlockDuringTransition,
        ..UiFlowTransitionSpec::default()
    };
    flow
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    #[test]
    fn resolve_active_prototype_preview_returns_none_when_inactive_and_nodes_when_active() {
        let mut proto = UiFlowPrototypeState::default();
        let mut catalog = crate::UiTemplateCatalogState::default();
        assert!(resolve_active_prototype_preview(&proto, &catalog, 800.0, 600.0).is_none());

        let tpl_guid = ae_plugin_api::AssetGuid::from_raw(0xABCD);
        let root_guid = ae_plugin_api::EntityGuid::from_raw(0x1111);
        let mut tpl = ae_ui_reactive::template::UiTemplateAsset::new(
            tpl_guid, "MenuTpl", root_guid, "MenuRoot",
        );
        tpl.nodes[0].components.insert(
            "UiText".to_owned(),
            std::collections::BTreeMap::from([(
                "text".to_owned(),
                ae_ui_core::reflection::UiPropertyValue::Text("Play".to_owned()),
            )]),
        );
        catalog
            .entries
            .push(crate::UiTemplateCatalogEntry::from_asset(tpl));

        let mut screen = UiScreenDescriptor::new("main", UiLayerKind::Menu);
        screen.template_asset = Some(tpl_guid);
        let flow = UiFlowAsset::new("main", vec![screen], Vec::new());
        proto.set_flow_asset(flow).expect("flow valid");
        proto.enter().expect("enter prototype");

        let (sid, asset, nodes) = resolve_active_prototype_preview(&proto, &catalog, 800.0, 600.0)
            .expect("active preview");
        assert_eq!(sid, "main");
        assert_eq!(asset, Some(tpl_guid));
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].label, "Play");
    }
}
