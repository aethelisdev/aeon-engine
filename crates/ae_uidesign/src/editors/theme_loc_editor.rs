// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live `.aeuitheme` / `.aeuistyle` design-token editor and `.aeuiloc` String Table editor with
//! disk persistence, hot-reload, and instant ECS canvas preview updates.

use super::io::{read_text_file, write_text_file};
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiElement, UiPanel, UiText};
use ae_ui_reactive::localization::{UiLocaleAsset, UiLocalizedText, format_localized_template};
use ae_ui_reactive::style::{
    UiSelector, UiStyleDeclValue, UiStyleProperty, UiStyleRule, UiStyleRuleDecl, UiStyleSheetAsset,
    UiThemeAsset, UiThemeError, UiThemeMode, UiTokenValue,
};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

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

/// Display caption for a [`UiStyleProperty`].
#[must_use]
pub const fn style_property_label(prop: UiStyleProperty) -> &'static str {
    match prop {
        UiStyleProperty::BackgroundColor => "Background",
        UiStyleProperty::ForegroundColor => "Foreground",
        UiStyleProperty::BorderColor => "BorderColor",
        UiStyleProperty::BorderWidth => "BorderWidth",
        UiStyleProperty::CornerRadius => "CornerRadius",
        UiStyleProperty::FontSize => "FontSize",
        UiStyleProperty::FontId => "FontId",
        UiStyleProperty::Opacity => "Opacity",
        UiStyleProperty::Padding => "Padding",
        UiStyleProperty::Disabled => "Disabled",
    }
}

/// Cycles through commonly authored scalar/color [`UiStyleProperty`] variants.
#[must_use]
pub const fn next_style_property(prop: UiStyleProperty) -> UiStyleProperty {
    match prop {
        UiStyleProperty::BackgroundColor => UiStyleProperty::ForegroundColor,
        UiStyleProperty::ForegroundColor => UiStyleProperty::BorderColor,
        UiStyleProperty::BorderColor => UiStyleProperty::BorderWidth,
        UiStyleProperty::BorderWidth => UiStyleProperty::CornerRadius,
        UiStyleProperty::CornerRadius => UiStyleProperty::FontSize,
        UiStyleProperty::FontSize => UiStyleProperty::Opacity,
        UiStyleProperty::Opacity
        | UiStyleProperty::FontId
        | UiStyleProperty::Padding
        | UiStyleProperty::Disabled => UiStyleProperty::BackgroundColor,
    }
}

/// Parses a stylesheet declaration value: `$token.name` produces [`UiStyleDeclValue::TokenRef`],
/// `font:<hex>` produces [`UiStyleDeclValue::FontId`], `(l,t,r,b)` on padding properties produces
/// [`UiStyleDeclValue::Padding`], `(r,g,b,a)` produces RGBA [`UiStyleDeclValue::Literal`],
/// rejecting bare `"$"`; otherwise delegates to [`parse_token_value_text`].
#[must_use]
pub fn parse_style_decl_value_text(raw: &str) -> Option<UiStyleDeclValue> {
    parse_style_decl_value_for_property(raw, UiStyleProperty::BackgroundColor)
}

/// Property-aware parser that round-trips every format emitted by `style_locale_section.rs`:
/// `$token`, `font:<hex>`, `(l,t,r,b)` (`Padding` when `prop == Padding`, else RGBA `Color`),
/// `#RRGGBB`/`#RRGGBBAA`, `true`/`false`, finite float, or fallback text.
#[must_use]
pub fn parse_style_decl_value_for_property(
    raw: &str,
    prop: UiStyleProperty,
) -> Option<UiStyleDeclValue> {
    let trimmed = raw.trim();
    if let Some(token_key) = trimmed.strip_prefix('$') {
        let key = token_key.trim();
        return (!key.is_empty()).then(|| UiStyleDeclValue::TokenRef(key.to_string()));
    }
    if let Some(hex_id) = trimmed.strip_prefix("font:") {
        let id = u64::from_str_radix(hex_id.trim(), 16).ok()?;
        return Some(UiStyleDeclValue::FontId(id));
    }
    if let Some(quad) = parse_paren_quad(trimmed) {
        if prop == UiStyleProperty::Padding {
            return Some(UiStyleDeclValue::Padding(ae_plugin_api::UiPadding {
                left: quad[0],
                top: quad[1],
                right: quad[2],
                bottom: quad[3],
            }));
        }
        return Some(UiStyleDeclValue::Literal(UiTokenValue::Color([
            quad[0].clamp(0.0, 1.0),
            quad[1].clamp(0.0, 1.0),
            quad[2].clamp(0.0, 1.0),
            quad[3].clamp(0.0, 1.0),
        ])));
    }
    parse_token_value_text(trimmed).map(UiStyleDeclValue::Literal)
}

fn parse_paren_quad(raw: &str) -> Option<[f32; 4]> {
    let inner = raw.strip_prefix('(')?.strip_suffix(')')?;
    let mut vals = [0.0_f32; 4];
    let mut count = 0usize;
    for part in inner.split(',') {
        if count >= 4 {
            return None;
        }
        let v = part.trim().parse::<f32>().ok().filter(|v| v.is_finite())?;
        vals[count] = v;
        count += 1;
    }
    (count == 4).then_some(vals)
}

/// Parses a user-entered token literal (`#RRGGBB`, `#RRGGBBAA`, `true`/`false`, finite float,
/// or fallback text). Returns `None` for empty strings or invalid hex tokens.
#[must_use]
pub fn parse_token_value_text(raw: &str) -> Option<UiTokenValue> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex_color(hex).map(UiTokenValue::Color);
    }
    if trimmed.eq_ignore_ascii_case("true") {
        return Some(UiTokenValue::Bool(true));
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return Some(UiTokenValue::Bool(false));
    }
    if let Ok(v) = trimmed.parse::<f32>()
        && v.is_finite()
    {
        return Some(UiTokenValue::Float(v));
    }
    Some(UiTokenValue::Text(trimmed.to_string()))
}

fn parse_hex_color(hex: &str) -> Option<[f32; 4]> {
    let bytes = match hex.len() {
        6 => [
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            255,
        ],
        8 => [
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            u8::from_str_radix(&hex[6..8], 16).ok()?,
        ],
        _ => return None,
    };
    Some([
        f32::from(bytes[0]) / 255.0,
        f32::from(bytes[1]) / 255.0,
        f32::from(bytes[2]) / 255.0,
        f32::from(bytes[3]) / 255.0,
    ])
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
    /// Optional source-language `.aeuiloc` asset exported as `<source>` in XLIFF 1.2 documents.
    pub source_locale: Option<UiLocaleAsset>,
    /// Locale-specific asset variant override registry (`Config/locale_overrides.json`).
    pub asset_overrides: ae_ui_reactive::localization::LocaleAssetOverrideTable,
    /// Currently selected rule index inside [`Self::stylesheet`].
    pub selected_style_rule_idx: Option<usize>,
    /// Next property cycled when inserting or editing a stylesheet declaration.
    pub next_style_property: UiStyleProperty,
    /// Monotonic revision bumped whenever any token, style, or localization entry changes.
    pub dirty_revision: u64,
    /// Snapshot Undo/Redo stack over `(theme, stylesheet, locale)`.
    pub history: super::SnapshotHistory<(UiThemeAsset, UiStyleSheetAsset, UiLocaleAsset)>,
    watched_theme: Option<(PathBuf, Option<SystemTime>)>,
    watched_style: Option<(PathBuf, Option<SystemTime>)>,
    watched_locale: Option<(PathBuf, Option<SystemTime>)>,
}

impl Default for UiThemeLocEditorState {
    fn default() -> Self {
        Self {
            theme: UiThemeAsset::dark_default(),
            stylesheet: default_stylesheet(),
            locale: UiLocaleAsset::new("en-US"),
            source_locale: None,
            asset_overrides: ae_ui_reactive::localization::LocaleAssetOverrideTable::new(),
            selected_style_rule_idx: None,
            next_style_property: UiStyleProperty::BackgroundColor,
            dirty_revision: 1,
            history: super::SnapshotHistory::default(),
            watched_theme: None,
            watched_style: None,
            watched_locale: None,
        }
    }
}

impl UiThemeLocEditorState {
    fn bump_dirty(&mut self) {
        self.dirty_revision = self.dirty_revision.saturating_add(1);
    }

    /// Captures the current `(theme, stylesheet, locale)` tuple onto the Undo stack.
    pub fn record_undo(&mut self) {
        self.history.record((
            self.theme.clone(),
            self.stylesheet.clone(),
            self.locale.clone(),
        ));
    }

    /// Reverts the most recent theme, stylesheet, or locale mutation.
    pub fn undo(&mut self) -> bool {
        let current = (
            self.theme.clone(),
            self.stylesheet.clone(),
            self.locale.clone(),
        );
        let Some((theme, stylesheet, locale)) = self.history.undo(current) else {
            return false;
        };
        self.theme = theme;
        self.stylesheet = stylesheet;
        self.locale = locale;
        self.bump_dirty();
        true
    }

    /// Reapplies the most recently undone theme, stylesheet, or locale mutation.
    pub fn redo(&mut self) -> bool {
        let current = (
            self.theme.clone(),
            self.stylesheet.clone(),
            self.locale.clone(),
        );
        let Some((theme, stylesheet, locale)) = self.history.redo(current) else {
            return false;
        };
        self.theme = theme;
        self.stylesheet = stylesheet;
        self.locale = locale;
        self.bump_dirty();
        true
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
        self.record_undo();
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
        write_text_file(path, &json)
    }

    /// Reloads and validates a `.aeuitheme` file from `path`, keeping existing state on failure
    /// and watching `path` for automatic disk hot-reloads.
    pub fn reload_theme_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = read_text_file(path)?;
        let upgraded = ae_ui_reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
            &raw,
            Some(ae_plugin_api::UiAssetKind::Theme),
        )
        .map_err(|e| e.to_string())?;
        let parsed = UiThemeAsset::from_json_str(&upgraded).map_err(|e| e.to_string())?;
        self.theme = parsed;
        self.watched_theme = Some((path.to_path_buf(), path_mtime(path)));
        self.bump_dirty();
        Ok(())
    }

    /// Validates and writes [`Self::stylesheet`] as pretty `.aeuistyle` JSON to `path`.
    pub fn save_style_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self
            .stylesheet
            .to_pretty_json()
            .map_err(|e| e.to_string())?;
        write_text_file(path, &json)
    }

    /// Reloads and validates a `.aeuistyle` file from `path`, keeping existing state on failure
    /// and watching `path` for automatic disk hot-reloads.
    pub fn reload_style_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = read_text_file(path)?;
        let upgraded = ae_ui_reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
            &raw,
            Some(ae_plugin_api::UiAssetKind::Style),
        )
        .map_err(|e| e.to_string())?;
        let parsed = UiStyleSheetAsset::from_json_str(&upgraded).map_err(|e| e.to_string())?;
        self.selected_style_rule_idx = (!parsed.rules.is_empty()).then_some(0);
        self.stylesheet = parsed;
        self.watched_style = Some((path.to_path_buf(), path_mtime(path)));
        self.bump_dirty();
        Ok(())
    }

    /// Polls watched `.aeuitheme`/`.aeuistyle` files and reloads changed files safely.
    pub fn poll_disk_hot_reloads(&mut self) -> usize {
        let mut reloaded = 0usize;
        if let Some((path, prev_mtime)) = self.watched_theme.clone() {
            let cur = path_mtime(&path);
            if cur.is_some() && cur != prev_mtime && self.reload_theme_from_path(&path).is_ok() {
                reloaded += 1;
            }
        }
        if let Some((path, prev_mtime)) = self.watched_style.clone() {
            let cur = path_mtime(&path);
            if cur.is_some() && cur != prev_mtime && self.reload_style_from_path(&path).is_ok() {
                reloaded += 1;
            }
        }
        if let Some((path, prev_mtime)) = self.watched_locale.clone() {
            let cur = path_mtime(&path);
            if cur.is_some() && cur != prev_mtime && self.reload_locale_from_path(&path).is_ok() {
                reloaded += 1;
            }
        }
        reloaded
    }

    /// Validates `selector` and `value`, appends a new `.aeuistyle` rule accepting either a
    /// literal token or a `$token.key` reference, and selects it.
    pub fn add_style_rule_decl(
        &mut self,
        selector: &str,
        property: UiStyleProperty,
        value: UiStyleDeclValue,
    ) -> Result<usize, UiThemeError> {
        let trimmed = selector.trim();
        UiSelector::parse(trimmed).map_err(|e| UiThemeError::InvalidSelector {
            rule_index: self.stylesheet.rules.len(),
            detail: e.to_string(),
        })?;
        if let UiStyleDeclValue::Literal(ref tok) = value
            && !tok.is_finite_valid()
        {
            return Err(UiThemeError::NonFiniteToken {
                key: style_property_label(property).to_string(),
            });
        }
        self.record_undo();
        self.stylesheet.rules.push(UiStyleRule {
            selector: trimmed.to_string(),
            declarations: vec![UiStyleRuleDecl { property, value }],
        });
        let idx = self.stylesheet.rules.len() - 1;
        self.selected_style_rule_idx = Some(idx);
        self.stylesheet.revision = self.stylesheet.revision.saturating_add(1);
        self.bump_dirty();
        Ok(idx)
    }

    /// Validates `selector` and literal `value`, appends a new `.aeuistyle` rule, and selects it.
    pub fn add_style_rule(
        &mut self,
        selector: &str,
        property: UiStyleProperty,
        value: UiTokenValue,
    ) -> Result<usize, UiThemeError> {
        self.add_style_rule_decl(selector, property, UiStyleDeclValue::Literal(value))
    }

    /// Updates rule `idx`'s selector after validating CSS/USS selector syntax.
    pub fn update_style_rule_selector(
        &mut self,
        idx: usize,
        selector: &str,
    ) -> Result<(), UiThemeError> {
        let trimmed = selector.trim();
        UiSelector::parse(trimmed).map_err(|e| UiThemeError::InvalidSelector {
            rule_index: idx,
            detail: e.to_string(),
        })?;
        let Some(rule) = self.stylesheet.rules.get_mut(idx) else {
            return Ok(());
        };
        rule.selector = trimmed.to_string();
        self.stylesheet.revision = self.stylesheet.revision.saturating_add(1);
        self.bump_dirty();
        Ok(())
    }

    /// Inserts or replaces a property declaration on stylesheet rule `idx`.
    pub fn set_style_rule_decl(
        &mut self,
        idx: usize,
        property: UiStyleProperty,
        value: UiStyleDeclValue,
    ) -> Result<(), UiThemeError> {
        if let UiStyleDeclValue::Literal(ref tok) = value
            && !tok.is_finite_valid()
        {
            return Err(UiThemeError::NonFiniteToken {
                key: style_property_label(property).to_string(),
            });
        }
        let Some(rule) = self.stylesheet.rules.get_mut(idx) else {
            return Ok(());
        };
        if let Some(decl) = rule
            .declarations
            .iter_mut()
            .find(|d| d.property == property)
        {
            decl.value = value;
        } else {
            rule.declarations.push(UiStyleRuleDecl { property, value });
        }
        self.stylesheet.revision = self.stylesheet.revision.saturating_add(1);
        self.bump_dirty();
        Ok(())
    }

    /// Removes a single property declaration from stylesheet rule `idx`.
    pub fn remove_style_rule_decl(&mut self, idx: usize, property: UiStyleProperty) -> bool {
        self.record_undo();
        let Some(rule) = self.stylesheet.rules.get_mut(idx) else {
            return false;
        };
        let prev = rule.declarations.len();
        rule.declarations.retain(|d| d.property != property);
        let removed = rule.declarations.len() != prev;
        if removed {
            self.stylesheet.revision = self.stylesheet.revision.saturating_add(1);
            self.bump_dirty();
        }
        removed
    }

    /// Inserts or replaces a locale asset override mapping and bumps [`Self::dirty_revision`].
    pub fn set_asset_override(
        &mut self,
        base_asset: ae_plugin_api::AssetGuid,
        locale: &str,
        override_asset: ae_plugin_api::AssetGuid,
    ) -> bool {
        let ok = self
            .asset_overrides
            .insert(base_asset, locale, override_asset);
        if ok {
            self.bump_dirty();
        }
        ok
    }

    /// Removes a locale asset override mapping and bumps [`Self::dirty_revision`].
    pub fn remove_asset_override(
        &mut self,
        base_asset: ae_plugin_api::AssetGuid,
        locale: &str,
    ) -> bool {
        let ok = self.asset_overrides.remove(base_asset, locale);
        if ok {
            self.bump_dirty();
        }
        ok
    }

    /// Saves [`Self::asset_overrides`] as pretty JSON to `path`.
    pub fn save_locale_overrides_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self.asset_overrides.to_pretty_json()?;
        write_text_file(path, &json)
    }

    /// Loads and validates [`Self::asset_overrides`] from `path`, keeping existing state on error.
    pub fn load_locale_overrides_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = read_text_file(path)?;
        let parsed = ae_ui_reactive::localization::LocaleAssetOverrideTable::from_json_str(&raw)?;
        self.asset_overrides = parsed;
        self.bump_dirty();
        Ok(())
    }

    /// Removes the stylesheet rule at `idx` and keeps selection within bounds.
    pub fn remove_style_rule(&mut self, idx: usize) -> bool {
        self.record_undo();
        if idx >= self.stylesheet.rules.len() {
            return false;
        }
        self.stylesheet.rules.remove(idx);
        self.selected_style_rule_idx =
            (!self.stylesheet.rules.is_empty()).then(|| idx.min(self.stylesheet.rules.len() - 1));
        self.stylesheet.revision = self.stylesheet.revision.saturating_add(1);
        self.bump_dirty();
        true
    }

    /// Advances [`Self::next_style_property`] to the next property lane.
    pub fn cycle_next_style_property(&mut self) -> UiStyleProperty {
        self.next_style_property = next_style_property(self.next_style_property);
        self.next_style_property
    }

    /// Validates and writes [`Self::locale`] as pretty `.aeuiloc` JSON to `path`.
    pub fn save_locale_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self.locale.to_pretty_json().map_err(|e| e.to_string())?;
        write_text_file(path, &json)
    }

    /// Reloads and validates a `.aeuiloc` file from `path`, keeping existing state on failure.
    pub fn reload_locale_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = read_text_file(path)?;
        let upgraded = ae_ui_reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
            &raw,
            Some(ae_plugin_api::UiAssetKind::Localization),
        )
        .map_err(|e| e.to_string())?;
        let parsed = UiLocaleAsset::from_json_str(&upgraded).map_err(|e| e.to_string())?;
        self.locale = parsed;
        self.watched_locale = Some((path.to_path_buf(), path_mtime(path)));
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
        let accent = token_color(&self.theme, "color.accent")
            .or_else(|| token_color(&self.theme, "color.primary"));
        let radius = token_float(&self.theme, "radius.md");
        let font_size = token_float(&self.theme, "font.size.md")
            .or_else(|| token_float(&self.theme, "text.size"));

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

            if let Some(c) = accent
                && let Ok(btn) = world.get_mut::<ae_plugin_api::UiButton>(entity)
                && btn.normal_color != c
            {
                btn.normal_color = c;
                updated += 1;
            }

            if let Some(c) = accent {
                if let Ok(bar) = world.get_mut::<ae_plugin_api::UiProgressBar>(entity)
                    && bar.fill_color != c
                {
                    bar.fill_color = c;
                    updated += 1;
                }
                if let Ok(slider) = world.get_mut::<ae_plugin_api::UiSlider>(entity)
                    && slider.thumb_color != c
                {
                    slider.thumb_color = c;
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
                if let Some(fs) = font_size
                    && fs.is_finite()
                    && fs >= 1.0
                    && (text.font_size - fs).abs() > 1e-4
                {
                    text.font_size = fs;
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

fn path_mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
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

#[cfg(test)]
mod roundtrip_tests {
    use super::*;

    #[test]
    fn style_decl_value_round_trips_color_padding_font_and_rejects_malformed() {
        assert_eq!(
            parse_style_decl_value_for_property(
                "(0.25,0.50,0.75,1.00)",
                UiStyleProperty::BackgroundColor
            ),
            Some(UiStyleDeclValue::Literal(UiTokenValue::Color([
                0.25, 0.5, 0.75, 1.0
            ])))
        );
        assert_eq!(
            parse_style_decl_value_for_property("(4,8,12,16)", UiStyleProperty::Padding),
            Some(UiStyleDeclValue::Padding(ae_plugin_api::UiPadding {
                left: 4.0,
                top: 8.0,
                right: 12.0,
                bottom: 16.0,
            }))
        );
        assert_eq!(
            parse_style_decl_value_for_property("font:2a", UiStyleProperty::FontId),
            Some(UiStyleDeclValue::FontId(0x2a))
        );
        assert_eq!(
            parse_style_decl_value_for_property("$color.accent", UiStyleProperty::BackgroundColor),
            Some(UiStyleDeclValue::TokenRef("color.accent".to_owned()))
        );
        // Negative / malformed inputs
        assert_eq!(
            parse_style_decl_value_for_property("font:zzz", UiStyleProperty::FontId),
            None
        );
        assert_eq!(
            parse_style_decl_value_for_property("$", UiStyleProperty::BackgroundColor),
            None
        );
        assert!(matches!(
            parse_style_decl_value_for_property("(1,2,3)", UiStyleProperty::BackgroundColor),
            Some(UiStyleDeclValue::Literal(UiTokenValue::Text(_)))
        ));
    }
}
