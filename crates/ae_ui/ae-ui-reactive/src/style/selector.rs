// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! CSS/USS-inspired UI selector parser, specificity tuple `(ids, classes_and_pseudos, types)`,
//! and hierarchy combinator matcher (`type`, `.class`, `#id`, descendant ` `, direct child `>`,
//! and `:hover`, `:pressed`, `:focus`, `:disabled`, `:checked`, `:rtl`).

use super::cascade::{UiInteractionState, UiStyleRef};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Interactive or directional pseudo-class supported in stylesheet selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiPseudoClass {
    /// Pointer hovers over element bounds (`:hover`).
    Hover,
    /// Pointer or confirm button actively held down (`:pressed`).
    Pressed,
    /// Element owns keyboard/gamepad focus (`:focus`).
    Focus,
    /// Element or ancestor `UiCanvasGroup` disabled interaction (`:disabled`).
    Disabled,
    /// Checkbox/toggle/radio checked state is active (`:checked`).
    Checked,
    /// Resolved layout writing direction is RTL (`:rtl`).
    Rtl,
}

impl UiPseudoClass {
    /// Parses a lowercase pseudo-class name without leading `:`.
    #[must_use]
    pub fn parse_name(name: &str) -> Option<Self> {
        match name {
            "hover" => Some(Self::Hover),
            "pressed" | "active" => Some(Self::Pressed),
            "focus" => Some(Self::Focus),
            "disabled" => Some(Self::Disabled),
            "checked" => Some(Self::Checked),
            "rtl" => Some(Self::Rtl),
            _ => None,
        }
    }

    /// Evaluates whether `state` satisfies this pseudo-class.
    #[must_use]
    pub const fn matches(self, state: UiInteractionState) -> bool {
        match self {
            Self::Hover => state.hovered,
            Self::Pressed => state.pressed,
            Self::Focus => state.focused,
            Self::Disabled => state.disabled,
            Self::Checked => state.checked,
            Self::Rtl => state.rtl,
        }
    }
}

/// Combinator linking two adjacent compound selectors from left (ancestor) to right (descendant).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiCombinator {
    /// Any ancestor above in the UI tree (`A B`).
    Descendant,
    /// Immediate direct parent node (`A > B`).
    Child,
}

/// Single node-matching selector unit (`Button.primary#ok:hover`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiCompoundSelector {
    /// Optional widget type name (e.g. `"Button"` or `"UiButton"`, `"*"` wildcard excluded from specificity).
    pub element_type: Option<String>,
    /// Optional unique `#id` requirement.
    pub id: Option<String>,
    /// Required `.class` memberships (all must match).
    pub classes: Vec<String>,
    /// Required `:pseudo` flags (all must match).
    pub pseudo_classes: Vec<UiPseudoClass>,
}

impl UiCompoundSelector {
    /// Returns `true` when `style_ref` and `state` satisfy every constraint in this compound unit.
    #[must_use]
    pub fn matches(&self, style_ref: &UiStyleRef, state: UiInteractionState) -> bool {
        if let Some(req_type) = &self.element_type
            && req_type != "*"
            && !style_ref.matches_element_type(req_type)
        {
            return false;
        }
        if let Some(req_id) = &self.id
            && style_ref.style_id.as_deref() != Some(req_id.as_str())
        {
            return false;
        }
        if !self
            .classes
            .iter()
            .all(|cls| style_ref.classes.iter().any(|c| c == cls))
        {
            return false;
        }
        self.pseudo_classes.iter().all(|p| p.matches(state))
    }
}

/// Canonical `(id, class_or_pseudo, type)` specificity tuple ordered lexicographically so
/// `#id > .class/:pseudo > type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct UiSpecificity {
    /// Count of `#id` selectors across the chain.
    pub ids: u32,
    /// Count of `.class` and `:pseudo` selectors across the chain.
    pub classes_and_pseudos: u32,
    /// Count of explicit element type selectors (`*` excluded).
    pub types: u32,
}

/// Errors emitted while parsing a stylesheet selector string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiSelectorError {
    /// Raw invalid selector text.
    pub input: String,
    /// Reason parsing failed.
    pub reason: &'static str,
}

impl fmt::Display for UiSelectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid selector '{}': {}", self.input, self.reason)
    }
}

/// Snapshot pair of node style metadata + live pseudo-class flags used during ancestor matching.
pub type StyleMatchNode<'a> = (&'a UiStyleRef, UiInteractionState);

/// Parsed stylesheet selector consisting of compound segments joined by combinators.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSelector {
    raw: String,
    /// Segments ordered ancestor-to-target (`segments.last()` matches the styled target node).
    segments: Vec<UiCompoundSelector>,
    /// Combinators linking `segments[i]` with `segments[i + 1]` (`combinators.len() + 1 == segments.len()`).
    combinators: Vec<UiCombinator>,
    specificity: UiSpecificity,
}

impl UiSelector {
    /// Parses a stylesheet selector such as `"Button.primary:hover"` or `".hud-panel > UiText:rtl"`.
    pub fn parse(raw: &str) -> Result<Self, UiSelectorError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(UiSelectorError {
                input: raw.to_string(),
                reason: "selector cannot be empty",
            });
        }

        // Normalize `>` spacing so `"A>B"` and `"A > B"` parse identically.
        let mut spaced = String::with_capacity(trimmed.len() + 4);
        for ch in trimmed.chars() {
            if ch == '>' {
                spaced.push_str(" > ");
            } else {
                spaced.push(ch);
            }
        }

        let mut segments = Vec::new();
        let mut combinators = Vec::new();
        let mut pending_child_combinator = false;

        for token in spaced.split_whitespace() {
            if token == ">" {
                if segments.is_empty() || pending_child_combinator {
                    return Err(UiSelectorError {
                        input: raw.to_string(),
                        reason: "unexpected '>' combinator",
                    });
                }
                pending_child_combinator = true;
                continue;
            }

            if !segments.is_empty() {
                combinators.push(if pending_child_combinator {
                    UiCombinator::Child
                } else {
                    UiCombinator::Descendant
                });
            }
            pending_child_combinator = false;
            segments.push(parse_compound(token, raw)?);
        }

        if pending_child_combinator || segments.is_empty() {
            return Err(UiSelectorError {
                input: raw.to_string(),
                reason: "dangling '>' combinator or missing selector target",
            });
        }

        let specificity = compute_specificity(&segments);
        Ok(Self {
            raw: trimmed.to_string(),
            segments,
            combinators,
            specificity,
        })
    }

    /// Returns canonical specificity tuple `(ids, classes_and_pseudos, types)`.
    #[must_use]
    pub const fn specificity(&self) -> UiSpecificity {
        self.specificity
    }

    /// Returns original trimmed selector text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Evaluates whether a target node paired with `ancestors` (ordered immediate parent -> root)
    /// matches every compound selector and combinator in right-to-left CSS order.
    #[must_use]
    pub fn matches_chain(
        &self,
        target: StyleMatchNode<'_>,
        ancestors: &[StyleMatchNode<'_>],
    ) -> bool {
        let Some(target_sel) = self.segments.last() else {
            return false;
        };
        if !target_sel.matches(target.0, target.1) {
            return false;
        }
        match_remaining_ancestors(
            &self.segments[..self.segments.len() - 1],
            &self.combinators,
            ancestors,
        )
    }
}

fn match_remaining_ancestors(
    segs: &[UiCompoundSelector],
    combinators: &[UiCombinator],
    ancestors: &[StyleMatchNode<'_>],
) -> bool {
    let Some((req_seg, rest_segs)) = segs.split_last() else {
        return true;
    };
    let comb = combinators[segs.len() - 1];
    match comb {
        UiCombinator::Child => {
            let Some((parent, rest_ancestors)) = ancestors.split_first() else {
                return false;
            };
            req_seg.matches(parent.0, parent.1)
                && match_remaining_ancestors(
                    rest_segs,
                    &combinators[..segs.len() - 1],
                    rest_ancestors,
                )
        }
        UiCombinator::Descendant => {
            for (idx, cand) in ancestors.iter().enumerate() {
                if req_seg.matches(cand.0, cand.1)
                    && match_remaining_ancestors(
                        rest_segs,
                        &combinators[..segs.len() - 1],
                        &ancestors[idx + 1..],
                    )
                {
                    return true;
                }
            }
            false
        }
    }
}

fn compute_specificity(segments: &[UiCompoundSelector]) -> UiSpecificity {
    let mut spec = UiSpecificity::default();
    for seg in segments {
        if seg.id.is_some() {
            spec.ids += 1;
        }
        spec.classes_and_pseudos +=
            u32::try_from(seg.classes.len() + seg.pseudo_classes.len()).unwrap_or(u32::MAX);
        if seg.element_type.as_deref().is_some_and(|t| t != "*") {
            spec.types += 1;
        }
    }
    spec
}

fn parse_compound(token: &str, full_raw: &str) -> Result<UiCompoundSelector, UiSelectorError> {
    let mut sel = UiCompoundSelector::default();
    let bytes = token.as_bytes();
    let mut idx = 0usize;

    // Leading optional type or `*` selector before `#`, `.`, or `:`.
    let type_end = scan_ident_or_star(bytes, idx);
    if type_end > idx {
        sel.element_type = Some(token[idx..type_end].to_string());
        idx = type_end;
    }

    while idx < bytes.len() {
        let prefix = bytes[idx];
        if !matches!(prefix, b'#' | b'.' | b':') {
            return Err(UiSelectorError {
                input: full_raw.to_string(),
                reason: "unexpected token character in compound selector",
            });
        }
        idx += 1;
        let ident_end = scan_ident(bytes, idx);
        if ident_end == idx {
            return Err(UiSelectorError {
                input: full_raw.to_string(),
                reason: "missing identifier after '.', '#', or ':'",
            });
        }
        let name = &token[idx..ident_end];
        idx = ident_end;

        match prefix {
            b'#' => {
                if sel.id.is_some() {
                    return Err(UiSelectorError {
                        input: full_raw.to_string(),
                        reason: "multiple '#id' parts in single compound selector",
                    });
                }
                sel.id = Some(name.to_string());
            }
            b'.' => sel.classes.push(name.to_string()),
            b':' => {
                let Some(pseudo) = UiPseudoClass::parse_name(name) else {
                    return Err(UiSelectorError {
                        input: full_raw.to_string(),
                        reason: "unknown pseudo-class",
                    });
                };
                sel.pseudo_classes.push(pseudo);
            }
            _ => unreachable!(),
        }
    }

    if sel.element_type.is_none()
        && sel.id.is_none()
        && sel.classes.is_empty()
        && sel.pseudo_classes.is_empty()
    {
        return Err(UiSelectorError {
            input: full_raw.to_string(),
            reason: "empty compound selector",
        });
    }

    Ok(sel)
}

fn scan_ident_or_star(bytes: &[u8], start: usize) -> usize {
    if bytes.get(start) == Some(&b'*') {
        return start + 1;
    }
    scan_ident(bytes, start)
}

fn scan_ident(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
    {
        i += 1;
    }
    i
}
