// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Screen UI Primitives Inspector Cards
//!
//! Provides declarative inspector cards for core UI Designer widgets:
//! - `UiElement`: Primary 2D screen transform placeholder
//! - `UiPanel`: Background panel with border width and corner radius
//! - `UiText`: Text label with font size and alignment dropdown
//! - `UiProgressBar`: Numeric min/max/value scrubbers with visual bar preview
//! - `UiButton`: Interactive button with enable/disable checkbox
//! - `UiImage`: Sprite image display with slice mode label

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use ae_ui::UiTextAlignment;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Maps [`UiTextAlignment`] enum variant to combo dropdown selection index.
#[inline]
const fn alignment_to_index(alignment: UiTextAlignment) -> usize {
    match alignment {
        UiTextAlignment::Left => 0,
        UiTextAlignment::Center => 1,
        UiTextAlignment::Right => 2,
    }
}

/// Maps combo dropdown selection index back to [`UiTextAlignment`].
#[inline]
const fn index_to_alignment(index: usize) -> UiTextAlignment {
    match index {
        0 => UiTextAlignment::Left,
        1 => UiTextAlignment::Center,
        _ => UiTextAlignment::Right,
    }
}

/// Computes the normalized [0.0, 1.0] fraction for progress bar rendering.
#[inline]
fn progress_bar_fraction(min: f32, max: f32, value: f32) -> f32 {
    if max > min {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Maps [`ae_plugin_api::UiSliceMode`] to its dropdown index.
#[inline]
const fn slice_mode_to_index(mode: ae_plugin_api::UiSliceMode) -> usize {
    match mode {
        ae_plugin_api::UiSliceMode::Stretch => 0,
        ae_plugin_api::UiSliceMode::Fit => 1,
        ae_plugin_api::UiSliceMode::NineSlice => 2,
        ae_plugin_api::UiSliceMode::Tile => 3,
        ae_plugin_api::UiSliceMode::Radial360 => 4,
    }
}

/// Maps a dropdown index back to [`ae_plugin_api::UiSliceMode`].
#[inline]
const fn index_to_slice_mode(index: usize) -> ae_plugin_api::UiSliceMode {
    match index {
        1 => ae_plugin_api::UiSliceMode::Fit,
        2 => ae_plugin_api::UiSliceMode::NineSlice,
        3 => ae_plugin_api::UiSliceMode::Tile,
        4 => ae_plugin_api::UiSliceMode::Radial360,
        _ => ae_plugin_api::UiSliceMode::Stretch,
    }
}

/// Renders the declarative 2D Screen UI Element (RectTransform) component card.
///
/// Handled as the primary 2D Screen Transform card at the top of the Inspector
/// when [`ae_plugin_api::UiElement`] is present on [`ae_ecs::Entity`].
#[inline]
pub fn draw_ui_element_card(
    _scope: &mut UiScope<'_>,
    _world: &ae_ecs::World,
    _entity: ae_ecs::Entity,
    _action_bus: &mut ActionBus<EngineUiAction>,
) {
    // Handled as the primary 2D Screen Transform card at the top of the Inspector
}

/// Renders the declarative UI Background Panel component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Emits [`EngineUiAction::ModifyComponent`] when border width or corner radius change.
pub fn draw_ui_panel_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::UiPanel>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiPanelCard",
            "UiPanel",
            "UI Background Panel",
            "",
            Color::rgba(0.20, 0.85, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_UI_PANEL),
        action_bus,
        |card, p| {
            fields::prop_color_rgba(card, "Background", &mut p.background_color);
            fields::prop_color_rgba(card, "Border", &mut p.border_color);
            fields::prop_f32(card, "Border Width", &mut p.border_width, 0.0..=50.0, 0.5);
            fields::prop_f32(
                card,
                "Corner Radius",
                &mut p.corner_radius,
                0.0..=100.0,
                0.5,
            );
        },
    );
}

/// Renders the declarative UI Text Label component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Emits [`EngineUiAction::ModifyComponent`] when text string, font size, or alignment change.
pub fn draw_ui_text_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::UiText>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiTextCard",
            "UiText",
            "UI Text Label",
            "",
            Color::rgba(0.20, 0.85, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_TEXT),
        action_bus,
        |card, t| {
            fields::prop_text(card, "Text", &mut t.text, "Enter text...");
            fields::prop_f32(card, "Font Size", &mut t.font_size, 6.0..=128.0, 0.5);
            fields::prop_color_rgba(card, "Color", &mut t.color);
            fields::prop_combobox(
                card,
                "Align",
                alignment_to_index(t.alignment),
                &["Left", "Center", "Right"],
                &mut t.alignment,
                index_to_alignment,
            );
        },
    );
}

/// Renders the declarative UI Progress Bar component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Emits [`EngineUiAction::ModifyComponent`] when min, max, or current value change.
pub fn draw_ui_progress_bar_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::UiProgressBar>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiProgressBarCard",
            "UiProgressBar",
            "UI Progress Bar",
            "",
            Color::rgba(0.20, 0.85, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_STATS),
        action_bus,
        |card, pb| {
            fields::prop_f32(card, "Min", &mut pb.min, -100_000.0..=100_000.0, 1.0);
            fields::prop_f32(card, "Max", &mut pb.max, -100_000.0..=100_000.0, 1.0);
            fields::prop_f32(
                card,
                "Value",
                &mut pb.value,
                pb.min..=pb.max.max(pb.min),
                1.0,
            );
            fields::prop_color_rgba(card, "Fill Color", &mut pb.fill_color);
            fields::prop_color_rgba(card, "Track Color", &mut pb.background_color);
            fields::prop_color_rgba(card, "Border Color", &mut pb.border_color);
            fields::prop_f32(
                card,
                "Corner Radius",
                &mut pb.corner_radius,
                0.0..=100.0,
                0.5,
            );
            card.progress_bar_named(
                "MiniBarTrack",
                "MiniBarFill",
                240.0,
                10.0,
                progress_bar_fraction(pb.min, pb.max, pb.value),
                card.theme().accent,
            );
        },
    );
}

/// Renders the declarative Interactive Button component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Emits [`EngineUiAction::ModifyComponent`] when button enabled state changes.
pub fn draw_ui_button_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::UiButton>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiButtonCard",
            "UiButton",
            "Interactive Button",
            "",
            Color::rgba(0.40, 0.75, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_BUTTON),
        action_bus,
        |card, b| {
            fields::prop_text(card, "Text", &mut b.text, "Button label...");
            fields::prop_bool(card, "Enabled", &mut b.is_enabled);
            fields::prop_color_rgba(card, "Normal Color", &mut b.normal_color);
            fields::prop_color_rgba(card, "Hover Color", &mut b.hover_color);
            fields::prop_color_rgba(card, "Pressed Color", &mut b.pressed_color);
            fields::prop_color_rgba(card, "Disabled Color", &mut b.disabled_color);
        },
    );
}

/// Renders the editable declarative UI Sprite Image component card into [`UiScope`].
///
/// Emits [`EngineUiAction::ModifyComponent`] when slice mode, tint, borders, or sprite assignment
/// change, with zero intermediate variable plumbing.
fn format_sprite_id(sprite_id: Option<u64>) -> StackString<48> {
    sprite_id.map_or_else(
        || StackString::<48>::from_args(format_args!("Sprite: None")),
        |id| StackString::<48>::from_args(format_args!("Sprite: {id:#x}")),
    )
}

fn draw_ui_image_fields(card: &mut UiScope<'_>, img: &mut ae_plugin_api::UiImage) {
    fields::prop_combobox(
        card,
        "Slice Mode",
        slice_mode_to_index(img.slice_mode),
        &["Stretch", "Fit", "NineSlice", "Tile", "Radial360"],
        &mut img.slice_mode,
        index_to_slice_mode,
    );
    fields::prop_color_rgba(card, "Tint", &mut img.tint);
    card.when(
        img.slice_mode == ae_plugin_api::UiSliceMode::NineSlice,
        |b| {
            fields::prop_f32(b, "Border L", &mut img.slice_border[0], 0.0..=512.0, 0.5);
            fields::prop_f32(b, "Border T", &mut img.slice_border[1], 0.0..=512.0, 0.5);
            fields::prop_f32(b, "Border R", &mut img.slice_border[2], 0.0..=512.0, 0.5);
            fields::prop_f32(b, "Border B", &mut img.slice_border[3], 0.0..=512.0, 0.5);
        },
    );
    card.label_desc_colored(
        "UiImageSprite",
        format_sprite_id(img.sprite_id).as_str(),
        card.theme().text_muted,
    );
    card.when(img.sprite_id.is_some(), |b| {
        fields::prop_action_button(b, "Clear Sprite", || img.sprite_id = None);
    });
}

/// Renders the editable declarative UI Sprite Image component card into [`UiScope`].
///
/// Emits [`EngineUiAction::ModifyComponent`] when slice mode, tint, borders, or sprite assignment
/// change, with zero intermediate variable plumbing.
pub fn draw_ui_image_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::UiImage>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiImageCard",
            "UiImage",
            "UI Sprite Image",
            "",
            Color::rgba(0.20, 0.85, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_IMAGE),
        action_bus,
        draw_ui_image_fields,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ui_panel_render_and_in_place_mutation() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiPanel {
            border_width: 2.0,
            corner_radius: 4.0,
            ..Default::default()
        },));

        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");

        let mut bus = ActionBus::new();
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_ui_panel_card(&mut scope, &world, entity, &mut bus);
        }

        // Verify direct in-place mutation
        {
            let p = world.get_mut::<ae_plugin_api::UiPanel>(entity).unwrap();
            p.border_width = 5.0;
            p.corner_radius = 8.0;
        }
        world
            .inspect::<ae_plugin_api::UiPanel, _>(entity, |panel| {
                assert_eq!(panel.border_width, 5.0);
                assert_eq!(panel.corner_radius, 8.0);
            })
            .unwrap();
    }

    #[test]
    fn test_draw_ui_panel_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiPanel::default(),));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_panel_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiPanelCard")),
            "UiPanelCard container must be rendered"
        );
        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 2,
            "UiPanel must emit 2 numeric drag pills (Border Width, Corner Radius)"
        );
    }

    #[test]
    fn test_draw_ui_text_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiText::default(),));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_text_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiTextCard")),
            "UiTextCard container must be rendered"
        );
        assert!(
            tree.iter().any(|(_, n)| n.role == WidgetRole::TextInput),
            "TextInput must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("ComboPill")),
            "ComboPill must be rendered for Alignment"
        );
    }

    #[test]
    fn test_draw_ui_progress_bar_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiProgressBar {
            value: 50.0,
            min: 0.0,
            max: 100.0,
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_progress_bar_card(&mut scope, &world, entity, &mut bus);
        assert!(bus.is_empty());

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiProgressBarCard")),
            "UiProgressBarCard container must be rendered"
        );
        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 4,
            "UiProgressBar must emit 4 numeric pills (Min, Max, Value, Corner Radius)"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("MiniBarTrack")),
            "MiniBarTrack must be rendered"
        );
    }

    #[test]
    fn test_ui_progress_bar_inverted_min_max_does_not_panic() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiProgressBar {
            value: 50.0,
            min: 141.0,
            max: 100.0,
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_progress_bar_card(&mut scope, &world, entity, &mut bus);
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiProgressBarCard"))
        );
    }

    #[test]
    fn test_ui_button_toggle_mutation() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiButton {
            is_enabled: true,
            ..Default::default()
        },));

        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");

        let mut bus = ActionBus::new();
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_ui_button_card(&mut scope, &world, entity, &mut bus);
        }

        {
            let b = world.get_mut::<ae_plugin_api::UiButton>(entity).unwrap();
            b.is_enabled = false;
        }
        assert!(
            !world
                .inspect::<ae_plugin_api::UiButton, _>(entity, |b| b.is_enabled)
                .unwrap()
        );
    }

    #[test]
    fn test_draw_ui_button_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiButton::default(),));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_button_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiButtonCard")),
            "UiButtonCard container must be rendered"
        );
        assert!(
            tree.iter().any(|(_, n)| n.role == WidgetRole::Checkbox),
            "UiButton checkbox must be rendered"
        );
        assert!(
            tree.iter().any(|(_, n)| n.role == WidgetRole::TextInput),
            "UiButton text input must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.text.as_deref() == Some("Normal Color")),
            "UiButton Normal Color row must be rendered"
        );
    }

    #[test]
    fn test_draw_ui_image_card_standalone() {
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiImage {
            slice_mode: ae_ui::UiSliceMode::NineSlice,
            slice_border: [0.0; 4],
            ..Default::default()
        },));

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_image_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiImageCard")),
            "UiImageCard container must be rendered"
        );
        let has_mode = tree
            .iter()
            .any(|(_, n)| n.text.as_deref().is_some_and(|t| t.contains("NineSlice")));
        assert!(has_mode, "UiImage card must display NineSlice");
    }

    #[test]
    fn test_text_alignment_and_slice_mode_mappings() {
        assert_eq!(alignment_to_index(UiTextAlignment::Left), 0);
        assert_eq!(alignment_to_index(UiTextAlignment::Center), 1);
        assert_eq!(alignment_to_index(UiTextAlignment::Right), 2);

        assert_eq!(index_to_alignment(0), UiTextAlignment::Left);
        assert_eq!(index_to_alignment(1), UiTextAlignment::Center);
        assert_eq!(index_to_alignment(2), UiTextAlignment::Right);
        assert_eq!(index_to_alignment(99), UiTextAlignment::Right);

        assert_eq!(
            index_to_slice_mode(slice_mode_to_index(ae_plugin_api::UiSliceMode::Stretch)),
            ae_plugin_api::UiSliceMode::Stretch
        );
        assert_eq!(
            index_to_slice_mode(slice_mode_to_index(ae_plugin_api::UiSliceMode::Fit)),
            ae_plugin_api::UiSliceMode::Fit
        );
        assert_eq!(
            index_to_slice_mode(slice_mode_to_index(ae_plugin_api::UiSliceMode::NineSlice)),
            ae_plugin_api::UiSliceMode::NineSlice
        );
        assert_eq!(
            index_to_slice_mode(slice_mode_to_index(ae_plugin_api::UiSliceMode::Tile)),
            ae_plugin_api::UiSliceMode::Tile
        );
        assert_eq!(
            index_to_slice_mode(slice_mode_to_index(ae_plugin_api::UiSliceMode::Radial360)),
            ae_plugin_api::UiSliceMode::Radial360
        );

        assert_eq!(progress_bar_fraction(0.0, 100.0, 50.0), 0.5);
        assert_eq!(progress_bar_fraction(0.0, 100.0, -10.0), 0.0);
        assert_eq!(progress_bar_fraction(0.0, 100.0, 150.0), 1.0);
        assert_eq!(progress_bar_fraction(100.0, 50.0, 75.0), 0.0);
    }
}
