// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Asset & Folder Floating Context Menu Builder
//!
//! Renders declarative right-click context menu items for individual assets
//! and directories on [`UiLayer::Popup`] via [`UiScope`].

use super::types::AssetsPanelAction;
use crate::ui::CreateScriptLanguage;
use ae_assets::types::{AssetCategory, AssetItem};
use irisui::prelude::*;
use std::path::{Path, PathBuf};

/// Context menu target in the Asset Browser.
#[derive(Debug, Clone, PartialEq)]
pub enum AssetsContextMenuTarget {
    /// Right-clicked on a specific asset card or row.
    Asset(AssetItem),
    /// Right-clicked on a folder in the sidebar tree or empty content area.
    Folder(PathBuf),
}

/// Resolves the category-specific spawn action label for an asset item.
#[inline]
#[must_use]
fn category_spawn_label(category: AssetCategory) -> &'static str {
    match category {
        AssetCategory::Models3D => "Spawn into 3D Scene",
        AssetCategory::Textures2D => "Spawn as 2D Sprite",
        AssetCategory::Scenes => "Load World Scene",
        AssetCategory::Data => "Edit Data Asset (.aedata)",
        AssetCategory::Scripts => "Open in External Editor",
        _ => "Open / Apply Asset",
    }
}

/// Renders declarative context menu items for an individual [`AssetItem`] into an active menu [`UiScope`].
pub fn render_asset_context_menu_items(
    menu: &mut UiScope<'_>,
    item: &AssetItem,
    actions: &mut Vec<AssetsPanelAction>,
) {
    menu.context_menu_item("Quick Inspect (Space)")
        .on_click(|| actions.push(AssetsPanelAction::OpenInspectModal(item.clone())));

    menu.context_menu_item(category_spawn_label(item.category))
        .on_click(|| {
            actions.push(AssetsPanelAction::SpawnAsset(
                item.path.clone(),
                item.category,
            ))
        });

    menu.context_menu_separator();

    menu.context_menu_item("Rename").on_click(|| {
        actions.push(AssetsPanelAction::OpenRename(
            item.path.clone(),
            item.name.clone(),
            false,
        ))
    });

    menu.context_menu_item("Delete")
        .on_click(|| actions.push(AssetsPanelAction::OpenDelete(item.path.clone())));

    menu.context_menu_separator();

    menu.context_menu_item("Copy File Path")
        .on_click(|| actions.push(AssetsPanelAction::CopyPath(item.path.clone())));

    menu.context_menu_item("Reveal in Explorer")
        .on_click(|| actions.push(AssetsPanelAction::RevealFolder(item.path.clone())));
}

/// Renders declarative context menu items for a directory into an active menu [`UiScope`].
///
/// Offers subfolder creation, pure Rust (WASM) & Rhai script generators, `.aedata` template
/// creation, folder rename/delete, and OS file explorer reveal with zero imperative `let` statements.
pub fn render_folder_context_menu_items(
    menu: &mut UiScope<'_>,
    folder: &Path,
    actions: &mut Vec<AssetsPanelAction>,
) {
    menu.context_menu_item("New Subfolder").on_click(|| {
        actions.push(AssetsPanelAction::OpenCreateSubfolder(folder.to_path_buf()));
    });

    menu.context_menu_separator();

    menu.context_menu_item("Create Rust Script (WASM)")
        .on_click(|| {
            actions.push(AssetsPanelAction::OpenCreateScript(
                folder.to_path_buf(),
                CreateScriptLanguage::Rust,
            ));
        });
    menu.context_menu_item("Create Rhai Script (.rhai)")
        .on_click(|| {
            actions.push(AssetsPanelAction::OpenCreateScript(
                folder.to_path_buf(),
                CreateScriptLanguage::Rhai,
            ));
        });
    menu.context_menu_item("Create Script Data (.aedata)")
        .on_click(|| {
            actions.push(AssetsPanelAction::OpenCreateScriptData(
                folder.to_path_buf(),
            ));
        });

    if folder != Path::new("assets") && !folder.as_os_str().is_empty() {
        menu.context_menu_separator();
        menu.context_menu_item("Rename").on_click(|| {
            actions.push(AssetsPanelAction::OpenRename(
                folder.to_path_buf(),
                folder
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("assets")
                    .to_string(),
                true,
            ));
        });
        menu.context_menu_item("Delete Folder")
            .on_click(|| actions.push(AssetsPanelAction::OpenDelete(folder.to_path_buf())));
    }

    menu.context_menu_separator();
    menu.context_menu_item("Reveal in Explorer")
        .on_click(|| actions.push(AssetsPanelAction::RevealFolder(folder.to_path_buf())));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_folder_context_menu_emits_rust_rhai_and_aedata_create_actions() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let folder = Path::new("Scripts");
        let mut actions = Vec::new();

        {
            let mut scope = UiScope::new(&mut tree, root);
            render_folder_context_menu_items(&mut scope, folder, &mut actions);
        }
        assert!(actions.is_empty());

        let rust_tag = UiScope::new(&mut tree, root).tag_for("Create Rust Script (WASM)");
        let rhai_tag = UiScope::new(&mut tree, root).tag_for("Create Rhai Script (.rhai)");
        let data_tag = UiScope::new(&mut tree, root).tag_for("Create Script Data (.aedata)");

        for (tag, expected) in [
            (
                rust_tag,
                AssetsPanelAction::OpenCreateScript(
                    folder.to_path_buf(),
                    CreateScriptLanguage::Rust,
                ),
            ),
            (
                rhai_tag,
                AssetsPanelAction::OpenCreateScript(
                    folder.to_path_buf(),
                    CreateScriptLanguage::Rhai,
                ),
            ),
            (
                data_tag,
                AssetsPanelAction::OpenCreateScriptData(folder.to_path_buf()),
            ),
        ] {
            tree.clear();
            let root = tree.create_root().expect("root node");
            tree.event_state.frame_clicked_tag = Some(tag);
            let mut scope = UiScope::new(&mut tree, root);
            let mut emitted = Vec::new();
            render_folder_context_menu_items(&mut scope, folder, &mut emitted);
            assert_eq!(emitted, vec![expected]);
        }
    }
}
