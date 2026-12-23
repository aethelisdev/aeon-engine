// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests for `.aeuiloc` String Table validation, fallback locales, `{0}` formatting, and
//! single-frame reactive hot-reload on [`UiLocalizedText`] entities.

use super::{
    UiLocaleAsset, UiLocaleError, UiLocalizationManager, UiLocalizedText, format_localized_template,
};
use ae_ecs::World;
use ae_plugin_api::{UiAssetHeader, UiAssetKind, UiDirtyFlags, UiText};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::UiWidgetRegistry;

#[test]
fn test_localization_fallback_chain_formatting_and_reactive_hot_reload() {
    let mut en = UiLocaleAsset::new("en-US");
    en.insert("menu.play", "Play Game");
    en.insert("hud.greeting", "Hello {0}, level {1}!");
    en.insert("menu.credits", "Credits");

    let mut tr = UiLocaleAsset::new("tr-TR").with_fallback_locale("en-US");
    tr.insert("menu.play", "Oyna");
    tr.insert("hud.greeting", "Merhaba {0}, seviye {1}!");
    // Note: "menu.credits" intentionally omitted in tr-TR so fallback_locale ("en-US") kicks in!

    let json = tr.to_pretty_json().expect("valid .aeuiloc JSON");
    let tr_decoded = UiLocaleAsset::from_json_str(&json).expect("roundtrip .aeuiloc");
    assert_eq!(tr, tr_decoded);

    let mut manager = UiLocalizationManager::new("en-US");
    manager.upsert_table(en).unwrap();
    manager.upsert_table(tr_decoded).unwrap();

    let registry = UiWidgetRegistry::new();
    let mut world = World::new();
    let play_ent = world.spawn((
        UiLocalizedText::new("menu.play"),
        UiText::new("", 16.0),
        UiDirtyFlags::clean(),
    ));
    let greet_ent = world.spawn((
        UiLocalizedText::new("hud.greeting").with_args(vec!["Kaan".into(), "12".into()]),
        UiText::new("", 16.0),
        UiDirtyFlags::clean(),
    ));
    let credits_ent = world.spawn((
        UiLocalizedText::new("menu.credits"),
        UiText::new("", 16.0),
        UiDirtyFlags::clean(),
    ));
    let missing_ent = world.spawn((
        UiLocalizedText::new("unknown.key").with_fallback("Fallback Label"),
        UiText::new("", 16.0),
        UiDirtyFlags::clean(),
    ));

    let mut dirty = UiDirtyTracker::new();
    let r1 = manager.apply_to_world(&mut world, &registry, Some(&mut dirty));
    assert_eq!(r1.entities_evaluated, 4);
    assert_eq!(r1.entities_updated, 4);

    assert_eq!(
        world
            .inspect::<UiText, _>(play_ent, |t| t.text.clone())
            .unwrap(),
        "Play Game"
    );
    assert_eq!(
        world
            .inspect::<UiText, _>(greet_ent, |t| t.text.clone())
            .unwrap(),
        "Hello Kaan, level 12!"
    );
    assert_eq!(
        world
            .inspect::<UiText, _>(credits_ent, |t| t.text.clone())
            .unwrap(),
        "Credits"
    );
    assert_eq!(
        world
            .inspect::<UiText, _>(missing_ent, |t| t.text.clone())
            .unwrap(),
        "Fallback Label"
    );
    dirty.clear_all(&mut world);

    // Hot-switch active locale to Turkish -> updates play & greeting in 1 frame, keeps fallback Credits!
    manager.set_active_locale("tr-TR").unwrap();
    let r2 = manager.apply_to_world(&mut world, &registry, Some(&mut dirty));
    assert_eq!(r2.entities_updated, 2);
    assert_eq!(
        world
            .inspect::<UiText, _>(play_ent, |t| t.text.clone())
            .unwrap(),
        "Oyna"
    );
    assert_eq!(
        world
            .inspect::<UiText, _>(greet_ent, |t| t.text.clone())
            .unwrap(),
        "Merhaba Kaan, seviye 12!"
    );
    assert_eq!(
        world
            .inspect::<UiText, _>(credits_ent, |t| t.text.clone())
            .unwrap(),
        "Credits"
    );
    assert_eq!(
        dirty.record_for(play_ent).map(|r| r.reasons.as_slice()),
        Some([DirtyReason::TextChanged].as_slice())
    );
    dirty.clear_all(&mut world);

    // Hot-reload tr-TR .aeuiloc file -> newly translated text updates in 1 frame!
    let mut tr_v2 = UiLocaleAsset::new("tr-TR").with_fallback_locale("en-US");
    tr_v2.revision = 2;
    tr_v2.insert("menu.play", "Başla!");
    tr_v2.insert("hud.greeting", "Merhaba {0}, seviye {1}!");
    manager.upsert_table(tr_v2).unwrap();
    let r3 = manager.apply_to_world(&mut world, &registry, Some(&mut dirty));
    assert_eq!(r3.entities_updated, 1);
    assert_eq!(
        world
            .inspect::<UiText, _>(play_ent, |t| t.text.clone())
            .unwrap(),
        "Başla!"
    );
}

#[test]
fn test_localization_formatting_and_negative_validation_safety() {
    assert_eq!(
        format_localized_template("HP: {{0}} = {0}/{5}", &["42".to_string()]),
        "HP: {0} = 42/{5}"
    );

    let mut bad_loc = UiLocaleAsset::new("   ");
    assert_eq!(bad_loc.validate(), Err(UiLocaleError::EmptyLocaleCode));

    bad_loc.locale = "en".to_string();
    bad_loc.header = UiAssetHeader::new(UiAssetKind::Theme);
    assert!(matches!(
        bad_loc.validate(),
        Err(UiLocaleError::InvalidHeader(_))
    ));
}

#[test]
fn test_localization_manager_icu_plural_currency_date_and_fallbacks() {
    use super::icu::{IcuArg, PluralCategory};
    use std::collections::BTreeMap;

    let mut manager = UiLocalizationManager::new("en-US");
    let mut en = UiLocaleAsset::new("en-US");
    en.insert("bag.items", "{count, plural, one {# item} other {# items}}");
    manager.upsert_table(en).unwrap();

    let mut args = BTreeMap::new();
    args.insert("count", IcuArg::Number(1.0));
    assert_eq!(manager.resolve_icu_text("bag.items", &args, ""), "1 item");
    args.insert("count", IcuArg::Number(4.0));
    assert_eq!(manager.resolve_icu_text("bag.items", &args, ""), "4 items");
    assert_eq!(manager.select_plural(1.0), PluralCategory::One);
    assert_eq!(manager.select_plural(3.0), PluralCategory::Other);
    assert_eq!(manager.format_currency(12.5, "USD"), "$12.50");
    assert_eq!(manager.format_date(2026, 12, 23, "short"), "12/23/2026");

    // Missing key falls back to fallback_text when provided, or key when empty.
    assert_eq!(
        manager.resolve_icu_text("missing.key", &BTreeMap::new(), "Fallback"),
        "Fallback"
    );
    assert_eq!(
        manager.resolve_icu_text("missing.key", &BTreeMap::new(), ""),
        "missing.key"
    );
    assert_eq!(manager.select_plural(f64::NAN), PluralCategory::Other);
}

#[test]
fn test_apply_to_world_evaluates_icu_plural_patterns() {
    let mut world = World::new();
    let registry = UiWidgetRegistry::new();
    let ent = world.spawn((
        UiText::new("", 16.0),
        UiLocalizedText::new("loot.count").with_args(vec!["1".to_string()]),
    ));
    let mut en = UiLocaleAsset::new("en-US");
    en.insert("loot.count", "{0, plural, one {# coin} other {# coins}}");

    let mut manager = UiLocalizationManager::new("en-US");
    manager.upsert_table(en).unwrap();
    let r1 = manager.apply_to_world(&mut world, &registry, None);
    assert_eq!(r1.entities_updated, 1);
    assert_eq!(
        world.inspect::<UiText, _>(ent, |t| t.text.clone()).unwrap(),
        "1 coin"
    );

    world
        .mutate::<UiLocalizedText, _>(ent, |l| l.args = vec!["5".to_string()])
        .unwrap();
    let r2 = manager.apply_to_world(&mut world, &registry, None);
    assert_eq!(r2.entities_updated, 1);
    assert_eq!(
        world.inspect::<UiText, _>(ent, |t| t.text.clone()).unwrap(),
        "5 coins"
    );

    // Named ICU arguments + ISO-8601 date parsing inside apply_to_world.
    let mut named = std::collections::BTreeMap::new();
    named.insert("count".to_string(), "3".to_string());
    named.insert("when".to_string(), "2026-12-23".to_string());
    let mut en_named = UiLocaleAsset::new("en-US");
    en_named.insert(
        "mail.summary",
        "{count,plural,one{# note}other{# notes}} on {when,date,short}",
    );
    manager.upsert_table(en_named).unwrap();
    let mail = world.spawn((
        UiText::new("", 16.0),
        UiLocalizedText::new("mail.summary").with_named_args(named),
    ));
    let _ = manager.apply_to_world(&mut world, &registry, None);
    assert_eq!(
        world
            .inspect::<UiText, _>(mail, |t| t.text.clone())
            .unwrap(),
        "3 notes on 12/23/2026"
    );
}
