// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe recursive-descent binding expression parser and evaluator ([`UiBindingExpr`]) with
//! bounded recursion depth and zero `NaN` or divide-by-zero panics.

use super::diagnostics::UiBindingError;
use ae_ui_core::reflection::UiPropertyValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_EXPR_DEPTH: usize = 32;

/// Parsed AST node for declarative binding expressions (`"x * 100.0"`, `"x >= 0.5 ? 1.0 : 0.0"`).
///
/// Bound value is referenced as variable `x` (or `value`), plus optional additional numeric
/// literals and functions (`min`, `max`, `clamp`, `abs`, `round`, `floor`, `ceil`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiExprNode {
    /// Constant numeric literal (`f64`).
    Number(f64),
    /// Constant boolean literal.
    Bool(bool),
    /// Primary input variable (`x` or `value`) or named variable token.
    Var(String),
    /// Logical negation (`!expr`) or arithmetic unary minus (`-expr`).
    Unary {
        /// Unary operator kind.
        op: UiUnaryOp,
        /// Inner operand node.
        operand: Box<UiExprNode>,
    },
    /// Binary arithmetic, comparison, or boolean operator.
    Binary {
        /// Binary operator kind.
        op: UiBinaryOp,
        /// Left-hand side operand.
        left: Box<UiExprNode>,
        /// Right-hand side operand.
        right: Box<UiExprNode>,
    },
    /// Ternary conditional (`cond ? then_branch : else_branch`).
    Ternary {
        /// Boolean condition expression.
        cond: Box<UiExprNode>,
        /// Expression evaluated when `cond` is truthy.
        when_true: Box<UiExprNode>,
        /// Expression evaluated when `cond` is falsy.
        when_false: Box<UiExprNode>,
    },
    /// Built-in pure math call (`min`, `max`, `clamp`, `abs`, `round`, `floor`, `ceil`).
    Call {
        /// Canonical lowercase math function identifier.
        func: String,
        /// Evaluated argument nodes.
        args: Vec<UiExprNode>,
    },
}

/// Unary operator supported inside [`UiBindingExpr`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiUnaryOp {
    /// Arithmetic negation (`-x`).
    Neg,
    /// Boolean logical NOT (`!x`).
    Not,
}

/// Binary operator supported inside [`UiBindingExpr`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiBinaryOp {
    /// Addition (`+`).
    Add,
    /// Subtraction (`-`).
    Sub,
    /// Multiplication (`*`).
    Mul,
    /// Guarded division (`/`, rejects divisor near zero cleanly).
    Div,
    /// Numeric equality within epsilon (`==`).
    Eq,
    /// Numeric inequality (`!=`).
    Ne,
    /// Less-than comparison (`<`).
    Lt,
    /// Less-than-or-equal comparison (`<=`).
    Le,
    /// Greater-than comparison (`>`).
    Gt,
    /// Greater-than-or-equal comparison (`>=`).
    Ge,
    /// Logical conjunction (`&&`).
    And,
    /// Logical disjunction (`||`).
    Or,
}

/// Pre-parsed deterministic binding expression evaluated in $O(\text{nodes})$ with bounded
/// recursion depth and zero `NaN`/divide-by-zero panics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiBindingExpr {
    source: String,
    root: UiExprNode,
}

impl UiBindingExpr {
    /// Parses `source` into an expression AST, rejecting malformed tokens or excessive depth.
    pub fn parse(source: &str) -> Result<Self, UiBindingError> {
        let tokens = tokenize_expr(source)?;
        let mut parser = ExprParser {
            source,
            tokens: &tokens,
            pos: 0,
        };
        let root = parser.parse_ternary(0)?;
        if parser.pos < parser.tokens.len() {
            return Err(UiBindingError::InvalidExpression {
                source: source.to_string(),
                reason: "unexpected trailing tokens in expression",
            });
        }
        Ok(Self {
            source: source.trim().to_string(),
            root,
        })
    }

    /// Returns original expression source text.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Evaluates the expression with `input` bound to `x` / `value` (plus optional extra vars).
    pub fn eval(
        &self,
        input: &UiPropertyValue,
        extra_vars: Option<&BTreeMap<String, UiPropertyValue>>,
    ) -> Result<UiPropertyValue, UiBindingError> {
        let val = eval_node(&self.root, input, extra_vars, 0)?;
        match val {
            EvalVal::Num(n) => {
                if !n.is_finite() {
                    return Err(UiBindingError::ConversionError {
                        detail: format!("expression '{}' produced non-finite number", self.source),
                    });
                }
                if matches!(input, UiPropertyValue::Int(_)) && (n - n.trunc()).abs() <= 1e-6 {
                    Ok(UiPropertyValue::Int(n.round() as i64))
                } else {
                    Ok(UiPropertyValue::Float(n as f32))
                }
            }
            EvalVal::Bool(b) => Ok(UiPropertyValue::Bool(b)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum ExprToken {
    Num(f64),
    Bool(bool),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Bang,
    EqEq,
    BangEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Question,
    Colon,
    Comma,
    LParen,
    RParen,
}

fn tokenize_expr(source: &str) -> Result<Vec<ExprToken>, UiBindingError> {
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut tokens = Vec::new();
    while i < bytes.len() {
        let ch = bytes[i];
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if ch.is_ascii_digit()
            || (ch == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let num: f64 =
                source[start..i]
                    .parse()
                    .map_err(|_| UiBindingError::InvalidExpression {
                        source: source.to_string(),
                        reason: "invalid numeric literal",
                    })?;
            tokens.push(ExprToken::Num(num));
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &source[start..i];
            match ident {
                "true" => tokens.push(ExprToken::Bool(true)),
                "false" => tokens.push(ExprToken::Bool(false)),
                _ => tokens.push(ExprToken::Ident(ident.to_string())),
            }
            continue;
        }
        let next = bytes.get(i + 1).copied();
        let (tok, step) = match (ch, next) {
            (b'=', Some(b'=')) => (ExprToken::EqEq, 2),
            (b'!', Some(b'=')) => (ExprToken::BangEq, 2),
            (b'<', Some(b'=')) => (ExprToken::Le, 2),
            (b'>', Some(b'=')) => (ExprToken::Ge, 2),
            (b'&', Some(b'&')) => (ExprToken::AndAnd, 2),
            (b'|', Some(b'|')) => (ExprToken::OrOr, 2),
            (b'+', _) => (ExprToken::Plus, 1),
            (b'-', _) => (ExprToken::Minus, 1),
            (b'*', _) => (ExprToken::Star, 1),
            (b'/', _) => (ExprToken::Slash, 1),
            (b'!', _) => (ExprToken::Bang, 1),
            (b'<', _) => (ExprToken::Lt, 1),
            (b'>', _) => (ExprToken::Gt, 1),
            (b'?', _) => (ExprToken::Question, 1),
            (b':', _) => (ExprToken::Colon, 1),
            (b',', _) => (ExprToken::Comma, 1),
            (b'(', _) => (ExprToken::LParen, 1),
            (b')', _) => (ExprToken::RParen, 1),
            _ => {
                return Err(UiBindingError::InvalidExpression {
                    source: source.to_string(),
                    reason: "unsupported character in expression",
                });
            }
        };
        tokens.push(tok);
        i += step;
    }
    if tokens.is_empty() {
        return Err(UiBindingError::InvalidExpression {
            source: source.to_string(),
            reason: "empty expression",
        });
    }
    Ok(tokens)
}

struct ExprParser<'a> {
    source: &'a str,
    tokens: &'a [ExprToken],
    pos: usize,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&ExprToken> {
        self.tokens.get(self.pos)
    }

    fn bump(&mut self) -> Option<ExprToken> {
        let tok = self.tokens.get(self.pos).cloned();
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn err(&self, reason: &'static str) -> UiBindingError {
        UiBindingError::InvalidExpression {
            source: self.source.to_string(),
            reason,
        }
    }

    fn parse_ternary(&mut self, depth: usize) -> Result<UiExprNode, UiBindingError> {
        if depth > MAX_EXPR_DEPTH {
            return Err(self.err("expression nesting exceeds MAX_EXPR_DEPTH"));
        }
        let cond = self.parse_or(depth + 1)?;
        if matches!(self.peek(), Some(ExprToken::Question)) {
            let _ = self.bump();
            let when_true = self.parse_ternary(depth + 1)?;
            if !matches!(self.bump(), Some(ExprToken::Colon)) {
                return Err(self.err("expected ':' in ternary expression"));
            }
            let when_false = self.parse_ternary(depth + 1)?;
            return Ok(UiExprNode::Ternary {
                cond: Box::new(cond),
                when_true: Box::new(when_true),
                when_false: Box::new(when_false),
            });
        }
        Ok(cond)
    }

    fn parse_or(&mut self, depth: usize) -> Result<UiExprNode, UiBindingError> {
        let mut lhs = self.parse_and(depth)?;
        while matches!(self.peek(), Some(ExprToken::OrOr)) {
            let _ = self.bump();
            let rhs = self.parse_and(depth)?;
            lhs = UiExprNode::Binary {
                op: UiBinaryOp::Or,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self, depth: usize) -> Result<UiExprNode, UiBindingError> {
        let mut lhs = self.parse_cmp(depth)?;
        while matches!(self.peek(), Some(ExprToken::AndAnd)) {
            let _ = self.bump();
            let rhs = self.parse_cmp(depth)?;
            lhs = UiExprNode::Binary {
                op: UiBinaryOp::And,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self, depth: usize) -> Result<UiExprNode, UiBindingError> {
        let mut lhs = self.parse_add(depth)?;
        while let Some(op) = match self.peek() {
            Some(ExprToken::EqEq) => Some(UiBinaryOp::Eq),
            Some(ExprToken::BangEq) => Some(UiBinaryOp::Ne),
            Some(ExprToken::Lt) => Some(UiBinaryOp::Lt),
            Some(ExprToken::Le) => Some(UiBinaryOp::Le),
            Some(ExprToken::Gt) => Some(UiBinaryOp::Gt),
            Some(ExprToken::Ge) => Some(UiBinaryOp::Ge),
            _ => None,
        } {
            let _ = self.bump();
            let rhs = self.parse_add(depth)?;
            lhs = UiExprNode::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self, depth: usize) -> Result<UiExprNode, UiBindingError> {
        let mut lhs = self.parse_mul(depth)?;
        while let Some(op) = match self.peek() {
            Some(ExprToken::Plus) => Some(UiBinaryOp::Add),
            Some(ExprToken::Minus) => Some(UiBinaryOp::Sub),
            _ => None,
        } {
            let _ = self.bump();
            let rhs = self.parse_mul(depth)?;
            lhs = UiExprNode::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self, depth: usize) -> Result<UiExprNode, UiBindingError> {
        let mut lhs = self.parse_unary(depth)?;
        while let Some(op) = match self.peek() {
            Some(ExprToken::Star) => Some(UiBinaryOp::Mul),
            Some(ExprToken::Slash) => Some(UiBinaryOp::Div),
            _ => None,
        } {
            let _ = self.bump();
            let rhs = self.parse_unary(depth)?;
            lhs = UiExprNode::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<UiExprNode, UiBindingError> {
        if depth > MAX_EXPR_DEPTH {
            return Err(self.err("expression nesting exceeds MAX_EXPR_DEPTH"));
        }
        match self.peek() {
            Some(ExprToken::Minus) => {
                let _ = self.bump();
                Ok(UiExprNode::Unary {
                    op: UiUnaryOp::Neg,
                    operand: Box::new(self.parse_unary(depth + 1)?),
                })
            }
            Some(ExprToken::Bang) => {
                let _ = self.bump();
                Ok(UiExprNode::Unary {
                    op: UiUnaryOp::Not,
                    operand: Box::new(self.parse_unary(depth + 1)?),
                })
            }
            _ => self.parse_primary(depth + 1),
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Result<UiExprNode, UiBindingError> {
        match self.bump() {
            Some(ExprToken::Num(n)) => Ok(UiExprNode::Number(n)),
            Some(ExprToken::Bool(b)) => Ok(UiExprNode::Bool(b)),
            Some(ExprToken::Ident(name)) => {
                if !matches!(self.peek(), Some(ExprToken::LParen)) {
                    return Ok(UiExprNode::Var(name));
                }
                let _ = self.bump();
                let mut args = Vec::new();
                if !matches!(self.peek(), Some(ExprToken::RParen)) {
                    loop {
                        args.push(self.parse_ternary(depth + 1)?);
                        match self.peek() {
                            Some(ExprToken::Comma) => {
                                let _ = self.bump();
                            }
                            Some(ExprToken::RParen) => break,
                            _ => return Err(self.err("expected ',' or ')' in function call")),
                        }
                    }
                }
                let _ = self.bump();
                Ok(UiExprNode::Call { func: name, args })
            }
            Some(ExprToken::LParen) => {
                let inner = self.parse_ternary(depth + 1)?;
                if !matches!(self.bump(), Some(ExprToken::RParen)) {
                    return Err(self.err("missing closing ')'"));
                }
                Ok(inner)
            }
            _ => Err(self.err("unexpected token in expression")),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum EvalVal {
    Num(f64),
    Bool(bool),
}

impl EvalVal {
    fn as_num(self) -> Result<f64, UiBindingError> {
        match self {
            Self::Num(n) if n.is_finite() => Ok(n),
            Self::Bool(b) => Ok(if b { 1.0 } else { 0.0 }),
            Self::Num(_) => Err(UiBindingError::ConversionError {
                detail: "non-finite number in expression".to_string(),
            }),
        }
    }

    fn as_bool(self) -> bool {
        match self {
            Self::Bool(b) => b,
            Self::Num(n) => n.is_finite() && n.abs() > 1e-9,
        }
    }
}

fn eval_node(
    node: &UiExprNode,
    input: &UiPropertyValue,
    extra: Option<&BTreeMap<String, UiPropertyValue>>,
    depth: usize,
) -> Result<EvalVal, UiBindingError> {
    if depth > MAX_EXPR_DEPTH {
        return Err(UiBindingError::ConversionError {
            detail: "expression evaluation exceeded MAX_EXPR_DEPTH".to_string(),
        });
    }
    match node {
        UiExprNode::Number(n) => Ok(EvalVal::Num(*n)),
        UiExprNode::Bool(b) => Ok(EvalVal::Bool(*b)),
        UiExprNode::Var(name) => resolve_var(name, input, extra),
        UiExprNode::Unary { op, operand } => {
            let v = eval_node(operand, input, extra, depth + 1)?;
            match op {
                UiUnaryOp::Neg => Ok(EvalVal::Num(-v.as_num()?)),
                UiUnaryOp::Not => Ok(EvalVal::Bool(!v.as_bool())),
            }
        }
        UiExprNode::Binary { op, left, right } => {
            let l = eval_node(left, input, extra, depth + 1)?;
            let r = eval_node(right, input, extra, depth + 1)?;
            eval_binary(*op, l, r)
        }
        UiExprNode::Ternary {
            cond,
            when_true,
            when_false,
        } => {
            let c = eval_node(cond, input, extra, depth + 1)?;
            if c.as_bool() {
                eval_node(when_true, input, extra, depth + 1)
            } else {
                eval_node(when_false, input, extra, depth + 1)
            }
        }
        UiExprNode::Call { func, args } => eval_call(func, args, input, extra, depth + 1),
    }
}

fn resolve_var(
    name: &str,
    input: &UiPropertyValue,
    extra: Option<&BTreeMap<String, UiPropertyValue>>,
) -> Result<EvalVal, UiBindingError> {
    let val = if name == "x" || name == "value" {
        input
    } else if let Some(found) = extra.and_then(|m| m.get(name)) {
        found
    } else {
        return Err(UiBindingError::ConversionError {
            detail: format!("unknown expression variable '{name}'"),
        });
    };
    match val {
        UiPropertyValue::Float(f) if f.is_finite() => Ok(EvalVal::Num(f64::from(*f))),
        UiPropertyValue::Int(i) => Ok(EvalVal::Num(*i as f64)),
        UiPropertyValue::Bool(b) => Ok(EvalVal::Bool(*b)),
        other => Err(UiBindingError::ConversionError {
            detail: format!(
                "expression expected Float, Int, or Bool, found {:?}",
                other.kind()
            ),
        }),
    }
}

fn eval_binary(op: UiBinaryOp, l: EvalVal, r: EvalVal) -> Result<EvalVal, UiBindingError> {
    match op {
        UiBinaryOp::And => Ok(EvalVal::Bool(l.as_bool() && r.as_bool())),
        UiBinaryOp::Or => Ok(EvalVal::Bool(l.as_bool() || r.as_bool())),
        UiBinaryOp::Add => Ok(EvalVal::Num(l.as_num()? + r.as_num()?)),
        UiBinaryOp::Sub => Ok(EvalVal::Num(l.as_num()? - r.as_num()?)),
        UiBinaryOp::Mul => Ok(EvalVal::Num(l.as_num()? * r.as_num()?)),
        UiBinaryOp::Div => {
            let rhs = r.as_num()?;
            if rhs.abs() <= 1e-12 {
                return Err(UiBindingError::ConversionError {
                    detail: "division by zero in binding expression".to_string(),
                });
            }
            Ok(EvalVal::Num(l.as_num()? / rhs))
        }
        UiBinaryOp::Eq => Ok(EvalVal::Bool((l.as_num()? - r.as_num()?).abs() <= 1e-5)),
        UiBinaryOp::Ne => Ok(EvalVal::Bool((l.as_num()? - r.as_num()?).abs() > 1e-5)),
        UiBinaryOp::Lt => Ok(EvalVal::Bool(l.as_num()? < r.as_num()?)),
        UiBinaryOp::Le => Ok(EvalVal::Bool(l.as_num()? <= r.as_num()?)),
        UiBinaryOp::Gt => Ok(EvalVal::Bool(l.as_num()? > r.as_num()?)),
        UiBinaryOp::Ge => Ok(EvalVal::Bool(l.as_num()? >= r.as_num()?)),
    }
}

fn eval_call(
    func: &str,
    args: &[UiExprNode],
    input: &UiPropertyValue,
    extra: Option<&BTreeMap<String, UiPropertyValue>>,
    depth: usize,
) -> Result<EvalVal, UiBindingError> {
    let mut vals = Vec::with_capacity(args.len());
    for arg in args {
        vals.push(eval_node(arg, input, extra, depth + 1)?.as_num()?);
    }
    match (func, vals.as_slice()) {
        ("abs", [a]) => Ok(EvalVal::Num(a.abs())),
        ("round", [a]) => Ok(EvalVal::Num(a.round())),
        ("floor", [a]) => Ok(EvalVal::Num(a.floor())),
        ("ceil", [a]) => Ok(EvalVal::Num(a.ceil())),
        ("min", [a, b]) => Ok(EvalVal::Num(a.min(*b))),
        ("max", [a, b]) => Ok(EvalVal::Num(a.max(*b))),
        ("clamp", [x, a, b]) => {
            let lo = a.min(*b);
            let hi = a.max(*b);
            Ok(EvalVal::Num(x.clamp(lo, hi)))
        }
        _ => Err(UiBindingError::ConversionError {
            detail: format!(
                "unknown function '{func}' or wrong arg count {}",
                vals.len()
            ),
        }),
    }
}
