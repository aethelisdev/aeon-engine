// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stylesheet cascade evaluator (`.aeuistyle`), `UiStyleRef` local override masks,
//! `StyleSourceTrace` provenance records, and single-frame theme/stylesheet hot reload.

use super::selector::{StyleMatchNode, UiSelector, UiSpecificity};
use super::theme::{UiThemeAsset, UiThemeError, UiTokenValue};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, UiAssetHeader, UiAssetKind, UiCanvas, UiCanvasGroup, UiDirtyFlags, UiLayoutDirection,
    UiPadding,
};
use ae_ui_core::contract::UiResolvedWidgetStyle;
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::UiWidgetRegistry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Live interaction and direction flags evaluated by pseudo-class selectors (`:hover`..`:rtl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiInteractionState {
    /// Pointer currently hovers over element bounds.
    pub hovered: bool,
    /// Pointer or primary confirm button is pressed on element.
    pub pressed: bool,
    /// Element currently owns keyboard/gamepad focus.
    pub focused: bool,
    /// Interaction is disabled locally or by an ancestor `UiCanvasGroup`.
    pub disabled: bool,
    /// Checked toggle state is active.
    pub checked: bool,
    /// Effective writing/mirroring direction is RTL (`UiLayoutDirection::Rtl`).
    pub rtl: bool,
}

/// Target property mutated by a stylesheet rule declaration and tracked in [`StyleSourceTrace`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum UiStyleProperty {
    /// Background fill RGBA color.
    BackgroundColor,
    /// Text / icon / foreground RGBA color.
    ForegroundColor,
    /// Border stroke RGBA color.
    BorderColor,
    /// Border stroke thickness in pixels.
    BorderWidth,
    /// Rounded rectangle radius in pixels.
    CornerRadius,
    /// Font size in logical pixels.
    FontSize,
    /// Font face asset ID.
    FontId,
    /// Opacity multiplier `[0.0..1.0]`.
    Opacity,
    /// Inner container padding.
    Padding,
    /// Disabled interaction override flag.
    Disabled,
}

impl UiStyleProperty {
    /// Unique bitmask lane for [`UiStyleOverrideMask`].
    #[must_use]
    pub const fn mask_bit(self) -> u16 {
        match self {
            Self::BackgroundColor => 1 << 0,
            Self::ForegroundColor => 1 << 1,
            Self::BorderColor => 1 << 2,
            Self::BorderWidth => 1 << 3,
            Self::CornerRadius => 1 << 4,
            Self::FontSize => 1 << 5,
            Self::FontId => 1 << 6,
            Self::Opacity => 1 << 7,
            Self::Padding => 1 << 8,
            Self::Disabled => 1 << 9,
        }
    }
}

/// Bitmask indicating which [`UiResolvedWidgetStyle`] fields on [`UiStyleRef`] explicitly override
/// theme tokens and stylesheet cascade rules locally on an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiStyleOverrideMask {
    /// Packed `UiStyleProperty::mask_bit` flags.
    pub bits: u16,
}

impl UiStyleOverrideMask {
    /// Empty mask preserving 100% of cascade & theme inheritance.
    pub const NONE: Self = Self { bits: 0 };

    /// Returns `true` when `prop` is overridden locally on this instance.
    #[must_use]
    pub const fn contains(self, prop: UiStyleProperty) -> bool {
        (self.bits & prop.mask_bit()) != 0
    }

    /// Sets or clears the local override bit for `prop`.
    pub fn set(&mut self, prop: UiStyleProperty, overridden: bool) {
        if overridden {
            self.bits |= prop.mask_bit();
        } else {
            self.bits &= !prop.mask_bit();
        }
    }

    /// Builder-style helper returning mask with `prop` enabled.
    #[must_use]
    pub const fn with(mut self, prop: UiStyleProperty) -> Self {
        self.bits |= prop.mask_bit();
        self
    }
}

/// ECS component attaching element type, `#id`, `.class` list, and masked local style overrides
/// to any UI entity participating in stylesheet cascade and hot reloading.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiStyleRef {
    /// Widget/element type name matched by type selectors (`"UiButton"` or `"Button"`).
    pub element_type: String,
    /// Optional unique `#id` identifier (without leading `#`).
    #[serde(default)]
    pub style_id: Option<String>,
    /// Class identifiers (without leading `.`).
    #[serde(default)]
    pub classes: Vec<String>,
    /// Optional registered [`UiWidget::static_type_name()`](ae_ui_widgets::UiWidget::static_type_name)
    /// override when different from `element_type`.
    #[serde(default)]
    pub target_widget_type: Option<String>,
    /// Bitmask controlling which fields in [`Self::local_overrides`] supersede cascade rules.
    #[serde(default)]
    pub override_mask: UiStyleOverrideMask,
    /// Local per-entity property overrides applied wherever `override_mask` bit is set.
    #[serde(default)]
    pub local_overrides: UiResolvedWidgetStyle,
}

impl UiStyleRef {
    /// Creates a new `UiStyleRef` for `element_type`.
    #[must_use]
    pub fn new(element_type: impl Into<String>) -> Self {
        Self {
            element_type: element_type.into(),
            ..Self::default()
        }
    }

    /// Assigns the optional `#id` selector identifier.
    #[must_use]
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.style_id = Some(id.into());
        self
    }

    /// Adds a `.class` name if not already present.
    #[must_use]
    pub fn with_class(mut self, class_name: impl Into<String>) -> Self {
        let name = class_name.into();
        if !self.classes.iter().any(|c| c == &name) {
            self.classes.push(name);
        }
        self
    }

    /// Overrides a single property locally and activates its corresponding bit in `override_mask`.
    pub fn set_local_override(
        &mut self,
        prop: UiStyleProperty,
        apply_fn: impl FnOnce(&mut UiResolvedWidgetStyle),
    ) {
        apply_fn(&mut self.local_overrides);
        self.override_mask.set(prop, true);
    }

    /// Clears a local override bit, restoring stylesheet/theme inheritance on the next resolve pass.
    pub fn clear_local_override(&mut self, prop: UiStyleProperty) {
        self.override_mask.set(prop, false);
    }

    /// Matches `"Button"` against `"Button"` or `"UiButton"` without string heuristic guesswork.
    #[must_use]
    pub fn matches_element_type(&self, query_type: &str) -> bool {
        if self.element_type == query_type {
            return true;
        }
        self.element_type
            .strip_prefix("Ui")
            .is_some_and(|stripped| stripped == query_type)
            || query_type
                .strip_prefix("Ui")
                .is_some_and(|stripped| stripped == self.element_type)
    }
}

/// Declaration right-hand side value inside a `.aeuistyle` rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiStyleDeclValue {
    /// Concrete color, float, string, or bool literal.
    Literal(UiTokenValue),
    /// Reference to a token inside the active [`UiThemeAsset`] (`"$color.accent"` or `"color.accent"`).
    TokenRef(String),
    /// Concrete edge padding values.
    Padding(UiPadding),
    /// Explicit font asset hash/ID.
    FontId(u64),
}

/// Single property declaration inside a [`UiStyleRule`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiStyleRuleDecl {
    /// Target resolved style property.
    pub property: UiStyleProperty,
    /// Literal value or theme token reference.
    pub value: UiStyleDeclValue,
}

/// Selector + ordered declarations pair inside a `.aeuistyle` stylesheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiStyleRule {
    /// Text selector parsed by [`UiSelector::parse`].
    pub selector: String,
    /// Declarations applied when `selector` matches.
    pub declarations: Vec<UiStyleRuleDecl>,
}

/// Canonical versioned `.aeuistyle` asset holding ordered CSS/USS-style rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiStyleSheetAsset {
    /// Versioned asset envelope (`UiAssetKind::Style`).
    pub header: UiAssetHeader,
    /// Stylesheet identifier (`"hud_default"`, `"inventory_skin"`).
    pub name: String,
    /// Monotonic hot-reload revision counter.
    pub revision: u64,
    /// Ordered rule list evaluated in specificity + source order.
    pub rules: Vec<UiStyleRule>,
}

impl UiStyleSheetAsset {
    /// Creates an empty named stylesheet stamped with [`UiAssetHeader::new(UiAssetKind::Style)`].
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            header: UiAssetHeader::new(UiAssetKind::Style),
            name: name.into(),
            revision: 1,
            rules: Vec::new(),
        }
    }

    /// Appends one rule cleanly.
    pub fn add_rule(&mut self, selector: impl Into<String>, declarations: Vec<UiStyleRuleDecl>) {
        self.rules.push(UiStyleRule {
            selector: selector.into(),
            declarations,
        });
    }

    /// Validates asset header, parses every rule selector, and checks float literal finiteness.
    pub fn validate(&self) -> Result<(), UiThemeError> {
        self.header.validate(Some(UiAssetKind::Style))?;
        for (rule_index, rule) in self.rules.iter().enumerate() {
            if let Err(err) = UiSelector::parse(&rule.selector) {
                return Err(UiThemeError::InvalidSelector {
                    rule_index,
                    detail: err.to_string(),
                });
            }
            for decl in &rule.declarations {
                if let UiStyleDeclValue::Literal(tok) = &decl.value
                    && !tok.is_finite_valid()
                {
                    return Err(UiThemeError::NonFiniteToken {
                        key: format!("{:?}", decl.property),
                    });
                }
            }
        }
        Ok(())
    }

    /// Serializes stylesheet into pretty git-diff-friendly JSON for `.aeuistyle`.
    pub fn to_pretty_json(&self) -> Result<String, UiThemeError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|err| UiThemeError::SerializationError {
            detail: err.to_string(),
        })
    }

    /// Parses and validates a `.aeuistyle` JSON document.
    pub fn from_json_str(json: &str) -> Result<Self, UiThemeError> {
        let asset: Self =
            serde_json::from_str(json).map_err(|err| UiThemeError::SerializationError {
                detail: err.to_string(),
            })?;
        asset.validate()?;
        Ok(asset)
    }
}

/// Provenance record identifying which rule/token/override produced a resolved property value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StyleRuleOrigin {
    /// Inherited via a matched `.aeuistyle` selector rule.
    StylesheetRule {
        /// Stylesheet name.
        stylesheet: String,
        /// Zero-based rule index inside the stylesheet.
        rule_index: usize,
        /// Original selector text.
        selector: String,
        /// Specificity tuple `(ids, classes_and_pseudos, types)`.
        specificity: UiSpecificity,
        /// Optional theme token resolved inside the declaration (e.g. `"$color.accent"`).
        resolved_token: Option<String>,
    },
    /// Explicitly overridden on the entity via [`UiStyleRef::override_mask`].
    LocalStyleRefOverride,
}

/// Per-entity diagnostic style trace recording resolved provenance for every property (`U2.2` / `U7.1`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StyleSourceTrace {
    /// Property provenance keyed by [`UiStyleProperty`].
    pub sources: BTreeMap<UiStyleProperty, StyleRuleOrigin>,
    /// Selectors matched during the latest cascade evaluation.
    pub matched_selectors: Vec<String>,
    /// Final resolved style pushed onto the entity.
    pub resolved_style: UiResolvedWidgetStyle,
}

/// Counters emitted by [`UiStyleEngine::apply_cascade_to_world`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UiStyleApplyReport {
    /// Total styled entities inspected.
    pub entities_evaluated: usize,
    /// Entities whose resolved style changed and updated widget/dirty state.
    pub entities_updated: usize,
}

struct CompiledRule {
    sheet_idx: usize,
    rule_idx: usize,
    sheet_name: String,
    selector: UiSelector,
    declarations: Vec<UiStyleRuleDecl>,
}

/// Runtime stylesheet cascade engine owning active theme tokens, compiled stylesheets, and
/// per-entity provenance traces with single-frame hot-reload support.
#[derive(Default)]
pub struct UiStyleEngine {
    theme: UiThemeAsset,
    stylesheets: Vec<UiStyleSheetAsset>,
    compiled_rules: Vec<CompiledRule>,
    traces: BTreeMap<u64, StyleSourceTrace>,
}

impl UiStyleEngine {
    /// Creates a style engine initialized with [`UiThemeAsset::dark_default`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Borrows the currently active `.aeuitheme` asset.
    #[must_use]
    pub const fn theme(&self) -> &UiThemeAsset {
        &self.theme
    }

    /// Hot-swaps the active `.aeuitheme` asset (validating token finiteness).
    pub fn set_theme(&mut self, theme: UiThemeAsset) -> Result<(), UiThemeError> {
        theme.validate()?;
        self.theme = theme;
        Ok(())
    }

    /// Inserts or hot-reloads a `.aeuistyle` stylesheet matching `sheet.name`, compiling all selectors.
    pub fn upsert_stylesheet(&mut self, sheet: UiStyleSheetAsset) -> Result<(), UiThemeError> {
        sheet.validate()?;
        if let Some(existing) = self.stylesheets.iter_mut().find(|s| s.name == sheet.name) {
            *existing = sheet;
        } else {
            self.stylesheets.push(sheet);
        }
        self.recompile_rules()
    }

    /// Returns the latest provenance [`StyleSourceTrace`] captured for `entity`.
    #[must_use]
    pub fn trace_for(&self, entity: Entity) -> Option<&StyleSourceTrace> {
        self.traces.get(&entity.to_bits().get())
    }

    /// Resolves effective style + provenance for `target` and `ancestors` (parent -> root order).
    #[must_use]
    pub fn resolve_style_for_chain(
        &self,
        target: StyleMatchNode<'_>,
        ancestors: &[StyleMatchNode<'_>],
    ) -> StyleSourceTrace {
        let mut trace = StyleSourceTrace::default();

        // Collect all rules matching `(target, ancestors)`, then sort by `(specificity, sheet_idx, rule_idx)`.
        let mut matched: Vec<&CompiledRule> = self
            .compiled_rules
            .iter()
            .filter(|rule| rule.selector.matches_chain(target, ancestors))
            .collect();
        matched.sort_by_key(|rule| (rule.selector.specificity(), rule.sheet_idx, rule.rule_idx));

        let mut style = UiResolvedWidgetStyle::new();
        for rule in matched {
            trace
                .matched_selectors
                .push(rule.selector.as_str().to_string());
            for decl in &rule.declarations {
                let resolved_tok = apply_decl_to_style(&mut style, decl, &self.theme);
                trace.sources.insert(
                    decl.property,
                    StyleRuleOrigin::StylesheetRule {
                        stylesheet: rule.sheet_name.clone(),
                        rule_index: rule.rule_idx,
                        selector: rule.selector.as_str().to_string(),
                        specificity: rule.selector.specificity(),
                        resolved_token: resolved_tok,
                    },
                );
            }
        }

        apply_masked_local_overrides(target.0, &mut style, &mut trace);
        trace.resolved_style = style;
        trace
    }

    /// Resolves and pushes cascade styles across all entities holding [`UiStyleRef`] inside `world`
    /// in one frame, updating registered [`UiWidgetRegistry`] components and marking changed entities
    /// dirty with [`DirtyReason::StyleChanged`].
    pub fn apply_cascade_to_world(
        &mut self,
        world: &mut World,
        registry: &UiWidgetRegistry,
        mut dirty_tracker: Option<&mut UiDirtyTracker>,
        default_direction: UiLayoutDirection,
    ) -> UiStyleApplyReport {
        let mut styled_entities: Vec<Entity> = world
            .query::<(Entity, &UiStyleRef)>()
            .iter()
            .map(|(ent, _)| ent)
            .collect();
        styled_entities.sort_by_key(|e| e.to_bits().get());

        let mut report = UiStyleApplyReport {
            entities_evaluated: styled_entities.len(),
            entities_updated: 0,
        };

        for entity in styled_entities {
            let Ok(target_ref) = world.get_cloned::<UiStyleRef>(entity) else {
                continue;
            };
            let target_state =
                resolve_effective_interaction_state(world, entity, default_direction);
            let ancestors = collect_ancestor_style_chain(world, entity, default_direction);
            let ancestor_refs: Vec<StyleMatchNode<'_>> =
                ancestors.iter().map(|(r, s)| (r, *s)).collect();

            let trace = self.resolve_style_for_chain((&target_ref, target_state), &ancestor_refs);
            let resolved = trace.resolved_style;

            let prev_style = self
                .traces
                .get(&entity.to_bits().get())
                .map(|t| t.resolved_style);
            let style_changed = prev_style.is_none_or(|prev| prev != resolved);
            self.traces.insert(entity.to_bits().get(), trace);

            let widget_key = target_ref
                .target_widget_type
                .as_deref()
                .unwrap_or(&target_ref.element_type);
            if registry.contains(widget_key) {
                let _ = registry.apply_style(world, entity, widget_key, &resolved);
            }

            if style_changed {
                report.entities_updated += 1;
                if let Some(tracker) = dirty_tracker.as_deref_mut() {
                    let _ = tracker.mark_dirty(
                        world,
                        entity,
                        UiDirtyFlags {
                            paint_dirty: true,
                            style_dirty: true,
                            ..UiDirtyFlags::clean()
                        },
                        DirtyReason::StyleChanged,
                    );
                }
            }
        }

        report
    }

    fn recompile_rules(&mut self) -> Result<(), UiThemeError> {
        self.compiled_rules.clear();
        for (sheet_idx, sheet) in self.stylesheets.iter().enumerate() {
            for (rule_idx, rule) in sheet.rules.iter().enumerate() {
                let selector = UiSelector::parse(&rule.selector).map_err(|err| {
                    UiThemeError::InvalidSelector {
                        rule_index: rule_idx,
                        detail: err.to_string(),
                    }
                })?;
                self.compiled_rules.push(CompiledRule {
                    sheet_idx,
                    rule_idx,
                    sheet_name: sheet.name.clone(),
                    selector,
                    declarations: rule.declarations.clone(),
                });
            }
        }
        Ok(())
    }
}

fn resolve_effective_interaction_state(
    world: &World,
    entity: Entity,
    default_direction: UiLayoutDirection,
) -> UiInteractionState {
    let mut state = world
        .get_copied::<UiInteractionState>(entity)
        .unwrap_or_default();

    // Walk up hierarchy once to inherit ancestor `UiCanvasGroup::interactable` and `UiLayoutDirection`.
    let mut dir = if state.rtl {
        UiLayoutDirection::Rtl
    } else {
        default_direction
    };
    let mut cursor = Some(entity);
    let mut depth = 0usize;
    while let Some(cur) = cursor {
        depth += 1;
        if depth > 512 {
            break;
        }
        if world
            .get_copied::<UiCanvasGroup>(cur)
            .is_ok_and(|g| !g.interactable)
        {
            state.disabled = true;
        }
        if let Ok(canvas) = world.get_copied::<UiCanvas>(cur)
            && canvas.direction != UiLayoutDirection::Inherit
        {
            dir = canvas.direction;
        }
        cursor = world.get_copied::<Parent>(cur).ok().map(|p| p.0);
    }
    if dir == UiLayoutDirection::Rtl {
        state.rtl = true;
    }
    state
}

fn collect_ancestor_style_chain(
    world: &World,
    entity: Entity,
    default_direction: UiLayoutDirection,
) -> Vec<(UiStyleRef, UiInteractionState)> {
    let mut out = Vec::new();
    let mut cursor = world.get_copied::<Parent>(entity).ok().map(|p| p.0);
    let mut depth = 0usize;
    while let Some(parent) = cursor {
        depth += 1;
        if depth > 512 || !world.contains(parent) {
            break;
        }
        if let Ok(parent_ref) = world.get_cloned::<UiStyleRef>(parent) {
            let parent_state =
                resolve_effective_interaction_state(world, parent, default_direction);
            out.push((parent_ref, parent_state));
        }
        cursor = world.get_copied::<Parent>(parent).ok().map(|p| p.0);
    }
    out
}

fn apply_decl_to_style(
    style: &mut UiResolvedWidgetStyle,
    decl: &UiStyleRuleDecl,
    theme: &UiThemeAsset,
) -> Option<String> {
    let (token_val, token_name) = match &decl.value {
        UiStyleDeclValue::Literal(v) => (Some(v), None),
        UiStyleDeclValue::TokenRef(tok_name) => (theme.get_token(tok_name), Some(tok_name.clone())),
        UiStyleDeclValue::Padding(pad) => {
            if decl.property == UiStyleProperty::Padding {
                style.padding = Some(*pad);
            }
            return None;
        }
        UiStyleDeclValue::FontId(id) => {
            if decl.property == UiStyleProperty::FontId {
                style.font_id = Some(*id);
            }
            return None;
        }
    };

    let Some(val) = token_val else {
        return token_name;
    };
    match (decl.property, val) {
        (UiStyleProperty::BackgroundColor, UiTokenValue::Color(c)) => {
            *style = style.with_background_color(*c);
        }
        (UiStyleProperty::ForegroundColor, UiTokenValue::Color(c)) => {
            *style = style.with_foreground_color(*c);
        }
        (UiStyleProperty::BorderColor, UiTokenValue::Color(c)) => {
            *style = style.with_border_color(*c);
        }
        (UiStyleProperty::BorderWidth, UiTokenValue::Float(w)) => {
            *style = style.with_border_width(*w);
        }
        (UiStyleProperty::CornerRadius, UiTokenValue::Float(r)) => {
            *style = style.with_corner_radius(*r);
        }
        (UiStyleProperty::FontSize, UiTokenValue::Float(s)) => {
            *style = style.with_font_size(*s);
        }
        (UiStyleProperty::Opacity, UiTokenValue::Float(a)) => {
            *style = style.with_opacity(*a);
        }
        (UiStyleProperty::Disabled, UiTokenValue::Bool(d)) => {
            style.disabled = Some(*d);
        }
        _ => {}
    }
    token_name
}

fn apply_masked_local_overrides(
    style_ref: &UiStyleRef,
    style: &mut UiResolvedWidgetStyle,
    trace: &mut StyleSourceTrace,
) {
    let mask = style_ref.override_mask;
    if mask.bits == 0 {
        return;
    }
    let ov = &style_ref.local_overrides;
    let apply =
        |prop: UiStyleProperty, dst: &mut UiResolvedWidgetStyle, trace: &mut StyleSourceTrace| {
            if !mask.contains(prop) {
                return;
            }
            match prop {
                UiStyleProperty::BackgroundColor if ov.background_color.is_some() => {
                    dst.background_color = ov.background_color;
                }
                UiStyleProperty::ForegroundColor if ov.foreground_color.is_some() => {
                    dst.foreground_color = ov.foreground_color;
                }
                UiStyleProperty::BorderColor if ov.border_color.is_some() => {
                    dst.border_color = ov.border_color;
                }
                UiStyleProperty::BorderWidth if ov.border_width.is_some() => {
                    dst.border_width = ov.border_width;
                }
                UiStyleProperty::CornerRadius if ov.corner_radius.is_some() => {
                    dst.corner_radius = ov.corner_radius;
                }
                UiStyleProperty::FontSize if ov.font_size.is_some() => {
                    dst.font_size = ov.font_size;
                }
                UiStyleProperty::FontId if ov.font_id.is_some() => {
                    dst.font_id = ov.font_id;
                }
                UiStyleProperty::Opacity if ov.opacity.is_some() => {
                    dst.opacity = ov.opacity;
                }
                UiStyleProperty::Padding if ov.padding.is_some() => {
                    dst.padding = ov.padding;
                }
                UiStyleProperty::Disabled if ov.disabled.is_some() => {
                    dst.disabled = ov.disabled;
                }
                _ => return,
            }
            trace
                .sources
                .insert(prop, StyleRuleOrigin::LocalStyleRefOverride);
        };

    const ALL_PROPS: [UiStyleProperty; 10] = [
        UiStyleProperty::BackgroundColor,
        UiStyleProperty::ForegroundColor,
        UiStyleProperty::BorderColor,
        UiStyleProperty::BorderWidth,
        UiStyleProperty::CornerRadius,
        UiStyleProperty::FontSize,
        UiStyleProperty::FontId,
        UiStyleProperty::Opacity,
        UiStyleProperty::Padding,
        UiStyleProperty::Disabled,
    ];
    for prop in ALL_PROPS {
        apply(prop, style, trace);
    }
}
