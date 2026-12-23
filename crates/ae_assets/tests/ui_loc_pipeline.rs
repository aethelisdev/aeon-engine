// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Round-trip and boundary verification for the CSV, PO, and XLIFF 1.2 localization interchange
//! pipeline and the BCP-47 [`LocaleAssetOverrideTable`] fallback resolver.

use ae_assets::{
    LocaleAssetOverrideTable, LocaleExchangeFormat, export_locale_csv, export_locale_po,
    export_locale_xliff, import_locale_csv, import_locale_po, import_locale_xliff,
};
use ae_plugin_api::AssetGuid;
use ae_ui_reactive::localization::UiLocaleAsset;

fn sample_source_locale() -> UiLocaleAsset {
    let mut table = UiLocaleAsset::new("en-US");
    table.insert("menu.play", "Play Game");
    table.insert("dialog.quote", "Say \"Hello\", friend!\nLine 2");
    table.insert("xml.expr", "HP < 10 & MP > 0 'crit'");
    table
}

fn sample_edited_locale() -> UiLocaleAsset {
    let mut table = UiLocaleAsset::new("tr-TR");
    table.insert("menu.play", "Oyunu Başlat (ğüşıöçİ)");
    table.insert("dialog.quote", "Merhaba \"Dostum\", nasılsın?\nSatır 2");
    table.insert("xml.expr", "Can < 10 & Büyü > 0 'kritik' — 漢字");
    table
}

#[test]
fn locale_exchange_format_extensions_match_canonical_names() {
    assert_eq!(LocaleExchangeFormat::Csv.extension(), "csv");
    assert_eq!(LocaleExchangeFormat::Po.extension(), "po");
    assert_eq!(LocaleExchangeFormat::Xliff.extension(), "xlf");
}

#[test]
fn csv_export_edit_reimport_round_trip_preserves_quotes_newlines_and_utf8() {
    let base = sample_source_locale();
    let exported = export_locale_csv(&base);
    assert!(exported.starts_with("key,value\n"));

    let edited_csv = exported
        .replace('\n', "\r\n")
        .replace("Play Game", "Oyunu Başlat (ğüşıöçİ)")
        .replace(
            "Say \"\"Hello\"\", friend!\r\nLine 2",
            "Merhaba \"\"Dostum\"\", nasılsın?\nSatır 2",
        )
        .replace(
            "HP < 10 & MP > 0 'crit'",
            "Can < 10 & Büyü > 0 'kritik' — 漢字",
        );

    let imported = import_locale_csv("tr-TR", &edited_csv).expect("valid edited CSV");
    let expected = sample_edited_locale();
    assert_eq!(imported.locale, "tr-TR");
    assert_eq!(imported.entries, expected.entries);

    // Literal CRLF inside a quoted CSV field is preserved per RFC 4180.
    let quoted_crlf = "key,value\r\nmsg,\"a\r\nb\"\r\n";
    let crlf_asset = import_locale_csv("en", quoted_crlf).expect("CRLF inside quotes");
    assert_eq!(crlf_asset.get("msg"), Some("a\r\nb"));
}

#[test]
fn csv_import_accepts_headerless_table_and_rejects_malformed_rows() {
    let headerless = "btn.ok,Tamam\n\nbtn.cancel,\"İptal, çık\"\n";
    let imported = import_locale_csv("tr", headerless).expect("headerless CSV");
    assert_eq!(imported.get("btn.ok"), Some("Tamam"));
    assert_eq!(imported.get("btn.cancel"), Some("İptal, çık"));

    assert!(import_locale_csv("  ", headerless).is_err());
    assert!(import_locale_csv("tr", "key,value\nbroken_row\n").is_err());
    assert!(import_locale_csv("tr", "key,value\n,NoKey\n").is_err());
    assert!(import_locale_csv("tr", "key,value\na,\"unterminated").is_err());
}

#[test]
fn po_export_edit_reimport_round_trip_supports_escapes_comments_and_continuations() {
    let base = sample_source_locale();
    let exported = export_locale_po(&base);
    assert!(exported.contains("Content-Type: text/plain; charset=UTF-8"));

    let edited_po = exported
        .replace(
            "msgid \"menu.play\"\nmsgstr \"Play Game\"",
            "# Translator note\nmsgid \"menu.play\"\nmsgstr \"Oyunu \"\n\"Başlat (ğüşıöçİ)\"",
        )
        .replace(
            "msgstr \"Say \\\"Hello\\\", friend!\\nLine 2\"",
            "msgstr \"Merhaba \\\"Dostum\\\", nasılsın?\\nSatır 2\"",
        )
        .replace(
            "msgstr \"HP < 10 & MP > 0 'crit'\"",
            "msgstr \"Can < 10 & Büyü > 0 'kritik' — 漢字\"",
        )
        + "\nmsgid \"todo.empty\"\nmsgstr \"\"\n";

    let imported = import_locale_po("tr-TR", &edited_po).expect("valid edited PO");
    let expected = sample_edited_locale();
    assert_eq!(imported.get("menu.play"), expected.get("menu.play"));
    assert_eq!(imported.get("dialog.quote"), expected.get("dialog.quote"));
    assert_eq!(imported.get("xml.expr"), expected.get("xml.expr"));
    assert_eq!(imported.get("todo.empty"), Some(""));
    assert_eq!(imported.get(""), None);
}

#[test]
fn po_import_rejects_invalid_syntax_and_escape_sequences() {
    assert!(import_locale_po("", "msgid \"a\"\nmsgstr \"b\"\n").is_err());
    assert!(import_locale_po("tr", "msgid unquoted\nmsgstr \"b\"\n").is_err());
    assert!(import_locale_po("tr", "msgid \"a\"\nmsgstr \"bad\\q\"\n").is_err());
    assert!(import_locale_po("tr", "msgid \"a\"\nmsgstr \"trailing\\\"\n").is_err());
    assert!(import_locale_po("tr", "unexpected garbage line\n").is_err());
}

#[test]
fn xliff_export_edit_reimport_round_trip_escapes_xml_and_falls_back_to_source() {
    let source = sample_source_locale();
    let exported = export_locale_xliff(&source, Some(&source));
    assert!(exported.contains("<xliff version=\"1.2\">"));
    assert!(exported.contains("HP &lt; 10 &amp; MP &gt; 0 &apos;crit&apos;"));

    let edited = exported
        .replace(
            "<target>Play Game</target>",
            "<target>Oyunu Başlat (ğüşıöçİ)</target>",
        )
        .replace(
            "<target>Say &quot;Hello&quot;, friend!\nLine 2</target>",
            "<target>Merhaba &quot;Dostum&quot;, nasılsın?\nSatır 2</target>",
        )
        .replace(
            "<target>HP &lt; 10 &amp; MP &gt; 0 &apos;crit&apos;</target>",
            "<target>Can &lt; 10 &amp; Büyü &gt; 0 &apos;kritik&apos; — 漢字</target>",
        );

    let imported = import_locale_xliff("tr-TR", &edited).expect("valid edited XLIFF");
    let expected = sample_edited_locale();
    assert_eq!(imported.entries, expected.entries);

    let source_only = r#"<?xml version="1.0" encoding="UTF-8"?>
<xliff version="1.2">
  <file source-language="en-US" target-language="fr-FR" datatype="plaintext">
    <body>
      <trans-unit data-id="wrong" id="menu.ok">
        <source>Fallback &amp; OK</source>
      </trans-unit>
    </body>
  </file>
</xliff>"#;
    let fallback = import_locale_xliff("fr-FR", source_only).expect("source fallback");
    assert_eq!(fallback.get("menu.ok"), Some("Fallback & OK"));
}

#[test]
fn xliff_import_rejects_missing_root_and_unterminated_units() {
    assert!(import_locale_xliff("", "<xliff></xliff>").is_err());
    assert!(import_locale_xliff("tr", "<root/>").is_err());
    assert!(import_locale_xliff("tr", "<xliff><trans-unit id=\"a\"></xliff>").is_err());
    assert!(
        import_locale_xliff(
            "tr",
            "<xliff><trans-unit><source>x</source></trans-unit></xliff>"
        )
        .is_err()
    );
    assert!(
        import_locale_xliff(
            "tr",
            "<xliff><trans-unit data-id=\"a\"></trans-unit></xliff>"
        )
        .is_err()
    );
}

#[test]
fn locale_asset_override_resolves_exact_prefix_and_base_fallback_with_json_round_trip() {
    let base_banner = AssetGuid(10);
    let tr_banner = AssetGuid(20);
    let tr_tr_banner = AssetGuid(30);
    let unrelated = AssetGuid(99);

    let mut table = LocaleAssetOverrideTable::new();
    assert!(!table.insert(base_banner, "   ", tr_banner));
    assert!(table.insert(base_banner, "tr", tr_banner));
    assert!(table.insert(base_banner, "TR_tr", tr_tr_banner));
    assert_eq!(table.overrides.len(), 2);

    // Overwriting an existing normalized key updates in place without duplicating entries.
    let updated_tr_tr = AssetGuid(31);
    assert!(table.insert(base_banner, "tr-TR", updated_tr_tr));
    assert_eq!(table.overrides.len(), 2);

    assert_eq!(table.resolve(base_banner, "tr-TR"), updated_tr_tr);
    assert_eq!(table.resolve(base_banner, "TR_tr"), updated_tr_tr);
    assert_eq!(table.resolve(base_banner, "tr-CY"), tr_banner);
    assert_eq!(table.resolve(base_banner, "de-DE"), base_banner);
    assert_eq!(table.resolve(base_banner, ""), base_banner);
    assert_eq!(table.resolve(unrelated, "tr-TR"), unrelated);

    let json = table.to_pretty_json().expect("serialize override table");
    let reloaded = LocaleAssetOverrideTable::from_json_str(&json).expect("reload override table");
    assert_eq!(reloaded, table);
    assert_eq!(reloaded.resolve(base_banner, "tr-TR"), updated_tr_tr);
    assert!(LocaleAssetOverrideTable::from_json_str("{bad json").is_err());
}
