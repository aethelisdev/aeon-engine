// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standalone entry point building the out-of-core UI Widget Gallery showcase stream.

use ui_widget_gallery::build_gallery_draw_stream;

fn main() {
    let stream = build_gallery_draw_stream();
    log::info!(
        "Built UI Widget Gallery showcase stream with {} draw items",
        stream.items.len()
    );
}
