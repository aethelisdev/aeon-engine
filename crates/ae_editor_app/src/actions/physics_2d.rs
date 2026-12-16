// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side handlers for [`Physics2DUiAction`] emitted by 2D physics inspector cards,
//! Preferences (`Physics 2D`), and the viewport debug overlay.

use std::path::Path;

use ae_editor_ui::ui::{PanelId, Physics2DUiAction};
use ae_plugin_api::{Collider2D, Physics2DSettings, SpriteRenderer};
use irisui::prelude::Color;

use crate::session::EditorSession;

fn refresh_physics_settings_and_ui(engine: &mut EditorSession) -> (bool, bool) {
    engine
        .sim
        .physics_2d
        .refresh_settings(&engine.core.resources);
    engine.ui.tag_panel_redraw(PanelId::Inspector);
    engine.ui.tag_panel_redraw(PanelId::Preferences);
    (true, false)
}

/// Applies a discrete [`Physics2DUiAction`] onto [`EditorSession`] and returns
/// `(mark_dirty, trigger_panel_refresh)`.
pub(crate) fn handle_physics_2d_action(
    engine: &mut EditorSession,
    action: Physics2DUiAction,
) -> (bool, bool) {
    match action {
        Physics2DUiAction::UpdateSettings(settings) => {
            engine.core.resources.insert(*settings);
            refresh_physics_settings_and_ui(engine)
        }
        Physics2DUiAction::UpsertMaterial { guid, mut asset } => {
            asset.bump_revision();
            let mut settings = engine
                .core
                .resources
                .get::<Physics2DSettings>()
                .cloned()
                .unwrap_or_default();
            settings.materials.insert(guid, asset);
            engine.core.resources.insert(settings);
            refresh_physics_settings_and_ui(engine)
        }
        Physics2DUiAction::RemoveMaterial(guid) => {
            if let Some(settings) = engine.core.resources.get_mut::<Physics2DSettings>() {
                settings.materials.remove(&guid);
            }
            refresh_physics_settings_and_ui(engine)
        }
        Physics2DUiAction::UpdateDebugOptions(opts) => {
            engine.editor.show_all_colliders = opts.show_all_colliders;
            if let Some(g2d) = engine.gizmos.as_2d_mut() {
                g2d.physics_2d_debug = opts;
            }
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (false, false)
        }
        Physics2DUiAction::AutoConfigureJointAnchor2D(entity) => {
            let changed = ae_editor::actions::auto_configure_selected_joint_2d(
                &mut engine.core.world,
                &mut engine.editor,
                entity,
            );
            if changed {
                engine.ui.tag_panel_redraw(PanelId::Inspector);
            }
            (changed, changed)
        }
        Physics2DUiAction::GenerateSpriteOutline2D(entity) => {
            let changed = generate_sprite_outline_for_entity(engine, entity);
            (changed, changed)
        }
    }
}

/// Pure helper extracting alpha contour outlines from `entity`'s attached `SpriteRenderer`
/// texture into its [`Collider2D`] shape with full undo history recording.
pub(crate) fn generate_sprite_outline_for_entity(
    engine: &mut EditorSession,
    entity: ae_ecs::Entity,
) -> bool {
    let Ok(sprite) = engine.core.world.get_cloned::<SpriteRenderer>(entity) else {
        engine.ui.set_status_message(
            "Auto Outline requires a SpriteRenderer component on the entity.".to_string(),
            Color::YELLOW,
        );
        return false;
    };
    let Some(tex_handle) = sprite.texture else {
        engine.ui.set_status_message(
            "SpriteRenderer has no assigned texture for outline extraction.".to_string(),
            Color::YELLOW,
        );
        return false;
    };
    let Some(source_path) = engine
        .render
        .asset_manager
        .textures
        .get(tex_handle)
        .map(|t| t.source_path.clone())
    else {
        engine.ui.set_status_message(
            "Sprite texture path is unavailable in AssetManager.".to_string(),
            Color::YELLOW,
        );
        return false;
    };
    let Ok(edge_radius) = engine
        .core
        .world
        .inspect::<Collider2D, _>(entity, |col| col.shape.edge_radius())
    else {
        return false;
    };

    let cfg = ae_assets::SpriteOutlineConfig {
        pivot_normalized: sprite.pivot,
        ..Default::default()
    };
    let outlines =
        match ae_assets::extract_sprite_alpha_outlines_from_file(Path::new(&source_path), &cfg) {
            Ok(loops) => loops,
            Err(err) => {
                engine
                    .ui
                    .set_status_message(format!("Auto Outline failed: {err}"), Color::RED);
                return false;
            }
        };
    let Some(new_shape) = ae_assets::build_sprite_outline_shape(&outlines, edge_radius) else {
        engine.ui.set_status_message(
            "Auto Outline found no solid alpha island above threshold.".to_string(),
            Color::YELLOW,
        );
        return false;
    };

    let applied = ae_editor::actions::apply_collider_2d_shape_with_undo(
        &mut engine.core.world,
        &mut engine.editor,
        entity,
        new_shape,
    );
    if applied {
        engine.ui.tag_panel_redraw(PanelId::Inspector);
    }
    applied
}

#[cfg(test)]
mod tests {
    use ae_plugin_api::{
        AssetGuid, ColliderShape2D, Physics2DSettings, PhysicsMaterial2DAsset, Resources,
    };

    #[test]
    fn test_settings_and_material_registry_mutations() {
        let mut resources = Resources::new();
        resources.insert(Physics2DSettings::default());
        let guid = AssetGuid::from_raw(42);
        let mut asset = PhysicsMaterial2DAsset {
            friction: 0.9,
            restitution: 0.25,
            ..Default::default()
        };
        asset.bump_revision();
        let mut next = resources
            .get::<Physics2DSettings>()
            .cloned()
            .unwrap_or_default();
        next.materials.insert(guid, asset);
        resources.insert(next);

        let stored = resources
            .get::<Physics2DSettings>()
            .expect("settings stored");
        assert_eq!(stored.materials.get(&guid).map(|m| m.revision), Some(2));
        assert!((stored.materials.get(&guid).unwrap().friction - 0.9).abs() < f32::EPSILON);

        // Negative: invalid edge radius still sanitizes or leaves shape intact on empty outline slices
        assert!(ae_assets::build_sprite_outline_shape(&[], -2.0).is_none());
        let valid = vec![vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]];
        assert!(matches!(
            ae_assets::build_sprite_outline_shape(&valid, -1.0),
            Some(ColliderShape2D::Polygon { edge_radius, .. }) if edge_radius == 0.0
        ));
    }
}
