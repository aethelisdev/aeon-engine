// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Composable bidirectional value converters ([`UiValueConverter`], [`UiConverterChain`]).

use super::diagnostics::UiBindingError;
use super::expr::UiBindingExpr;
use ae_ui_core::reflection::UiPropertyValue;
use serde::{Deserialize, Serialize};

/// Single composable conversion step attached to a [`UiBinding`](super::UiBinding).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiValueConverter {
    /// Inverts boolean (`true <-> false`); invertible for `TwoWay`.
    NegateBool,
    /// Clamps float/int scalars to `[min, max]`; passes through unmodified on reverse if valid.
    ClampFloat {
        /// Inclusive lower clamp bound.
        min: f32,
        /// Inclusive upper clamp bound.
        max: f32,
    },
    /// Applies affine map `y = x * scale + bias` (and inverse `(y - bias) / scale` on `TwoWay`).
    ScaleBias {
        /// Multiplicative scale (`!= 0.0` required for `TwoWay` inversion).
        scale: f32,
        /// Additive offset.
        bias: f32,
    },
    /// Converts `Float` (`[0..1]` or arbitrary) into formatted percentage string (`"75%"`). Forward-only.
    FloatToPercentText {
        /// Decimal digits rendered after `.` (`0` emits integer `%`).
        decimals: usize,
    },
    /// Formats any scalar by replacing `"{0}"` or `"{}"` inside `template`. Forward-only.
    FormatTemplate {
        /// Template text (e.g. `"HP: {0}"`).
        template: String,
    },
    /// Maps `Bool` <-> `[f32; 4]` linear color pair (invertible via `approx_eq`).
    BoolToColor {
        /// Output color when boolean is `true`.
        true_color: [f32; 4],
        /// Output color when boolean is `false`.
        false_color: [f32; 4],
    },
    /// Maps `Bool` <-> opacity scalar (`true -> 1.0`, `false -> 0.0`); invertible around `>= 0.5`.
    BoolToVisibilityAlpha,
    /// Maps `Float >= threshold` (or `>`) to `Bool`. Forward-only.
    FloatThresholdBool {
        /// Numeric comparison cutoff.
        threshold: f32,
        /// Uses `>=` when `true`, strict `>` when `false`.
        inclusive: bool,
    },
    /// Safe compiled expression evaluator ([`UiBindingExpr`]). Forward-only.
    Expression(UiBindingExpr),
}

impl UiValueConverter {
    /// Applies this converter step forward (`ViewModel -> Widget`).
    pub fn forward(&self, input: &UiPropertyValue) -> Result<UiPropertyValue, UiBindingError> {
        match self {
            Self::NegateBool => match input {
                UiPropertyValue::Bool(b) => Ok(UiPropertyValue::Bool(!b)),
                other => Err(type_err("NegateBool", "Bool", other)),
            },
            Self::ClampFloat { min, max } => clamp_forward(*min, *max, input),
            Self::ScaleBias { scale, bias } => scale_bias_forward(*scale, *bias, input),
            Self::FloatToPercentText { decimals } => percent_text_forward(*decimals, input),
            Self::FormatTemplate { template } => Ok(UiPropertyValue::Text(format_scalar_template(
                template, input,
            ))),
            Self::BoolToColor {
                true_color,
                false_color,
            } => match input {
                UiPropertyValue::Bool(b) => Ok(UiPropertyValue::Color(if *b {
                    *true_color
                } else {
                    *false_color
                })),
                other => Err(type_err("BoolToColor", "Bool", other)),
            },
            Self::BoolToVisibilityAlpha => match input {
                UiPropertyValue::Bool(b) => Ok(UiPropertyValue::Float(if *b { 1.0 } else { 0.0 })),
                other => Err(type_err("BoolToVisibilityAlpha", "Bool", other)),
            },
            Self::FloatThresholdBool {
                threshold,
                inclusive,
            } => threshold_forward(*threshold, *inclusive, input),
            Self::Expression(expr) => expr.eval(input, None),
        }
    }

    /// Applies the mathematical inverse (`Widget -> ViewModel`) for reversible converters.
    pub fn reverse(&self, input: &UiPropertyValue) -> Result<UiPropertyValue, UiBindingError> {
        match self {
            Self::NegateBool => self.forward(input),
            Self::ClampFloat { min, max } => clamp_forward(*min, *max, input),
            Self::ScaleBias { scale, bias } => scale_bias_reverse(*scale, *bias, input),
            Self::BoolToColor {
                true_color,
                false_color,
            } => match input {
                UiPropertyValue::Color(c) => {
                    let t_val = UiPropertyValue::Color(*true_color);
                    let f_val = UiPropertyValue::Color(*false_color);
                    let in_val = UiPropertyValue::Color(*c);
                    if in_val.approx_eq(&t_val) {
                        Ok(UiPropertyValue::Bool(true))
                    } else if in_val.approx_eq(&f_val) {
                        Ok(UiPropertyValue::Bool(false))
                    } else {
                        Err(UiBindingError::ConversionError {
                            detail: "BoolToColor reverse failed: color matched neither branch"
                                .to_string(),
                        })
                    }
                }
                other => Err(type_err("BoolToColor(reverse)", "Color", other)),
            },
            Self::BoolToVisibilityAlpha => match input {
                UiPropertyValue::Float(a) if a.is_finite() => Ok(UiPropertyValue::Bool(*a >= 0.5)),
                other => Err(type_err("BoolToVisibilityAlpha(reverse)", "Float", other)),
            },
            Self::FloatToPercentText { .. }
            | Self::FormatTemplate { .. }
            | Self::FloatThresholdBool { .. }
            | Self::Expression(_) => Err(UiBindingError::ConversionError {
                detail: "converter is forward-only and cannot be inverted for TwoWay binding"
                    .to_string(),
            }),
        }
    }
}

/// Ordered pipeline of [`UiValueConverter`] stages applied sequentially forward or in reverse.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiConverterChain {
    /// Ordered converter stages (`stages[0]` runs first in forward direction).
    pub stages: Vec<UiValueConverter>,
}

impl UiConverterChain {
    /// Creates an empty pass-through converter chain.
    #[must_use]
    pub const fn empty() -> Self {
        Self { stages: Vec::new() }
    }

    /// Creates a chain from ordered converter steps.
    #[must_use]
    pub fn from_stages(stages: Vec<UiValueConverter>) -> Self {
        Self { stages }
    }

    /// Executes all stages left-to-right (`ViewModel -> Target`).
    pub fn convert_forward(
        &self,
        input: &UiPropertyValue,
    ) -> Result<UiPropertyValue, UiBindingError> {
        let mut current = input.clone();
        for stage in &self.stages {
            current = stage.forward(&current)?;
        }
        Ok(current)
    }

    /// Executes all stages right-to-left (`Target -> ViewModel`).
    pub fn convert_reverse(
        &self,
        input: &UiPropertyValue,
    ) -> Result<UiPropertyValue, UiBindingError> {
        let mut current = input.clone();
        for stage in self.stages.iter().rev() {
            current = stage.reverse(&current)?;
        }
        Ok(current)
    }
}

fn type_err(conv: &str, expected: &str, found: &UiPropertyValue) -> UiBindingError {
    UiBindingError::ConversionError {
        detail: format!("{conv} expected {expected}, found {:?}", found.kind()),
    }
}

fn clamp_forward(
    min: f32,
    max: f32,
    input: &UiPropertyValue,
) -> Result<UiPropertyValue, UiBindingError> {
    if !min.is_finite() || !max.is_finite() {
        return Err(UiBindingError::ConversionError {
            detail: "ClampFloat bounds must be finite".to_string(),
        });
    }
    let lo = min.min(max);
    let hi = min.max(max);
    match input {
        UiPropertyValue::Float(v) if v.is_finite() => Ok(UiPropertyValue::Float(v.clamp(lo, hi))),
        UiPropertyValue::Int(i) => Ok(UiPropertyValue::Int(
            (*i).clamp(lo.round() as i64, hi.round() as i64),
        )),
        other => Err(type_err("ClampFloat", "finite Float or Int", other)),
    }
}

fn scale_bias_forward(
    scale: f32,
    bias: f32,
    input: &UiPropertyValue,
) -> Result<UiPropertyValue, UiBindingError> {
    if !scale.is_finite() || !bias.is_finite() {
        return Err(UiBindingError::ConversionError {
            detail: "ScaleBias parameters must be finite".to_string(),
        });
    }
    match input {
        UiPropertyValue::Float(v) if v.is_finite() => {
            let res = *v * scale + bias;
            if res.is_finite() {
                Ok(UiPropertyValue::Float(res))
            } else {
                Err(UiBindingError::ConversionError {
                    detail: "ScaleBias produced non-finite float".to_string(),
                })
            }
        }
        UiPropertyValue::Int(i) => {
            let res = (*i as f32) * scale + bias;
            if res.is_finite() {
                Ok(UiPropertyValue::Float(res))
            } else {
                Err(UiBindingError::ConversionError {
                    detail: "ScaleBias produced non-finite float".to_string(),
                })
            }
        }
        other => Err(type_err("ScaleBias", "finite Float or Int", other)),
    }
}

fn scale_bias_reverse(
    scale: f32,
    bias: f32,
    input: &UiPropertyValue,
) -> Result<UiPropertyValue, UiBindingError> {
    if !scale.is_finite() || !bias.is_finite() || scale.abs() <= 1e-12 {
        return Err(UiBindingError::ConversionError {
            detail: "ScaleBias reverse requires finite non-zero scale".to_string(),
        });
    }
    match input {
        UiPropertyValue::Float(v) if v.is_finite() => {
            let res = (*v - bias) / scale;
            if res.is_finite() {
                Ok(UiPropertyValue::Float(res))
            } else {
                Err(UiBindingError::ConversionError {
                    detail: "ScaleBias reverse produced non-finite float".to_string(),
                })
            }
        }
        other => Err(type_err("ScaleBias(reverse)", "finite Float", other)),
    }
}

fn percent_text_forward(
    decimals: usize,
    input: &UiPropertyValue,
) -> Result<UiPropertyValue, UiBindingError> {
    let val = match input {
        UiPropertyValue::Float(v) if v.is_finite() => f64::from(*v) * 100.0,
        UiPropertyValue::Int(i) => (*i as f64) * 100.0,
        other => return Err(type_err("FloatToPercentText", "finite Float or Int", other)),
    };
    let clamped_dec = decimals.min(6);
    Ok(UiPropertyValue::Text(format!("{val:.clamped_dec$}%")))
}

fn threshold_forward(
    threshold: f32,
    inclusive: bool,
    input: &UiPropertyValue,
) -> Result<UiPropertyValue, UiBindingError> {
    if !threshold.is_finite() {
        return Err(UiBindingError::ConversionError {
            detail: "FloatThresholdBool requires finite threshold".to_string(),
        });
    }
    let val = match input {
        UiPropertyValue::Float(v) if v.is_finite() => *v,
        UiPropertyValue::Int(i) => *i as f32,
        other => return Err(type_err("FloatThresholdBool", "finite Float or Int", other)),
    };
    let hit = if inclusive {
        val >= threshold
    } else {
        val > threshold
    };
    Ok(UiPropertyValue::Bool(hit))
}

fn format_scalar_template(template: &str, value: &UiPropertyValue) -> String {
    let text = match value {
        UiPropertyValue::Bool(b) => b.to_string(),
        UiPropertyValue::Int(i) => i.to_string(),
        UiPropertyValue::Float(f) => f.to_string(),
        UiPropertyValue::Text(s) => s.clone(),
        UiPropertyValue::Color(c) => {
            format!("[{:.2}, {:.2}, {:.2}, {:.2}]", c[0], c[1], c[2], c[3])
        }
        UiPropertyValue::Vec2(v) => format!("({:.2}, {:.2})", v[0], v[1]),
        UiPropertyValue::AssetGuid(g) => format!("{g:?}"),
        UiPropertyValue::EntityGuid(g) => format!("{g:?}"),
        UiPropertyValue::Enum { name, .. } => name.clone(),
    };
    if template.contains("{0}") {
        template.replace("{0}", &text)
    } else if template.contains("{}") {
        template.replacen("{}", &text, 1)
    } else {
        format!("{template}{text}")
    }
}
