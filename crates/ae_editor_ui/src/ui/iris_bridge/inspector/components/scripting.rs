// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Script Inspector Component Cards Module
//!
//! Exports declarative inspector cards and reference pickers for [`ae_plugin_api::ScriptStack`]
//! and [`ae_plugin_api::ScriptTag`] alongside `.aedata` shared value editors.

pub mod entity_picker;
pub mod paused_fields;
pub mod schema_fields;
pub mod script_tag;
pub mod stack_card;

pub(crate) use entity_picker::draw_entity_guid_selector;
pub use script_tag::draw_script_tag_card;
pub use stack_card::{ScriptStackUiContext, draw_script_stack_card};
