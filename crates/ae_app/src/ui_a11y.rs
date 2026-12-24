// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared runtime accessibility host bridging `UiAccessibilitySettings`, `UiDyslexiaFontProfile`,
//! `Switch-Access`, direct Live Region TTS flushing into the host's authoritative
//! [`UiTtsBackend`], incremental `accesskit::TreeUpdate` draining, bidirectional `ActionRequest`
//! dispatch, and `high_contrast` theme resolution across `ae_runtime` and `ae_editor_app`.

use crate::simulation_host::ui::UiRuntimeState;
use crate::simulation_host::ui::widget_dispatch::{
    activate_widget_entity, adjust_widget_step, dispatch_ui_trigger_event,
    emit_atomic_value_changed,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiDirtyFlags, UiSlider, UiSpinBox, UiTextInput};
use ae_ui::accesskit_bridge::UiA11yActionEvent;
use ae_ui::core::{
    DirtyReason, UiAccessibilitySettings, UiDyslexiaFontProfile, UiLiveRegionPoliteness,
    UiTtsBackend,
};
use ae_ui::flow::{LocalPlayerId, UiActionTrigger};
use ae_ui::reactive::UiThemeAsset;
use ae_ui::widgets::set_dropdown_open;
use ae_ui::{UnifiedRuntimeUiPass, accesskit, is_canvas_group_chain_interactable};
use std::collections::BTreeMap;

/// Default theme preset key selected automatically when `UiAccessibilitySettings::high_contrast`
/// is enabled.
pub const HIGH_CONTRAST_THEME_ID: &str = "high_contrast";

/// Selects the active [`UiThemeAsset`], overriding `preferred_theme_id` with
/// [`HIGH_CONTRAST_THEME_ID`] whenever `settings.high_contrast` is enabled and present.
#[must_use]
pub fn resolve_theme_for_accessibility<'a>(
    themes: &'a BTreeMap<String, UiThemeAsset>,
    settings: &UiAccessibilitySettings,
    preferred_theme_id: &str,
) -> Option<&'a UiThemeAsset> {
    if settings.high_contrast
        && let Some(hc) = themes.get(HIGH_CONTRAST_THEME_ID)
    {
        return Some(hc);
    }
    themes
        .get(preferred_theme_id)
        .or_else(|| themes.values().next())
}

/// Persistent host-side accessibility coordinator owned by `RuntimeSession` and `EditorSession`.
#[derive(Debug, Default)]
pub struct UiAccessibilityHost {
    /// Active dyslexia-friendly readability profile forwarded into layout measurement and shaping.
    pub dyslexia_profile: UiDyslexiaFontProfile,
    /// Whether Switch-Access scanning is enabled over visible interactive UI nodes.
    pub switch_access_enabled: bool,
    /// Most recent incremental `AccessKit` `TreeUpdate` captured from `UnifiedRuntimeUiPass`.
    last_tree_update: Option<accesskit::TreeUpdate>,
    typography_initialized: bool,
    opentype_features: ae_ui::core::UiOpenTypeFeatureSet,
    default_font_weight: Option<u16>,
    ruby_annotations: Vec<ae_ui::core::RubyAnnotation>,
    text_path: Option<(ae_ui::core::ArcLengthPath, f32)>,
    typography_dirty: bool,
}

impl UiAccessibilityHost {
    /// Applies optional VFS `Config/accessibility.json` overrides onto host flags and typography.
    pub fn apply_config(&mut self, cfg: &crate::ui_vfs_assets::RuntimeUiAccessibilityConfig) {
        self.dyslexia_profile = cfg.dyslexia_profile.sanitized();
        self.switch_access_enabled = cfg.switch_access_enabled;
        let mut features = ae_ui::core::UiOpenTypeFeatureSet::default();
        for tag in &cfg.opentype_features {
            let bytes = tag.as_bytes();
            if bytes.len() == 4 {
                features.set_feature(
                    ae_ui::core::UiOpenTypeFeatureTag([bytes[0], bytes[1], bytes[2], bytes[3]]),
                    1,
                );
            }
        }
        self.opentype_features = features;
        self.default_font_weight = cfg.default_font_weight.map(|w| w.clamp(100, 900));
        self.ruby_annotations = cfg
            .ruby_annotations
            .iter()
            .map(|r| ae_ui::core::RubyAnnotation {
                base_text: r.base_text.clone(),
                ruby_text: r.ruby_text.clone(),
                ruby_scale: r.ruby_scale.clamp(0.25, 1.0),
                gap_px: r.gap_px.max(0.0),
            })
            .collect();
        self.text_path = cfg.text_path_points.as_deref().and_then(|pts| {
            (pts.len() >= 2).then(|| {
                (
                    ae_ui::core::ArcLengthPath::from_polyline(pts),
                    cfg.text_path_start_distance.max(0.0),
                )
            })
        });
        self.typography_dirty = true;
    }

    /// Creates a new accessibility host with default readability settings.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Synchronizes global settings, dyslexia profile, switch-access mode, live-region TTS
    /// announcements (flushed directly into `tts` without double-draining), and incremental
    /// `AccessKit` tree updates against `pass`.
    ///
    /// Returns the number of live-region announcements flushed into `tts`.
    pub fn sync_into_pass(
        &mut self,
        settings: UiAccessibilitySettings,
        pass: &mut UnifiedRuntimeUiPass,
        tts: &mut dyn UiTtsBackend,
    ) -> usize {
        if !self.typography_initialized {
            self.typography_initialized = true;
            pass.configure_typography(
                self.opentype_features.clone(),
                ae_ui::core::UiWritingMode::HorizontalLtr,
                vec![
                    "Noto Sans".to_owned(),
                    "DejaVu Sans".to_owned(),
                    "Liberation Sans".to_owned(),
                ],
                Vec::new(),
            );
            self.typography_dirty = true;
        }
        if self.typography_dirty {
            self.typography_dirty = false;
            pass.set_opentype_features(self.opentype_features.clone());
            pass.set_default_weight(self.default_font_weight.unwrap_or(400));
            pass.set_ruby_annotations(self.ruby_annotations.clone());
            let (path, start_dist) = self
                .text_path
                .clone()
                .map_or((None, 0.0), |(p, d)| (Some(p), d));
            pass.set_text_path(path, start_dist);
        }
        pass.set_accessibility(settings);
        pass.set_dyslexia_profile(self.dyslexia_profile);
        pass.set_switch_access_enabled(self.switch_access_enabled);
        let flushed = pass.flush_live_regions_to_tts(tts);
        if let Some(update) = pass.take_last_a11y_update() {
            self.last_tree_update = Some(update);
        }
        flushed
    }

    /// Registers or clears an entity's live-region politeness override on `pass`.
    pub fn set_live_region(
        &self,
        pass: &mut UnifiedRuntimeUiPass,
        entity: Entity,
        politeness: Option<UiLiveRegionPoliteness>,
    ) {
        pass.set_entity_live_region(entity, politeness);
    }

    /// Takes the latest captured incremental `AccessKit` [`accesskit::TreeUpdate`] for forwarding
    /// to an OS accessibility adapter.
    pub fn take_tree_update(&mut self) -> Option<accesskit::TreeUpdate> {
        self.last_tree_update.take()
    }
}

/// Translates and applies queued OS `AccessKit` [`accesskit::ActionRequest`] events onto the
/// live ECS world, `UiRuntimeState`, and `UnifiedRuntimeUiPass` focus mirror.
///
/// Returns the number of action requests successfully applied.
pub fn apply_a11y_action_requests(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    pass: &mut UnifiedRuntimeUiPass,
    requests: &[accesskit::ActionRequest],
) -> usize {
    let mut applied = 0usize;
    for request in requests {
        let Some(event) = pass.translate_a11y_action_request(request) else {
            continue;
        };
        let is_focus = matches!(event, UiA11yActionEvent::Focus { .. });
        if apply_a11y_action_event(world, runtime, &event) {
            if is_focus {
                pass.set_focused_entity_for_player(
                    LocalPlayerId(0),
                    runtime.focus.focused_entity(LocalPlayerId(0)),
                );
            }
            applied += 1;
        }
    }
    applied
}

/// Applies one decoded [`UiA11yActionEvent`] to `world` and `runtime`, rejecting unknown
/// entities and controls blocked by disabled ancestor `UiCanvasGroup` chains.
///
/// Returns `true` when the target accepted and processed the accessibility action.
pub fn apply_a11y_action_event(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    event: &UiA11yActionEvent,
) -> bool {
    let entity_bits = match event {
        UiA11yActionEvent::Click { entity_bits }
        | UiA11yActionEvent::Focus { entity_bits }
        | UiA11yActionEvent::SetValue { entity_bits, .. }
        | UiA11yActionEvent::Increment { entity_bits }
        | UiA11yActionEvent::Decrement { entity_bits }
        | UiA11yActionEvent::Expand { entity_bits }
        | UiA11yActionEvent::Collapse { entity_bits } => *entity_bits,
    };
    let Some(entity) = Entity::from_bits(entity_bits) else {
        return false;
    };
    if !world.contains(entity) || !is_canvas_group_chain_interactable(world, entity) {
        return false;
    }

    match event {
        UiA11yActionEvent::Focus { .. } => {
            if runtime.layout.is_empty() {
                runtime.ensure_layout_solved(world);
            }
            let updated = runtime.focus.set_focus(
                LocalPlayerId(0),
                Some(entity),
                world,
                &runtime.layout,
                &runtime.layers,
            );
            updated == Some(entity)
        }
        UiA11yActionEvent::Click { .. } => {
            activate_widget_entity(world, runtime, entity, 0);
            true
        }
        UiA11yActionEvent::Increment { .. } => adjust_widget_step(world, runtime, entity, 1, 0),
        UiA11yActionEvent::Decrement { .. } => adjust_widget_step(world, runtime, entity, -1, 0),
        UiA11yActionEvent::SetValue { value, .. } => {
            apply_a11y_set_value(world, runtime, entity, value)
        }
        UiA11yActionEvent::Expand { .. } => set_dropdown_open(
            world,
            entity,
            true,
            &mut runtime.layers,
            LocalPlayerId(0),
            Some(&mut runtime.dirty_tracker),
        ),
        UiA11yActionEvent::Collapse { .. } => set_dropdown_open(
            world,
            entity,
            false,
            &mut runtime.layers,
            LocalPlayerId(0),
            Some(&mut runtime.dirty_tracker),
        ),
    }
}

fn apply_a11y_set_value(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity: Entity,
    raw_value: &str,
) -> bool {
    if world.contains(entity)
        && let Ok(ti) = world.get_mut::<UiTextInput>(entity)
    {
        if !ti.is_enabled || ti.read_only {
            return false;
        }
        let next = match ti.max_length {
            Some(cap) => raw_value.chars().take(cap).collect::<String>(),
            None => raw_value.to_owned(),
        };
        if ti.text == next {
            return false;
        }
        ti.text = next;
        let _ = runtime.dirty_tracker.mark_dirty(
            world,
            entity,
            UiDirtyFlags {
                layout_dirty: true,
                paint_dirty: true,
                semantics_dirty: true,
                ..UiDirtyFlags::default()
            },
            DirtyReason::TextChanged,
        );
        dispatch_ui_trigger_event(
            world,
            runtime,
            Some(entity),
            UiActionTrigger::ValueChanged {
                widget_type: "UiTextInput".to_owned(),
                property: "text".to_owned(),
            },
            None,
        );
        return true;
    }

    let Ok(parsed) = raw_value.trim().parse::<f32>() else {
        return false;
    };
    if !parsed.is_finite() {
        return false;
    }

    if let Ok(slider) = world.get_mut::<UiSlider>(entity) {
        if !slider.is_enabled {
            return false;
        }
        let clamped = parsed.clamp(slider.min, slider.max);
        if (slider.value - clamped).abs() <= f32::EPSILON {
            return false;
        }
        slider.value = clamped;
        mark_numeric_value_changed(world, runtime, entity, "UiSlider");
        return true;
    }

    if let Ok(spin) = world.get_mut::<UiSpinBox>(entity) {
        if !spin.is_enabled {
            return false;
        }
        let clamped = parsed.clamp(spin.min, spin.max);
        if (spin.value - clamped).abs() <= f32::EPSILON {
            return false;
        }
        spin.value = clamped;
        mark_numeric_value_changed(world, runtime, entity, "UiSpinBox");
        return true;
    }

    false
}

fn mark_numeric_value_changed(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity: Entity,
    widget_type: &str,
) {
    let _ = runtime.dirty_tracker.mark_dirty(
        world,
        entity,
        UiDirtyFlags {
            paint_dirty: true,
            semantics_dirty: true,
            ..UiDirtyFlags::default()
        },
        DirtyReason::SemanticsChanged,
    );
    emit_atomic_value_changed(world, runtime, entity);
    dispatch_ui_trigger_event(
        world,
        runtime,
        Some(entity),
        UiActionTrigger::ValueChanged {
            widget_type: widget_type.to_owned(),
            property: "value".to_owned(),
        },
        None,
    );
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ae_plugin_api::{Parent, UiAnchor, UiCanvas, UiCanvasGroup, UiCheckbox, UiElement};
    use ae_ui::core::RecordingTtsBackend;
    use ae_ui::reactive::UiThemeMode;

    pub(crate) fn try_headless_gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            flags: wgpu::InstanceFlags::from_build_config(),
            backend_options: wgpu::BackendOptions::default(),
            display: Default::default(),
            memory_budget_thresholds: Default::default(),
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
                ..Default::default()
            }))
        })
        .ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("ae_app_a11y_test_device"),
            required_features: wgpu::Features::empty(),
            required_limits: adapter.limits(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
            experimental_features: Default::default(),
        }))
        .ok()
    }

    #[test]
    fn high_contrast_theme_override_and_fallback_work_deterministically() {
        let mut themes = BTreeMap::new();
        themes.insert("dark".to_string(), UiThemeAsset::dark_default());
        themes.insert(
            HIGH_CONTRAST_THEME_ID.to_string(),
            UiThemeAsset::high_contrast_default(),
        );
        let mut hc_only = UiThemeAsset::new("custom_dark", UiThemeMode::Dark);
        hc_only.theme_id = "custom_dark".to_string();
        themes.insert("custom_dark".to_string(), hc_only);

        let normal = UiAccessibilitySettings::DEFAULT;
        assert_eq!(
            resolve_theme_for_accessibility(&themes, &normal, "custom_dark")
                .expect("theme")
                .theme_id,
            "custom_dark"
        );

        let hc = UiAccessibilitySettings {
            high_contrast: true,
            ..UiAccessibilitySettings::DEFAULT
        };
        assert_eq!(
            resolve_theme_for_accessibility(&themes, &hc, "custom_dark")
                .expect("hc theme")
                .theme_id,
            HIGH_CONTRAST_THEME_ID
        );

        assert!(resolve_theme_for_accessibility(&themes, &normal, "missing").is_some());
        assert!(resolve_theme_for_accessibility(&BTreeMap::new(), &hc, "dark").is_none());
    }

    #[test]
    fn sync_into_pass_flushes_live_regions_directly_to_caller_tts_without_starvation() {
        let Some((device, queue)) = try_headless_gpu() else {
            return;
        };
        let mut pass = UnifiedRuntimeUiPass::new(&device, &queue);
        let mut host = UiAccessibilityHost::new();
        let mut os_tts = RecordingTtsBackend::default();

        let _ = pass
            .live_regions_mut()
            .announce(UiLiveRegionPoliteness::Off, "Ignored", false);
        let _ = pass
            .live_regions_mut()
            .announce(UiLiveRegionPoliteness::Assertive, "   ", false);
        let _ =
            pass.live_regions_mut()
                .announce(UiLiveRegionPoliteness::Assertive, "Health low", true);

        let flushed = host.sync_into_pass(UiAccessibilitySettings::DEFAULT, &mut pass, &mut os_tts);
        assert_eq!(flushed, 1);
        assert_eq!(os_tts.spoken.len(), 1);
        assert_eq!(os_tts.spoken[0].text, "Health low");
        assert_eq!(os_tts.stop_count, 1);
    }

    #[test]
    fn apply_a11y_action_event_routes_valid_actions_and_rejects_invalid_targets() {
        let mut world = World::new();
        let mut runtime = UiRuntimeState::new();
        let canvas = world.spawn((
            UiCanvas::default(),
            UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
        ));
        let checkbox = world.spawn((
            Parent(canvas),
            UiElement::new(UiAnchor::TopLeft, [8.0, 8.0], [120.0, 28.0]),
            UiCheckbox {
                label: "Audio".to_owned(),
                is_checked: false,
                ..UiCheckbox::default()
            },
        ));
        let slider = world.spawn((
            Parent(canvas),
            UiElement::new(UiAnchor::TopLeft, [8.0, 44.0], [120.0, 24.0]),
            UiSlider {
                min: 0.0,
                max: 10.0,
                value: 5.0,
                ..UiSlider::default()
            },
        ));
        let input = world.spawn((
            Parent(canvas),
            UiElement::new(UiAnchor::TopLeft, [8.0, 80.0], [160.0, 28.0]),
            UiTextInput {
                max_length: Some(5),
                ..UiTextInput::default()
            },
        ));
        let disabled_group = world.spawn((
            Parent(canvas),
            UiElement::new(UiAnchor::TopLeft, [8.0, 120.0], [160.0, 60.0]),
            UiCanvasGroup {
                interactable: false,
                ..UiCanvasGroup::default()
            },
        ));
        let blocked_checkbox = world.spawn((
            Parent(disabled_group),
            UiElement::new(UiAnchor::TopLeft, [0.0, 0.0], [80.0, 24.0]),
            UiCheckbox {
                label: "Blocked".to_owned(),
                is_checked: false,
                ..UiCheckbox::default()
            },
        ));
        runtime.ensure_layout_solved(&world);

        assert!(apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::Focus {
                entity_bits: checkbox.to_bits().get(),
            },
        ));
        assert_eq!(
            runtime.focus.focused_entity(LocalPlayerId(0)),
            Some(checkbox)
        );

        assert!(apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::Click {
                entity_bits: checkbox.to_bits().get(),
            },
        ));
        assert!(
            world
                .inspect::<UiCheckbox, _>(checkbox, |c| c.is_checked)
                .expect("cb")
        );

        assert!(apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::Increment {
                entity_bits: slider.to_bits().get(),
            },
        ));
        let after_inc = world
            .inspect::<UiSlider, _>(slider, |s| s.value)
            .expect("slider");
        assert!(after_inc > 5.0);

        assert!(apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::Decrement {
                entity_bits: slider.to_bits().get(),
            },
        ));
        let after_dec = world
            .inspect::<UiSlider, _>(slider, |s| s.value)
            .expect("slider");
        assert!((after_dec - 5.0).abs() <= 1e-4);

        assert!(apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::SetValue {
                entity_bits: slider.to_bits().get(),
                value: "99.0".to_owned(),
            },
        ));
        assert_eq!(
            world
                .inspect::<UiSlider, _>(slider, |s| s.value)
                .expect("slider"),
            10.0
        );

        assert!(apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::SetValue {
                entity_bits: input.to_bits().get(),
                value: "abcdefg".to_owned(),
            },
        ));
        assert_eq!(
            world
                .inspect::<UiTextInput, _>(input, |t| t.text.clone())
                .expect("input"),
            "abcde"
        );

        // Negative cases: reserved root ID, non-existent entity bits, NaN numeric string,
        // and control under non-interactable ancestor UiCanvasGroup.
        assert!(!apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::Click {
                entity_bits: ae_ui::ROOT_NODE_ID.0,
            },
        ));
        assert!(!apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::Click {
                entity_bits: 0xDEAD_BEEF,
            },
        ));
        assert!(!apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::SetValue {
                entity_bits: slider.to_bits().get(),
                value: "NaN".to_owned(),
            },
        ));
        assert!(!apply_a11y_action_event(
            &mut world,
            &mut runtime,
            &UiA11yActionEvent::Click {
                entity_bits: blocked_checkbox.to_bits().get(),
            },
        ));
        assert!(
            !world
                .inspect::<UiCheckbox, _>(blocked_checkbox, |c| c.is_checked)
                .expect("blocked")
        );
    }

    #[test]
    fn apply_config_propagates_advanced_typography_settings_to_pass() {
        let Some((device, queue)) = try_headless_gpu() else {
            return;
        };
        let mut pass = UnifiedRuntimeUiPass::new(&device, &queue);
        let mut host = UiAccessibilityHost::new();
        let cfg = crate::ui_vfs_assets::RuntimeUiAccessibilityConfig {
            opentype_features: vec!["liga".to_owned(), "tnum".to_owned(), "bad".to_owned()],
            default_font_weight: Some(700),
            ruby_annotations: vec![crate::ui_vfs_assets::RuntimeRubyAnnotationConfig {
                base_text: "漢字".to_owned(),
                ruby_text: "かんじ".to_owned(),
                ruby_scale: 0.5,
                gap_px: 2.0,
            }],
            text_path_points: Some(vec![[0.0, 0.0], [100.0, 20.0]]),
            text_path_start_distance: 4.0,
            ..Default::default()
        };
        host.apply_config(&cfg);
        assert!(
            host.opentype_features
                .is_enabled(ae_ui::core::UiOpenTypeFeatureTag::LIGA)
        );
        assert!(
            host.opentype_features
                .is_enabled(ae_ui::core::UiOpenTypeFeatureTag::TNUM)
        );
        assert_eq!(host.default_font_weight, Some(700));
        assert_eq!(host.ruby_annotations.len(), 1);
        assert!(host.text_path.is_some());

        let mut tts = ae_ui::core::RecordingTtsBackend::default();
        let _ = host.sync_into_pass(UiAccessibilitySettings::DEFAULT, &mut pass, &mut tts);
        assert!(!host.typography_dirty);
    }

    #[test]
    fn apply_config_propagates_advanced_typography_settings_to_pass() {
        let Some((device, queue)) = try_headless_gpu() else {
            return;
        };
        let mut pass = UnifiedRuntimeUiPass::new(&device, &queue);
        let mut host = UiAccessibilityHost::new();
        let cfg = crate::ui_vfs_assets::RuntimeUiAccessibilityConfig {
            opentype_features: vec!["liga".to_owned(), "tnum".to_owned(), "bad".to_owned()],
            default_font_weight: Some(700),
            ruby_annotations: vec![crate::ui_vfs_assets::RuntimeRubyAnnotationConfig {
                base_text: "漢字".to_owned(),
                ruby_text: "かんじ".to_owned(),
                ruby_scale: 0.5,
                gap_px: 2.0,
            }],
            text_path_points: Some(vec![[0.0, 0.0], [100.0, 20.0]]),
            text_path_start_distance: 4.0,
            ..Default::default()
        };
        host.apply_config(&cfg);
        assert!(host.opentype_features.is_enabled(ae_ui::core::UiOpenTypeFeatureTag::LIGA));
        assert!(host.opentype_features.is_enabled(ae_ui::core::UiOpenTypeFeatureTag::TNUM));
        assert_eq!(host.default_font_weight, Some(700));
        assert_eq!(host.ruby_annotations.len(), 1);
        assert!(host.text_path.is_some());

        let mut tts = ae_ui::core::RecordingTtsBackend::default();
        let _ = host.sync_into_pass(UiAccessibilitySettings::DEFAULT, &mut pass, &mut tts);
        assert!(!host.typography_dirty);
    }
}
