// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Interaction events, hit-testing, focus management, and widget event dispatching.

use crate::geometry::Point;
use crate::id::WidgetId;
use crate::tree::UiTree;
use std::path::PathBuf;

/// Mouse button identifiers for pointer interaction events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MouseButton {
    /// Primary left mouse button.
    #[default]
    Left,
    /// Secondary right mouse button (context menus, navigation).
    Right,
    /// Middle mouse button / scroll wheel press.
    Middle,
    /// Auxiliary mouse button indexed by hardware code.
    Other(u16),
}

/// Virtual key codes for keyboard navigation and input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// Backspace key for deleting previous character.
    Backspace,
    /// Delete key for deleting next character.
    Delete,
    /// Enter / Return key for submitting or confirming input.
    Enter,
    /// Escape key for cancelling or unfocusing.
    Escape,
    /// Left arrow key.
    ArrowLeft,
    /// Right arrow key.
    ArrowRight,
    /// Up arrow key.
    ArrowUp,
    /// Down arrow key.
    ArrowDown,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Tab key for focus traversal.
    Tab,
    /// Spacebar key.
    Space,
    /// Printable text character.
    Character(char),
    /// Other unmapped hardware key.
    Other,
}

/// Snapshot of active keyboard modifier keys maintained across UI event dispatches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct InputModifiers {
    /// Whether the Control (or Command on macOS) modifier key is currently held.
    pub ctrl: bool,
    /// Whether the Shift modifier key is currently held.
    pub shift: bool,
    /// Whether the Alt (or Option on macOS) modifier key is currently held.
    pub alt: bool,
}

impl InputModifiers {
    /// Creates an empty modifier state with no keys held.
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// Creates a modifier snapshot from explicit `ctrl` and `shift` booleans (`alt = false`).
    #[inline]
    #[must_use]
    pub const fn from_ctrl_shift(ctrl: bool, shift: bool) -> Self {
        Self {
            ctrl,
            shift,
            alt: false,
        }
    }

    /// Creates a modifier snapshot from explicit `ctrl`, `shift`, and `alt` booleans.
    #[inline]
    #[must_use]
    pub const fn from_ctrl_shift_alt(ctrl: bool, shift: bool, alt: bool) -> Self {
        Self { ctrl, shift, alt }
    }

    /// Returns `true` if Control (or Command on macOS) is currently held.
    #[inline]
    #[must_use]
    pub const fn ctrl(&self) -> bool {
        self.ctrl
    }

    /// Returns `true` if Shift is currently held.
    #[inline]
    #[must_use]
    pub const fn shift(&self) -> bool {
        self.shift
    }

    /// Returns `true` if Alt (or Option on macOS) is currently held.
    #[inline]
    #[must_use]
    pub const fn alt(&self) -> bool {
        self.alt
    }
}

/// Interactive state of a widget node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WidgetState {
    /// Default idle state.
    #[default]
    Normal,
    /// Pointer is currently hovering over the widget.
    Hovered,
    /// Pointer button is currently pressed down on the widget.
    Pressed,
    /// Widget currently owns keyboard or input focus.
    Focused,
    /// Widget is disabled and ignores interaction events.
    Disabled,
}

/// Incoming raw interaction events from the windowing system.
#[derive(Debug, Clone, PartialEq)]
pub enum UiEvent {
    /// Cursor moved to a new screen-space coordinate.
    MouseMove {
        /// Absolute coordinate in screen pixels.
        point: Point,
    },
    /// Mouse button pressed down at a specific coordinate.
    MouseDown {
        /// Pressed mouse button.
        button: MouseButton,
        /// Screen coordinate where the press occurred.
        point: Point,
    },
    /// Mouse button released at a specific coordinate.
    MouseUp {
        /// Released mouse button.
        button: MouseButton,
        /// Screen coordinate where the release occurred.
        point: Point,
    },
    /// Mouse wheel or touchpad scroll delta.
    MouseScroll {
        /// Horizontal scroll amount.
        delta_x: f32,
        /// Vertical scroll amount.
        delta_y: f32,
        /// Screen coordinate of the cursor during scroll.
        point: Point,
    },
    /// Keyboard key press or release.
    KeyboardInput {
        /// Key code of the pressed/released key.
        key: KeyCode,
        /// Optional UTF-8 text representation produced by the key event.
        text: Option<String>,
        /// Whether the key was pressed (`true`) or released (`false`).
        is_pressed: bool,
        /// Whether the Control (or Command on macOS) modifier key was held.
        ctrl_held: bool,
        /// Whether the Shift modifier key was held.
        shift_held: bool,
    },
    /// Keyboard modifier flags changed (Ctrl / Shift / Alt press or release).
    ModifiersChanged {
        /// Whether the Control (or Command on macOS) modifier key is currently held.
        ctrl_held: bool,
        /// Whether the Shift modifier key is currently held.
        shift_held: bool,
        /// Whether the Alt (or Option on macOS) modifier key is currently held.
        alt_held: bool,
    },
    /// Operating system IME input composition or commit.
    Ime(ImeEvent),
    /// A file is hovered over the window, with optional screen coordinates when supplied by the compositor.
    FileHovered {
        /// File system path of the file being hovered over the window.
        path: PathBuf,
        /// Screen coordinate in logical pixels, or `None` when the OS drag source omits live cursor coordinates.
        point: Option<Point>,
    },
    /// One or more files were dropped onto the window, with optional screen coordinates when supplied by the compositor.
    FileDropped {
        /// File system paths of the dropped files.
        paths: Vec<PathBuf>,
        /// Screen coordinate in logical pixels, or `None` when the OS drop occurred without a tracked pointer location.
        point: Option<Point>,
    },
    /// An in-progress file drag/drop operation was cancelled or exited the window.
    FileCancelled,
}

impl UiEvent {
    /// Extracts the physical or logical screen coordinate of the pointer cursor for events carrying spatial data.
    ///
    /// Returns `Some(point)` for `MouseMove`, `MouseDown`, `MouseUp`, `MouseScroll`, and positioned file drag events.
    /// Returns `None` for keyboard, IME, cancellation, and unpositioned OS file drag events.
    #[must_use]
    #[inline]
    pub const fn pointer_position(&self) -> Option<Point> {
        match self {
            Self::MouseMove { point }
            | Self::MouseDown { point, .. }
            | Self::MouseUp { point, .. }
            | Self::MouseScroll { point, .. } => Some(*point),
            Self::FileHovered { point, .. } | Self::FileDropped { point, .. } => *point,
            Self::KeyboardInput { .. }
            | Self::ModifiersChanged { .. }
            | Self::Ime(_)
            | Self::FileCancelled => None,
        }
    }

    /// Returns `true` if this event represents an external operating system file drag-and-drop gesture.
    ///
    /// Matches [`Self::FileHovered`], [`Self::FileDropped`], and [`Self::FileCancelled`].
    #[must_use]
    #[inline]
    pub const fn is_file_drag_event(&self) -> bool {
        matches!(
            self,
            Self::FileHovered { .. } | Self::FileDropped { .. } | Self::FileCancelled
        )
    }

    /// Extracts the slice of dropped file system paths and optional drop coordinates if this is a [`Self::FileDropped`] event.
    #[must_use]
    #[inline]
    pub fn file_drop_payload(&self) -> Option<(&[PathBuf], Option<Point>)> {
        match self {
            Self::FileDropped { paths, point } => Some((paths.as_slice(), *point)),
            _ => None,
        }
    }

    /// Extracts the hovered file path and optional hover coordinates if this is a [`Self::FileHovered`] event.
    #[must_use]
    #[inline]
    pub fn file_hover_payload(&self) -> Option<(&std::path::Path, Option<Point>)> {
        match self {
            Self::FileHovered { path, point } => Some((path.as_path(), *point)),
            _ => None,
        }
    }
}

/// Target resolution metadata for an incoming file drag-and-drop operation against the UI hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileDropTarget {
    /// Deepest interactive widget node located beneath the cursor coordinate.
    pub widget_id: WidgetId,
    /// Semantic 64-bit tag assigned to the targeted widget.
    pub tag: u64,
    /// Nearest ancestor invalidation boundary container (e.g. dock panel root) hosting the target widget.
    pub boundary_id: Option<WidgetId>,
}

impl FileDropTarget {
    /// Constructs a new file drop target descriptor.
    #[must_use]
    #[inline]
    pub const fn new(widget_id: WidgetId, tag: u64, boundary_id: Option<WidgetId>) -> Self {
        Self {
            widget_id,
            tag,
            boundary_id,
        }
    }
}

/// Operating system Input Method Editor (IME) composition and commit events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeEvent {
    /// IME composition enabled by system.
    Enabled,
    /// In-progress uncommitted composition string and optional cursor range `(start, end)`.
    Preedit(String, Option<(usize, usize)>),
    /// Finalized committed text string.
    Commit(String),
    /// IME composition disabled by system.
    Disabled,
}

/// High-level interaction event emitted to widget callbacks.
#[derive(Debug, Clone, PartialEq)]
pub enum InteractionEvent {
    /// Cursor entered the widget bounds.
    HoverEnter,
    /// Cursor exited the widget bounds.
    HoverLeave,
    /// Mouse button was clicked (down + up) within the widget bounds.
    Click {
        /// Clicked button.
        button: MouseButton,
    },
    /// Dragging active with pointer displacement delta.
    Drag {
        /// Distance moved since the previous frame in pixels.
        delta: Point,
    },
    /// Text was inputted into the focused widget.
    TextInput {
        /// The new accumulated string value.
        text: String,
    },
    /// In-progress IME composition preedit string.
    ImePreedit {
        /// In-progress text.
        text: String,
        /// Selection or cursor range within preedit string.
        cursor: Option<(usize, usize)>,
    },
    /// Finalized committed IME text string.
    ImeCommit {
        /// Committed string value.
        text: String,
    },
    /// Key was pressed while this widget was focused.
    KeyDown {
        /// Pressed key.
        key: KeyCode,
    },
    /// Widget gained user input focus.
    FocusGained,
    /// Widget lost user input focus.
    FocusLost,
}

/// Global focus and active interaction state manager for the UI hierarchy.
#[derive(Debug, Clone, Default)]
pub struct FocusManager {
    /// Widget currently owning keyboard input focus.
    pub focused: Option<WidgetId>,
    /// Semantic 64-bit tag currently owning keyboard input focus.
    pub focused_tag: Option<u64>,
    /// Widget currently hovered by the pointer cursor.
    pub hovered: Option<WidgetId>,
    /// Widget currently pressed down by the pointer.
    pub pressed: Option<WidgetId>,
    /// Screen coordinate where mouse press initiated.
    pub press_origin: Option<Point>,
}

impl FocusManager {
    /// Creates a new, unpopulated focus manager.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets keyboard input focus to the specified widget.
    pub fn set_focus(&mut self, id: WidgetId) {
        self.focused = Some(id);
    }

    /// Sets keyboard input focus to the specified 64-bit semantic tag.
    pub fn set_focus_tag(&mut self, tag: u64) {
        self.focused_tag = if tag != 0 { Some(tag) } else { None };
    }

    /// Sets keyboard input focus to both a widget ID and its optional semantic tag.
    pub fn set_focus_target(&mut self, id: WidgetId, tag: u64) {
        self.focused = Some(id);
        self.focused_tag = if tag != 0 { Some(tag) } else { None };
    }

    /// Clears any active keyboard input focus from both widget and semantic tag.
    pub fn clear_focus(&mut self) {
        self.focused = None;
        self.focused_tag = None;
    }

    /// Returns whether any widget or semantic tag currently holds keyboard input focus.
    #[must_use]
    #[inline]
    pub fn has_focus(&self) -> bool {
        self.focused.is_some() || self.focused_tag.is_some()
    }

    /// Checks if a specific widget ID currently holds keyboard input focus.
    #[must_use]
    #[inline]
    pub fn is_focused(&self, id: WidgetId) -> bool {
        self.focused == Some(id)
    }

    /// Checks if a specific 64-bit semantic tag currently holds keyboard input focus.
    #[must_use]
    #[inline]
    pub fn is_tag_focused(&self, tag: u64) -> bool {
        tag != 0 && self.focused_tag == Some(tag)
    }

    /// Returns the currently focused 64-bit semantic tag, if any.
    #[must_use]
    #[inline]
    pub fn focused_tag(&self) -> Option<u64> {
        self.focused_tag
    }

    /// Returns the recommended screen rectangle for the OS IME composition popup.
    pub fn get_ime_cursor_area(&self, tree: &UiTree) -> Option<crate::geometry::Rect> {
        let focused_id = self.focused?;
        let node = tree.get(focused_id)?;
        Some(node.computed_rect)
    }

    /// Advances focus to the next interactive widget in the tree (Tab traversal).
    pub fn advance_focus(&mut self, tree: &UiTree, reverse: bool) {
        let mut interactive_nodes = Vec::new();
        if let Some(root) = tree.root() {
            tree.traverse_depth_first(root, &mut |id, node| {
                if node.interactive && node.visible {
                    interactive_nodes.push(id);
                }
            });
        }

        if interactive_nodes.is_empty() {
            self.focused = None;
            return;
        }

        let current_idx = self
            .focused
            .and_then(|f| interactive_nodes.iter().position(|&id| id == f));

        let next_idx = match current_idx {
            Some(idx) => {
                if reverse {
                    if idx == 0 {
                        interactive_nodes.len() - 1
                    } else {
                        idx - 1
                    }
                } else {
                    (idx + 1) % interactive_nodes.len()
                }
            }
            None => {
                if reverse {
                    interactive_nodes.len() - 1
                } else {
                    0
                }
            }
        };

        self.focused = Some(interactive_nodes[next_idx]);
    }

    /// Automatically synchronizes keyboard focus with the active text editing state of the UI tree.
    ///
    /// If no active text editing session is present and this manager holds focus, clears focus
    /// and returns `true`. If an active text edit session is present, aligns the focused tag and node ID.
    pub fn auto_sync_focus_state(&mut self, tree: &UiTree) -> bool {
        if tree.event_state.active_text_edit.is_none() && self.has_focus() {
            self.clear_focus();
            true
        } else if let Some(ref edit) = tree.event_state.active_text_edit {
            self.focused_tag = Some(edit.tag);
            if self.focused.is_none() {
                self.focused = tree.find_node_by_tag(edit.tag);
            }
            false
        } else {
            false
        }
    }
}

/// Dispatches raw `UiEvent` inputs into target widgets and returns high-level responses.
pub struct EventDispatcher;

impl EventDispatcher {
    /// Dispatches a raw `UiEvent` into the UI tree, updating the `FocusManager` and returning emitted interaction events.
    pub fn dispatch(
        tree: &mut UiTree,
        focus: &mut FocusManager,
        event: UiEvent,
    ) -> Vec<(WidgetId, InteractionEvent)> {
        let mut emitted = Vec::new();

        match event {
            UiEvent::MouseMove { point } => {
                let hit = tree.hit_test_layered(point);

                // Check for hover changes
                if hit != focus.hovered {
                    if let Some(old_hover) = focus.hovered {
                        emitted.push((old_hover, InteractionEvent::HoverLeave));
                    }
                    if let Some(new_hover) = hit {
                        emitted.push((new_hover, InteractionEvent::HoverEnter));
                    }
                    focus.hovered = hit;
                }

                // Check for active dragging
                if let Some(pressed_id) = focus.pressed
                    && let Some(origin) = focus.press_origin
                {
                    let delta = Point::new(point.x - origin.x, point.y - origin.y);
                    emitted.push((pressed_id, InteractionEvent::Drag { delta }));
                }
            }
            UiEvent::MouseDown { button: _, point } => {
                let hit = tree.hit_test_layered(point);
                focus.pressed = hit;
                focus.press_origin = Some(point);

                // Focus transition
                if hit != focus.focused {
                    if let Some(old_focus) = focus.focused {
                        emitted.push((old_focus, InteractionEvent::FocusLost));
                    }
                    if let Some(new_focus) = hit {
                        emitted.push((new_focus, InteractionEvent::FocusGained));
                    }
                    focus.focused = hit;
                }
            }
            UiEvent::MouseUp { button, point } => {
                let hit = tree.hit_test_layered(point);

                if let Some(pressed_id) = focus.pressed
                    && hit == Some(pressed_id)
                {
                    emitted.push((pressed_id, InteractionEvent::Click { button }));
                }

                focus.pressed = None;
                focus.press_origin = None;
            }
            UiEvent::KeyboardInput {
                key,
                text,
                is_pressed,
                ..
            } => {
                if is_pressed {
                    if key == KeyCode::Tab {
                        focus.advance_focus(tree, false);
                    }

                    if let Some(focused_id) = focus.focused {
                        emitted.push((focused_id, InteractionEvent::KeyDown { key }));
                        if let Some(txt) = text {
                            emitted.push((focused_id, InteractionEvent::TextInput { text: txt }));
                        }
                    }
                }
            }
            UiEvent::Ime(ime_event) => {
                if let Some(focused_id) = focus.focused {
                    match ime_event {
                        ImeEvent::Preedit(text, cursor) => {
                            emitted
                                .push((focused_id, InteractionEvent::ImePreedit { text, cursor }));
                        }
                        ImeEvent::Commit(text) => {
                            emitted.push((focused_id, InteractionEvent::ImeCommit { text }));
                        }
                        _ => {}
                    }
                }
            }
            UiEvent::MouseScroll { .. }
            | UiEvent::ModifiersChanged { .. }
            | UiEvent::FileHovered { .. }
            | UiEvent::FileDropped { .. }
            | UiEvent::FileCancelled => {}
        }

        emitted
    }
}

/// Result of a hit-test operation against the active UI hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitTestResult {
    /// Deepest interactive `WidgetId` under the cursor.
    pub target: WidgetId,
}
