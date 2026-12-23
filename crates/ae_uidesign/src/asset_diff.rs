// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic line-level visual diff summary for text-based UI assets (`.aeuitree`,
//! `.aeuitemplate`, `.aeuistyle`, `.aeuitheme`, `.aeuianim`, `.aeuiflow`, `.aeuiaction`,
//! `.aeuiloc`).

/// Maximum lines per input evaluated via exact LCS before falling back to bounded index diffing.
pub const MAX_LCS_DIFF_LINES: usize = 512;

/// Change classification of one line inside a [`UiTextDiffReport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiDiffLineKind {
    /// Identical line preserved between `before` and `after`.
    Context,
    /// Line present only in `after`.
    Added,
    /// Line present only in `before`.
    Removed,
}

/// One formatted entry inside [`UiTextDiffReport::lines`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiDiffLine {
    /// Classification (`Context`, `Added`, or `Removed`).
    pub kind: UiDiffLineKind,
    /// Line text without trailing newline.
    pub text: String,
}

/// Summarized line diff ready for UI diff preview rendering and automated checks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiTextDiffReport {
    /// Ordered diff entries.
    pub lines: Vec<UiDiffLine>,
    /// Number of [`UiDiffLineKind::Added`] entries.
    pub added_count: usize,
    /// Number of [`UiDiffLineKind::Removed`] entries.
    pub removed_count: usize,
    /// Number of [`UiDiffLineKind::Context`] entries.
    pub unchanged_count: usize,
}

impl UiTextDiffReport {
    /// Returns `true` when `before` and `after` contain zero added or removed lines.
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        self.added_count == 0 && self.removed_count == 0
    }
}

/// Computes a deterministic diff summary comparing `before` and `after` line by line.
///
/// Uses exact dynamic-programming LCS up to [`MAX_LCS_DIFF_LINES`] per side and falls back
/// cleanly to positional comparison for oversized files to prevent quadratic memory spikes.
#[must_use]
pub fn compute_text_diff_summary(before: &str, after: &str) -> UiTextDiffReport {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();

    let raw_lines = if a.len() <= MAX_LCS_DIFF_LINES && b.len() <= MAX_LCS_DIFF_LINES {
        compute_lcs_diff(&a, &b)
    } else {
        compute_positional_diff(&a, &b)
    };

    let mut report = UiTextDiffReport::default();
    for line in raw_lines {
        match line.kind {
            UiDiffLineKind::Context => report.unchanged_count += 1,
            UiDiffLineKind::Added => report.added_count += 1,
            UiDiffLineKind::Removed => report.removed_count += 1,
        }
        report.lines.push(line);
    }
    report
}

fn compute_lcs_diff(a: &[&str], b: &[&str]) -> Vec<UiDiffLine> {
    let rows = a.len() + 1;
    let cols = b.len() + 1;
    let mut dp = vec![0_usize; rows * cols];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            dp[i * cols + j] = if a[i] == b[j] {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
        }
    }

    let mut out = Vec::with_capacity(a.len() + b.len());
    let mut i = 0_usize;
    let mut j = 0_usize;
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push(UiDiffLine {
                kind: UiDiffLineKind::Context,
                text: a[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            out.push(UiDiffLine {
                kind: UiDiffLineKind::Removed,
                text: a[i].to_string(),
            });
            i += 1;
        } else {
            out.push(UiDiffLine {
                kind: UiDiffLineKind::Added,
                text: b[j].to_string(),
            });
            j += 1;
        }
    }
    for &rem in &a[i..] {
        out.push(UiDiffLine {
            kind: UiDiffLineKind::Removed,
            text: rem.to_string(),
        });
    }
    for &add in &b[j..] {
        out.push(UiDiffLine {
            kind: UiDiffLineKind::Added,
            text: add.to_string(),
        });
    }
    out
}

fn compute_positional_diff(a: &[&str], b: &[&str]) -> Vec<UiDiffLine> {
    let max_len = a.len().max(b.len());
    let mut out = Vec::with_capacity(max_len);
    for idx in 0..max_len {
        match (a.get(idx), b.get(idx)) {
            (Some(&la), Some(&lb)) if la == lb => out.push(UiDiffLine {
                kind: UiDiffLineKind::Context,
                text: la.to_string(),
            }),
            (Some(&la), Some(&lb)) => {
                out.push(UiDiffLine {
                    kind: UiDiffLineKind::Removed,
                    text: la.to_string(),
                });
                out.push(UiDiffLine {
                    kind: UiDiffLineKind::Added,
                    text: lb.to_string(),
                });
            }
            (Some(&la), None) => out.push(UiDiffLine {
                kind: UiDiffLineKind::Removed,
                text: la.to_string(),
            }),
            (None, Some(&lb)) => out.push(UiDiffLine {
                kind: UiDiffLineKind::Added,
                text: lb.to_string(),
            }),
            (None, None) => {}
        }
    }
    out
}
