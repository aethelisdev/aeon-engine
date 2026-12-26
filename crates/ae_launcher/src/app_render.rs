// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Launcher Draw Command & Hover Collector
//!
//! Traverses a laid-out [`UiTree`] to emit GPU quads, icon texture quads, and text sections,
//! dynamically resolving `hover_background` and `hover_border` overrides from the active
//! pointer hit target without mutating node styles.

use irisui::core::color::Color;
use irisui::core::geometry::Rect;
use irisui::core::id::WidgetId;
use irisui::core::tree::UiTree;
use irisui::text::TextSection;
use irisui::wgpu_backend::{DrawCommandList, QuadInstance, TextureQuadInstance};

/// Collects quads, icon texture quads, and aligned text sections from `node_id` downward.
///
/// Applies `hover_background` and `hover_border` when the node matches `hovered_id` or a
/// non-zero `hovered_tag`, evaluating visibility after overrides so transparent caption
/// controls (e.g., minimize, maximize, close) highlight immediately on hover.
pub(crate) fn populate_commands_and_text<'a>(
    tree: &'a UiTree,
    node_id: WidgetId,
    hovered_id: Option<WidgetId>,
    hovered_tag: Option<u64>,
    cmd_list: &mut DrawCommandList,
    sections: &mut Vec<TextSection<'a>>,
) {
    let Some(node) = tree.get(node_id) else {
        return;
    };

    let is_hovered = (hovered_id.is_some() && hovered_id == Some(node_id))
        || (node.tag != 0 && hovered_tag == Some(node.tag));

    let rect = node.computed_rect;
    if rect.width > 0.0 && rect.height > 0.0 {
        let mut effective_style = node.style;
        if is_hovered {
            if let Some(hover_bg) = node.style.hover_background {
                effective_style.background_color = hover_bg;
            }
            if let Some(hover_border) = node.style.hover_border {
                effective_style.border = hover_border;
            }
        }

        let has_border = (effective_style.border.width.top > 0.0
            || effective_style.border.width.bottom > 0.0
            || effective_style.border.width.left > 0.0
            || effective_style.border.width.right > 0.0)
            && effective_style.border.color.a > 0.0;

        if effective_style.background_color.a > 0.0
            || has_border
            || effective_style.box_shadow.is_some()
        {
            cmd_list.push_quad(QuadInstance::from_style(rect, &effective_style, None));
        }

        if let Some(uv) = node.texture_uv {
            let tint = node.texture_tint.unwrap_or(Color::WHITE);
            cmd_list.push_texture_quad(TextureQuadInstance {
                rect: [rect.x, rect.y, rect.width, rect.height],
                uv_rect: uv,
                tint: [tint.r, tint.g, tint.b, tint.a],
                clip_rect: [0.0, 0.0, 0.0, 0.0],
            });
        }

        if let Some(ref text) = node.text {
            // Clip horizontally to the laid-out rect so long paths never bleed over sibling buttons,
            // while adding 2px vertical margin so font ascenders/descenders are not shaved.
            let text_clip = Rect::new(rect.x, rect.y - 2.0, rect.width, rect.height + 4.0);
            sections.push(
                TextSection::new(text, rect)
                    .with_font_size(node.font_size, node.line_height.max(node.font_size * 1.2))
                    .with_color(node.text_color)
                    .with_align(node.text_align)
                    .with_clip(Some(text_clip)),
            );
        }
    }

    for &child_id in &node.children {
        populate_commands_and_text(tree, child_id, hovered_id, hovered_tag, cmd_list, sections);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{ProjectConfig, ProjectRegistry};
    use crate::ui::LauncherUiState;
    use crate::ui::recent_projects::{TAG_PROJECT_REMOVE_BASE, build_recent_projects_view_at};
    use crate::ui::title_bar::{TAG_WINDOW_CLOSE, build_title_bar};
    use irisui::core::geometry::Size;
    use irisui::layout::LayoutEngine;
    use irisui::prelude::UiScope;

    #[test]
    fn test_hover_applies_hover_background_to_transparent_close_button() {
        let mut tree = UiTree::new();
        let mut engine = LayoutEngine::new();
        let root = tree.create_root().expect("root node");
        let state = LauncherUiState::default();

        let _ = build_title_bar(&mut UiScope::new(&mut tree, root), &state);
        engine
            .compute_layout(&mut tree, Size::new(920.0, 580.0))
            .expect("layout must succeed");

        let close_node_id = tree
            .iter()
            .find(|(_, n)| n.name.as_deref() == Some("WindowCloseButton"))
            .map(|(id, _)| id)
            .expect("WindowCloseButton must exist");

        let mut idle_cmds = DrawCommandList::new();
        let mut idle_sections = Vec::new();
        populate_commands_and_text(&tree, root, None, None, &mut idle_cmds, &mut idle_sections);

        let mut hover_cmds = DrawCommandList::new();
        let mut hover_sections = Vec::new();
        populate_commands_and_text(
            &tree,
            root,
            Some(close_node_id),
            Some(TAG_WINDOW_CLOSE),
            &mut hover_cmds,
            &mut hover_sections,
        );

        let red = Color::hex("#e81123").to_linear();
        let is_red = |q: &QuadInstance| {
            (q.color[0] - red.r).abs() < 0.01
                && (q.color[1] - red.g).abs() < 0.01
                && (q.color[2] - red.b).abs() < 0.01
        };
        assert!(
            !idle_cmds.quads.iter().any(is_red),
            "idle close button must not be red"
        );
        assert!(
            hover_cmds.quads.iter().any(is_red),
            "hovered close button must emit red hover quad"
        );
    }

    #[test]
    fn test_nested_remove_button_hover_does_not_highlight_outer_project_card() {
        let mut tree = UiTree::new();
        let mut engine = LayoutEngine::new();
        let root = tree.create_root().expect("root node");
        let state = LauncherUiState::default();
        let mut registry = ProjectRegistry::default();
        registry.recent_projects.push(ProjectConfig {
            name: "Alpha".to_string(),
            path: "/nonexistent/alpha".to_string(),
            dimension_mode: "3D".to_string(),
            last_opened: 100,
            ..Default::default()
        });

        let _ = build_recent_projects_view_at(
            &mut UiScope::new(&mut tree, root),
            &state,
            &registry,
            200,
        );
        engine
            .compute_layout(&mut tree, Size::new(700.0, 540.0))
            .expect("layout must succeed");

        let remove_id = tree
            .iter()
            .find(|(_, n)| n.name.as_deref() == Some("ProjectRemoveButton"))
            .map(|(id, _)| id)
            .expect("ProjectRemoveButton must exist");

        let mut hover_cmds = DrawCommandList::new();
        let mut hover_sections = Vec::new();
        populate_commands_and_text(
            &tree,
            root,
            Some(remove_id),
            Some(TAG_PROJECT_REMOVE_BASE),
            &mut hover_cmds,
            &mut hover_sections,
        );

        let card_hover_bg = Color::hex("#181e2a").to_linear();
        let card_highlighted = hover_cmds.quads.iter().any(|q| {
            (q.color[0] - card_hover_bg.r).abs() < 0.005
                && (q.color[1] - card_hover_bg.g).abs() < 0.005
                && (q.color[2] - card_hover_bg.b).abs() < 0.005
        });
        assert!(
            !card_highlighted,
            "outer ProjectCard must stay calm when hovering ProjectRemoveButton"
        );
        let remove_hover_bg = Color::rgba(0.95, 0.28, 0.30, 0.35).to_linear();
        let remove_highlighted = hover_cmds.quads.iter().any(|q| {
            (q.color[0] - remove_hover_bg.r).abs() < 0.01
                && (q.color[1] - remove_hover_bg.g).abs() < 0.01
                && (q.color[3] - remove_hover_bg.a).abs() < 0.01
        });
        assert!(
            remove_highlighted,
            "ProjectRemoveButton must emit translucent red hover quad"
        );
        let subtitle_clip = hover_sections
            .iter()
            .find(|s| s.text.contains("/nonexistent/alpha"))
            .and_then(|s| s.clip_bounds)
            .expect("CardSubtitle text section must carry horizontal clip bounds");
        let reveal_rect = tree
            .iter()
            .find(|(_, n)| n.name.as_deref() == Some("ProjectRevealButton"))
            .map(|(_, n)| n.computed_rect)
            .expect("ProjectRevealButton must exist");
        assert!(
            subtitle_clip.x + subtitle_clip.width <= reveal_rect.x,
            "subtitle clip ({subtitle_clip:?}) must end before ProjectRevealButton ({reveal_rect:?})"
        );
    }
}
