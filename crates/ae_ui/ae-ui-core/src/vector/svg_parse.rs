// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic SVG path data (`d` attribute) parser supporting `M/m`, `L/l`, `H/h`, `V/v`,
//! `Q/q`, `C/c`, and `Z/z` commands into [`UiVectorPathCmd`].

use ae_plugin_api::UiVectorPathCmd;
use std::fmt;

/// Hard upper bound on emitted vector commands to prevent denial-of-service from malformed SVG input.
pub const MAX_SVG_PATH_COMMANDS: usize = 8192;

/// Structured failure returned by [`parse_svg_path`] on malformed path syntax.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiVectorParseError {
    /// Encountered an unsupported or unrecognized command letter.
    UnsupportedCommand(char),
    /// Missing required numeric coordinate for the active command.
    MissingCoordinate {
        /// Byte offset inside the SVG path string.
        offset: usize,
    },
    /// Token could not be parsed as a finite `f32`.
    InvalidNumber {
        /// Byte offset inside the SVG path string.
        offset: usize,
    },
    /// Path command count exceeded [`MAX_SVG_PATH_COMMANDS`].
    TooManyCommands {
        /// Maximum allowed command limit.
        limit: usize,
    },
}

impl fmt::Display for UiVectorParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedCommand(c) => write!(f, "unsupported SVG path command '{c}'"),
            Self::MissingCoordinate { offset } => {
                write!(f, "missing SVG path coordinate at byte {offset}")
            }
            Self::InvalidNumber { offset } => {
                write!(f, "invalid SVG path number at byte {offset}")
            }
            Self::TooManyCommands { limit } => {
                write!(f, "SVG path exceeded command limit of {limit}")
            }
        }
    }
}

impl std::error::Error for UiVectorParseError {}

/// Parses an SVG path `d` string into absolute [`UiVectorPathCmd`] instructions.
pub fn parse_svg_path(d: &str) -> Result<Vec<UiVectorPathCmd>, UiVectorParseError> {
    let mut parser = SvgCursor {
        bytes: d.as_bytes(),
        pos: 0,
    };
    let mut out = Vec::new();
    let mut active_cmd: Option<char> = None;
    let mut cur = [0.0_f32, 0.0_f32];
    let mut subpath_start = [0.0_f32, 0.0_f32];

    while parser.skip_separators() {
        if out.len() >= MAX_SVG_PATH_COMMANDS {
            return Err(UiVectorParseError::TooManyCommands {
                limit: MAX_SVG_PATH_COMMANDS,
            });
        }
        let next = parser.peek_byte();
        let cmd = if let Some(b) = next
            && b.is_ascii_alphabetic()
        {
            parser.pos += 1;
            let c = b as char;
            active_cmd = Some(c);
            c
        } else if let Some(prev) = active_cmd {
            match prev {
                'M' => 'L',
                'm' => 'l',
                other => other,
            }
        } else {
            return Err(UiVectorParseError::InvalidNumber { offset: parser.pos });
        };

        match cmd {
            'M' | 'm' => {
                let pt = parser.read_pair()?;
                let abs = if cmd == 'm' { add(cur, pt) } else { pt };
                out.push(UiVectorPathCmd::MoveTo(abs));
                cur = abs;
                subpath_start = abs;
                active_cmd = Some(if cmd == 'm' { 'l' } else { 'L' });
            }
            'L' | 'l' => {
                let pt = parser.read_pair()?;
                let abs = if cmd == 'l' { add(cur, pt) } else { pt };
                out.push(UiVectorPathCmd::LineTo(abs));
                cur = abs;
            }
            'H' | 'h' => {
                let x = parser.read_f32()?;
                let abs_x = if cmd == 'h' { cur[0] + x } else { x };
                cur = [abs_x, cur[1]];
                out.push(UiVectorPathCmd::LineTo(cur));
            }
            'V' | 'v' => {
                let y = parser.read_f32()?;
                let abs_y = if cmd == 'v' { cur[1] + y } else { y };
                cur = [cur[0], abs_y];
                out.push(UiVectorPathCmd::LineTo(cur));
            }
            'Q' | 'q' => {
                let c = parser.read_pair()?;
                let to = parser.read_pair()?;
                let (abs_c, abs_to) = if cmd == 'q' {
                    (add(cur, c), add(cur, to))
                } else {
                    (c, to)
                };
                out.push(UiVectorPathCmd::QuadTo {
                    ctrl: abs_c,
                    to: abs_to,
                });
                cur = abs_to;
            }
            'C' | 'c' => {
                let c1 = parser.read_pair()?;
                let c2 = parser.read_pair()?;
                let to = parser.read_pair()?;
                let (abs_c1, abs_c2, abs_to) = if cmd == 'c' {
                    (add(cur, c1), add(cur, c2), add(cur, to))
                } else {
                    (c1, c2, to)
                };
                out.push(UiVectorPathCmd::CubicTo {
                    ctrl1: abs_c1,
                    ctrl2: abs_c2,
                    to: abs_to,
                });
                cur = abs_to;
            }
            'Z' | 'z' => {
                out.push(UiVectorPathCmd::Close);
                cur = subpath_start;
                active_cmd = None;
            }
            unsupported => return Err(UiVectorParseError::UnsupportedCommand(unsupported)),
        }
    }
    Ok(out)
}

#[inline]
fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

struct SvgCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl SvgCursor<'_> {
    fn peek_byte(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_separators(&mut self) -> bool {
        while let Some(b) = self.peek_byte() {
            if b.is_ascii_whitespace() || b == b',' {
                self.pos += 1;
            } else {
                return true;
            }
        }
        false
    }

    fn read_pair(&mut self) -> Result<[f32; 2], UiVectorParseError> {
        let x = self.read_f32()?;
        let y = self.read_f32()?;
        Ok([x, y])
    }

    fn read_f32(&mut self) -> Result<f32, UiVectorParseError> {
        if !self.skip_separators() {
            return Err(UiVectorParseError::MissingCoordinate { offset: self.pos });
        }
        let start = self.pos;
        if let Some(b'+' | b'-') = self.peek_byte() {
            self.pos += 1;
        }
        let mut saw_digit = false;
        let mut saw_dot = false;
        while let Some(b) = self.peek_byte() {
            if b.is_ascii_digit() {
                saw_digit = true;
                self.pos += 1;
            } else if b == b'.' && !saw_dot {
                saw_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if saw_digit && let Some(b'e' | b'E') = self.peek_byte() {
            self.pos += 1;
            if let Some(b'+' | b'-') = self.peek_byte() {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while let Some(b) = self.peek_byte() {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.pos == exp_start {
                return Err(UiVectorParseError::InvalidNumber { offset: start });
            }
        }
        if !saw_digit || self.pos == start {
            return Err(UiVectorParseError::InvalidNumber { offset: start });
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| UiVectorParseError::InvalidNumber { offset: start })?;
        let val = slice
            .parse::<f32>()
            .map_err(|_| UiVectorParseError::InvalidNumber { offset: start })?;
        if !val.is_finite() {
            return Err(UiVectorParseError::InvalidNumber { offset: start });
        }
        Ok(val)
    }
}
