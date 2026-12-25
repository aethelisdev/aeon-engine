// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless unit tests for MVVM binding/converter editing, live `.aeuitheme` / `.aeuistyle` /
//! `.aeuiloc` preview propagation, and disk save/hot-reload round-trips.

use crate::editors::binding_editor::{UiBindingEditorState, UiConverterPreset};
use crate::editors::theme_loc_editor::{UiThemeLocEditorState, parse_token_value_text};
use ae_ecs::World;
use ae_plugin_api::{UiElement, UiPanel, UiText};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::binding::{UiBindingMode, UiBindingTarget};
use ae_ui_reactive::localization::UiLocalizedText;
use ae_ui_reactive::style::{UiStyleDeclValue, UiStyleProperty, UiTokenValue};
use std::fs;
use std::path::PathBuf;

fn unique_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aeon_uidesign_{label}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn test_binding_editor_modes_converters_and_invalid_paths() {
    let mut world = World::new();
    let ent = world.spawn((UiElement::default(),));
    let mut editor = UiBindingEditorState::default();

    // Invalid empty path must fail cleanly.
    assert!(
        editor
            .add_binding(
                "HudVM",
                "   ",
                UiBindingMode::OneWay,
                UiBindingTarget::WidgetProperty {
                    entity: ent,
                    widget_type: "UiText".to_string(),
                    property: "text".to_string(),
                },
                UiConverterPreset::None,
            )
            .is_err()
    );

    let idx = editor
        .add_binding(
            "HudVM",
            "player.stamina",
            UiBindingMode::OneWay,
            UiBindingTarget::WidgetProperty {
                entity: ent,
                widget_type: "UiText".to_string(),
                property: "text".to_string(),
            },
            UiConverterPreset::FloatToPercentText,
        )
        .expect("valid binding");

    assert_eq!(
        editor.preview_forward(idx, &UiPropertyValue::Float(0.75)),
        Ok(UiPropertyValue::Text("75%".to_string()))
    );
    assert_eq!(editor.cycle_mode(idx), Some(UiBindingMode::TwoWay));
    assert_eq!(
        editor.cycle_converter(idx),
        Some(UiConverterPreset::ClampZeroOne)
    );
    assert_eq!(
        editor.cycle_converter(idx),
        Some(UiConverterPreset::Scale100)
    );
    assert_eq!(
        editor.preview_forward(idx, &UiPropertyValue::Float(0.42)),
        Ok(UiPropertyValue::Float(42.0))
    );
    assert_eq!(editor.toggle_enabled(idx), Some(false));
    assert!(editor.remove_binding(idx));
    assert!(editor.bindings.is_empty());
}

#[test]
fn test_theme_style_and_locale_live_preview_and_disk_round_trip() {
    let mut world = World::new();
    let card = world.spawn((UiElement::default(), UiPanel::default()));
    let label = world.spawn((
        UiElement::default(),
        UiText::new("Fallback", 14.0),
        UiLocalizedText::new("menu.play").with_fallback("Fallback"),
    ));

    let mut editor = UiThemeLocEditorState::default();
    let custom_bg = [0.25, 0.35, 0.55, 1.0];
    let custom_fg = [0.98, 0.96, 0.88, 1.0];

    // Reject non-finite token and empty keys.
    assert!(
        editor
            .set_token("radius.md", UiTokenValue::Float(f32::NAN))
            .is_err()
    );
    assert!(!editor.set_locale_entry("   ", "ignored"));

    editor
        .set_token("color.surface", UiTokenValue::Color(custom_bg))
        .expect("valid surface token");
    editor
        .set_token("color.text", UiTokenValue::Color(custom_fg))
        .expect("valid text token");
    assert!(editor.set_locale_entry("menu.play", "Start Game"));

    // Live canvas preview updates immediately in ECS World.
    let updated = editor.apply_preview_to_world(&mut world);
    assert_eq!(updated, 2);
    assert_eq!(
        world
            .get_copied::<UiPanel>(card)
            .expect("panel")
            .background_color,
        custom_bg
    );
    assert_eq!(
        world
            .inspect::<UiText, _>(label, |t| (t.text.clone(), t.color))
            .expect("text"),
        ("Start Game".to_string(), custom_fg)
    );

    // Save .aeuitheme, .aeuistyle, and .aeuiloc to disk and reload cleanly.
    let dir = unique_temp_dir("theme_loc");
    let theme_path = dir.join("custom.aeuitheme");
    let style_path = dir.join("custom.aeuistyle");
    let loc_path = dir.join("en-US.aeuiloc");
    editor.save_theme_to_path(&theme_path).expect("save theme");
    editor.save_style_to_path(&style_path).expect("save style");
    editor.save_locale_to_path(&loc_path).expect("save locale");

    let mut reloaded = UiThemeLocEditorState::default();
    reloaded
        .reload_theme_from_path(&theme_path)
        .expect("reload theme");
    reloaded
        .reload_style_from_path(&style_path)
        .expect("reload style");
    reloaded
        .reload_locale_from_path(&loc_path)
        .expect("reload locale");
    assert_eq!(
        reloaded.theme.get_token("$color.surface"),
        Some(&UiTokenValue::Color(custom_bg))
    );
    assert_eq!(
        reloaded.resolve_locale_pattern("menu.play", ""),
        "Start Game"
    );

    // Malformed reload must not overwrite valid state.
    let bad_path = dir.join("broken.aeuitheme");
    fs::write(&bad_path, "{ not json").expect("write broken");
    assert!(reloaded.reload_theme_from_path(&bad_path).is_err());
    assert_eq!(
        reloaded.theme.get_token("$color.surface"),
        Some(&UiTokenValue::Color(custom_bg))
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn token_parser_and_style_rule_crud_validate_inputs() {
    assert_eq!(
        parse_token_value_text("#ff0000"),
        Some(UiTokenValue::Color([1.0, 0.0, 0.0, 1.0]))
    );
    assert_eq!(
        parse_token_value_text("12.5"),
        Some(UiTokenValue::Float(12.5))
    );
    assert_eq!(
        parse_token_value_text("true"),
        Some(UiTokenValue::Bool(true))
    );
    assert_eq!(parse_token_value_text("   "), None);
    assert_eq!(parse_token_value_text("#xyz"), None);

    let mut editor = UiThemeLocEditorState::default();
    let idx = editor
        .add_style_rule(
            "UiButton:hover",
            UiStyleProperty::BackgroundColor,
            UiTokenValue::Color([0.2, 0.6, 0.9, 1.0]),
        )
        .expect("valid rule");
    assert!(
        editor
            .update_style_rule_selector(idx, "UiButton:pressed")
            .is_ok()
    );
    assert!(
        editor
            .set_style_rule_decl(
                idx,
                UiStyleProperty::CornerRadius,
                UiStyleDeclValue::Literal(UiTokenValue::Float(8.0)),
            )
            .is_ok()
    );
    assert_eq!(editor.stylesheet.rules[idx].declarations.len(), 2);

    // Invalid selector and non-finite literal rejected safely.
    assert!(
        editor
            .add_style_rule("", UiStyleProperty::CornerRadius, UiTokenValue::Float(4.0),)
            .is_err()
    );
    assert!(
        editor
            .set_style_rule_decl(
                idx,
                UiStyleProperty::CornerRadius,
                UiStyleDeclValue::Literal(UiTokenValue::Float(f32::NAN)),
            )
            .is_err()
    );
    assert!(editor.remove_style_rule(idx));
    assert!(editor.stylesheet.rules.is_empty());
}

#[test]
fn style_token_ref_decl_removal_mock_vm_converter_and_locale_overrides() {
    use crate::editors::{UiBindingEditorState, parse_style_decl_value_text};
    use crate::preview::MockViewModelPreview;
    use ae_plugin_api::AssetGuid;
    use ae_ui_reactive::binding::{UiConverterChain, UiValueConverter};

    // TokenRef parsing accepts $key and rejects bare $.
    assert_eq!(
        parse_style_decl_value_text("$color.accent"),
        Some(UiStyleDeclValue::TokenRef("color.accent".to_string()))
    );
    assert_eq!(parse_style_decl_value_text("$"), None);
    assert_eq!(parse_style_decl_value_text("   "), None);

    // Per-declaration removal keeps rule intact until explicitly removed.
    let mut editor = UiThemeLocEditorState::default();
    let idx = editor
        .add_style_rule_decl(
            "UiPanel",
            UiStyleProperty::BackgroundColor,
            UiStyleDeclValue::TokenRef("color.surface".to_string()),
        )
        .expect("token ref rule");
    editor
        .set_style_rule_decl(
            idx,
            UiStyleProperty::CornerRadius,
            UiStyleDeclValue::Literal(UiTokenValue::Float(6.0)),
        )
        .expect("radius decl");
    assert!(editor.remove_style_rule_decl(idx, UiStyleProperty::CornerRadius));
    assert!(!editor.remove_style_rule_decl(idx, UiStyleProperty::CornerRadius));
    assert_eq!(editor.stylesheet.rules[idx].declarations.len(), 1);

    // MockViewModelPreview evaluates materialized UiViewModel + UiConverterChain.
    let mut mock = MockViewModelPreview {
        enabled: true,
        values: Default::default(),
    };
    mock.set_value("player.hp", "0.75");
    let chain =
        UiConverterChain::from_stages(vec![UiValueConverter::FloatToPercentText { decimals: 0 }]);
    assert_eq!(
        mock.resolve_binding_text("HudVM", "player.hp", &chain, "0%"),
        "75%"
    );

    // LocaleAssetOverrideTable add, remove, and disk round-trip.
    let base = AssetGuid(0x100);
    let tr = AssetGuid(0x200);
    assert!(editor.set_asset_override(base, "tr_TR", tr));
    assert!(!editor.set_asset_override(base, "   ", tr));
    assert_eq!(editor.asset_overrides.resolve(base, "tr-TR"), tr);
    let dir = std::env::temp_dir().join(format!("ae_uidesign_loc_ov_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let ov_path = dir.join("locale_overrides.json");
    editor
        .save_locale_overrides_to_path(&ov_path)
        .expect("save overrides");
    let mut reloaded = UiThemeLocEditorState::default();
    reloaded
        .load_locale_overrides_from_path(&ov_path)
        .expect("load overrides");
    assert_eq!(reloaded.asset_overrides.resolve(base, "tr-TR"), tr);
    assert!(reloaded.remove_asset_override(base, "tr-tr"));
    assert!(!reloaded.remove_asset_override(base, "tr-tr"));
    assert_eq!(reloaded.asset_overrides.resolve(base, "tr-TR"), base);
    // Wrong asset kind header rejected cleanly by UiBindingEditorState.
    let mut bind_editor = UiBindingEditorState::default();
    let bad_bind_path = dir.join("wrong_kind.aeuibind");
    fs::write(
        &bad_bind_path,
        r#"{"header":{"kind":"Theme","schema_version":1},"bindings":[]}"#,
    )
    .expect("write wrong header");
    assert!(bind_editor.load_from_path(&bad_bind_path).is_err());
    let _ = fs::remove_dir_all(&dir);
}
