// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for deterministic text UI asset diff summarization.

use crate::preview::asset_diff::{MAX_LCS_DIFF_LINES, UiDiffLineKind, compute_text_diff_summary};

#[test]
fn test_text_diff_summary_exact_counts_identical_and_large_fallback() {
    let before = "line1\nline2\nline3";
    let after = "line1\nline2_mod\nline3\nline4";
    let diff = compute_text_diff_summary(before, after);
    assert!(!diff.is_clean());
    assert_eq!(diff.unchanged_count, 2);
    assert_eq!(diff.removed_count, 1);
    assert_eq!(diff.added_count, 2);
    assert!(
        diff.lines
            .iter()
            .any(|l| l.kind == UiDiffLineKind::Added && l.text == "line4")
    );

    // Identical inputs yield zero changes.
    let same = compute_text_diff_summary(before, before);
    assert!(same.is_clean());
    assert_eq!(same.unchanged_count, 3);

    // Empty inputs stay clean without panicking.
    assert!(compute_text_diff_summary("", "").is_clean());

    // Oversized input (> MAX_LCS_DIFF_LINES) uses positional fallback deterministically.
    let big_a: String = (0..=MAX_LCS_DIFF_LINES)
        .map(|i| format!("row_{i}\n"))
        .collect();
    let mut big_b = big_a.clone();
    big_b.push_str("extra_row\n");
    let big_diff = compute_text_diff_summary(&big_a, &big_b);
    assert_eq!(big_diff.added_count, 1);
    assert_eq!(big_diff.removed_count, 0);
}
