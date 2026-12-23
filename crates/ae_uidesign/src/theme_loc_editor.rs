// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live `.aeuitheme` / `.aeuistyle` design-token editor and `.aeuiloc` String Table editor with
//! disk persistence, hot-reload, and instant ECS canvas preview updates.

use ae_ecs::{Entity, World};
use ae_plugin_api::{UiElement, UiPanel, UiText};
use ae_ui_reactive::localization::{UiLocaleAsset, UiLocalizedText, format_localized_template};
use ae_ui_reactive::style::{
    UiStyleSheetAsset, UiThemeAsset, UiThemeError, UiThemeMode, UiTokenValue,
};
use std::fs;
use std::path::Path;

/// Returns a concise display label for a [`UiThemeMode`].
#[must_use]
pub fn theme_mode_label(mode: &UiThemeMode) -> &str {
    match mode {
        UiThemeMode::Dark => "Dark",
        UiThemeMode::Light => "Light",
        UiThemeMode::HighContrast => "HighContrast",
        UiThemeMode::Brand(name) => name.as_str(),
    }
}

/// Cycles built-in theme modes (`Dark -> Light -> HighContrast -> Dark`).
#[must_use]
pub fn next_builtin_theme_mode(mode: &UiThemeMode) -> UiThemeMode {
    match mode {
        UiThemeMode::Dark => UiThemeMode::Light,
        UiThemeMode::Light => UiThemeMode::HighContrast,
        UiThemeMode::HighContrast | UiThemeMode::Brand(_) => UiThemeMode::Dark,
    }
}

/// Returns an empty versioned `.aeuistyle` stylesheet stamped with [`UiAssetKind::Style`](ae_plugin_api::UiAssetKind::Style).
#[must_use]
pub fn default_stylesheet() -> UiStyleSheetAsset {
    UiStyleSheetAsset::new("DefaultStyle")
}

/// Persistent Designer state editing `.aeuitheme`, `.aeuistyle`, and `.aeuiloc` assets with
/// instant preview application and clean JSON disk save/reload.
#[derive(Debug, Clone)]
pub struct UiThemeLocEditorState {
    /// Active `.aeuitheme` design token asset.
    pub theme: UiThemeAsset,
    /// Active `.aeuistyle` stylesheet asset.
    pub stylesheet: UiStyleSheetAsset,
    /// Active `.aeuiloc` localization string table asset.
    pub locale: UiLocaleAsset,
    /// Monotonic revision bumped whenever any token, style, or localization entry changes.
    pub dirty_revision: u64,
}

impl Default for UiThemeLocEditorState {
    fn default() -> Self {
        Self {
            theme: UiThemeAsset::dark_default(),
            stylesheet: default_stylesheet(),
            locale: UiLocaleAsset::new("en-US"),
            dirty_revision: 1,
        }
    }
}

impl UiThemeLocEditorState {
    fn bump_dirty(&mut self) {
        self.dirty_revision = self.dirty_revision.saturating_add(1);
    }

    /// Replaces [`Self::theme`] with the built-in palette matching `mode`.
    pub fn switch_builtin_theme(&mut self, mode: &UiThemeMode) {
        self.theme = match mode {
            UiThemeMode::Light => UiThemeAsset::light_default(),
            UiThemeMode::HighContrast => UiThemeAsset::high_contrast_default(),
            UiThemeMode::Dark | UiThemeMode::Brand(_) => UiThemeAsset::dark_default(),
        };
        self.bump_dirty();
    }

    /// Cycles [`Self::theme`] through `Dark -> Light -> HighContrast -> Dark`.
    pub fn cycle_builtin_theme(&mut self) {
        let next = next_builtin_theme_mode(&self.theme.mode);
        self.switch_builtin_theme(&next);
    }

    /// Inserts or updates a validated token on [`Self::theme`], rejecting empty keys or non-finite values.
    pub fn set_token(
        &mut self,
        key: impl Into<String>,
        value: UiTokenValue,
    ) -> Result<(), UiThemeError> {
        let key_str = key.into();
        if key_str.trim().is_empty() {
            return Err(UiThemeError::NonFiniteToken { key: key_str });
        }
        if !value.is_finite_valid() {
            return Err(UiThemeError::NonFiniteToken { key: key_str });
        }
        self.theme.insert_token(key_str, value);
        self.theme.revision = self.theme.revision.saturating_add(1);
        self.bump_dirty();
        Ok(())
    }

    /// Inserts or updates a localization entry inside [`Self::locale`].
    ///
    /// Returns `false` and ignores the edit if `key` is empty or whitespace-only.
    pub fn set_locale_entry(&mut self, key: impl Into<String>, pattern: impl Into<String>) -> bool {
        let key_str = key.into();
        if key_str.trim().is_empty() {
            return false;
        }
        self.locale.insert(key_str, pattern);
        self.locale.revision = self.locale.revision.saturating_add(1);
        self.bump_dirty();
        true
    }

    /// Removes a localization entry by key, returning `true` when deleted.
    pub fn remove_locale_entry(&mut self, key: &str) -> bool {
        let removed = self.locale.entries.remove(key).is_some();
        if removed {
            self.locale.revision = self.locale.revision.saturating_add(1);
            self.bump_dirty();
        }
        removed
    }

    /// Resolves a localization template key from [`Self::locale`], falling back to `fallback`.
    #[must_use]
    pub fn resolve_locale_pattern<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        self.locale.get(key).unwrap_or(fallback)
    }

    /// Validates and writes [`Self::theme`] as pretty `.aeuitheme` JSON to `path`.
    pub fn save_theme_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self.theme.to_pretty_json().map_err(|e| e.to_string())?;
        write_text_atomic(path, &json)
    }

    /// Reloads and validates a `.aeuitheme` file from `path`, keeping existing state on failure.
    pub fn reload_theme_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let parsed = UiThemeAsset::from_json_str(&raw).map_err(|e| e.to_string())?;
        self.theme = parsed;
        self.bump_dirty();
        Ok(())
    }

    /// Validates and writes [`Self::stylesheet`] as pretty `.aeuistyle` JSON to `path`.
    pub fn save_style_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self
            .stylesheet
            .to_pretty_json()
            .map_err(|e| e.to_string())?;
        write_text_atomic(path, &json)
    }

    /// Reloads and validates a `.aeuistyle` file from `path`, keeping existing state on failure.
    pub fn reload_style_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let parsed = UiStyleSheetAsset::from_json_str(&raw).map_err(|e| e.to_string())?;
        self.stylesheet = parsed;
        self.bump_dirty();
        Ok(())
    }

    /// Validates and writes [`Self::locale`] as pretty `.aeuiloc` JSON to `path`.
    pub fn save_locale_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self.locale.to_pretty_json().map_err(|e| e.to_string())?;
        write_text_atomic(path, &json)
    }

    /// Reloads and validates a `.aeuiloc` file from `path`, keeping existing state on failure.
    pub fn reload_locale_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let parsed = UiLocaleAsset::from_json_str(&raw).map_err(|e| e.to_string())?;
        self.locale = parsed;
        self.bump_dirty();
        Ok(())
    }

    /// Applies active design tokens (`color.surface`, `color.border`, `color.text`, `radius.md`)
    /// and `.aeuiloc` entries directly onto live visible entities in `world` for instant canvas
    /// preview updates, returning the number of mutated component updates.
    pub fn apply_preview_to_world(&self, world: &mut World) -> usize {
        let surface = token_color(&self.theme, "color.surface");
        let border = token_color(&self.theme, "color.border");
        let text_color = token_color(&self.theme, "color.text");
        let radius = token_float(&self.theme, "radius.md");

        let entities: Vec<Entity> = world
            .query::<(Entity, &UiElement)>()
            .iter()
            .filter(|(_, elem)| elem.visible)
            .map(|(ent, _)| ent)
            .collect();

        let mut updated = 0_usize;
        for entity in entities {
            if let Ok(panel) = world.get_mut::<UiPanel>(entity) {
                let mut changed = false;
                if let Some(c) = surface
                    && panel.background_color != c
                {
                    panel.background_color = c;
                    changed = true;
                }
                if let Some(b) = border
                    && panel.border_color != b
                {
                    panel.border_color = b;
                    changed = true;
                }
                if let Some(r) = radius
                    && (panel.corner_radius - r).abs() > 1e-4
                {
                    panel.corner_radius = r;
                    changed = true;
                }
                if changed {
                    updated += 1;
                }
            }

            let localized = world
                .inspect::<UiLocalizedText, _>(entity, |loc| {
                    self.locale
                        .get(&loc.table_key)
                        .map(|pat| format_localized_template(pat, &loc.args))
                        .unwrap_or_else(|| loc.fallback_text.clone())
                })
                .ok();

            if let Ok(text) = world.get_mut::<UiText>(entity) {
                let mut changed = false;
                if let Some(c) = text_color
                    && text.color != c
                {
                    text.color = c;
                    changed = true;
                }
                if let Some(next_str) = localized
                    && text.text != next_str
                {
                    text.text = next_str;
                    changed = true;
                }
                if changed {
                    updated += 1;
                }
            }
        }
        updated
    }
}

fn token_color(theme: &UiThemeAsset, key: &str) -> Option<[f32; 4]> {
    match theme.get_token(key) {
        Some(UiTokenValue::Color(c)) => Some(*c),
        _ => None,
    }
}

fn token_float(theme: &UiThemeAsset, key: &str) -> Option<f32> {
    match theme.get_token(key) {
        Some(UiTokenValue::Float(v)) if v.is_finite() => Some(*v),
        _ => None,
    }
}

fn write_text_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, content).map_err(|e| e.to_string())
}
