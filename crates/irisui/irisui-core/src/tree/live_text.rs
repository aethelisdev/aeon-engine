// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # In-Place Retained Live Text Updates (`UiTree`)
//!
//! Provides zero-layout-rebuild live text and color updates for nodes registered under
//! semantic 64-bit tags inside [`UiTree`].

use super::arena::UiTree;
use crate::DirtyFlags;

impl UiTree {
    /// Updates the retained text of the node tagged `tag` in place without mutating layout.
    ///
    /// Marks `DirtyFlags::TEXT` (plus `DirtyFlags::PAINT` when the node has quad primitives)
    /// and records live text (and quad, if applicable) refresh flags only when text changed.
    /// Returns `true` when the text was updated.
    pub fn update_live_text_by_tag(&mut self, tag: u64, text: &str) -> bool {
        self.update_live_text_inner(tag, text, None)
    }

    /// Updates both the retained text and foreground color of the node tagged `tag` in place
    /// without mutating layout.
    ///
    /// Marks `DirtyFlags::TEXT` (plus `DirtyFlags::PAINT` when the node has quad primitives)
    /// only when either text or color changed.
    pub fn update_live_text_colored_by_tag(
        &mut self,
        tag: u64,
        text: &str,
        color: crate::color::Color,
    ) -> bool {
        self.update_live_text_inner(tag, text, Some(color))
    }

    fn update_live_text_inner(
        &mut self,
        tag: u64,
        text: &str,
        color: Option<crate::color::Color>,
    ) -> bool {
        let Some(id) = self.node_tagged(tag).map(|n| n.id) else {
            return false;
        };
        if tag != 0 && self.live_node_tags.insert(tag) {
            self.pending_static_text_sync = true;
        }
        let has_canvas = self.canvas_primitives(id).is_some();
        let Some(node) = self.nodes.get_mut(id) else {
            return false;
        };
        let text_same = node.text.as_deref() == Some(text);
        let color_same = color.is_none_or(|c| node.text_color == c);
        if text_same && color_same {
            return false;
        }
        if !text_same {
            if let Some(existing) = &mut node.text {
                existing.clear();
                existing.push_str(text);
            } else {
                node.text = Some(text.to_owned());
            }
        }
        if let Some(next_color) = color {
            node.text_color = next_color;
        }
        let has_border_quad = node.style.border.color.a > 0.0
            && (node.style.border.width.top > 0.0
                || node.style.border.width.bottom > 0.0
                || node.style.border.width.left > 0.0
                || node.style.border.width.right > 0.0);
        let emits_quad = has_canvas
            || node.style.background_color.a > 0.0
            || node.style.hover_background.is_some()
            || node.style.focus_background.is_some()
            || node.style.box_shadow.is_some()
            || has_border_quad
            || node.texture_uv.is_some()
            || node.external_texture.is_some();
        if emits_quad {
            self.mark_dirty(id, DirtyFlags::PAINT | DirtyFlags::TEXT);
            self.record_live_quad_update();
        } else {
            node.mark_dirty(DirtyFlags::TEXT);
        }
        self.record_live_text_update();
        true
    }
}
