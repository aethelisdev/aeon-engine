// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Localization interchange pipeline converting [`UiLocaleAsset`] (`.aeuiloc`) cleanly to and
//! from industry-standard **CSV** (RFC 4180), **PO** (Gettext), and **XLIFF 1.2** text formats.
//!
//! Zero external parser crates are required; all escaping/unescaping preserves arbitrary UTF-8
//! text (diacritics, CJK, RTL scripts, quotes, newlines).

use ae_ui_reactive::localization::UiLocaleAsset;

/// Supported external translation interchange formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocaleExchangeFormat {
    /// RFC 4180 comma-separated `key,value` table.
    Csv,
    /// Gettext portable object (`msgid` / `msgstr`).
    Po,
    /// XML Localization Interchange File Format (`XLIFF 1.2`).
    Xliff,
}

impl LocaleExchangeFormat {
    /// Canonical lowercase file extension without leading dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Po => "po",
            Self::Xliff => "xlf",
        }
    }
}

fn ensure_valid_locale(locale: &str) -> Result<String, String> {
    let trimmed = locale.trim();
    if trimmed.is_empty() {
        return Err("Locale code cannot be empty".to_string());
    }
    Ok(trimmed.to_string())
}

// ---------- CSV (RFC 4180) ----------

fn escape_csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        let mut out = String::with_capacity(value.len() + 2);
        out.push('"');
        for ch in value.chars() {
            if ch == '"' {
                out.push('"');
            }
            out.push(ch);
        }
        out.push('"');
        out
    } else {
        value.to_string()
    }
}

/// Exports `asset` entries as a deterministic RFC 4180 `key,value` CSV table.
#[must_use]
pub fn export_locale_csv(asset: &UiLocaleAsset) -> String {
    let mut out = String::from("key,value\n");
    for (key, value) in &asset.entries {
        out.push_str(&escape_csv_field(key));
        out.push(',');
        out.push_str(&escape_csv_field(value));
        out.push('\n');
    }
    out
}

/// Imports an RFC 4180 `key,value` CSV table into a validated [`UiLocaleAsset`].
///
/// Supports quoted multiline fields, escaped `""`, CRLF/LF endings, and optional header row.
pub fn import_locale_csv(locale: &str, csv: &str) -> Result<UiLocaleAsset, String> {
    let loc = ensure_valid_locale(locale)?;
    let rows = parse_csv_rows(csv)?;
    let mut asset = UiLocaleAsset::new(loc);
    for (idx, row) in rows.into_iter().enumerate() {
        if row.is_empty() || (row.len() == 1 && row[0].trim().is_empty()) {
            continue;
        }
        if idx == 0
            && row.len() >= 2
            && row[0].trim().eq_ignore_ascii_case("key")
            && row[1].trim().eq_ignore_ascii_case("value")
        {
            continue;
        }
        if row.len() < 2 {
            return Err(format!("CSV row {} is missing value column", idx + 1));
        }
        if row[0].trim().is_empty() {
            return Err(format!("CSV row {} has an empty key", idx + 1));
        }
        asset.insert(row[0].clone(), row[1].clone());
    }
    Ok(asset)
}

fn parse_csv_rows(csv: &str) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = csv.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => in_quotes = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            other => field.push(other),
        }
    }
    if in_quotes {
        return Err("Unterminated quoted field in CSV".to_string());
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

// ---------- PO (Gettext) ----------

fn escape_po_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_po_str(input: &str) -> Result<String, String> {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let esc = chars
            .next()
            .ok_or_else(|| "Trailing backslash in PO string".to_string())?;
        match esc {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            other => return Err(format!("Unsupported PO escape sequence '\\{other}'")),
        }
    }
    Ok(out)
}

/// Exports `asset` entries in deterministic Gettext PO format (`msgid` / `msgstr`).
#[must_use]
pub fn export_locale_po(asset: &UiLocaleAsset) -> String {
    let mut out = format!(
        "msgid \"\"\nmsgstr \"\"\n\"Language: {}\\n\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\n",
        escape_po_str(&asset.locale)
    );
    for (key, value) in &asset.entries {
        out.push_str(&format!(
            "msgid \"{}\"\nmsgstr \"{}\"\n\n",
            escape_po_str(key),
            escape_po_str(value)
        ));
    }
    out
}

/// Imports a Gettext PO document into a validated [`UiLocaleAsset`].
///
/// Ignores comments (`#`), the empty metadata header (`msgid ""`), and blank lines while
/// concatenating continuation string lines cleanly.
pub fn import_locale_po(locale: &str, po: &str) -> Result<UiLocaleAsset, String> {
    let loc = ensure_valid_locale(locale)?;
    let mut asset = UiLocaleAsset::new(loc);
    let mut cur_id: Option<String> = None;
    let mut cur_str: Option<String> = None;
    let mut reading_str = false;

    let flush = |asset: &mut UiLocaleAsset, id: &mut Option<String>, val: &mut Option<String>| {
        if let (Some(k), Some(v)) = (id.take(), val.take())
            && !k.is_empty()
        {
            asset.insert(k, v);
        }
    };

    for raw_line in po.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            flush(&mut asset, &mut cur_id, &mut cur_str);
            reading_str = false;
            continue;
        }
        if let Some(rest) = line.strip_prefix("msgid ") {
            flush(&mut asset, &mut cur_id, &mut cur_str);
            cur_id = Some(parse_po_quoted(rest)?);
            reading_str = false;
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            cur_str = Some(parse_po_quoted(rest)?);
            reading_str = true;
        } else if line.starts_with('"') {
            let chunk = parse_po_quoted(line)?;
            if reading_str {
                if let Some(buf) = cur_str.as_mut() {
                    buf.push_str(&chunk);
                }
            } else if let Some(buf) = cur_id.as_mut() {
                buf.push_str(&chunk);
            }
        } else {
            return Err(format!("Unexpected PO line: '{line}'"));
        }
    }
    flush(&mut asset, &mut cur_id, &mut cur_str);
    Ok(asset)
}

fn parse_po_quoted(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or_else(|| format!("Expected quoted PO literal, got '{trimmed}'"))?;
    unescape_po_str(inner)
}

// ---------- XLIFF 1.2 ----------

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_xml(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Exports `target` entries as deterministic **XLIFF 1.2** XML (`<trans-unit id="...">`).
///
/// Uses `source` patterns inside `<source>` when provided, otherwise copies the target text.
#[must_use]
pub fn export_locale_xliff(target: &UiLocaleAsset, source: Option<&UiLocaleAsset>) -> String {
    let src_lang = source.map_or("en-US", |s| s.locale.as_str());
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xliff version=\"1.2\">\n  <file source-language=\"{}\" target-language=\"{}\" datatype=\"plaintext\">\n    <body>\n",
        escape_xml(src_lang),
        escape_xml(&target.locale)
    );
    for (key, value) in &target.entries {
        let src_text = source.and_then(|s| s.get(key)).unwrap_or(value.as_str());
        out.push_str(&format!(
            "      <trans-unit id=\"{}\">\n        <source>{}</source>\n        <target>{}</target>\n      </trans-unit>\n",
            escape_xml(key),
            escape_xml(src_text),
            escape_xml(value)
        ));
    }
    out.push_str("    </body>\n  </file>\n</xliff>\n");
    out
}

/// Imports an **XLIFF 1.2** XML document into a validated [`UiLocaleAsset`].
///
/// Reads `<trans-unit id="...">` entries preferring `<target>` over `<source>` when present.
pub fn import_locale_xliff(locale: &str, xliff: &str) -> Result<UiLocaleAsset, String> {
    let loc = ensure_valid_locale(locale)?;
    if !xliff.contains("<xliff") {
        return Err("Missing <xliff> root element".to_string());
    }
    let mut asset = UiLocaleAsset::new(loc);
    let mut rest = xliff;
    while let Some(unit_start) = rest.find("<trans-unit") {
        let after_start = &rest[unit_start..];
        let Some(tag_end) = after_start.find('>') else {
            return Err("Unterminated <trans-unit> open tag".to_string());
        };
        let open_tag = &after_start[..tag_end];
        let id = extract_xml_attr(open_tag, "id")
            .ok_or_else(|| "Missing id attribute on <trans-unit>".to_string())?;
        let body_start = &after_start[tag_end + 1..];
        let Some(unit_end) = body_start.find("</trans-unit>") else {
            return Err("Unterminated <trans-unit> element".to_string());
        };
        let unit_body = &body_start[..unit_end];
        let value = extract_xml_elem_text(unit_body, "target")
            .or_else(|| extract_xml_elem_text(unit_body, "source"))
            .unwrap_or_default();
        asset.insert(unescape_xml(id), unescape_xml(&value));
        rest = &body_start[unit_end + "</trans-unit>".len()..];
    }
    Ok(asset)
}

fn extract_xml_attr<'a>(open_tag: &'a str, name: &str) -> Option<&'a str> {
    let pattern = format!("{name}=\"");
    let mut search_from = 0;
    while let Some(rel) = open_tag[search_from..].find(&pattern) {
        let abs = search_from + rel;
        let preceded_by_ws = open_tag[..abs]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        if preceded_by_ws {
            let rest = &open_tag[abs + pattern.len()..];
            let end = rest.find('"')?;
            return Some(&rest[..end]);
        }
        search_from = abs + pattern.len();
    }
    None
}

fn extract_xml_elem_text(body: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body.find(&open)? + open.len();
    let rest = &body[start..];
    let end = rest.find(&close)?;
    Some(rest[..end].to_string())
}
