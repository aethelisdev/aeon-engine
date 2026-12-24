// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Glyph atlases, MSDF generation, paragraph shaping, bundled fonts, and curved/ruby text layout.

pub mod dyslexia_font;
pub(crate) mod glyph_atlas_host;
pub mod glyph_cache;
pub mod msdf_generator;
pub mod text_advanced_shape;
pub(crate) mod text_bidi_order;
pub mod text_layout_cache;
pub mod text_measurer;
pub(crate) mod text_plan_ops;
