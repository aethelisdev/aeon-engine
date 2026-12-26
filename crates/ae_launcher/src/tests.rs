// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use std::fs;
use std::path::PathBuf;

use crate::project::{
    ProjectConfig, ProjectRegistry, format_relative_age, load_project_config,
    validate_new_project_form,
};
use crate::ui::{LauncherTab, LauncherUiState};

#[test]
fn test_project_config_serialization_roundtrip() {
    let config = ProjectConfig {
        name: "Test2DGame".to_string(),
        path: "/tmp/test_project".to_string(),
        dimension_mode: "2D".to_string(),
        engine_version: "0.10.0".to_string(),
        entry_scene: "scenes/main.aee".to_string(),
        last_opened: 1726000000,
    };

    let json = serde_json::to_string(&config).expect("Serialize failed");
    let deserialized: ProjectConfig = serde_json::from_str(&json).expect("Deserialize failed");

    assert_eq!(config, deserialized);
}

#[test]
fn test_project_registry_add_and_touch() {
    let temp_dir = std::env::temp_dir().join(format!(
        "ae_test_registry_{}_{}",
        std::process::id(),
        line!()
    ));
    let _ = fs::remove_dir_all(&temp_dir);
    let registry_path = temp_dir.join("recent_projects.json");

    let mut registry = ProjectRegistry::default();
    assert!(registry.recent_projects.is_empty());

    let p1 = ProjectConfig {
        name: "ProjectAlpha".to_string(),
        path: "/tmp/alpha".to_string(),
        dimension_mode: "2D".to_string(),
        ..Default::default()
    };

    let p2 = ProjectConfig {
        name: "ProjectBeta".to_string(),
        path: "/tmp/beta".to_string(),
        dimension_mode: "3D".to_string(),
        ..Default::default()
    };

    registry.add_or_touch_in_memory(p1.clone(), 100);
    registry.add_or_touch_in_memory(p2.clone(), 200);
    registry.save_to_path(&registry_path);

    let reloaded = ProjectRegistry::load_from_path(&registry_path);
    assert_eq!(reloaded.recent_projects.len(), 2);
    assert_eq!(reloaded.recent_projects[0].path, "/tmp/beta");

    // Touching p1 moves it to the top
    registry.add_or_touch_in_memory(p1, 300);
    assert_eq!(registry.recent_projects[0].path, "/tmp/alpha");
    assert_eq!(registry.recent_projects.len(), 2);

    registry.remove_in_memory("/tmp/alpha");
    assert_eq!(registry.recent_projects.len(), 1);
    assert_eq!(registry.recent_projects[0].path, "/tmp/beta");

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_format_relative_age_boundaries() {
    assert_eq!(format_relative_age(0, 10_000), "Unknown");
    assert_eq!(format_relative_age(10_500, 10_000), "Just now");
    assert_eq!(format_relative_age(9_980, 10_000), "Just now");
    assert_eq!(format_relative_age(9_700, 10_000), "5m ago");
    assert_eq!(format_relative_age(2_800, 10_000), "2h ago");
    assert_eq!(format_relative_age(100_000, 100_000 + 3 * 86_400), "3d ago");
    assert_eq!(
        format_relative_age(100_000, 100_000 + 2 * 604_800),
        "2w ago"
    );
    assert_eq!(
        format_relative_age(100_000, 100_000 + 4 * 2_592_000),
        "4mo ago"
    );
    assert_eq!(format_relative_age(100_000, 100_000 + 31_536_000), "1y ago");
}

#[test]
fn test_validate_new_project_form_rejects_invalid_and_existing_targets() {
    let temp_dir = std::env::temp_dir().join(format!("ae_test_validate_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();

    assert!(validate_new_project_form("", &temp_dir).is_err());
    assert!(validate_new_project_form("   ", &temp_dir).is_err());
    assert!(validate_new_project_form("../escape", &temp_dir).is_err());
    assert!(validate_new_project_form("a/b", &temp_dir).is_err());
    assert!(validate_new_project_form("a\\b", &temp_dir).is_err());
    assert!(validate_new_project_form("ValidName", &temp_dir.join("missing_parent")).is_err());

    let existing_proj = temp_dir.join("Existing");
    fs::create_dir_all(&existing_proj).unwrap();
    fs::write(existing_proj.join("aeon_project.json"), "{}").unwrap();
    assert!(validate_new_project_form("Existing", &temp_dir).is_err());

    let file_collision = temp_dir.join("FileCollision");
    fs::write(&file_collision, "x").unwrap();
    assert!(validate_new_project_form("FileCollision", &temp_dir).is_err());

    assert_eq!(
        validate_new_project_form("FreshGame", &temp_dir),
        Ok(temp_dir.join("FreshGame"))
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_load_project_config_handles_valid_missing_and_malformed() {
    let temp_dir = std::env::temp_dir().join(format!("ae_test_load_cfg_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();

    assert!(load_project_config(&temp_dir).is_err());

    fs::write(temp_dir.join("aeon_project.json"), "{ not json").unwrap();
    assert!(load_project_config(&temp_dir).is_err());

    let created = ProjectRegistry::create_project("Loadable", &temp_dir, "2D")
        .expect("project creation should succeed");
    let loaded = load_project_config(&PathBuf::from(&created.path))
        .expect("created project manifest must load");
    assert_eq!(loaded.name, "Loadable");
    assert_eq!(loaded.dimension_mode, "2D");
    assert!(loaded.exists_on_disk());

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_create_project_on_disk() {
    let temp_dir = std::env::temp_dir().join(format!("ae_test_proj_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();

    let config_2d = ProjectRegistry::create_project("Sandbox2D", &temp_dir, "2D")
        .expect("Project creation failed");

    assert_eq!(config_2d.name, "Sandbox2D");
    assert_eq!(config_2d.dimension_mode, "2D");
    assert_eq!(
        config_2d.entry_scene,
        ae_world::ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL
    );

    let proj_2d_path = PathBuf::from(&config_2d.path);
    let layout_2d = ae_world::ProjectWorkspaceLayout::new(&proj_2d_path);
    assert!(layout_2d.config_dir().is_dir());
    assert!(layout_2d.content_dir().is_dir());
    assert!(layout_2d.world_dir("MainWorld").join("cells").is_dir());
    assert!(layout_2d.intermediate_dir().is_dir());
    assert!(layout_2d.autosaves_dir().is_dir());
    assert!(layout_2d.logs_dir().is_dir());
    assert!(layout_2d.savegames_dir().is_dir());
    assert!(proj_2d_path.join(&config_2d.entry_scene).is_file());
    let (loaded_2d, _, is_part_2d) =
        ae_world::WorldDocument::load_auto(&proj_2d_path.join(&config_2d.entry_scene), None)
            .expect("2D binary entry world must be valid");
    assert!(is_part_2d);
    assert!(loaded_2d.is_2d);
    assert!(proj_2d_path.join("aeon_project.json").is_file());

    let config_3d = ProjectRegistry::create_project("Sandbox3D", &temp_dir, "3D")
        .expect("Project creation failed");
    assert_eq!(
        config_3d.entry_scene,
        ae_world::ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL
    );
    let proj_3d_path = PathBuf::from(&config_3d.path);
    assert!(proj_3d_path.join(&config_3d.entry_scene).is_file());
    let (loaded_3d, _, is_part_3d) =
        ae_world::WorldDocument::load_auto(&proj_3d_path.join(&config_3d.entry_scene), None)
            .expect("3D binary entry world must be valid");
    assert!(is_part_3d);
    assert!(!loaded_3d.is_2d);

    // Clean up
    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_launcher_ui_state_defaults() {
    let state = LauncherUiState::default();
    assert_eq!(state.active_tab, LauncherTab::RecentProjects);
    assert_eq!(state.selected_mode, "3D");
    assert_eq!(state.new_project_name, "MyNewGame");
    assert!(!state.is_name_focused);
    assert!(!state.cursor_blink_visible);
    assert!(state.status_message.is_none());
}

#[test]
fn test_launcher_focus_and_cursor_blink() {
    let mut state = LauncherUiState::default();
    assert!(!state.is_name_focused);

    // Focusing enables typing and blink
    state.is_name_focused = true;
    state.cursor_blink_visible = true;
    assert!(state.is_name_focused && state.cursor_blink_visible);

    // Unfocusing disables both
    state.is_name_focused = false;
    state.cursor_blink_visible = false;
    assert!(!state.is_name_focused);
}

#[test]
fn test_launcher_icon_loading() {
    const AEON_ICON_BYTES: &[u8] = include_bytes!("../../ae_editor_app/assets/icon/aeicon.png");
    let icon = crate::icon::load_icon_from_memory(AEON_ICON_BYTES);
    assert!(icon.is_some(), "Aeon Engine icon must decode successfully");
}
