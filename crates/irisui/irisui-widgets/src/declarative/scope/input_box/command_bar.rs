// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Command / REPL Input Bar (`UiScope::command_input_bar`)
//!
//! Provides a reusable horizontal prompt bar combining an optional leading prefix,
//! optional target status badge, two-way bound [`TextInputField`], and submit button
//! that unifies Enter confirmation and button click into [`CommandInputBarResponse::on_submit`].

use super::bound_field::TextInputField;
use crate::declarative::scope::core::UiScope;
use crate::declarative::widget::Button;
use crate::input::TextInputState;
use irisui_core::{AlignItems, Color, Insets, Style, TextAlign};

/// Descriptor configuring a declarative [`UiScope::command_input_bar`] widget.
#[derive(Debug, Clone, Copy)]
pub struct CommandInputBarSpec<'a> {
    /// Debug/inspection node name for the bar root container.
    pub name: &'a str,
    /// Optional leading prompt glyph or prefix label (e.g., `">"`).
    pub prefix: &'a str,
    /// Color applied to [`Self::prefix`].
    pub prefix_color: Color,
    /// Optional compact status pill `(label, accent_color)` placed before the text box.
    pub badge: Option<(&'a str, Color)>,
    /// Placeholder hint shown while the input buffer is empty.
    pub placeholder: &'a str,
    /// Caption rendered on the trailing action submit button.
    pub submit_label: &'a str,
    /// Semantic interaction tag bound to the text input box.
    pub input_tag: u64,
    /// Semantic interaction tag bound to the submit button.
    pub submit_tag: u64,
    /// Whether command submission is active (inactive disables emission on Enter/click).
    pub active: bool,
    /// Bar height in logical pixels (defaults to `32.0`).
    pub height: f32,
}

impl<'a> CommandInputBarSpec<'a> {
    /// Constructs a command bar descriptor with default `32.0px` height and `"Run"` submit caption.
    #[inline]
    #[must_use]
    pub const fn new(name: &'a str, input_tag: u64, submit_tag: u64) -> Self {
        Self {
            name,
            prefix: ">",
            prefix_color: Color::rgba(0.0, 0.85, 1.0, 0.95),
            badge: None,
            placeholder: "Enter expression...",
            submit_label: "Run",
            input_tag,
            submit_tag,
            active: true,
            height: 32.0,
        }
    }

    /// Sets the leading prompt prefix text and color.
    #[inline]
    #[must_use]
    pub const fn prefix(mut self, prefix: &'a str, color: Color) -> Self {
        self.prefix = prefix;
        self.prefix_color = color;
        self
    }

    /// Attaches an optional status badge pill before the text input field.
    #[inline]
    #[must_use]
    pub const fn badge(mut self, badge: Option<(&'a str, Color)>) -> Self {
        self.badge = badge;
        self
    }

    /// Sets the input placeholder string.
    #[inline]
    #[must_use]
    pub const fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// Sets the trailing submit button caption.
    #[inline]
    #[must_use]
    pub const fn submit_label(mut self, label: &'a str) -> Self {
        self.submit_label = label;
        self
    }

    /// Sets whether command submission is currently enabled.
    #[inline]
    #[must_use]
    pub const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Overrides bar height in logical pixels.
    #[inline]
    #[must_use]
    pub const fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

/// Immediate-mode fluent response returned by [`UiScope::command_input_bar`].
///
/// Unifies buffer modification notifications (`on_change`) and non-empty command submissions
/// (`on_submit`) from both keyboard confirmation (`Enter`) and submit button clicks.
#[derive(Debug, Clone, Default)]
pub struct CommandInputBarResponse {
    /// `true` if the input buffer was edited or cleared this frame.
    pub changed: bool,
    /// Non-empty trimmed command text when submitted this frame while `active == true`.
    pub submitted_command: Option<String>,
}

impl CommandInputBarResponse {
    /// Executes `f` when the text buffer changed during this frame, returning `self` for chaining.
    #[inline]
    pub fn on_change(self, f: impl FnOnce()) -> Self {
        if self.changed {
            f();
        }
        self
    }

    /// Executes `f` with the trimmed non-empty command text when submitted (Enter or submit button),
    /// returning `self` for fluent chaining.
    #[inline]
    pub fn on_submit(self, f: impl FnOnce(&str)) -> Self {
        if let Some(cmd) = self.submitted_command.as_deref() {
            f(cmd);
        }
        self
    }
}

impl UiScope<'_> {
    /// Emits a horizontal command / REPL prompt bar with optional prefix, target badge,
    /// two-way [`TextInputField`], and unified Enter/button submission response.
    pub fn command_input_bar(
        &mut self,
        spec: &CommandInputBarSpec<'_>,
        state: &mut TextInputState,
    ) -> CommandInputBarResponse {
        let mut changed = false;
        let mut submitted = false;

        self.container_named(
            spec.name,
            Style::new()
                .flex_row()
                .align_items(AlignItems::Center)
                .gap(6.0)
                .height(spec.height.max(24.0))
                .flex_shrink(0.0)
                .padding_insets(Insets::new(0.0, 8.0, 0.0, 8.0))
                .background(Color::rgba(0.03, 0.035, 0.05, 0.98))
                .border(1.0, Color::rgba(1.0, 1.0, 1.0, 0.08)),
            |bar| {
                if !spec.prefix.is_empty() {
                    bar.label_styled_passive(
                        "CommandBarPrefix",
                        spec.prefix,
                        11.0,
                        spec.prefix_color,
                        TextAlign::Left,
                        Style::new().flex_shrink(0.0),
                    );
                }

                if let Some((badge_text, badge_color)) = spec.badge {
                    bar.status_badge(badge_text, badge_color);
                }

                let input_resp = bar.add(
                    TextInputField::new(state)
                        .placeholder(spec.placeholder)
                        .clearable(true)
                        .tag(spec.input_tag),
                );
                changed |= input_resp.changed();
                submitted |= input_resp.submitted();

                let btn_resp = bar.add(
                    Button::new(spec.submit_label)
                        .small()
                        .active(spec.active)
                        .tag(spec.submit_tag),
                );
                submitted |= btn_resp.clicked() && !btn_resp.dragged();
            },
        );

        let trimmed = state.text().trim();
        let submitted_command = if spec.active && submitted && !trimmed.is_empty() {
            Some(trimmed.to_owned())
        } else {
            None
        };

        CommandInputBarResponse {
            changed,
            submitted_command,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui_core::{UiTag, UiTree};

    const TAG_INPUT: u64 = UiTag::from_str("cmd.input").raw();
    const TAG_SUBMIT: u64 = UiTag::from_str("cmd.submit").raw();

    #[test]
    fn test_command_input_bar_submits_only_when_active_and_non_empty() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let mut state = TextInputState::new("  speed * 2.0  ");

        // Negative 1: inactive bar suppresses submission even when submit button clicked.
        tree.event_state.frame_clicked_tag = Some(TAG_SUBMIT);
        let mut inactive_captured = None;
        {
            let mut scope = UiScope::new(&mut tree, root);
            scope
                .command_input_bar(
                    &CommandInputBarSpec::new("TestBar", TAG_INPUT, TAG_SUBMIT).active(false),
                    &mut state,
                )
                .on_submit(|cmd| inactive_captured = Some(cmd.to_owned()));
        }
        assert_eq!(inactive_captured, None);

        // Negative 2: active bar with whitespace-only buffer suppresses submission.
        tree.clear();
        let root = tree.create_root().expect("root node");
        let mut empty_state = TextInputState::new("   ");
        tree.event_state.frame_clicked_tag = Some(TAG_SUBMIT);
        let mut empty_captured = None;
        {
            let mut scope = UiScope::new(&mut tree, root);
            scope
                .command_input_bar(
                    &CommandInputBarSpec::new("TestBar", TAG_INPUT, TAG_SUBMIT).active(true),
                    &mut empty_state,
                )
                .on_submit(|cmd| empty_captured = Some(cmd.to_owned()));
        }
        assert_eq!(empty_captured, None);

        // Positive: active bar trims and delivers submitted command on button click.
        tree.clear();
        let root = tree.create_root().expect("root node");
        tree.event_state.frame_clicked_tag = Some(TAG_SUBMIT);
        let mut captured = None;
        {
            let mut scope = UiScope::new(&mut tree, root);
            scope
                .command_input_bar(
                    &CommandInputBarSpec::new("TestBar", TAG_INPUT, TAG_SUBMIT)
                        .prefix("rhai>", Color::CYAN)
                        .badge(Some(("player.rhai", Color::CYAN)))
                        .submit_label("▶ Eval")
                        .active(true),
                    &mut state,
                )
                .on_submit(|cmd| captured = Some(cmd.to_owned()));
        }
        assert_eq!(captured.as_deref(), Some("speed * 2.0"));
    }
}
