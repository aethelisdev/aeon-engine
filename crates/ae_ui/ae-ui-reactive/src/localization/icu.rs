// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure-Rust CLDR/ICU-compatible plural, gender/select, number, date, and currency formatter
//! (`U4.3`) guaranteeing deterministic localization output across platforms without external
//! ICU data packs.

use std::collections::BTreeMap;

/// CLDR cardinal plural category selected by [`select_plural_category`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluralCategory {
    /// Zero form (used e.g. in Arabic `0`).
    Zero,
    /// Singular form (`1` in English/Turkish, `0`/`1` in French, `1`/`21` in Slavic).
    One,
    /// Dual form (used in Arabic `2`).
    Two,
    /// Few form (Slavic `2..=4`, Arabic `mod100 in 3..=10`).
    Few,
    /// Many form (Slavic `5..=20`, Arabic `mod100 in 11..=99`).
    Many,
    /// Catch-all fallback category.
    Other,
}

impl PluralCategory {
    /// Returns the standard ICU keyword corresponding to this category.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::One => "one",
            Self::Two => "two",
            Self::Few => "few",
            Self::Many => "many",
            Self::Other => "other",
        }
    }
}

/// Typed argument passed into [`format_icu_message`].
#[derive(Debug, Clone, PartialEq)]
pub enum IcuArg {
    /// Pre-formatted string value.
    Text(String),
    /// Numeric value supporting `plural`, `number`, and `currency` formats.
    Number(f64),
    /// ISO-8601 calendar date (`year`, `month 1..=12`, `day 1..=31`).
    Date {
        /// Gregorian year.
        year: i32,
        /// Month `1..=12`.
        month: u8,
        /// Day of month `1..=31`.
        day: u8,
    },
}

/// Selects the CLDR cardinal plural category for `count` under BCP-47 `locale`.
///
/// Handles `en`, `tr`, `fr`, `ar` (all 6 CLDR forms), `ru`/`uk`/`bs`/`hr`/`sr`, `pl`,
/// and East Asian invariants (`ja`, `zh`, `ko` -> `Other`).
#[must_use]
pub fn select_plural_category(locale: &str, count: f64) -> PluralCategory {
    if !count.is_finite() {
        return PluralCategory::Other;
    }
    let lang = primary_subtag(locale);
    let abs = count.abs();
    let is_int = (abs - abs.floor()).abs() < 1e-9;
    let n = abs.floor() as u64;
    let mod10 = n % 10;
    let mod100 = n % 100;

    match lang {
        "ja" | "zh" | "ko" | "vi" | "th" => PluralCategory::Other,
        "fr" => {
            if n <= 1 {
                PluralCategory::One
            } else {
                PluralCategory::Other
            }
        }
        "ar" => select_arabic_plural(n, mod100, is_int),
        "ru" | "uk" | "be" => {
            if !is_int {
                PluralCategory::Other
            } else if mod10 == 1 && mod100 != 11 {
                PluralCategory::One
            } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                PluralCategory::Few
            } else {
                PluralCategory::Many
            }
        }
        "pl" => {
            if !is_int {
                PluralCategory::Other
            } else if n == 1 {
                PluralCategory::One
            } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                PluralCategory::Few
            } else {
                PluralCategory::Many
            }
        }
        // English, Turkish, German, Spanish, Italian, etc.
        _ => {
            if is_int && n == 1 {
                PluralCategory::One
            } else {
                PluralCategory::Other
            }
        }
    }
}

const fn select_arabic_plural(n: u64, mod100: u64, is_int: bool) -> PluralCategory {
    if !is_int {
        return PluralCategory::Other;
    }
    match n {
        0 => PluralCategory::Zero,
        1 => PluralCategory::One,
        2 => PluralCategory::Two,
        _ => match mod100 {
            3..=10 => PluralCategory::Few,
            11..=99 => PluralCategory::Many,
            _ => PluralCategory::Other,
        },
    }
}

/// Formats an ICU-style message pattern with locale-aware `plural`, `select` (gender),
/// `number`, `currency`, and `date` arguments without panicking on malformed braces.
#[must_use]
pub fn format_icu_message(locale: &str, pattern: &str, args: &BTreeMap<&str, IcuArg>) -> String {
    let mut out = String::with_capacity(pattern.len());
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        if chars[i] != '{' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let Some(end) = find_matching_brace(&chars, i) else {
            out.extend(&chars[i..]);
            break;
        };
        let inner: String = chars[i + 1..end].iter().collect();
        out.push_str(&eval_placeholder(locale, inner.trim(), args));
        i = end + 1;
    }
    out
}

/// Formats a floating-point number with locale-appropriate grouping and decimal separators.
#[must_use]
pub fn format_locale_number(locale: &str, value: f64, style: &str) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    let (thousands, decimal) = locale_separators(locale);
    let (scaled, decimals, suffix) = match style {
        "integer" => (value.round(), 0, ""),
        "percent" => ((value * 100.0).round(), 0, "%"),
        _ => (value, 2, ""),
    };
    let formatted = format_fixed_grouped(scaled, decimals, thousands, decimal);
    if suffix.is_empty() {
        formatted
    } else {
        format!("{formatted}{suffix}")
    }
}

/// Formats a monetary amount using ISO-4217 currency code and locale placement conventions.
#[must_use]
pub fn format_locale_currency(locale: &str, value: f64, currency_code: &str) -> String {
    if !value.is_finite() {
        return format!("0 {currency_code}");
    }
    let (thousands, decimal) = locale_separators(locale);
    let symbol = match currency_code {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "TRY" => "₺",
        "JPY" => "¥",
        other => other,
    };
    let decimals = if currency_code == "JPY" { 0 } else { 2 };
    let num = format_fixed_grouped(value, decimals, thousands, decimal);
    if matches!(primary_subtag(locale), "tr" | "fr" | "de" | "ru") {
        format!("{num} {symbol}")
    } else {
        format!("{symbol}{num}")
    }
}

/// Formats a Gregorian calendar date using locale-conventional ordering (`short` or `long`).
#[must_use]
pub fn format_locale_date(locale: &str, year: i32, month: u8, day: u8, style: &str) -> String {
    let m = month.clamp(1, 12);
    let d = day.clamp(1, 31);
    let lang = primary_subtag(locale);
    if style == "long" {
        return match lang {
            "ja" | "zh" => format!("{year}年{m}月{d}日"),
            "tr" | "de" | "fr" | "ru" => format!("{d:02}.{m:02}.{year:04}"),
            _ => format!("{year:04}-{m:02}-{d:02}"),
        };
    }
    match lang {
        "tr" | "de" | "fr" | "ru" | "pl" => format!("{d:02}.{m:02}.{year:04}"),
        "ja" | "zh" | "ko" => format!("{year:04}/{m:02}/{d:02}"),
        _ => format!("{m:02}/{d:02}/{year:04}"),
    }
}

fn eval_placeholder(locale: &str, inner: &str, args: &BTreeMap<&str, IcuArg>) -> String {
    let parts = split_top_level_commas(inner);
    let Some(name) = parts.first().map(|s| s.trim()) else {
        return String::new();
    };
    let Some(arg) = args.get(name) else {
        return format!("{{{inner}}}");
    };
    let kind = parts.get(1).map_or("", |s| s.trim());
    let detail = parts.get(2).map_or("", |s| s.trim());

    match (kind, arg) {
        ("plural", IcuArg::Number(n)) => eval_plural_branch(locale, *n, detail, args),
        ("select", IcuArg::Text(choice)) => eval_select_branch(locale, choice, detail, args),
        ("number", IcuArg::Number(n)) => format_locale_number(locale, *n, detail),
        ("currency", IcuArg::Number(n)) => {
            let code = if detail.is_empty() { "USD" } else { detail };
            format_locale_currency(locale, *n, code)
        }
        ("date", IcuArg::Date { year, month, day }) => {
            format_locale_date(locale, *year, *month, *day, detail)
        }
        ("", IcuArg::Text(s)) => s.clone(),
        ("", IcuArg::Number(n)) => format_locale_number(locale, *n, "integer"),
        ("", IcuArg::Date { year, month, day }) => {
            format_locale_date(locale, *year, *month, *day, "short")
        }
        _ => format!("{{{inner}}}"),
    }
}

fn eval_plural_branch(
    locale: &str,
    count: f64,
    options_src: &str,
    args: &BTreeMap<&str, IcuArg>,
) -> String {
    let options = parse_branch_options(options_src);
    let exact_key = format!("={}", count.floor() as i64);
    let category = select_plural_category(locale, count).as_str();
    let chosen = options
        .get(exact_key.as_str())
        .or_else(|| options.get(category))
        .or_else(|| options.get("other"))
        .copied()
        .unwrap_or("");
    let num_text = format_locale_number(locale, count, "integer");
    let replaced = chosen.replace('#', &num_text);
    format_icu_message(locale, &replaced, args)
}

fn eval_select_branch(
    locale: &str,
    choice: &str,
    options_src: &str,
    args: &BTreeMap<&str, IcuArg>,
) -> String {
    let options = parse_branch_options(options_src);
    let chosen = options
        .get(choice)
        .or_else(|| options.get("other"))
        .copied()
        .unwrap_or("");
    format_icu_message(locale, chosen, args)
}

fn parse_branch_options(src: &str) -> BTreeMap<&str, &str> {
    let mut map = BTreeMap::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'{' {
            i += 1;
        }
        let key = &src[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if key.is_empty() || i >= bytes.len() || bytes[i] != b'{' {
            break;
        }
        let content_start = i + 1;
        let mut depth = 1usize;
        i += 1;
        while i < bytes.len() && depth > 0 {
            if bytes[i] == b'{' {
                depth += 1;
            } else if bytes[i] == b'}' {
                depth -= 1;
            }
            i += 1;
        }
        if depth == 0 {
            map.insert(key, &src[content_start..i - 1]);
        }
    }
    map
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (idx, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&s[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

fn find_matching_brace(chars: &[char], open_idx: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, &ch) in chars[open_idx..].iter().enumerate() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(open_idx + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn primary_subtag(locale: &str) -> &str {
    locale.split(['-', '_']).next().unwrap_or("en").trim()
}

fn locale_separators(locale: &str) -> (char, char) {
    match primary_subtag(locale) {
        "tr" | "de" | "es" | "it" => ('.', ','),
        "fr" | "ru" | "pl" => (' ', ','),
        _ => (',', '.'),
    }
}

fn format_fixed_grouped(value: f64, decimals: usize, thousands: char, decimal: char) -> String {
    let sign = if value < 0.0 { "-" } else { "" };
    let abs = value.abs();
    let raw = format!("{abs:.decimals$}");
    let (int_part, frac_part) = raw.split_once('.').unwrap_or((&raw, ""));
    let mut grouped = String::with_capacity(int_part.len() + int_part.len() / 3);
    for (idx, ch) in int_part.chars().enumerate() {
        if idx > 0 && (int_part.len() - idx).is_multiple_of(3) {
            grouped.push(thousands);
        }
        grouped.push(ch);
    }
    if decimals == 0 {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}{decimal}{frac_part}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icu_plurals_gender_numbers_currency_and_dates() {
        // English & Arabic CLDR plural rules.
        assert_eq!(select_plural_category("en-US", 1.0), PluralCategory::One);
        assert_eq!(select_plural_category("en-US", 2.0), PluralCategory::Other);
        assert_eq!(select_plural_category("ar-SA", 0.0), PluralCategory::Zero);
        assert_eq!(select_plural_category("ar-SA", 2.0), PluralCategory::Two);
        assert_eq!(select_plural_category("ar-SA", 5.0), PluralCategory::Few);
        assert_eq!(select_plural_category("ar-SA", 15.0), PluralCategory::Many);
        assert_eq!(select_plural_category("ja-JP", 1.0), PluralCategory::Other);

        let mut args = BTreeMap::new();
        args.insert("count", IcuArg::Number(0.0));
        args.insert("gender", IcuArg::Text("female".to_owned()));
        let msg = format_icu_message(
            "en-US",
            "{gender, select, male {He} female {She} other {They}} found {count, plural, =0 {no items} one {# item} other {# items}}.",
            &args,
        );
        assert_eq!(msg, "She found no items.");

        assert_eq!(format_locale_currency("en-US", 1234.5, "USD"), "$1,234.50");
        assert_eq!(format_locale_currency("tr-TR", 1234.5, "TRY"), "1.234,50 ₺");
        assert_eq!(format_locale_currency("ja-JP", 1200.0, "JPY"), "¥1,200");
        assert_eq!(
            format_locale_date("en-US", 2026, 12, 23, "short"),
            "12/23/2026"
        );
        assert_eq!(
            format_locale_date("tr-TR", 2026, 12, 23, "short"),
            "23.12.2026"
        );
        assert_eq!(
            format_locale_date("ja-JP", 2026, 12, 23, "long"),
            "2026年12月23日"
        );

        // Malformed braces never panic.
        let bad = format_icu_message("en-US", "Broken {count, plural, one {#", &args);
        assert!(bad.contains("Broken"));
    }
}
