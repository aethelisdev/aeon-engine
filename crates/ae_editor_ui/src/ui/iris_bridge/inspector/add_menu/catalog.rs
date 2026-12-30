// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Built-in Component Menu Presentation Icons
//!
//! Maps authoritative [`ae_scene::BUILTIN_COMPONENTS`] entries to UI text fallback icons
//! and GPU texture atlas UVs for the cascading Add Component menu without duplicating ECS logic.

use crate::ui::iris_bridge::icons::{
    ICON_ANIMATION, ICON_AUDIO, ICON_BUTTON, ICON_CAMERA, ICON_CHECKBOX, ICON_CRYSTAL, ICON_CUBE,
    ICON_EAR, ICON_EYE_OPEN, ICON_FLAG, ICON_FLASK, ICON_FOLDER, ICON_GEAR, ICON_IMAGE,
    ICON_LAYERS, ICON_LIGHT, ICON_LIGHTNING, ICON_LINE_RENDERER, ICON_LINK, ICON_MATERIAL,
    ICON_MOBILE, ICON_PACKAGE, ICON_PADDING, ICON_PIN, ICON_PLATFORM, ICON_PLUGIN, ICON_REFRESH,
    ICON_ROTATE, ICON_ROUGHNESS, ICON_RULER, ICON_RUNNER, ICON_SCRIPT, ICON_SENSOR,
    ICON_SET_SQUARE, ICON_SLIDERS, ICON_SPARKLE, ICON_STATS, ICON_TAG, ICON_TARGET, ICON_TEXT,
    ICON_TEXT_INPUT, ICON_UI_PANEL, ICON_USER, ICON_WAVE, ICON_WIND, ICON_WIREFRAME,
};
pub use ae_scene::{BUILTIN_COMPONENTS, BuiltinComponentSpec, find_builtin_component};
use irisui::widgets::cascading_menu::CascadingMenuIcon;

/// Resolves the display icon for a built-in component `type_name` inside the Add Component menu.
#[inline]
#[must_use]
pub const fn menu_icon_for_component(type_name: &str) -> CascadingMenuIcon {
    match type_name.as_bytes() {
        b"RigidBody" => CascadingMenuIcon::Texture(ICON_GEAR),
        b"Collider" => CascadingMenuIcon::Texture(ICON_WIREFRAME),
        b"PhysicsMaterial" => CascadingMenuIcon::Texture(ICON_FLASK),
        b"RigidBody2D" => CascadingMenuIcon::Texture(ICON_GEAR),
        b"Collider2D" => CascadingMenuIcon::Texture(ICON_WIREFRAME),
        b"Velocity2D" => CascadingMenuIcon::Texture(ICON_LIGHTNING),
        b"ConstantForce2D" => CascadingMenuIcon::Texture(ICON_WIND),
        b"Joint2D" => CascadingMenuIcon::Texture(ICON_LINK),
        b"Effector2D" => CascadingMenuIcon::Texture(ICON_WAVE),
        b"CharacterController2D" => CascadingMenuIcon::Texture(ICON_RUNNER),
        b"CharacterController" => CascadingMenuIcon::Texture(ICON_RUNNER),
        b"CharacterAction" => CascadingMenuIcon::Texture(ICON_WIND),
        b"PlayerTag" => CascadingMenuIcon::Texture(ICON_USER),
        b"Velocity" => CascadingMenuIcon::Texture(ICON_LIGHTNING),
        b"Rotator" => CascadingMenuIcon::Texture(ICON_ROTATE),
        b"MovingPlatform" => CascadingMenuIcon::Texture(ICON_PLATFORM),
        b"TriggerZone" => CascadingMenuIcon::Texture(ICON_SENSOR),
        b"DestructibleTarget" => CascadingMenuIcon::Texture(ICON_TARGET),
        b"ScriptStack" => CascadingMenuIcon::Texture(ICON_SCRIPT),
        b"ScriptTag" => CascadingMenuIcon::Texture(ICON_TAG),
        b"PersistAcrossScenes" => CascadingMenuIcon::Texture(ICON_PIN),
        b"CameraRig" => CascadingMenuIcon::Texture(ICON_CAMERA),
        b"Light" => CascadingMenuIcon::Texture(ICON_LIGHT),
        b"Emissive" => CascadingMenuIcon::Texture(ICON_SPARKLE),
        b"PbrMaterial" => CascadingMenuIcon::Texture(ICON_MATERIAL),
        b"ReflectionProbe" => CascadingMenuIcon::Texture(ICON_CRYSTAL),
        b"ModelId" => CascadingMenuIcon::Texture(ICON_CUBE),
        b"Shape" => CascadingMenuIcon::Texture(ICON_CUBE),
        b"LodGroup" => CascadingMenuIcon::Texture(ICON_EYE_OPEN),
        b"LineRenderer" => CascadingMenuIcon::Texture(ICON_LINE_RENDERER),
        b"AnimationPlayer" => CascadingMenuIcon::Texture(ICON_ANIMATION),
        b"AudioSource" => CascadingMenuIcon::Texture(ICON_AUDIO),
        b"AudioListener" => CascadingMenuIcon::Texture(ICON_EAR),
        b"UiElement" => CascadingMenuIcon::Texture(ICON_SET_SQUARE),
        b"UiPanel" => CascadingMenuIcon::Texture(ICON_UI_PANEL),
        b"UiText" => CascadingMenuIcon::Texture(ICON_TEXT),
        b"UiProgressBar" => CascadingMenuIcon::Texture(ICON_STATS),
        b"UiButton" => CascadingMenuIcon::Texture(ICON_BUTTON),
        b"UiImage" => CascadingMenuIcon::Texture(ICON_IMAGE),
        b"UiSlider" => CascadingMenuIcon::Texture(ICON_SLIDERS),
        b"UiCheckbox" => CascadingMenuIcon::Texture(ICON_CHECKBOX),
        b"UiTextInput" => CascadingMenuIcon::Texture(ICON_TEXT_INPUT),
        b"UiLayoutGroup" => CascadingMenuIcon::Texture(ICON_LAYERS),
        b"UiCanvas" => CascadingMenuIcon::Texture(ICON_IMAGE),
        b"UiCanvasGroup" => CascadingMenuIcon::Texture(ICON_FOLDER),
        b"UiSafeArea" => CascadingMenuIcon::Texture(ICON_MOBILE),
        b"UiWorldAnchor" => CascadingMenuIcon::Texture(ICON_PIN),
        b"UiPadding" => CascadingMenuIcon::Texture(ICON_PADDING),
        b"UiSizeConstraint" => CascadingMenuIcon::Texture(ICON_RULER),
        b"UiAspectRatio" => CascadingMenuIcon::Texture(ICON_SET_SQUARE),
        b"UiRelayoutBoundary" => CascadingMenuIcon::Texture(ICON_ROUGHNESS),
        b"UiRenderTransform" => CascadingMenuIcon::Texture(ICON_REFRESH),
        b"UiDirtyFlags" => CascadingMenuIcon::Texture(ICON_FLAG),
        b"UiPrefabInstanceLink" => CascadingMenuIcon::Texture(ICON_LINK),
        b"UiSlot" => CascadingMenuIcon::Texture(ICON_PACKAGE),
        _ => CascadingMenuIcon::Texture(ICON_PLUGIN),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_every_builtin_component_has_explicit_menu_icon_and_no_fallback_text_puzzle() {
        for spec in BUILTIN_COMPONENTS {
            let icon = menu_icon_for_component(spec.component_name);
            assert!(
                !matches!(icon, CascadingMenuIcon::Texture(uv) if uv == ICON_PLUGIN),
                "Built-in component '{}' must define an explicit menu icon",
                spec.component_name
            );
        }
        assert!(matches!(
            menu_icon_for_component("UnknownCustomComponent"),
            CascadingMenuIcon::Texture(uv) if uv == ICON_PLUGIN
        ));
    }
}
