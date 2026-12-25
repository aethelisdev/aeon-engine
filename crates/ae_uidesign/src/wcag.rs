// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure WCAG 2.1 contrast and basic UI accessibility auditor for the UI Designer.
//!
//! Reuses [`srgb_to_linear_channel`] from `ae_ui_core` to keep color linearization math
//! defined in a single authoritative location.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, UiButton, UiCheckbox, UiElement, UiPanel, UiProgressBar, UiRect, UiSlider, UiText,
    UiTextInput,
};
use ae_ui_core::srgb_to_linear_channel;

/// Default dark canvas backdrop assumed when no ancestor panel or button fills behind a widget.
pub const DEFAULT_CANVAS_BACKDROP_RGB: [f32; 3] = [0.06, 0.07, 0.09];

/// Recommended minimum interactive touch target extent in logical pixels (WCAG 2.5.5 / mobile HIG).
pub const DEFAULT_MIN_TOUCH_TARGET_PX: f32 = 44.0;

/// WCAG 2.1 normal-text minimum luminance contrast ratio (Level AA).
pub const WCAG_AA_NORMAL_RATIO: f32 = 4.5;

/// WCAG 2.1 large-text (`>= 24px`) minimum luminance contrast ratio (Level AA).
pub const WCAG_AA_LARGE_RATIO: f32 = 3.0;

/// WCAG 2.1 enhanced luminance contrast ratio (Level ).
pub const WCAG_AAA_RATIO: f32 = 7.0;

/// Font size threshold in logical pixels above which WCAG large-text ratio (`3.0:1`) applies.
const LARGE_TEXT_MIN_PX: f32 = 24.0;

/// WCAG 2.1 conformance tier classification for a measured contrast ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WcagLevel {
    /// Below `3.0:1` — fails both normal and large text AA thresholds.
    Fail,
    /// Between `3.0:1` and `4.5:1` — passes AA for large text (`>= 24px`) only.
    AaLarge,
    /// Between `4.5:1` and `7.0:1` — passes AA for all text sizes.
    Aa,
    /// At or above `7.0:1` — passes enhanced contrast for all text sizes.
    Aaa,
}

/// Specific accessibility or contrast defect detected by [`audit_ui_accessibility`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiA11yIssueKind {
    /// [`UiText`] foreground contrast against resolved background fell below AA requirement.
    LowContrastText,
    /// Default label contrast against [`UiButton::normal_color`] fell below AA requirement.
    LowContrastButton,
    /// [`UiButton`] has an empty or whitespace-only caption label.
    MissingButtonLabel,
    /// Interactive form control (`TextInput`/`Checkbox`) lacks label/placeholder text.
    MissingControlLabel,
    /// Control configuration has invalid numeric bounds (e.g. `ProgressBar` with `max <= min`).
    InvalidControlRange,
    /// Interactive hit box (including `hit_test_padding`) is below `44×44` px.
    SmallTouchTarget,
}

/// Single diagnostic row emitted by [`audit_ui_accessibility`].
#[derive(Debug, Clone, PartialEq)]
pub struct UiA11yIssue {
    /// Offending ECS entity handle.
    pub entity: Entity,
    /// Classified defect category.
    pub kind: UiA11yIssueKind,
    /// Measured WCAG contrast ratio when applicable (`1.0..=21.0`).
    pub ratio: Option<f32>,
    /// Required minimum WCAG contrast ratio when applicable.
    pub required_ratio: Option<f32>,
    /// Concise human-readable diagnostic summary.
    pub message: String,
}

#[inline]
#[must_use]
fn clean_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Computes WCAG 2.1 relative luminance (`[0.0, 1.0]`) for an sRGB triplet using Rec.709 weights.
///
/// Non-finite channels (`NaN`, `±inf`) are sanitized cleanly to `0.0` before clamping and
/// linearization via [`srgb_to_linear_channel`].
#[must_use]
pub fn relative_luminance(rgb: [f32; 3]) -> f32 {
    let r = srgb_to_linear_channel(clean_unit(rgb[0]));
    let g = srgb_to_linear_channel(clean_unit(rgb[1]));
    let b = srgb_to_linear_channel(clean_unit(rgb[2]));
    (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0)
}

/// Computes the WCAG 2.1 contrast ratio `(L1 + 0.05) / (L2 + 0.05)` in `[1.0, 21.0]`.
#[must_use]
pub fn contrast_ratio(fg_rgb: [f32; 3], bg_rgb: [f32; 3]) -> f32 {
    let l1 = relative_luminance(fg_rgb);
    let l2 = relative_luminance(bg_rgb);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    ((hi + 0.05) / (lo + 0.05)).clamp(1.0, 21.0)
}

/// Classifies a measured WCAG contrast ratio into its conformance tier.
#[must_use]
pub fn classify_contrast(ratio: f32) -> WcagLevel {
    if !ratio.is_finite() || ratio < WCAG_AA_LARGE_RATIO {
        WcagLevel::Fail
    } else if ratio < WCAG_AA_NORMAL_RATIO {
        WcagLevel::AaLarge
    } else if ratio < WCAG_AAA_RATIO {
        WcagLevel::Aa
    } else {
        WcagLevel::Aaa
    }
}

/// Alpha-composites a possibly translucent sRGB foreground color over an opaque RGB backdrop.
#[must_use]
pub fn blend_over_rgb(fg: [f32; 4], bg_rgb: [f32; 3]) -> [f32; 3] {
    let a = clean_unit(fg[3]);
    [
        clean_unit(fg[0]) * a + clean_unit(bg_rgb[0]) * (1.0 - a),
        clean_unit(fg[1]) * a + clean_unit(bg_rgb[1]) * (1.0 - a),
        clean_unit(fg[2]) * a + clean_unit(bg_rgb[2]) * (1.0 - a),
    ]
}

fn resolve_backdrop_rgb(
    world: &World,
    entity: Entity,
    fallback: [f32; 3],
    include_self_panel: bool,
) -> [f32; 3] {
    let mut chain = Vec::new();
    let mut cur = if include_self_panel {
        Some(entity)
    } else {
        world.get_copied::<Parent>(entity).ok().map(|p| p.0)
    };
    for _ in 0..32 {
        let Some(node) = cur else {
            break;
        };
        if chain.contains(&node) {
            break;
        }
        chain.push(node);
        cur = world.get_copied::<Parent>(node).ok().map(|p| p.0);
    }
    let mut rgb = fallback;
    for node in chain.into_iter().rev() {
        if let Ok(panel) = world.get_copied::<UiPanel>(node) {
            rgb = blend_over_rgb(panel.background_color, rgb);
        } else if let Ok(normal_color) = world.inspect::<UiButton, _>(node, |btn| btn.normal_color)
        {
            rgb = blend_over_rgb(normal_color, rgb);
        }
    }
    rgb
}

fn check_text_contrast(
    world: &World,
    entity: Entity,
    text: &UiText,
    canvas_backdrop_rgb: [f32; 3],
    out: &mut Vec<UiA11yIssue>,
) {
    let bg = resolve_backdrop_rgb(world, entity, canvas_backdrop_rgb, true);
    let fg = blend_over_rgb(text.color, bg);
    let ratio = contrast_ratio(fg, bg);
    let required = if text.font_size >= LARGE_TEXT_MIN_PX {
        WCAG_AA_LARGE_RATIO
    } else {
        WCAG_AA_NORMAL_RATIO
    };
    if ratio + 1e-4 < required {
        out.push(UiA11yIssue {
            entity,
            kind: UiA11yIssueKind::LowContrastText,
            ratio: Some(ratio),
            required_ratio: Some(required),
            message: format!("Text contrast {ratio:.2}:1 < {required:.1}:1 AA"),
        });
    }
}

fn check_touch_target(
    entity: Entity,
    elem: UiElement,
    parent_rect: UiRect,
    label: &str,
    out: &mut Vec<UiA11yIssue>,
) {
    let rect = elem.compute_rect(parent_rect.width(), parent_rect.height());
    let hit_w =
        rect.width() + elem.hit_test_padding[0].max(0.0) + elem.hit_test_padding[2].max(0.0);
    let hit_h =
        rect.height() + elem.hit_test_padding[1].max(0.0) + elem.hit_test_padding[3].max(0.0);
    if hit_w < DEFAULT_MIN_TOUCH_TARGET_PX || hit_h < DEFAULT_MIN_TOUCH_TARGET_PX {
        out.push(UiA11yIssue {
            entity,
            kind: UiA11yIssueKind::SmallTouchTarget,
            ratio: None,
            required_ratio: None,
            message: format!("{label} touch target {hit_w:.0}×{hit_h:.0}px < 44×44px"),
        });
    }
}

fn check_button_rules(
    world: &World,
    entity: Entity,
    elem: UiElement,
    btn: &UiButton,
    parent_rect: UiRect,
    canvas_backdrop_rgb: [f32; 3],
    out: &mut Vec<UiA11yIssue>,
) {
    if btn.text.trim().is_empty() {
        out.push(UiA11yIssue {
            entity,
            kind: UiA11yIssueKind::MissingButtonLabel,
            ratio: None,
            required_ratio: None,
            message: "Button caption is empty".to_string(),
        });
    }
    check_touch_target(entity, elem, parent_rect, "Button", out);
    if world.inspect::<UiText, _>(entity, |_| ()).is_err() {
        let parent_bg = resolve_backdrop_rgb(world, entity, canvas_backdrop_rgb, false);
        let btn_bg = blend_over_rgb(btn.normal_color, parent_bg);
        let ratio = contrast_ratio([1.0, 1.0, 1.0], btn_bg);
        if ratio + 1e-4 < WCAG_AA_NORMAL_RATIO {
            out.push(UiA11yIssue {
                entity,
                kind: UiA11yIssueKind::LowContrastButton,
                ratio: Some(ratio),
                required_ratio: Some(WCAG_AA_NORMAL_RATIO),
                message: format!("Button contrast {ratio:.2}:1 < 4.5:1 AA"),
            });
        }
    }
}

/// Runs deterministic WCAG 2.1 contrast and touch-target checks over all visible [`UiElement`]
/// entities in `world`.
///
/// Hidden elements (`!elem.visible`) are skipped to avoid false positives on inactive screens.
/// Results are sorted deterministically by entity handle bits.
#[must_use]
pub fn audit_ui_accessibility(
    world: &World,
    parent_rect: UiRect,
    canvas_backdrop_rgb: [f32; 3],
) -> Vec<UiA11yIssue> {
    let mut issues = Vec::new();
    let mut entities: Vec<(Entity, UiElement)> = world
        .query::<(Entity, &UiElement)>()
        .iter()
        .filter(|(_, elem)| elem.visible)
        .map(|(ent, elem)| (ent, *elem))
        .collect();
    entities.sort_by_key(|(ent, _)| ent.to_bits().get());

    for (entity, elem) in entities {
        let _ = world.inspect::<UiText, _>(entity, |text| {
            check_text_contrast(world, entity, text, canvas_backdrop_rgb, &mut issues);
        });
        let _ = world.inspect::<UiButton, _>(entity, |btn| {
            check_button_rules(
                world,
                entity,
                elem,
                btn,
                parent_rect,
                canvas_backdrop_rgb,
                &mut issues,
            );
        });
        let _ = world.inspect::<UiTextInput, _>(entity, |input| {
            check_touch_target(entity, elem, parent_rect, "TextInput", &mut issues);
            let ratio = contrast_ratio(
                [
                    input.text_color[0],
                    input.text_color[1],
                    input.text_color[2],
                ],
                [
                    input.background_color[0],
                    input.background_color[1],
                    input.background_color[2],
                ],
            );
            if ratio < WCAG_AA_NORMAL_RATIO {
                issues.push(UiA11yIssue {
                    entity,
                    kind: UiA11yIssueKind::LowContrastText,
                    ratio: Some(ratio),
                    required_ratio: Some(WCAG_AA_NORMAL_RATIO),
                    message: format!(
                        "TextInput contrast {ratio:.2}:1 below {:.1}:1",
                        WCAG_AA_NORMAL_RATIO
                    ),
                });
            }
            if input.placeholder.trim().is_empty() && input.text.trim().is_empty() {
                issues.push(UiA11yIssue {
                    entity,
                    kind: UiA11yIssueKind::MissingControlLabel,
                    ratio: None,
                    required_ratio: None,
                    message: "TextInput lacks placeholder or label text".to_string(),
                });
            }
        });
        let _ = world.inspect::<UiCheckbox, _>(entity, |cb| {
            check_touch_target(entity, elem, parent_rect, "Checkbox", &mut issues);
            if cb.label.trim().is_empty() {
                issues.push(UiA11yIssue {
                    entity,
                    kind: UiA11yIssueKind::MissingControlLabel,
                    ratio: None,
                    required_ratio: None,
                    message: "Checkbox label is empty".to_string(),
                });
            }
        });
        let _ = world.inspect::<UiSlider, _>(entity, |sl| {
            check_touch_target(entity, elem, parent_rect, "Slider", &mut issues);
            if !sl.min.is_finite() || !sl.max.is_finite() || sl.max <= sl.min {
                issues.push(UiA11yIssue {
                    entity,
                    kind: UiA11yIssueKind::InvalidControlRange,
                    ratio: None,
                    required_ratio: None,
                    message: format!("Slider has invalid range {}..{}", sl.min, sl.max),
                });
            }
        });
        let _ = world.inspect::<UiProgressBar, _>(entity, |bar| {
            if !bar.min.is_finite() || !bar.max.is_finite() || bar.max <= bar.min {
                issues.push(UiA11yIssue {
                    entity,
                    kind: UiA11yIssueKind::InvalidControlRange,
                    ratio: None,
                    required_ratio: None,
                    message: format!("ProgressBar has invalid range {}..{}", bar.min, bar.max),
                });
            }
        });
    }
    issues
}
