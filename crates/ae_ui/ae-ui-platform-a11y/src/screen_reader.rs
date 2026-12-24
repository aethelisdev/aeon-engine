// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Desktop screen-reader bridge wrapping `accesskit_winit::Adapter` with zero `unsafe`.
//! Falls back to a harmless no-op on Android targets.

use accesskit::{ActionRequest, TreeUpdate};
use std::sync::{Arc, Mutex};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

/// Shared queue receiving OS assistive-technology action requests and initial tree requests.
#[derive(Default)]
struct AdapterInbox {
    actions: Vec<ActionRequest>,
    pending_initial: Option<TreeUpdate>,
    activation_requested: bool,
}

/// Safe host adapter feeding [`TreeUpdate`] diffs from `UnifiedRuntimeUiPass` into the OS
/// accessibility tree (`NVDA`/`Narrator`/`VoiceOver`/`Orca`) via `accesskit_winit`.
pub struct OsScreenReaderAdapter {
    #[cfg(not(target_os = "android"))]
    adapter: accesskit_winit::Adapter,
    inbox: Arc<Mutex<AdapterInbox>>,
}

#[cfg(not(target_os = "android"))]
struct SharedActivationHandler {
    inbox: Arc<Mutex<AdapterInbox>>,
}

#[cfg(not(target_os = "android"))]
impl accesskit::ActivationHandler for SharedActivationHandler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let mut guard = self.inbox.lock().ok()?;
        guard.activation_requested = true;
        guard.pending_initial.take()
    }
}

#[cfg(not(target_os = "android"))]
struct SharedActionHandler {
    inbox: Arc<Mutex<AdapterInbox>>,
}

#[cfg(not(target_os = "android"))]
impl accesskit::ActionHandler for SharedActionHandler {
    fn do_action(&mut self, request: ActionRequest) {
        if let Ok(mut guard) = self.inbox.lock() {
            guard.actions.push(request);
        }
    }
}

#[cfg(not(target_os = "android"))]
struct SharedDeactivationHandler;

#[cfg(not(target_os = "android"))]
impl accesskit::DeactivationHandler for SharedDeactivationHandler {
    fn deactivate_accessibility(&mut self) {}
}

impl OsScreenReaderAdapter {
    /// Creates a live screen-reader adapter bound to `window` (no-op stub on Android).
    #[must_use]
    pub fn new(event_loop: &ActiveEventLoop, window: &Window) -> Self {
        let inbox = Arc::new(Mutex::new(AdapterInbox::default()));
        #[cfg(not(target_os = "android"))]
        let adapter = accesskit_winit::Adapter::with_direct_handlers(
            event_loop,
            window,
            SharedActivationHandler {
                inbox: Arc::clone(&inbox),
            },
            SharedActionHandler {
                inbox: Arc::clone(&inbox),
            },
            SharedDeactivationHandler,
        );
        #[cfg(target_os = "android")]
        let _ = (event_loop, window);
        Self {
            #[cfg(not(target_os = "android"))]
            adapter,
            inbox,
        }
    }

    /// Forwards window lifecycle and focus events to the underlying OS accessibility adapter.
    pub fn process_event(&mut self, window: &Window, event: &WindowEvent) {
        #[cfg(not(target_os = "android"))]
        self.adapter.process_event(window, event);
        #[cfg(target_os = "android")]
        let _ = (window, event);
    }

    /// Publishes `update` to the OS screen reader if active, or caches it as the initial tree
    /// awaiting the first assistive-technology activation request.
    pub fn update_if_active(&mut self, update: TreeUpdate) {
        if let Ok(mut guard) = self.inbox.lock()
            && !guard.activation_requested
        {
            guard.pending_initial = Some(update.clone());
        }
        #[cfg(not(target_os = "android"))]
        self.adapter.update_if_active(|| update);
    }

    /// Drains action requests submitted by assistive technologies since the last poll.
    pub fn drain_actions(&mut self) -> Vec<ActionRequest> {
        let Ok(mut guard) = self.inbox.lock() else {
            return Vec::new();
        };
        std::mem::take(&mut guard.actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::{Action, Node, NodeId, Role, TreeId, TreeInfo};

    #[test]
    fn test_adapter_inbox_buffers_initial_tree_and_drains_actions() {
        let inbox = Arc::new(Mutex::new(AdapterInbox::default()));
        {
            let mut guard = inbox.lock().expect("lock");
            guard.actions.push(ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: NodeId(7),
                data: None,
            });
            guard.pending_initial = Some(TreeUpdate {
                nodes: vec![(NodeId(1), Node::new(Role::Window))],
                tree: Some(TreeInfo::new(NodeId(1))),
                tree_id: TreeId::ROOT,
                focus: NodeId(1),
            });
        }
        let mut guard = inbox.lock().expect("lock");
        let drained = std::mem::take(&mut guard.actions);
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].target_node, NodeId(7));
        assert!(guard.pending_initial.take().is_some());
        assert!(guard.pending_initial.is_none());
    }
}
