// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Generic coordinator promoting detached [`irisui_dock::FloatingWindow`] entries into
//! independent secondary OS windows and queuing their open/close lifecycle commands.

use irisui_dock::{DockState, FloatingWindow};
use irisui_winit::{SecondaryWindowCommand, SecondaryWindowId, SecondaryWindowSpec};
use std::collections::BTreeSet;

/// High-bit namespace separating detached dock pane OS windows from application tool windows.
pub const DOCK_FLOATING_WINDOW_ID_BASE: u64 = 0xD000_0000_0000_0000;

/// Maps a `irisui-dock` floating window ID into a collision-free [`SecondaryWindowId`].
#[must_use]
pub const fn dock_floating_window_id(dock_win_id: u64) -> SecondaryWindowId {
    SecondaryWindowId(DOCK_FLOATING_WINDOW_ID_BASE | (dock_win_id & 0x0FFF_FFFF_FFFF_FFFF))
}

/// Extracts the underlying `irisui-dock` floating window ID when `id` belongs to a detached dock pane.
#[must_use]
pub const fn parse_dock_floating_window_id(id: SecondaryWindowId) -> Option<u64> {
    if (id.0 & 0xF000_0000_0000_0000) == DOCK_FLOATING_WINDOW_ID_BASE {
        Some(id.0 & 0x0FFF_FFFF_FFFF_FFFF)
    } else {
        None
    }
}

/// Generic lifecycle queue tracking detached dock panels promoted into secondary OS windows.
///
/// Hosts own this coordinator alongside their [`DockState`], keeping ID namespacing, command
/// deduplication, drag-capture release, and stale-window closing inside `irisui-workbench`.
#[derive(Debug, Default)]
pub struct DetachedDockSync {
    promoted_dock_windows: BTreeSet<u64>,
    pending_commands: Vec<SecondaryWindowCommand>,
}

impl DetachedDockSync {
    /// Creates an empty detached dock OS window coordinator.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues an open or focus command for an application tool window (e.g. dialogs, inspectors).
    pub fn queue_open(&mut self, spec: SecondaryWindowSpec) {
        self.pending_commands
            .push(SecondaryWindowCommand::Open(spec));
    }

    /// Queues a close command for `id`.
    pub fn queue_close(&mut self, id: SecondaryWindowId) {
        self.pending_commands
            .push(SecondaryWindowCommand::Close(id));
    }

    /// Drains all queued OS secondary window commands for execution by the platform event loop.
    pub fn take_commands(&mut self) -> Vec<SecondaryWindowCommand> {
        std::mem::take(&mut self.pending_commands)
    }

    /// Synchronizes `dock.floating_windows` with promoted OS windows using `spec_fn` to build
    /// each newly promoted window's [`SecondaryWindowSpec`].
    pub fn sync<TabId>(
        &mut self,
        dock: &mut DockState<TabId>,
        mut spec_fn: impl FnMut(&FloatingWindow<TabId>) -> SecondaryWindowSpec,
    ) {
        if dock.floating_windows.is_empty() && self.promoted_dock_windows.is_empty() {
            return;
        }
        self.promoted_dock_windows.retain(|dock_id| {
            if dock.floating_windows.iter().any(|w| w.id == *dock_id) {
                true
            } else {
                self.pending_commands
                    .push(SecondaryWindowCommand::Close(dock_floating_window_id(
                        *dock_id,
                    )));
                false
            }
        });
        for idx in 0..dock.floating_windows.len() {
            let win_id = dock.floating_windows[idx].id;
            if self.promoted_dock_windows.insert(win_id) {
                self.pending_commands
                    .push(SecondaryWindowCommand::Open(spec_fn(
                        &dock.floating_windows[idx],
                    )));
                dock.set_floating_os_window(win_id, true);
            }
        }
    }

    /// Closes a promoted dock floating window after the OS window receives `CloseRequested`.
    /// Returns `true` when `id` belonged to a detached dock panel.
    pub fn on_os_window_closed<TabId>(
        &mut self,
        dock: &mut DockState<TabId>,
        id: SecondaryWindowId,
    ) -> bool {
        if let Some(dock_id) = parse_dock_floating_window_id(id) {
            self.promoted_dock_windows.remove(&dock_id);
            let _ = dock.close_floating_window(dock_id);
            true
        } else {
            false
        }
    }

    /// Docks a promoted OS dock window back into the main dock tree and queues its OS close.
    pub fn dock_back<TabId>(&mut self, dock: &mut DockState<TabId>, id: SecondaryWindowId) -> bool {
        if let Some(dock_id) = parse_dock_floating_window_id(id) {
            self.promoted_dock_windows.remove(&dock_id);
            let _ = dock.dock_back_floating_window(dock_id);
            self.pending_commands
                .push(SecondaryWindowCommand::Close(id));
            true
        } else {
            false
        }
    }

    /// Closes a promoted dock OS window programmatically and queues its OS close.
    pub fn close_dock_window<TabId>(
        &mut self,
        dock: &mut DockState<TabId>,
        id: SecondaryWindowId,
    ) -> bool {
        if self.on_os_window_closed(dock, id) {
            self.pending_commands
                .push(SecondaryWindowCommand::Close(id));
            true
        } else {
            false
        }
    }

    /// Returns `true` when `id` maps to a live detached dock floating window in `dock`.
    #[must_use]
    pub fn is_dock_window_open<TabId>(dock: &DockState<TabId>, id: SecondaryWindowId) -> bool {
        parse_dock_floating_window_id(id)
            .is_some_and(|dock_id| dock.floating_windows.iter().any(|w| w.id == dock_id))
    }

    /// Returns the number of currently promoted detached dock OS windows.
    #[must_use]
    pub fn promoted_count(&self) -> usize {
        self.promoted_dock_windows.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui_core::Rect;
    use irisui_dock::DockTree;
    use irisui_winit::WindowChromeMode;

    #[test]
    fn test_dock_floating_window_id_roundtrip_and_isolation() {
        let tool_id = SecondaryWindowId(0xE000_0001);
        for raw in [0_u64, 1, 42, 0x0FFF_FFFF_FFFF_FFFF] {
            let win_id = dock_floating_window_id(raw);
            assert_ne!(win_id, tool_id);
            assert_eq!(parse_dock_floating_window_id(win_id), Some(raw));
        }
        assert_eq!(parse_dock_floating_window_id(tool_id), None);
        assert_eq!(parse_dock_floating_window_id(SecondaryWindowId(0)), None);
        assert_eq!(
            parse_dock_floating_window_id(dock_floating_window_id(u64::MAX)),
            Some(0x0FFF_FFFF_FFFF_FFFF)
        );
    }

    #[test]
    fn test_detached_dock_sync_promotes_dedups_docks_back_and_closes_stale() {
        let mut tree = DockTree::new();
        let root = tree.create_leaf(vec!["Viewport"]);
        tree.set_root(root);
        let mut dock = DockState::new(tree);
        let mut sync = DetachedDockSync::new();

        sync.sync(&mut dock, |w| {
            SecondaryWindowSpec::new(dock_floating_window_id(w.id), &w.title, 400.0, 300.0)
        });
        assert!(sync.take_commands().is_empty());

        let win_id = dock.open_or_focus_floating_tab(
            "Inspector",
            "Inspector",
            Rect::new(0.0, 0.0, 420.0, 320.0),
        );
        sync.sync(&mut dock, |w| {
            SecondaryWindowSpec::new(
                dock_floating_window_id(w.id),
                &w.title,
                w.rect.width,
                w.rect.height,
            )
        });
        assert!(dock.is_floating_os_window(win_id));
        let cmds = sync.take_commands();
        assert_eq!(cmds.len(), 1);
        match &cmds[0] {
            SecondaryWindowCommand::Open(spec) => {
                assert_eq!(spec.chrome, WindowChromeMode::CustomFrameless);
                assert!(!spec.decorations);
            }
            other => panic!("expected Open command, got {other:?}"),
        }

        // Duplicate sync emits no second Open command.
        sync.sync(&mut dock, |w| {
            SecondaryWindowSpec::new(dock_floating_window_id(w.id), &w.title, 400.0, 300.0)
        });
        assert!(sync.take_commands().is_empty());

        // Docking back clears promotion, clears external flag, and queues OS Close.
        let os_id = dock_floating_window_id(win_id);
        assert!(sync.dock_back(&mut dock, os_id));
        assert!(!dock.is_floating_os_window(win_id));
        assert!(dock.floating_windows.is_empty());
        assert_eq!(
            sync.take_commands(),
            vec![SecondaryWindowCommand::Close(os_id)]
        );

        // Negative case: closing unknown ID is a safe no-op.
        assert!(!sync.on_os_window_closed(&mut dock, SecondaryWindowId(0xE000_0001)));
        assert_eq!(sync.promoted_count(), 0);
    }

    #[test]
    fn test_repeated_sync_does_not_cancel_active_or_pending_dock_tab_drag() {
        let mut tree = DockTree::new();
        let root = tree.create_leaf(vec!["Viewport", "Inspector"]);
        tree.set_root(root);
        let mut dock = DockState::new(tree);
        let mut sync = DetachedDockSync::new();

        let _pref_id = dock.open_or_focus_floating_tab(
            "Preferences",
            "Preferences",
            Rect::new(0.0, 0.0, 720.0, 480.0),
        );
        sync.sync(&mut dock, |w| {
            SecondaryWindowSpec::new(dock_floating_window_id(w.id), &w.title, 720.0, 480.0)
        });
        let _ = sync.take_commands();

        // Simulate user starting a tab drag on a docked tab while Preferences OS window is open.
        dock.pending_tab_drag = Some(irisui_dock::PendingTabDrag::new(
            root,
            1,
            "Inspector",
            irisui_core::Point::new(120.0, 14.0),
            Rect::new(0.0, 0.0, 800.0, 600.0),
        ));
        sync.sync(&mut dock, |w| {
            SecondaryWindowSpec::new(dock_floating_window_id(w.id), &w.title, 720.0, 480.0)
        });
        assert!(
            dock.pending_tab_drag.is_some(),
            "subsequent sync() must never clear pending_tab_drag on unrelated docked tabs"
        );
    }
}
