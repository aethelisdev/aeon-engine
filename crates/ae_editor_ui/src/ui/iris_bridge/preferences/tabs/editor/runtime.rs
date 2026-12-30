// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Runtime Preferences Card
//!
//! Renders engine hot-reload and live editor runtime execution settings
//! declaratively using [`UiScope`].

use irisui::prelude::*;

/// Builds the Runtime settings card declaratively using [`UiScope`].
pub fn build_runtime_card(scope: &mut UiScope<'_>, enable_live_updates: &mut bool) {
    scope.collapsing_section(
        "editor_runtime",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_GEAR)),
        "Runtime Settings",
        true,
        |body| {
            body.checkbox(
                "Enable Live Editor Updates (Hot Reload)",
                enable_live_updates,
            );
        },
    );
}
