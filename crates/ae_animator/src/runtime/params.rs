// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Dense runtime parameter storage, exponential float damping, and conditional trigger checks.

use crate::asset::ConditionMode;
use crate::compiled::{CompiledAnimatorController, CompiledCondition, CompiledParamDefault};
use crate::ids::ParamId;
use serde::{Deserialize, Serialize};

/// Live runtime value stored per parameter slot (zero strings).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum RuntimeParamValue {
    /// Boolean flag.
    Bool(bool),
    /// Signed 32-bit integer.
    Int(i32),
    /// Floating-point scalar with optional exponential damping.
    Float {
        /// Current smoothed value.
        current: f32,
        /// Target value written by scripts.
        target: f32,
        /// Exponential damping duration in seconds (`0.0` = instant).
        damp_time: f32,
    },
    /// One-shot trigger flag consumed only when a matching transition fires.
    Trigger(bool),
}

impl From<CompiledParamDefault> for RuntimeParamValue {
    fn from(def: CompiledParamDefault) -> Self {
        match def {
            CompiledParamDefault::Bool(b) => Self::Bool(b),
            CompiledParamDefault::Int(i) => Self::Int(i),
            CompiledParamDefault::Float { default, damp_time } => Self::Float {
                current: default,
                target: default,
                damp_time,
            },
            CompiledParamDefault::Trigger => Self::Trigger(false),
        }
    }
}

/// Dense parameter array supporting $O(1)$ indexed reads, damped writes, and trigger consumption.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParameterBank {
    /// Values indexed directly by [`ParamId`].
    pub values: Vec<RuntimeParamValue>,
}

impl ParameterBank {
    /// Initializes parameter slots from compiled controller defaults.
    #[must_use]
    pub fn from_compiled(compiled: &CompiledAnimatorController) -> Self {
        Self {
            values: compiled
                .parameters
                .iter()
                .map(|p| RuntimeParamValue::from(p.default_value))
                .collect(),
        }
    }

    /// Sets a boolean parameter value.
    pub fn set_bool(&mut self, id: ParamId, val: bool) {
        if let Some(idx) = id.index()
            && let Some(RuntimeParamValue::Bool(slot)) = self.values.get_mut(idx)
        {
            *slot = val;
        }
    }

    /// Sets an integer parameter value.
    pub fn set_int(&mut self, id: ParamId, val: i32) {
        if let Some(idx) = id.index()
            && let Some(RuntimeParamValue::Int(slot)) = self.values.get_mut(idx)
        {
            *slot = val;
        }
    }

    /// Sets a float parameter target value; ignores non-finite (`NaN`/`±inf`) inputs safely.
    pub fn set_float(&mut self, id: ParamId, val: f32) {
        if !val.is_finite() {
            return;
        }
        if let Some(idx) = id.index()
            && let Some(RuntimeParamValue::Float {
                current,
                target,
                damp_time,
            }) = self.values.get_mut(idx)
        {
            *target = val;
            if *damp_time <= 1e-5 {
                *current = val;
            }
        }
    }

    /// Arms a trigger parameter without consuming it until a matching transition actually fires.
    pub fn set_trigger(&mut self, id: ParamId) {
        if let Some(idx) = id.index()
            && let Some(RuntimeParamValue::Trigger(slot)) = self.values.get_mut(idx)
        {
            *slot = true;
        }
    }

    /// Clears a trigger parameter manually.
    pub fn reset_trigger(&mut self, id: ParamId) {
        if let Some(idx) = id.index()
            && let Some(RuntimeParamValue::Trigger(slot)) = self.values.get_mut(idx)
        {
            *slot = false;
        }
    }

    /// Reads the current boolean value (`false` when missing or mismatched).
    #[must_use]
    pub fn get_bool(&self, id: ParamId) -> bool {
        let Some(idx) = id.index() else {
            return false;
        };
        matches!(self.values.get(idx), Some(RuntimeParamValue::Bool(true)))
    }

    /// Reads the current smoothed float value (`0.0` when missing or mismatched).
    #[must_use]
    pub fn get_float(&self, id: ParamId) -> f32 {
        let Some(idx) = id.index() else {
            return 0.0;
        };
        match self.values.get(idx) {
            Some(RuntimeParamValue::Float { current, .. }) => *current,
            _ => 0.0,
        }
    }

    /// Reads the current integer value (`0` when missing or mismatched).
    #[must_use]
    pub fn get_int(&self, id: ParamId) -> i32 {
        let Some(idx) = id.index() else {
            return 0;
        };
        match self.values.get(idx) {
            Some(RuntimeParamValue::Int(v)) => *v,
            _ => 0,
        }
    }

    /// Reads whether a trigger is currently pending.
    #[must_use]
    pub fn get_trigger(&self, id: ParamId) -> bool {
        let Some(idx) = id.index() else {
            return false;
        };
        matches!(self.values.get(idx), Some(RuntimeParamValue::Trigger(true)))
    }

    /// Advances exponential float damping across all float parameters over `dt` seconds.
    pub fn advance_damping(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for val in &mut self.values {
            if let RuntimeParamValue::Float {
                current,
                target,
                damp_time,
            } = val
            {
                if *damp_time <= 1e-5 {
                    *current = *target;
                } else {
                    let alpha = 1.0 - (-dt / *damp_time).exp();
                    *current += (*target - *current) * alpha;
                }
            }
        }
    }

    /// Evaluates a condition list strictly read-only (`Trigger` values are NOT consumed here).
    #[must_use]
    pub fn conditions_satisfied(&self, conditions: &[CompiledCondition]) -> bool {
        for c in conditions {
            let Some(idx) = c.param.index() else {
                return false;
            };
            let Some(val) = self.values.get(idx) else {
                return false;
            };
            let ok = match (val, c.mode) {
                (RuntimeParamValue::Bool(b), ConditionMode::IfTrue) => *b,
                (RuntimeParamValue::Bool(b), ConditionMode::IfFalse) => !*b,
                (RuntimeParamValue::Trigger(t), ConditionMode::Trigger) => *t,
                (RuntimeParamValue::Int(i), ConditionMode::Equals) => *i == (c.threshold as i32),
                (RuntimeParamValue::Int(i), ConditionMode::NotEquals) => *i != (c.threshold as i32),
                (RuntimeParamValue::Int(i), ConditionMode::Greater) => (*i as f32) > c.threshold,
                (RuntimeParamValue::Int(i), ConditionMode::GreaterOrEqual) => {
                    (*i as f32) >= c.threshold
                }
                (RuntimeParamValue::Int(i), ConditionMode::Less) => (*i as f32) < c.threshold,
                (RuntimeParamValue::Int(i), ConditionMode::LessOrEqual) => {
                    (*i as f32) <= c.threshold
                }
                (RuntimeParamValue::Float { current, .. }, ConditionMode::Greater) => {
                    *current > c.threshold
                }
                (RuntimeParamValue::Float { current, .. }, ConditionMode::GreaterOrEqual) => {
                    *current >= c.threshold
                }
                (RuntimeParamValue::Float { current, .. }, ConditionMode::Less) => {
                    *current < c.threshold
                }
                (RuntimeParamValue::Float { current, .. }, ConditionMode::LessOrEqual) => {
                    *current <= c.threshold
                }
                _ => false,
            };
            if !ok {
                return false;
            }
        }
        true
    }

    /// Consumes all [`ConditionMode::Trigger`] parameters referenced by a fired transition.
    pub fn consume_transition_triggers(&mut self, conditions: &[CompiledCondition]) {
        for c in conditions {
            if c.mode == ConditionMode::Trigger {
                self.reset_trigger(c.param);
            }
        }
    }

    /// Exports all parameter slots coerced to `f32` (`ParamId::index()` order) into `out`
    /// without allocating heap capacity on steady frames.
    pub fn write_scalars_into(&self, out: &mut Vec<f32>) {
        out.clear();
        out.reserve(self.values.len());
        for v in &self.values {
            let s = match *v {
                RuntimeParamValue::Bool(b) | RuntimeParamValue::Trigger(b) => {
                    if b {
                        1.0
                    } else {
                        0.0
                    }
                }
                RuntimeParamValue::Int(i) => i as f32,
                RuntimeParamValue::Float { current, .. } => current,
            };
            out.push(s);
        }
    }
}
