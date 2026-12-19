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

struct SvgBuildState {
    active_cmd: Option<char>,
    cur: [f32; 2],
    subpath_start: [f32; 2],
}

/// Parses an SVG path `d` string into absolute [`UiVectorPathCmd`] instructions.
///
/// Note: `Z`/`z` resets the cursor to the subpath start and clears `active_cmd` so the next
/// subpath must begin with an explicit command letter rather than bare coordinates.
pub fn parse_svg_path(d: &str) -> Result<Vec<UiVectorPathCmd>, UiVectorParseError> {
    let mut parser = SvgCursor {
        bytes: d.as_bytes(),
        pos: 0,
    };
    let mut out = Vec::new();
    let mut state = SvgBuildState {
        active_cmd: None,
        cur: [0.0_f32, 0.0_f32],
        subpath_start: [0.0_f32, 0.0_f32],
    };

    while parser.skip_separators() {
        if out.len() >= MAX_SVG_PATH_COMMANDS {
            return Err(UiVectorParseError::TooManyCommands {
                limit: MAX_SVG_PATH_COMMANDS,
            });
        }
        let cmd = next_svg_command(&mut parser, &mut state)?;
        dispatch_svg_command(cmd, &mut parser, &mut state, &mut out)?;
    }
    Ok(out)
}

fn next_svg_command(
    parser: &mut SvgCursor<'_>,
    state: &mut SvgBuildState,
) -> Result<char, UiVectorParseError> {
    if let Some(b) = parser.peek_byte()
        && b.is_ascii_alphabetic()
    {
        parser.pos += 1;
        let c = b as char;
        state.active_cmd = Some(c);
        return Ok(c);
    }
    if let Some(prev) = state.active_cmd {
        return Ok(match prev {
            'M' => 'L',
            'm' => 'l',
            other => other,
        });
    }
    Err(UiVectorParseError::InvalidNumber { offset: parser.pos })
}

fn dispatch_svg_command(
    cmd: char,
    parser: &mut SvgCursor<'_>,
    state: &mut SvgBuildState,
    out: &mut Vec<UiVectorPathCmd>,
) -> Result<(), UiVectorParseError> {
    match cmd {
        'M' | 'm' => {
            let pt = parser.read_pair()?;
            let abs = if cmd == 'm' { add(state.cur, pt) } else { pt };
            out.push(UiVectorPathCmd::MoveTo(abs));
            state.cur = abs;
            state.subpath_start = abs;
            state.active_cmd = Some(if cmd == 'm' { 'l' } else { 'L' });
        }
        'L' | 'l' => {
            let pt = parser.read_pair()?;
            let abs = if cmd == 'l' { add(state.cur, pt) } else { pt };
            out.push(UiVectorPathCmd::LineTo(abs));
            state.cur = abs;
        }
        'H' | 'h' => {
            let x = parser.read_f32()?;
            let abs_x = if cmd == 'h' { state.cur[0] + x } else { x };
            state.cur = [abs_x, state.cur[1]];
            out.push(UiVectorPathCmd::LineTo(state.cur));
        }
        'V' | 'v' => {
            let y = parser.read_f32()?;
            let abs_y = if cmd == 'v' { state.cur[1] + y } else { y };
            state.cur = [state.cur[0], abs_y];
            out.push(UiVectorPathCmd::LineTo(state.cur));
        }
        'Q' | 'q' => {
            let c = parser.read_pair()?;
            let to = parser.read_pair()?;
            let (ctrl, end) = if cmd == 'q' {
                (add(state.cur, c), add(state.cur, to))
            } else {
                (c, to)
            };
            out.push(UiVectorPathCmd::QuadTo { ctrl, to: end });
            state.cur = end;
        }
        'C' | 'c' => {
            let c1 = parser.read_pair()?;
            let c2 = parser.read_pair()?;
            let to = parser.read_pair()?;
            let (ctrl1, ctrl2, end) = if cmd == 'c' {
                (add(state.cur, c1), add(state.cur, c2), add(state.cur, to))
            } else {
                (c1, c2, to)
            };
            out.push(UiVectorPathCmd::CubicTo {
                ctrl1,
                ctrl2,
                to: end,
            });
            state.cur = end;
        }
        'Z' | 'z' => {
            out.push(UiVectorPathCmd::Close);
            state.cur = state.subpath_start;
            state.active_cmd = None;
        }
        unsupported => return Err(UiVectorParseError::UnsupportedCommand(unsupported)),
    }
    Ok(())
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
