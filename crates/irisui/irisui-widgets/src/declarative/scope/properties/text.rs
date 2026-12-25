// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Text & String Property Rows
//!
//! Provides single-line string and text property editors on [`UiScope`].

use crate::declarative::scope::core::UiScope;
use crate::declarative::types::{WidgetResponse, split_label_id};
use irisui_core::{
    AlignItems, Color, Insets, Style, TextAlign, UiTag, WidgetCursor, WidgetId, WidgetRole,
};

/// Configuration options for text and string property rows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PropertyTextOptions<'a> {
    /// Placeholder hint displayed when the value string is empty.
    pub placeholder: &'a str,
    /// Whether the text input field is currently active in an editing session.
    pub is_editing: bool,
    /// Whether the cursor caret is visible in the current animation frame.
    pub blink_caret: bool,
    /// Whether all text within the input field is selected with a highlight capsule.
    pub is_all_selected: bool,
    /// Optional selection range (start_byte_idx, end_byte_idx) for selection highlight capsule.
    pub selection: Option<(usize, usize)>,
    /// Optional fixed column width in physical pixels for the left-aligned property label.
    pub label_width: Option<f32>,
    /// Optional explicit semantic tag override. If `None`, computed via `tag_for(label)`.
    pub custom_tag: Option<u64>,
    /// Whether clipboard shortcuts (`Ctrl+A`, `Ctrl+C`, `Ctrl+X`, `Ctrl+V`) are enabled for this text row.
    pub clipboard_shortcuts_enabled: bool,
    /// Whether autonomous undo/redo shortcuts (`Ctrl+Z`, `Ctrl+Y`, `Ctrl+Shift+Z`) are enabled for this text row.
    pub undo_shortcuts_enabled: bool,
    /// Optional directional outer margin insets applied to the property text row.
    pub margin_insets: Option<Insets>,
    /// Whether entered characters are masked with bullet glyphs while keeping the underlying buffer plaintext.
    pub password: bool,
}

impl<'a> Default for PropertyTextOptions<'a> {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> PropertyTextOptions<'a> {
    /// Creates a default text property options descriptor with shortcuts enabled.
    pub const fn new() -> Self {
        Self {
            placeholder: "",
            is_editing: false,
            blink_caret: false,
            is_all_selected: false,
            selection: None,
            label_width: None,
            custom_tag: None,
            clipboard_shortcuts_enabled: true,
            undo_shortcuts_enabled: true,
            margin_insets: None,
            password: false,
        }
    }

    /// Sets the placeholder hint displayed when the value string is empty.
    pub const fn with_placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// Sets whether the text input field is currently in an active editing session.
    pub const fn with_editing(mut self, is_editing: bool, blink_caret: bool) -> Self {
        self.is_editing = is_editing;
        self.blink_caret = blink_caret;
        self
    }

    /// Sets whether all text within the input field is currently selected with a highlight capsule.
    pub const fn with_all_selected(mut self, is_all_selected: bool) -> Self {
        self.is_all_selected = is_all_selected;
        self
    }

    /// Attaches an active text selection range to display a selection highlight capsule.
    pub const fn with_selection(mut self, selection: Option<(usize, usize)>) -> Self {
        self.selection = selection;
        self
    }

    /// Sets the fixed column width in physical pixels for the left-aligned property label.
    pub const fn with_label_width(mut self, label_width: f32) -> Self {
        self.label_width = Some(label_width);
        self
    }

    /// Sets a custom semantic tag for interactive hit-testing and event routing.
    pub const fn with_custom_tag(mut self, tag: u64) -> Self {
        self.custom_tag = Some(tag);
        self
    }

    /// Sets whether clipboard keyboard shortcuts (`Ctrl+A`, `Ctrl+C`, `Ctrl+X`, `Ctrl+V`) are enabled.
    pub const fn with_clipboard_shortcuts(mut self, enabled: bool) -> Self {
        self.clipboard_shortcuts_enabled = enabled;
        self
    }

    /// Sets whether undo and redo keyboard shortcuts (`Ctrl+Z`, `Ctrl+Y`, `Ctrl+Shift+Z`) are enabled.
    pub const fn with_undo_shortcuts(mut self, enabled: bool) -> Self {
        self.undo_shortcuts_enabled = enabled;
        self
    }

    /// Sets whether both clipboard and undo/redo keyboard shortcuts are enabled.
    pub const fn with_shortcuts(mut self, enabled: bool) -> Self {
        self.clipboard_shortcuts_enabled = enabled;
        self.undo_shortcuts_enabled = enabled;
        self
    }

    /// Sets directional outer margin insets applied to the property text row.
    pub const fn with_margin_insets(mut self, insets: Insets) -> Self {
        self.margin_insets = Some(insets);
        self
    }
}

/// Detailed interaction response returned from a property text row.
#[derive(Debug, Clone, Copy, Default)]
pub struct PropertyTextResponse {
    /// Generic interaction state (clicked, hovered, changed).
    pub response: WidgetResponse,
    /// Allocated widget identifier for the text input box.
    pub box_id: WidgetId,
    /// Allocated widget identifier for the text label node.
    pub text_id: WidgetId,
}

impl std::ops::Deref for PropertyTextResponse {
    type Target = WidgetResponse;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.response
    }
}

impl<'a> UiScope<'a> {
    /// Emits a standardized text input property row with label and interactive input pill.
    pub fn property_text(&mut self, label: &str, value: &str) -> PropertyTextResponse {
        self.property_text_with_options(label, value, PropertyTextOptions::default())
    }

    /// Emits a standardized two-way bound text input property row modifying `value` in-place.
    ///
    /// Manages the label column, autonomous single-line text editing, cursor movement, selection,
    /// and Enter/blur submission via [`UiScope::text_input_with_width_tagged`].
    ///
    /// # Arguments
    /// * `label` - Descriptive property caption displayed on the left.
    /// * `value` - Mutable string reference updated in-place as characters are typed or confirmed.
    pub fn prop_text(&mut self, label: &str, value: &mut String) -> WidgetResponse {
        self.prop_text_styled(label, value, None, "")
    }

    /// Emits a standardized two-way bound text input property row with explicit label width and placeholder.
    ///
    /// # Arguments
    /// * `label` - Descriptive property caption displayed on the left.
    /// * `value` - Mutable string reference updated in-place as characters are typed or confirmed.
    /// * `label_width` - Optional column width in physical pixels for the left-aligned property label.
    /// * `placeholder` - Hint text rendered when `value` is empty.
    pub fn prop_text_styled(
        &mut self,
        label: &str,
        value: &mut String,
        label_width: Option<f32>,
        placeholder: &str,
    ) -> WidgetResponse {
        let tag = self.tag_for(label);
        let mut input_resp = WidgetResponse::default();

        let _ = self.property_row_styled(label, label_width, |slot| {
            input_resp = slot.text_input_with_width_tagged(placeholder, tag, 0.0, value);
        });

        if input_resp.changed() {
            self.tree.mark_scope_changed();
        }
        if input_resp.submitted() {
            self.tree.mark_scope_committed();
        } else if input_resp.focused() {
            self.tree.mark_scope_live_drag();
        }
        input_resp
    }

    /// Emits a standardized two-way bound text input property row with explicit options descriptor.
    ///
    /// # Arguments
    /// * `label` - Descriptive property caption displayed on the left.
    /// * `value` - Mutable string reference updated in-place as characters are typed or confirmed.
    /// * `options` - Custom configuration options controlling placeholder, label width, custom tag, and shortcuts.
    pub fn prop_text_with_options(
        &mut self,
        label: &str,
        value: &mut String,
        options: PropertyTextOptions<'_>,
    ) -> WidgetResponse {
        let tag = options.custom_tag.unwrap_or_else(|| self.tag_for(label));
        let mut input_resp = WidgetResponse::default();

        let _ = self.property_row_styled_with_insets(
            label,
            options.label_width,
            options.margin_insets,
            |slot| {
                input_resp = slot.render_text_input(
                    options.placeholder,
                    crate::declarative::scope::input_box::rendering::TextInputConfig {
                        tag,
                        width: 0.0,
                        clipboard_shortcuts: options.clipboard_shortcuts_enabled,
                        undo_shortcuts: options.undo_shortcuts_enabled,
                        mask_password: options.password,
                    },
                    value,
                );
            },
        );

        if input_resp.changed() {
            self.tree.mark_scope_changed();
        }
        if input_resp.submitted() {
            self.tree.mark_scope_committed();
        } else if input_resp.focused() {
            self.tree.mark_scope_live_drag();
        }
        input_resp
    }

    /// Emits a two-way bound text input property row that automatically synchronizes `scratch`
    /// from `external_value` whenever this input is not actively being edited.
    ///
    /// Eliminates consumer-side post-render buffer synchronization boilerplate (such as resetting
    /// edit scratch buffers after selection changes or external Undo/Redo operations).
    pub fn prop_text_synced(
        &mut self,
        label: &str,
        key: UiTag,
        scratch: &mut String,
        external_value: &str,
    ) -> WidgetResponse {
        self.prop_text_synced_with_options(
            label,
            key,
            scratch,
            external_value,
            PropertyTextOptions::default(),
        )
    }

    /// Emits a synchronized two-way bound text input property row with explicit [`PropertyTextOptions`].
    ///
    /// When the retained tree has no active text edit session matching the resolved widget tag,
    /// `scratch` is updated in-place to match `external_value` prior to building the text node.
    /// While an editing session is active for this tag, in-progress user edits in `scratch` are preserved.
    pub fn prop_text_synced_with_options(
        &mut self,
        label: &str,
        key: UiTag,
        scratch: &mut String,
        external_value: &str,
        options: PropertyTextOptions<'_>,
    ) -> WidgetResponse {
        let tag = options.custom_tag.unwrap_or_else(|| key.raw());
        let is_editing_this = self
            .tree
            .event_state
            .active_text_edit
            .as_ref()
            .is_some_and(|session| session.tag == tag);

        if !is_editing_this && scratch.as_str() != external_value {
            scratch.clear();
            scratch.push_str(external_value);
        }

        self.prop_text_with_options(label, scratch, options.with_custom_tag(tag))
    }

    /// Emits a standardized text input property row with custom configuration options.
    pub fn property_text_with_options(
        &mut self,
        label: &str,
        value: &str,
        options: PropertyTextOptions<'_>,
    ) -> PropertyTextResponse {
        let tag = options.custom_tag.unwrap_or_else(|| self.tag_for(label));
        let mut text_response = PropertyTextResponse::default();

        let row_id = self.property_row_styled_with_insets(
            label,
            options.label_width,
            options.margin_insets,
            |slot| {
                let (visible_label, _) = split_label_id(label);
                let sanitized_label = visible_label.trim_end_matches(':').trim();
                let box_name = format!("{}InputBox", sanitized_label);
                let text_name = format!("{}InputText", sanitized_label);

                let is_hovered = slot.hovered_tag == Some(tag);

                let (bg, border_col) = if options.is_editing {
                    (
                        Color::rgba(0.086, 0.090, 0.106, 1.0),
                        Color::rgba(0.353, 0.376, 0.439, 0.95),
                    )
                } else if is_hovered {
                    (
                        Color::rgba(0.125, 0.133, 0.149, 0.98),
                        Color::rgba(0.271, 0.282, 0.329, 0.95),
                    )
                } else {
                    (
                        Color::rgba(0.106, 0.110, 0.125, 0.98),
                        Color::rgba(0.173, 0.180, 0.208, 0.85),
                    )
                };

                let box_style = Style::new()
                    .flex_grow(1.0)
                    .height(24.0)
                    .background(bg)
                    .border(1.0, border_col)
                    .border_radius(5.0)
                    .padding_insets(Insets::new(0.0, 8.0, 0.0, 8.0))
                    .flex_row()
                    .align_items(AlignItems::Center);

                let display_text = if options.is_editing {
                    if options.is_all_selected {
                        value.to_owned()
                    } else if options.blink_caret {
                        format!("{}|", value)
                    } else {
                        value.to_owned()
                    }
                } else if value.is_empty() {
                    options.placeholder.to_owned()
                } else {
                    value.to_owned()
                };

                let text_color = if options.is_editing {
                    Color::WHITE
                } else if value.is_empty() {
                    Color::rgba(0.50, 0.53, 0.60, 1.0)
                } else {
                    Color::rgba(0.886, 0.894, 0.918, 1.0)
                };

                let box_id = slot.tree.create_node();
                if let Some(node) = slot.tree.get_mut(box_id) {
                    node.set_name(box_name);
                    node.role = WidgetRole::TextInput;
                    node.tag = tag;
                    node.interactive = true;
                    node.cursor = Some(WidgetCursor::Text);
                    node.set_style(box_style);
                }
                let _ = slot.tree.add_child(slot.parent, box_id);

                let mut box_scope = slot.child_scope(box_id);
                let selection_range = options.selection.or({
                    if options.is_all_selected && !value.is_empty() {
                        Some((0, value.len()))
                    } else {
                        None
                    }
                });
                if options.is_editing
                    && let Some((start_byte, end_byte)) = selection_range
                    && !value.is_empty()
                {
                    let approx_char_w = 6.8;
                    let start_char_idx = value[..start_byte.min(value.len())].chars().count();
                    let end_char_idx = value[..end_byte.min(value.len())].chars().count();
                    let sel_start = start_char_idx.min(end_char_idx);
                    let sel_count = end_char_idx.saturating_sub(sel_start).max(1);
                    let sel_x = 6.0 + sel_start as f32 * approx_char_w;
                    let sel_w = sel_count as f32 * approx_char_w + 2.0;
                    let sel_name = format!("{}_Sel", sanitized_label);
                    let sel_style = Style::new()
                        .position_absolute()
                        .left(sel_x)
                        .top(3.5)
                        .width(sel_w)
                        .height(17.0)
                        .background(Color::rgba(0.14, 0.46, 0.88, 0.95))
                        .border_radius(3.0);
                    box_scope.empty_box_passive_named(sel_name, sel_style);
                }

                let text_id = box_scope.tree.create_node();
                if let Some(node) = box_scope.tree.get_mut(text_id) {
                    node.role = irisui_core::WidgetRole::Default;
                    node.set_name(text_name);
                    node.set_text(display_text);
                    node.font_size = 11.5;
                    node.line_height = 15.0;
                    node.text_color = text_color;
                    node.text_align = TextAlign::Left;
                    node.set_style(Style::new().flex_grow(1.0));
                }
                let _ = box_scope.tree.add_child(box_scope.parent, text_id);
                let captured_text_id = text_id;

                let (clicked, hovered, _) = slot.check_interaction(box_id);

                text_response = PropertyTextResponse {
                    response: WidgetResponse::new(box_id, clicked, hovered, false),
                    box_id,
                    text_id: captured_text_id,
                };
            },
        );

        if text_response.box_id == WidgetId::default() {
            text_response.box_id = row_id;
            text_response.response = self.response(row_id);
        }
        text_response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui_core::{Rect, UiTree};

    #[test]
    fn test_property_text_structure_and_layout() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node must exist");

        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.property_text_with_options(
            "🏷 Name:",
            "TestEntity",
            PropertyTextOptions::new().with_label_width(60.0),
        );

        assert!(resp.box_id != WidgetId::default());
        assert!(resp.text_id != WidgetId::default());

        let box_node = scope.tree().get(resp.box_id).expect("Box node must exist");
        assert_eq!(box_node.role, WidgetRole::TextInput);
        assert_eq!(box_node.cursor, Some(WidgetCursor::Text));

        let text_node = scope
            .tree()
            .get(resp.text_id)
            .expect("Text node must exist");
        assert_eq!(text_node.text.as_deref(), Some("TestEntity"));

        // Layout subtree and verify geometry computation
        scope.finish_layout(Rect::new(0.0, 0.0, 300.0, 50.0));

        let box_rect = scope.tree().get(resp.box_id).unwrap().computed_rect;
        assert!(box_rect.width > 100.0, "Box width must flex-expand");
        assert_eq!(box_rect.height, 24.0);
    }

    #[test]
    fn test_property_text_editing_caret() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node must exist");

        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.property_text_with_options(
            "Name",
            "Hero",
            PropertyTextOptions::new().with_editing(true, true),
        );

        let text_node = scope
            .tree()
            .get(resp.text_id)
            .expect("Text node must exist");
        assert_eq!(text_node.text.as_deref(), Some("Hero|"));
    }

    #[test]
    fn test_property_text_all_selected_capsule() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node must exist");

        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.property_text_with_options(
            "🏷 Name:",
            "Dynamic Cube",
            PropertyTextOptions::new()
                .with_editing(true, true)
                .with_all_selected(true),
        );

        let text_node = scope
            .tree()
            .get(resp.text_id)
            .expect("Text node must exist");
        assert_eq!(text_node.text.as_deref(), Some("Dynamic Cube"));

        let box_node = scope.tree().get(resp.box_id).expect("Box node must exist");
        assert_eq!(box_node.children.len(), 2);
        let sel_id = box_node.children[0];
        let sel_node = scope
            .tree()
            .get(sel_id)
            .expect("Selection capsule node must exist");
        assert_eq!(sel_node.name.as_deref(), Some("🏷 Name_Sel"));
        assert_eq!(
            sel_node.style.background_color,
            Color::rgba(0.14, 0.46, 0.88, 0.95)
        );

        scope.finish_layout(Rect::new(0.0, 0.0, 300.0, 50.0));
        let sel_node_after = scope
            .tree()
            .get(sel_id)
            .expect("Selection capsule node must exist after layout");
        assert!(
            sel_node_after.computed_rect.width < 100.0,
            "Capsule width {} must only cover text length",
            sel_node_after.computed_rect.width
        );
        assert!(sel_node_after.computed_rect.width >= 50.0);
    }

    #[test]
    fn test_prop_text_two_way_binding_structure_and_mutation() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");

        let mut scope = UiScope::new(&mut tree, root);
        let mut content = "Original".to_string();
        let resp = scope.prop_text("Text", &mut content);

        assert_eq!(content, "Original");
        assert!(!resp.changed());
        assert!(!resp.submitted());

        scope.finish_layout(Rect::new(0.0, 0.0, 300.0, 50.0));
        let tag = scope.tag_for("Text");
        let box_id = scope
            .tree()
            .find_node_by_tag(tag)
            .expect("Text input node must exist");
        let box_node = scope.tree().get(box_id).expect("Node must be retrieved");
        assert_eq!(box_node.role, WidgetRole::TextInput);
        assert_eq!(box_node.cursor, Some(WidgetCursor::Text));
    }

    #[test]
    fn test_prop_text_synced_lifecycle() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let key = UiTag::from_str("test.entity_name");
        let mut scratch = String::new();

        // 1. Initial sync before first render updates scratch from external value
        {
            let mut scope = UiScope::new(&mut tree, root);
            let _ = scope.prop_text_synced("Name:", key, &mut scratch, "Hero");
        }
        assert_eq!(scratch, "Hero");

        // 2. While active text edit is running for `key`, external_value does not clobber scratch
        tree.event_state
            .start_text_edit(None, key.raw(), "HeroTyped", 9, None);
        scratch = "HeroTyped".to_string();
        {
            let mut scope = UiScope::new(&mut tree, root);
            let _ = scope.prop_text_synced("Name:", key, &mut scratch, "Hero");
        }
        assert_eq!(scratch, "HeroTyped");

        // 3. Once editing ends, scratch re-syncs to updated external value (e.g. Undo or selection swap)
        tree.event_state.clear_text_edit();
        {
            let mut scope = UiScope::new(&mut tree, root);
            let _ = scope.prop_text_synced("Name:", key, &mut scratch, "Villain");
        }
        assert_eq!(scratch, "Villain");
    }
}
