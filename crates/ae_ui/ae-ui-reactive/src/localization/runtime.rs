// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Reactive localization manager ([`UiLocalizationManager`]) resolving active/fallback `.aeuiloc`
//! tables and propagating single-frame hot reloads onto [`UiLocalizedText`] ECS entities.

use super::asset_override::LocaleAssetOverrideTable;
use super::icu::{
    IcuArg, PluralCategory, format_icu_message, format_locale_currency, format_locale_date,
    select_plural_category,
};
use super::table::{UiLocaleAsset, UiLocaleError, UiLocalizedText, format_localized_template};
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiDirtyFlags, UiText};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::{UiPropWriteOutcome, UiPropertyValue, UiWidgetRegistry};
use std::collections::BTreeMap;

/// Telemetry returned by [`UiLocalizationManager::apply_to_world`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UiLocaleApplyReport {
    /// Total entities carrying [`UiLocalizedText`] evaluated.
    pub entities_evaluated: usize,
    /// Entities whose resolved localized text string changed during this pass.
    pub entities_updated: usize,
}

/// Runtime `.aeuiloc` String Table registry managing active locale selection, fallback chains,
/// `{0}` formatting, and single-frame hot reload onto ECS worlds.
#[derive(Debug, Clone)]
pub struct UiLocalizationManager {
    tables: BTreeMap<String, UiLocaleAsset>,
    asset_overrides: LocaleAssetOverrideTable,
    active_locale: String,
    default_fallback_locale: String,
    revision: u64,
}

impl Default for UiLocalizationManager {
    fn default() -> Self {
        Self::new("en-US")
    }
}

impl UiLocalizationManager {
    /// Creates a localization manager targeting `default_locale` as both active and fallback locale.
    #[must_use]
    pub fn new(default_locale: impl Into<String>) -> Self {
        let loc = default_locale.into();
        Self {
            tables: BTreeMap::new(),
            asset_overrides: LocaleAssetOverrideTable::new(),
            active_locale: loc.clone(),
            default_fallback_locale: loc,
            revision: 0,
        }
    }

    /// Registers or hot-reloads a validated `.aeuiloc` String Table for `asset.locale`.
    pub fn upsert_table(&mut self, asset: UiLocaleAsset) -> Result<(), UiLocaleError> {
        asset.validate()?;
        self.tables.insert(asset.locale.clone(), asset);
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// Switches active runtime locale (e.g. `"en-US"` -> `"tr-TR"`) and bumps revision.
    pub fn set_active_locale(&mut self, locale: impl Into<String>) -> Result<(), UiLocaleError> {
        let next = locale.into();
        if next.trim().is_empty() {
            return Err(UiLocaleError::EmptyLocaleCode);
        }
        if self.active_locale != next {
            self.active_locale = next;
            self.revision = self.revision.saturating_add(1);
        }
        Ok(())
    }

    /// Sets the global fallback locale used when neither active table nor its explicit parent has a key.
    pub fn set_default_fallback_locale(
        &mut self,
        locale: impl Into<String>,
    ) -> Result<(), UiLocaleError> {
        let next = locale.into();
        if next.trim().is_empty() {
            return Err(UiLocaleError::EmptyLocaleCode);
        }
        self.default_fallback_locale = next;
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// Returns currently active locale code.
    #[must_use]
    pub fn active_locale(&self) -> &str {
        &self.active_locale
    }

    /// Returns cumulative locale/table hot-reload revision.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Borrows the registered BCP-47 [`LocaleAssetOverrideTable`].
    #[must_use]
    pub const fn asset_overrides(&self) -> &LocaleAssetOverrideTable {
        &self.asset_overrides
    }

    /// Mutably borrows the registered BCP-47 [`LocaleAssetOverrideTable`].
    pub fn asset_overrides_mut(&mut self) -> &mut LocaleAssetOverrideTable {
        &mut self.asset_overrides
    }

    /// Replaces the active [`LocaleAssetOverrideTable`] and increments the revision stamp.
    pub fn set_asset_overrides(&mut self, table: LocaleAssetOverrideTable) {
        if self.asset_overrides != table {
            self.asset_overrides = table;
            self.revision = self.revision.saturating_add(1);
        }
    }

    /// Resolves `base_asset` through [`Self::asset_overrides`] using the active locale tag.
    #[must_use]
    pub fn resolve_localized_asset_guid(
        &self,
        base_asset: ae_plugin_api::AssetGuid,
    ) -> ae_plugin_api::AssetGuid {
        self.asset_overrides
            .resolve(base_asset, &self.active_locale)
    }

    /// Resolves and formats `key` along:
    /// `active_locale` -> `active_table.fallback_locale` -> `default_fallback_locale` -> `fallback_text` -> `key`.
    #[must_use]
    pub fn resolve_text(&self, key: &str, args: &[String], fallback_text: &str) -> String {
        let pattern = self.lookup_pattern(key).unwrap_or({
            if fallback_text.is_empty() {
                key
            } else {
                fallback_text
            }
        });
        format_localized_template(pattern, args)
    }

    /// Resolves `key` and evaluates ICU `plural`/`select`/`number`/`currency`/`date` syntax
    /// against the active locale.
    #[must_use]
    pub fn resolve_icu_text(
        &self,
        key: &str,
        args: &BTreeMap<&str, IcuArg>,
        fallback_text: &str,
    ) -> String {
        let pattern = self.lookup_pattern(key).unwrap_or({
            if fallback_text.is_empty() {
                key
            } else {
                fallback_text
            }
        });
        format_icu_message(&self.active_locale, pattern, args)
    }

    /// Returns the CLDR cardinal plural category for `count` under [`Self::active_locale`].
    #[must_use]
    pub fn select_plural(&self, count: f64) -> PluralCategory {
        select_plural_category(&self.active_locale, count)
    }

    /// Formats a monetary amount using [`Self::active_locale`] conventions.
    #[must_use]
    pub fn format_currency(&self, value: f64, currency_code: &str) -> String {
        format_locale_currency(&self.active_locale, value, currency_code)
    }

    /// Formats a calendar date using [`Self::active_locale`] conventions.
    #[must_use]
    pub fn format_date(&self, year: i32, month: u8, day: u8, style: &str) -> String {
        format_locale_date(&self.active_locale, year, month, day, style)
    }

    /// Evaluates every [`UiLocalizedText`] entity in `world` and updates attached [`UiText`] or
    /// registered [`UiWidget`](ae_ui_widgets::UiWidget) `"text"`/`"label"` properties immediately,
    /// marking modified entities dirty with [`DirtyReason::TextChanged`].
    pub fn apply_to_world(
        &self,
        world: &mut World,
        registry: &UiWidgetRegistry,
        mut dirty_tracker: Option<&mut UiDirtyTracker>,
    ) -> UiLocaleApplyReport {
        let mut entities: Vec<Entity> = world
            .query::<(Entity, &UiLocalizedText)>()
            .iter()
            .map(|(e, _)| e)
            .collect();
        entities.sort_by_key(|e| e.to_bits().get());

        let mut report = UiLocaleApplyReport {
            entities_evaluated: entities.len(),
            entities_updated: 0,
        };

        for entity in entities {
            let Ok(loc) = world.get_cloned::<UiLocalizedText>(entity) else {
                continue;
            };
            let formatted = if self.pattern_uses_icu(&loc.table_key, &loc.fallback_text) {
                let mut icu_args: BTreeMap<&str, IcuArg> = BTreeMap::new();
                let owned_keys: Vec<String> =
                    (0..loc.args.len()).map(|idx| idx.to_string()).collect();
                for (key, raw) in owned_keys.iter().zip(loc.args.iter()) {
                    icu_args.insert(key.as_str(), parse_icu_arg_value(raw));
                }
                for (name, raw) in &loc.named_args {
                    icu_args.insert(name.as_str(), parse_icu_arg_value(raw));
                }
                self.resolve_icu_text(&loc.table_key, &icu_args, &loc.fallback_text)
            } else {
                self.resolve_text(&loc.table_key, &loc.args, &loc.fallback_text)
            };
            let mut changed = false;

            if world.has::<UiText>(entity) {
                let updated = world
                    .mutate::<UiText, _>(entity, |ui_text| {
                        if ui_text.text != formatted {
                            ui_text.text = formatted.clone();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                changed |= updated;
            }

            if let Some(widget_type) = &loc.target_widget_type
                && registry.contains(widget_type)
            {
                let res = registry.set_prop(
                    world,
                    entity,
                    widget_type,
                    "label",
                    UiPropertyValue::Text(formatted.clone()),
                );
                let applied = match res {
                    Ok(UiPropWriteOutcome::Changed { .. }) => true,
                    Err(_) => matches!(
                        registry.set_prop(
                            world,
                            entity,
                            widget_type,
                            "text",
                            UiPropertyValue::Text(formatted),
                        ),
                        Ok(UiPropWriteOutcome::Changed { .. })
                    ),
                    Ok(UiPropWriteOutcome::Unchanged) => false,
                };
                changed |= applied;
            }

            if changed {
                report.entities_updated += 1;
                if let Some(tracker) = dirty_tracker.as_deref_mut() {
                    let _ = tracker.mark_dirty(
                        world,
                        entity,
                        UiDirtyFlags {
                            layout_dirty: true,
                            paint_dirty: true,
                            semantics_dirty: true,
                            ..UiDirtyFlags::clean()
                        },
                        DirtyReason::TextChanged,
                    );
                }
            }
        }

        report
    }

    fn pattern_uses_icu(&self, key: &str, fallback_text: &str) -> bool {
        let pattern = self.lookup_pattern(key).unwrap_or(fallback_text);
        let mut rest = pattern;
        while let Some(open) = rest.find('{') {
            let after_open = &rest[open + 1..];
            let Some(close) = after_open.find('}') else {
                break;
            };
            let head = after_open[..close].split(',').nth(1).map(str::trim);
            if matches!(
                head,
                Some("plural" | "select" | "number" | "currency" | "date")
            ) {
                return true;
            }
            rest = &after_open[close + 1..];
        }
        false
    }

    fn lookup_pattern(&self, key: &str) -> Option<&str> {
        if let Some(active_table) = self.tables.get(&self.active_locale) {
            if let Some(hit) = active_table.get(key) {
                return Some(hit);
            }
            if let Some(parent_loc) = &active_table.fallback_locale
                && let Some(parent_table) = self.tables.get(parent_loc)
                && let Some(hit) = parent_table.get(key)
            {
                return Some(hit);
            }
        }
        self.tables
            .get(&self.default_fallback_locale)
            .and_then(|t| t.get(key))
    }
}

fn parse_icu_arg_value(raw: &str) -> IcuArg {
    let trimmed = raw.trim();
    if let Ok(num) = trimmed.parse::<f64>()
        && num.is_finite()
    {
        return IcuArg::Number(num);
    }
    let mut parts = trimmed.split('-');
    if let (Some(y_s), Some(m_s), Some(d_s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
        && y_s.len() == 4
        && m_s.len() == 2
        && d_s.len() == 2
        && let (Ok(year), Ok(month), Ok(day)) =
            (y_s.parse::<i32>(), m_s.parse::<u8>(), d_s.parse::<u8>())
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
    {
        return IcuArg::Date { year, month, day };
    }
    IcuArg::Text(raw.to_owned())
}
