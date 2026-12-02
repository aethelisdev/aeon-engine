// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Structured compiler diagnostic parsers extracting `(file, line, column, message)` tuples
//! from Cargo JSON output (`--message-format=json`), `clang`/`clang++`, and `zig`.

use crate::toolchain::CompiledScriptLanguage;
use serde_json::Value;

/// Diagnostic severity level emitted by guest script compilers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompileDiagnosticSeverity {
    /// Fatal error preventing WebAssembly artifact emission.
    Error,
    /// Non-fatal compiler warning.
    Warning,
    /// Informational compiler note / hint.
    Note,
}

/// Clickable source diagnostic returned by a script compilation pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCompileDiagnostic {
    /// Compiler that reported the diagnostic.
    pub language: CompiledScriptLanguage,
    /// Error, warning, or note severity.
    pub severity: CompileDiagnosticSeverity,
    /// Source file path (`""` for workspace-level diagnostics without a source span).
    pub file: String,
    /// 1-based line number (`0` when unlocated).
    pub line: u32,
    /// 1-based column number (`0` when unlocated).
    pub column: u32,
    /// Concise human-readable diagnostic summary.
    pub message: String,
}

/// Parses structured Cargo `--message-format=json` lines along with any raw `stderr` manifest errors.
///
/// Extracts exact `(file, line, column)` from primary spans while avoiding duplicate fallback messages.
#[must_use]
pub fn parse_cargo_json_diagnostics(stdout: &str, stderr: &str) -> Vec<ScriptCompileDiagnostic> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if val.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(msg_obj) = val.get("message") else {
            continue;
        };
        let level_str = msg_obj
            .get("level")
            .and_then(Value::as_str)
            .unwrap_or("error");
        let severity = match level_str {
            "warning" => CompileDiagnosticSeverity::Warning,
            "note" | "help" => CompileDiagnosticSeverity::Note,
            "error" | "failure-note" | "error: internal compiler error" => {
                CompileDiagnosticSeverity::Error
            }
            _ => continue,
        };
        if level_str.starts_with("error: internal") || level_str == "failure-note" {
            continue;
        }

        let text = msg_obj
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if text.is_empty() || text.starts_with("aborting due to") {
            continue;
        }

        let (file, line_no, col_no) = extract_primary_span(msg_obj);
        out.push(ScriptCompileDiagnostic {
            language: CompiledScriptLanguage::Rust,
            severity,
            file,
            line: line_no,
            column: col_no,
            message: text.to_owned(),
        });
    }

    if out.is_empty() {
        parse_cargo_stderr_fallback(stderr, &mut out);
    }
    out
}

/// Parses standard Clang (`clang` / `clang++`) and Zig (`zig build-lib`) error streams structured
/// as `<file>:<line>:<column>: <severity>: <message>` (safe on Windows `C:\...` drive prefixes).
#[must_use]
pub fn parse_clang_or_zig_diagnostics(
    stderr: &str,
    language: CompiledScriptLanguage,
) -> Vec<ScriptCompileDiagnostic> {
    let mut out = Vec::new();
    for raw_line in stderr.lines() {
        let trimmed = raw_line.trim();
        if let Some(diag) = parse_colon_triple_diagnostic(trimmed, language) {
            out.push(diag);
        }
    }
    out
}

fn extract_primary_span(msg_obj: &Value) -> (String, u32, u32) {
    let Some(spans) = msg_obj.get("spans").and_then(Value::as_array) else {
        return (String::new(), 0, 0);
    };
    let chosen = spans
        .iter()
        .find(|s| s.get("is_primary").and_then(Value::as_bool) == Some(true))
        .or_else(|| spans.first());
    let Some(span) = chosen else {
        return (String::new(), 0, 0);
    };
    let file = span
        .get("file_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let line = span
        .get("line_start")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    let col = span
        .get("column_start")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    (file, line, col)
}

fn parse_cargo_stderr_fallback(stderr: &str, out: &mut Vec<ScriptCompileDiagnostic>) {
    for raw_line in stderr.lines() {
        let trimmed = raw_line.trim();
        if let Some(diag) = parse_colon_triple_diagnostic(trimmed, CompiledScriptLanguage::Rust) {
            out.push(diag);
            continue;
        }
        if let Some(msg) = trimmed.strip_prefix("error:") {
            out.push(ScriptCompileDiagnostic {
                language: CompiledScriptLanguage::Rust,
                severity: CompileDiagnosticSeverity::Error,
                file: String::new(),
                line: 0,
                column: 0,
                message: msg.trim().to_owned(),
            });
        }
    }
}

fn parse_colon_triple_diagnostic(
    line: &str,
    language: CompiledScriptLanguage,
) -> Option<ScriptCompileDiagnostic> {
    let (severity, rest_msg, prefix) = split_severity_tag(line)?;
    let (file, line_no, col_no) = parse_file_line_col(prefix)?;
    Some(ScriptCompileDiagnostic {
        language,
        severity,
        file: file.to_owned(),
        line: line_no,
        column: col_no,
        message: rest_msg.to_owned(),
    })
}

fn split_severity_tag(line: &str) -> Option<(CompileDiagnosticSeverity, &str, &str)> {
    for (needle, sev) in [
        (": fatal error:", CompileDiagnosticSeverity::Error),
        (": error:", CompileDiagnosticSeverity::Error),
        (": warning:", CompileDiagnosticSeverity::Warning),
        (": note:", CompileDiagnosticSeverity::Note),
    ] {
        if let Some(idx) = line.find(needle) {
            let prefix = line[..idx].trim();
            let msg = line[idx + needle.len()..].trim();
            return Some((sev, msg, prefix));
        }
    }
    None
}

fn parse_file_line_col(prefix: &str) -> Option<(&str, u32, u32)> {
    let col_sep = prefix.rfind(':')?;
    let col_str = &prefix[col_sep + 1..];
    let col: u32 = col_str.parse().ok()?;
    let before_col = &prefix[..col_sep];

    let line_sep = before_col.rfind(':')?;
    let line_str = &before_col[line_sep + 1..];
    let line: u32 = line_str.parse().ok()?;
    let file = before_col[..line_sep].trim();
    if file.is_empty() {
        return None;
    }
    Some((file, line, col))
}