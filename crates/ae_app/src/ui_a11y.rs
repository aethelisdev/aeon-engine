// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared runtime accessibility host bridging `UiAccessibilitySettings`, `UiDyslexiaFontProfile`,
//! `Switch-Access`, Live Region TTS flushing (`RecordingTtsBackend` until an OS TTS adapter is
//! linked), incremental `accesskit::TreeUpdate` draining, and `high_contrast` theme resolution
//! across standalone `ae_runtime` and editor Play viewport (`ae_editor_app`).

use ae_ui::core::{
    RecordingTtsBackend, UiAccessibilitySettings, UiDyslexiaFontProfile, UiLiveRegionPoliteness,
};
use ae_ui::reactive::UiThemeAsset;
use ae_ui::{UnifiedRuntimeUiPass, accesskit};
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
    /// Live region TTS sink (`RecordingTtsBackend` until a platform OS TTS crate is configured).
    pub tts_backend: RecordingTtsBackend,
    /// Most recent incremental `AccessKit` `TreeUpdate` captured from `UnifiedRuntimeUiPass`.
    last_tree_update: Option<accesskit::TreeUpdate>,
    typography_initialized: bool,
}

impl UiAccessibilityHost {
    /// Applies optional VFS `Config/accessibility.json` overrides onto host flags and world state.
    pub fn apply_config(&mut self, cfg: &crate::ui_vfs_assets::RuntimeUiAccessibilityConfig) {
        self.dyslexia_profile = cfg.dyslexia_profile.sanitized();
        self.switch_access_enabled = cfg.switch_access_enabled;
    }

    /// Creates a new accessibility host with default readability and TTS recording settings.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Synchronizes global settings, dyslexia profile, switch-access mode, live-region entities,
    /// TTS queue flushing, and incremental `AccessKit` updates against `pass`.
    ///
    /// Returns the number of live-region announcements flushed to [`Self::tts_backend`].
    pub fn sync_into_pass(
        &mut self,
        settings: UiAccessibilitySettings,
        pass: &mut UnifiedRuntimeUiPass,
    ) -> usize {
        if !self.typography_initialized {
            self.typography_initialized = true;
            pass.configure_typography(
                ae_ui::core::UiOpenTypeFeatureSet::default(),
                ae_ui::core::UiWritingMode::HorizontalLtr,
                vec![
                    "Noto Sans".to_owned(),
                    "DejaVu Sans".to_owned(),
                    "Liberation Sans".to_owned(),
                ],
                Vec::new(),
            );
        }
        pass.set_accessibility(settings);
        pass.set_dyslexia_profile(self.dyslexia_profile);
        pass.set_switch_access_enabled(self.switch_access_enabled);
        let flushed = pass.flush_live_regions_to_tts(&mut self.tts_backend);
        if let Some(update) = pass.take_last_a11y_update() {
            self.last_tree_update = Some(update);
        }
        flushed
    }

    /// Registers or clears an entity's live-region politeness override on `pass`.
    pub fn set_live_region(
        &self,
        pass: &mut UnifiedRuntimeUiPass,
        entity: ae_ecs::Entity,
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

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ui::reactive::UiThemeMode;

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

        // Missing requested theme falls back cleanly without panicking.
        assert!(resolve_theme_for_accessibility(&themes, &normal, "missing").is_some());
        assert!(resolve_theme_for_accessibility(&BTreeMap::new(), &hc, "dark").is_none());
    }
}
