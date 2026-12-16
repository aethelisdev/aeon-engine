// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests verifying selector specificity, descendant/child combinators, `:hover`..`:rtl`
//! pseudo-classes, `UiStyleRef` local override masks, `StyleSourceTrace`, and single-frame
//! `.aeuitheme` / `.aeuistyle` hot reload.

use ae_ecs::World;
use ae_plugin_api::{Parent, UiDirtyFlags, UiLayoutDirection};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, UiWidgetRegistry, get_prop_from_table, set_prop_in_table,
};
use ae_ui_reactive::style::{
    StyleRuleOrigin, UiInteractionState, UiSelector, UiSpecificity, UiStyleDeclValue,
    UiStyleEngine, UiStyleProperty, UiStyleRef, UiStyleRuleDecl, UiStyleSheetAsset, UiThemeAsset,
    UiThemeError, UiThemeMode, UiTokenValue,
};
use ae_ui_widgets::{
    UiResolvedWidgetStyle, UiSemanticRole, UiSemantics, UiWidget, UiWidgetContext,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct MockStyledButton {
    background_color: [f32; 4],
    foreground_color: [f32; 4],
    corner_radius: f32,
    font_size: f32,
    disabled: bool,
}

impl Default for MockStyledButton {
    fn default() -> Self {
        Self {
            background_color: [0.0, 0.0, 0.0, 1.0],
            foreground_color: [1.0, 1.0, 1.0, 1.0],
            corner_radius: 0.0,
            font_size: 12.0,
            disabled: false,
        }
    }
}

const STYLED_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("background_color", UiPropertyKind::Color),
    UiPropertyDescriptor::new("foreground_color", UiPropertyKind::Color),
];

const STYLED_ACCESSORS: &[UiPropertyAccessor<MockStyledButton>] = &[
    UiPropertyAccessor {
        name: "background_color",
        getter: |w| UiPropertyValue::Color(w.background_color),
        setter: |w, v| {
            if let UiPropertyValue::Color(c) = v {
                w.background_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "foreground_color",
        getter: |w| UiPropertyValue::Color(w.foreground_color),
        setter: |w, v| {
            if let UiPropertyValue::Color(c) = v {
                w.foreground_color = *c;
            }
        },
    },
];

impl UiWidget for MockStyledButton {
    fn static_type_name() -> &'static str {
        "MockStyledButton"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, _ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Button).with_disabled(self.disabled)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(bg) = resolved.background_color {
            self.background_color = bg;
        }
        if let Some(fg) = resolved.foreground_color {
            self.foreground_color = fg;
        }
        if let Some(r) = resolved.corner_radius {
            self.corner_radius = r;
        }
        if let Some(fs) = resolved.font_size {
            self.font_size = fs;
        }
        if let Some(dis) = resolved.disabled {
            self.disabled = dis;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        STYLED_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, STYLED_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            STYLED_PROPS,
            STYLED_ACCESSORS,
            name,
            value,
        )
    }
}

#[test]
fn test_selector_specificity_combinators_pseudo_classes_and_trace_provenance() {
    // Specificity ordering: `#id > .class:pseudo > type`.
    let sel_type = UiSelector::parse("Button").unwrap();
    let sel_class_hover = UiSelector::parse(".toolbar Button.primary:hover").unwrap();
    let sel_id = UiSelector::parse("#confirm_btn:rtl").unwrap();

    assert_eq!(
        sel_type.specificity(),
        UiSpecificity {
            ids: 0,
            classes_and_pseudos: 0,
            types: 1
        }
    );
    assert_eq!(
        sel_class_hover.specificity(),
        UiSpecificity {
            ids: 0,
            classes_and_pseudos: 3,
            types: 1
        }
    );
    assert_eq!(
        sel_id.specificity(),
        UiSpecificity {
            ids: 1,
            classes_and_pseudos: 1,
            types: 0
        }
    );
    assert!(sel_id.specificity() > sel_class_hover.specificity());
    assert!(sel_class_hover.specificity() > sel_type.specificity());

    let mut sheet = UiStyleSheetAsset::new("hud");
    // Rule 0: broad type selector (wins font_size via fallback, beaten on bg by class/id)
    sheet.add_rule(
        "Button",
        vec![
            UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::TokenRef("$color.surface".to_string()),
            },
            UiStyleRuleDecl {
                property: UiStyleProperty::FontSize,
                value: UiStyleDeclValue::TokenRef("$font.body".to_string()),
            },
        ],
    );
    // Rule 1: descendant `.toolbar > Button.primary:hover`
    sheet.add_rule(
        ".toolbar > Button.primary:hover",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::BackgroundColor,
            value: UiStyleDeclValue::TokenRef("$color.accent".to_string()),
        }],
    );
    // Rule 2: `#confirm_btn:rtl` beats background_color via highest ID specificity
    sheet.add_rule(
        "#confirm_btn:rtl",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::ForegroundColor,
            value: UiStyleDeclValue::Literal(UiTokenValue::Color([1.0, 0.2, 0.2, 1.0])),
        }],
    );

    let mut engine = UiStyleEngine::new();
    engine.upsert_stylesheet(sheet).unwrap();

    let toolbar_ref = UiStyleRef::new("Panel").with_class("toolbar");
    let mut btn_ref = UiStyleRef::new("UiButton")
        .with_class("primary")
        .with_id("confirm_btn");
    btn_ref.set_local_override(UiStyleProperty::CornerRadius, |ov| {
        *ov = ov.with_corner_radius(14.0);
    });

    let btn_state = UiInteractionState {
        hovered: true,
        rtl: true,
        ..UiInteractionState::default()
    };

    let trace = engine.resolve_style_for_chain(
        (&btn_ref, btn_state),
        &[(&toolbar_ref, UiInteractionState::default())],
    );

    assert_eq!(
        trace.resolved_style.background_color,
        Some([0.22, 0.54, 0.98, 1.0])
    );
    assert_eq!(
        trace.resolved_style.foreground_color,
        Some([1.0, 0.2, 0.2, 1.0])
    );
    assert_eq!(trace.resolved_style.font_size, Some(14.0));
    assert_eq!(trace.resolved_style.corner_radius, Some(14.0));

    // Provenance trace records exact rule/token vs local override origin.
    assert!(matches!(
        trace.sources.get(&UiStyleProperty::BackgroundColor),
        Some(StyleRuleOrigin::StylesheetRule {
            rule_index: 1,
            resolved_token: Some(tok),
            ..
        }) if tok == "$color.accent"
    ));
    assert_eq!(
        trace.sources.get(&UiStyleProperty::CornerRadius),
        Some(&StyleRuleOrigin::LocalStyleRefOverride)
    );
}

#[test]
fn test_single_frame_theme_and_stylesheet_hot_reload_updates_world_and_preserves_local_mask() {
    let mut registry = UiWidgetRegistry::new();
    registry.register::<MockStyledButton>(1);

    let mut world = World::new();
    let parent = world.spawn((UiStyleRef::new("Panel").with_class("toolbar"),));
    let mut style_ref = UiStyleRef::new("Button").with_class("primary");
    style_ref.target_widget_type = Some("MockStyledButton".to_string());
    style_ref.set_local_override(UiStyleProperty::CornerRadius, |ov| {
        *ov = ov.with_corner_radius(18.0);
    });

    let btn = world.spawn((
        Parent(parent),
        MockStyledButton::default(),
        style_ref,
        UiInteractionState {
            hovered: true,
            ..UiInteractionState::default()
        },
        UiDirtyFlags::clean(),
    ));

    let mut sheet = UiStyleSheetAsset::new("main");
    sheet.add_rule(
        ".toolbar Button.primary:hover",
        vec![
            UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::TokenRef("$color.accent".to_string()),
            },
            UiStyleRuleDecl {
                property: UiStyleProperty::CornerRadius,
                value: UiStyleDeclValue::TokenRef("$radius.md".to_string()),
            },
        ],
    );

    let mut engine = UiStyleEngine::new();
    engine.upsert_stylesheet(sheet.clone()).unwrap();

    let mut dirty = UiDirtyTracker::new();
    let rep1 = engine.apply_cascade_to_world(
        &mut world,
        &registry,
        Some(&mut dirty),
        UiLayoutDirection::Ltr,
    );
    assert_eq!(rep1.entities_evaluated, 2);
    assert_eq!(rep1.entities_updated, 2);
    assert_eq!(
        dirty.record_for(btn).map(|r| r.reasons.as_slice()),
        Some([DirtyReason::StyleChanged].as_slice())
    );
    world
        .inspect::<MockStyledButton, _>(btn, |w| {
            // Dark theme accent = [0.22, 0.54, 0.98, 1.0]; corner_radius kept at masked 18.0!
            assert_eq!(w.background_color, [0.22, 0.54, 0.98, 1.0]);
            assert_eq!(w.corner_radius, 18.0);
        })
        .unwrap();
    dirty.clear_all(&mut world);

    // Hot-swap theme from Dark to HighContrast -> single-frame cascade updates entities cleanly!
    engine
        .set_theme(UiThemeAsset::high_contrast_default())
        .unwrap();
    let rep2 = engine.apply_cascade_to_world(
        &mut world,
        &registry,
        Some(&mut dirty),
        UiLayoutDirection::Ltr,
    );
    assert_eq!(rep2.entities_updated, 1);
    world
        .inspect::<MockStyledButton, _>(btn, |w| {
            assert_eq!(w.background_color, [1.0, 0.90, 0.0, 1.0]);
            assert_eq!(w.corner_radius, 18.0);
        })
        .unwrap();
}

#[test]
fn test_style_and_theme_validation_rejects_bad_selectors_and_non_finite_tokens() {
    assert!(UiSelector::parse("").is_err());
    assert!(UiSelector::parse("Button:unknown_pseudo").is_err());
    assert!(UiSelector::parse("> Button").is_err());
    assert!(UiSelector::parse("Button >").is_err());
    assert!(UiSelector::parse("#a#b").is_err());

    let mut bad_theme = UiThemeAsset::new("bad", UiThemeMode::Dark);
    bad_theme.insert_token("radius.nan", UiTokenValue::Float(f32::NAN));
    assert!(matches!(
        bad_theme.validate(),
        Err(UiThemeError::NonFiniteToken { .. })
    ));

    let mut bad_sheet = UiStyleSheetAsset::new("bad_sheet");
    bad_sheet.add_rule("Button:bogus", vec![]);
    assert!(matches!(
        bad_sheet.validate(),
        Err(UiThemeError::InvalidSelector { rule_index: 0, .. })
    ));
}
