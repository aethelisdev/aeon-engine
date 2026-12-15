// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Procedural macros for `aeon_wasm_sdk` providing [`aeon_sequence`] multi-stage timer
//! coroutines without external proc-macro dependencies (`syn`/`quote`-free, zero `unsafe`).

extern crate proc_macro;

use proc_macro::{Delimiter, TokenStream, TokenTree};

/// Transforms a sequential script function containing top-level `wait(<seconds>);` statements into
/// a zero-allocation timer state machine backed by `aeon_wasm_sdk::timer::SequenceState`.
///
/// Generates `<fn_name>(<entity>: <EntityTy>, seq: &mut SequenceState)` to start at step `0` and
/// `<fn_name>_tick(<entity>: <EntityTy>, timer_sym: u32, seq: &mut SequenceState) -> bool` to
/// advance cleanly from `ae_on_timer`.
#[proc_macro_attribute]
pub fn aeon_sequence(_attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_aeon_sequence(item)
}

fn compile_err(msg: &str) -> TokenStream {
    let escaped = msg.replace('\\', "\\\\").replace('"', "\\\"");
    format!("::core::compile_error!(\"{escaped}\");")
        .parse()
        .unwrap_or_else(|_| TokenStream::new())
}

fn expand_aeon_sequence(item: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = item.into_iter().collect();
    let Some(fn_pos) = tokens
        .iter()
        .position(|t| matches!(t, TokenTree::Ident(id) if id.to_string() == "fn"))
    else {
        return compile_err("#[aeon_sequence] may only be applied to a `fn` item");
    };

    if fn_pos + 3 >= tokens.len() {
        return compile_err("#[aeon_sequence] expected `fn <name>(<entity>: <Type>) { ... }`");
    }

    let vis_tokens: String = tokens[..fn_pos]
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ");

    let fn_name = match &tokens[fn_pos + 1] {
        TokenTree::Ident(id) => id.to_string(),
        _ => return compile_err("#[aeon_sequence] expected function identifier after `fn`"),
    };

    let Some(TokenTree::Group(params_group)) = tokens.get(fn_pos + 2) else {
        return compile_err("#[aeon_sequence] expected parameter list `(<entity>: <Type>)`");
    };
    if params_group.delimiter() != Delimiter::Parenthesis {
        return compile_err("#[aeon_sequence] expected parenthesized parameter list");
    }

    let Some((entity_ident, entity_ty)) = parse_single_param(params_group.stream()) else {
        return compile_err(
            "#[aeon_sequence] requires at least one typed entity parameter, e.g. `(entity: Entity)`",
        );
    };

    let Some(body_group) = tokens.iter().rev().find_map(|tt| match tt {
        TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => Some(g),
        _ => None,
    }) else {
        return compile_err("#[aeon_sequence] expected function body `{ ... }`");
    };

    let stages = split_stages(body_group.stream());
    render_sequence_functions(&vis_tokens, &fn_name, &entity_ident, &entity_ty, &stages)
}

fn parse_single_param(stream: TokenStream) -> Option<(String, String)> {
    let items: Vec<TokenTree> = stream.into_iter().collect();
    let colon_idx = items
        .iter()
        .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ':'))?;
    let name = items[..colon_idx]
        .iter()
        .filter_map(|t| match t {
            TokenTree::Ident(id) => Some(id.to_string()),
            _ => None,
        })
        .next_back()?;
    let comma_idx = items[colon_idx + 1..]
        .iter()
        .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ','))
        .map_or(items.len(), |i| colon_idx + 1 + i);
    let ty_str = items[colon_idx + 1..comma_idx]
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    if name.is_empty() || ty_str.trim().is_empty() {
        return None;
    }
    Some((name, ty_str))
}

struct SequenceStage {
    body_code: String,
    wait_expr: Option<String>,
}

fn split_stages(body: TokenStream) -> Vec<SequenceStage> {
    let mut statements = Vec::new();
    let mut current: Vec<TokenTree> = Vec::new();
    for tt in body {
        let is_semi = matches!(&tt, TokenTree::Punct(p) if p.as_char() == ';');
        current.push(tt);
        if is_semi {
            statements.push(core::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        statements.push(current);
    }

    let mut stages = Vec::new();
    let mut active_stmts: Vec<String> = Vec::new();

    for stmt in statements {
        if let Some(delay_expr) = match_wait_statement(&stmt) {
            stages.push(SequenceStage {
                body_code: active_stmts.join("\n"),
                wait_expr: Some(delay_expr),
            });
            active_stmts.clear();
        } else {
            let text = tokens_to_source(&stmt);
            if !text.is_empty() {
                active_stmts.push(text);
            }
        }
    }

    stages.push(SequenceStage {
        body_code: active_stmts.join("\n"),
        wait_expr: None,
    });
    stages
}

fn match_wait_statement(stmt: &[TokenTree]) -> Option<String> {
    let first = stmt.first()?;
    let second = stmt.get(1)?;
    let TokenTree::Ident(id) = first else {
        return None;
    };
    if id.to_string() != "wait" {
        return None;
    }
    let TokenTree::Group(g) = second else {
        return None;
    };
    if g.delimiter() != Delimiter::Parenthesis {
        return None;
    }
    let trailing_ok = match stmt.get(2) {
        None => true,
        Some(TokenTree::Punct(p)) if p.as_char() == ';' && stmt.len() == 3 => true,
        _ => false,
    };
    if !trailing_ok {
        return None;
    }
    let expr: Vec<TokenTree> = g.stream().into_iter().collect();
    let txt = tokens_to_source(&expr);
    (!txt.is_empty()).then_some(txt)
}

fn tokens_to_source(tokens: &[TokenTree]) -> String {
    let mut out = String::new();
    for (idx, tt) in tokens.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(&tt.to_string());
    }
    out
}

fn render_sequence_functions(
    vis: &str,
    fn_name: &str,
    entity_ident: &str,
    entity_ty: &str,
    stages: &[SequenceStage],
) -> TokenStream {
    let vis_prefix = if vis.is_empty() {
        String::new()
    } else {
        format!("{vis} ")
    };
    let timer_name = fn_name;
    let tick_name = format!("{fn_name}_tick");

    let mut match_arms = String::new();
    for (idx, stage) in stages.iter().enumerate() {
        let next_idx = idx + 1;
        let advance_tail = match &stage.wait_expr {
            Some(delay) => format!(
                "seq.set_step({next_idx}u32); ::aeon_wasm_sdk::timer::after(\"{timer_name}\", {delay});"
            ),
            None => "seq.finish();".to_owned(),
        };
        match_arms.push_str(&format!(
            "{idx}u32 => {{\n    {body}\n    {advance_tail}\n}}\n",
            body = stage.body_code,
        ));
    }

    let generated = format!(
        r#"
/// Advances the `{fn_name}` sequence when invoked from `ae_on_timer`.
{vis_prefix}fn {tick_name}({entity_ident}: {entity_ty}, timer_sym: u32, seq: &mut ::aeon_wasm_sdk::timer::SequenceState) -> bool {{
    if !seq.matches_timer(timer_sym, "{timer_name}") {{
        return false;
    }}
    match seq.step() {{
        {match_arms}
        _ => seq.finish(),
    }}
    true
}}

/// Begins or restarts the `{fn_name}` timer coroutine at stage `0`.
{vis_prefix}fn {fn_name}({entity_ident}: {entity_ty}, seq: &mut ::aeon_wasm_sdk::timer::SequenceState) {{
    seq.begin();
    let _ = {tick_name}({entity_ident}, ::aeon_wasm_sdk::intern("{timer_name}"), seq);
}}
"#
    );

    generated
        .parse()
        .unwrap_or_else(|e| compile_err(&format!("internal #[aeon_sequence] expansion error: {e}")))
}
