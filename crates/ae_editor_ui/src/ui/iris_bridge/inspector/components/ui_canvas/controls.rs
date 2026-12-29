// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Screen UI Controls & Layout Inspector Cards
//!
//! Provides declarative inspector cards for UI Designer interactive controls:
//! - `UiSlider`: Numeric slider with min, max, value scrubbers
//! - `UiCheckbox`: Toggleable checkbox state
//! - `UiTextInput`: Text input field with placeholder property
//! - `UiLayoutGroup`: Automatic horizontal, vertical, and grid layout arranger

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Maps [`ae_plugin_api::UiLayoutType`] enum variant to combo dropdown selection index.
#[inline]
const fn layout_type_to_index(layout_type: ae_plugin_api::UiLayoutType) -> usize {
    match layout_type {
        ae_plugin_api::UiLayoutType::Horizontal => 0,
        ae_plugin_api::UiLayoutType::Vertical => 1,
        ae_plugin_api::UiLayoutType::Grid => 2,
    }
}

/// Maps combo dropdown selection index back to [`ae_plugin_api::UiLayoutType`].
#[inline]
const fn index_to_layout_type(index: usize) -> ae_plugin_api::UiLayoutType {
    match index {
        0 => ae_plugin_api::UiLayoutType::Horizontal,
        1 => ae_plugin_api::UiLayoutType::Vertical,
        _ => ae_plugin_api::UiLayoutType::Grid,
    }
}

/// Returns the static label prefix string for the layout properties readout.
#[inline]
const fn layout_props_prefix(layout_type: ae_plugin_api::UiLayoutType) -> &'static str {
    match layout_type {
        ae_plugin_api::UiLayoutType::Horizontal => "Type: Horizontal  |  Spacing: ",
        ae_plugin_api::UiLayoutType::Vertical => "Type: Vertical  |  Spacing: ",
        ae_plugin_api::UiLayoutType::Grid => "Type: Grid  |  Spacing: ",
    }
}

/// Renders the declarative UI Slider component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Modifies slider min, max, and current value in-place with aligned label/control columns.
pub fn draw_ui_slider_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::UiSlider>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiSliderCard",
            "UiSlider",
            "UI Numeric Slider",
            "",
            Color::rgba(0.20, 0.85, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_SLIDERS),
        action_bus,
        |card, s| {
            fields::prop_f32(card, "Min", &mut s.min, -100_000.0..=100_000.0, 0.1);
            fields::prop_f32(card, "Max", &mut s.max, -100_000.0..=100_000.0, 0.1);
            fields::prop_f32(card, "Value", &mut s.value, s.min..=s.max.max(s.min), 0.05);
            fields::prop_bool(card, "Enabled", &mut s.is_enabled);
            fields::prop_color_rgba(card, "Track Color", &mut s.track_color);
            fields::prop_color_rgba(card, "Thumb Color", &mut s.thumb_color);
        },
    );
}

/// Renders the declarative UI Checkbox component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Emits [`EngineUiAction::ModifyComponent`] when checkbox state changes.
pub fn draw_ui_checkbox_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::UiCheckbox>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiCheckboxCard",
            "UiCheckbox",
            "UI Checkbox",
            "",
            Color::rgba(0.20, 0.85, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_CHECKBOX),
        action_bus,
        |card, c| {
            fields::prop_text(card, "Label", &mut c.label, "Option...");
            fields::prop_bool(card, "Checked", &mut c.is_checked);
            fields::prop_bool(card, "Enabled", &mut c.is_enabled);
            fields::prop_color_rgba(card, "Box Color", &mut c.box_color);
            fields::prop_color_rgba(card, "Check Color", &mut c.check_color);
        },
    );
}

/// Renders the declarative UI Text Input component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Emits [`EngineUiAction::ModifyComponent`] when placeholder text changes.
pub fn draw_ui_text_input_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::UiTextInput>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiTextInputCard",
            "UiTextInput",
            "UI Text Input Field",
            "",
            Color::rgba(0.20, 0.85, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_TEXT_INPUT),
        action_bus,
        |card, input| {
            fields::prop_text(card, "Text", &mut input.text, "Initial text...");
            fields::prop_text(
                card,
                "Placeholder",
                &mut input.placeholder,
                "Placeholder...",
            );
            fields::prop_f32(card, "Font Size", &mut input.font_size, 6.0..=128.0, 0.5);
            fields::prop_bool(card, "Password", &mut input.is_password);
            fields::prop_bool(card, "Multiline", &mut input.multiline);
            fields::prop_bool(card, "Word Wrap", &mut input.word_wrap);
            fields::prop_bool(card, "Read Only", &mut input.read_only);
            fields::prop_bool(card, "Enabled", &mut input.is_enabled);
        },
    );
}

fn draw_layout_group_fields(card: &mut UiScope<'_>, lg: &mut ae_plugin_api::UiLayoutGroup) {
    card.label_number_desc(
        "UiLayoutProps",
        NumberLabelDescriptor::new(
            layout_props_prefix(lg.layout_type),
            lg.spacing as f64,
            " px",
        )
        .precision(1)
        .color(card.theme().text_primary),
    );
    fields::prop_combobox(
        card,
        "Layout Type",
        layout_type_to_index(lg.layout_type),
        &["Horizontal", "Vertical", "Grid"],
        &mut lg.layout_type,
        index_to_layout_type,
    );
    fields::prop_f32(card, "Spacing", &mut lg.spacing, 0.0..=500.0, 0.5);
}

/// Renders the declarative UI Layout Group auto-layout container component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Emits [`EngineUiAction::ModifyComponent`] when layout type or spacing changes.
pub fn draw_ui_layout_group_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::UiLayoutGroup>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiLayoutGroupCard",
            "UiLayoutGroup",
            "UI Layout Group",
            "🗂️",
            Color::rgba(0.20, 0.85, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_LAYERS),
        action_bus,
        draw_layout_group_fields,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_draw_ui_slider_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiSlider {
            value: 0.5,
            min: 0.0,
            max: 1.0,
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_slider_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiSliderCard")),
            "UiSliderCard container must be rendered"
        );
        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 3,
            "UiSliderCard must emit 3 numeric pills (Min, Max, Value)"
        );
    }

    #[test]
    fn test_draw_ui_checkbox_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiCheckbox {
            is_checked: true,
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_checkbox_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiCheckboxCard")),
            "UiCheckboxCard container must be rendered"
        );
        assert!(
            tree.iter().any(|(_, n)| n.role == WidgetRole::Checkbox),
            "UiCheckbox must emit a Checkbox widget"
        );
    }

    #[test]
    fn test_draw_ui_text_input_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiTextInput {
            placeholder: "Search...".to_string(),
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_text_input_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiTextInputCard")),
            "UiTextInputCard container must be rendered"
        );
        assert!(
            tree.iter().any(|(_, n)| n.role == WidgetRole::TextInput),
            "UiTextInput must emit a TextInput widget"
        );
    }

    #[test]
    fn test_draw_ui_layout_group_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::UiLayoutGroup {
            layout_type: ae_plugin_api::UiLayoutType::Vertical,
            spacing: 12.0,
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_ui_layout_group_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiLayoutGroupCard")),
            "UiLayoutGroupCard container must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("ComboPill")),
            "Layout Type combobox pill must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("NumericDrag")),
            "Spacing numeric pill must be rendered"
        );
        let has_props = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("UiLayoutProps")
                && n.text
                    .as_deref()
                    .is_some_and(|t| t.contains("Vertical") && t.contains("12.0 px"))
        });
        assert!(
            has_props,
            "UiLayoutProps label must render layout type and spacing"
        );
    }

    #[test]
    fn test_layout_type_mappings() {
        assert_eq!(
            layout_type_to_index(ae_plugin_api::UiLayoutType::Horizontal),
            0
        );
        assert_eq!(
            layout_type_to_index(ae_plugin_api::UiLayoutType::Vertical),
            1
        );
        assert_eq!(layout_type_to_index(ae_plugin_api::UiLayoutType::Grid), 2);

        assert_eq!(
            index_to_layout_type(0),
            ae_plugin_api::UiLayoutType::Horizontal
        );
        assert_eq!(
            index_to_layout_type(1),
            ae_plugin_api::UiLayoutType::Vertical
        );
        assert_eq!(index_to_layout_type(2), ae_plugin_api::UiLayoutType::Grid);
        assert_eq!(index_to_layout_type(99), ae_plugin_api::UiLayoutType::Grid);

        assert_eq!(
            layout_props_prefix(ae_plugin_api::UiLayoutType::Horizontal),
            "Type: Horizontal  |  Spacing: "
        );
        assert_eq!(
            layout_props_prefix(ae_plugin_api::UiLayoutType::Vertical),
            "Type: Vertical  |  Spacing: "
        );
        assert_eq!(
            layout_props_prefix(ae_plugin_api::UiLayoutType::Grid),
            "Type: Grid  |  Spacing: "
        );
    }
}
