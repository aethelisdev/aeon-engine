// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Secondary native OS window coordination promoting `Export Project` and every detached
//! `irisui-dock` floating window into independent OS windows (moveable across monitors,
//! resizable, maximizable, fullscreenable, and closable without exiting the main editor).

use crate::ui::editor_ui::EngineUi;
use crate::ui::iris_bridge::export_modal::{
    EXPORT_MODAL_TAG, EXPORT_WINDOW_ID, export_window_spec, render_export_project_body,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::panel_registry::EditorPanelContext;
use crate::ui::types::{EditorFrameData, EngineUiAction};
use irisui::dock::DockNode;
use irisui::prelude::*;
use irisui::winit::{SecondaryWindowCommand, SecondaryWindowId, SecondaryWindowSpec};
use irisui::workbench::ActionBus;
use std::collections::BTreeSet;

/// High-bit namespace separating detached dock pane OS windows from tool windows (`EXPORT_WINDOW_ID`).
pub const DOCK_FLOATING_WINDOW_ID_BASE: u64 = 0xD000_0000_0000_0000;

/// Tag for the secondary OS window header `Dock Back` button.
pub const SECONDARY_WIN_TAG_DOCK_BACK: u64 = UiTag::from_str("secondary_win.dock_back").raw();
/// Tag for the secondary OS window header `Fullscreen` toggle button.
pub const SECONDARY_WIN_TAG_FULLSCREEN: u64 = UiTag::from_str("secondary_win.fullscreen").raw();
/// Tag for the secondary OS window header `Close` button.
pub const SECONDARY_WIN_TAG_CLOSE: u64 = UiTag::from_str("secondary_win.close").raw();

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

/// Per-frame actions emitted while drawing a secondary OS window's UI tree.
#[derive(Debug, Default)]
pub struct SecondaryWindowFrameResult {
    /// `true` when the user clicked the window header `Fullscreen` toggle button.
    pub toggle_fullscreen: bool,
    /// Domain actions emitted by the tool window or detached dock panel on this frame.
    pub actions: Vec<EngineUiAction>,
}

fn secondary_header_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::SpaceBetween)
        .height(30.0)
        .flex_shrink(0.0)
        .padding_insets(Insets::new(4.0, 10.0, 4.0, 10.0))
        .background(Color::rgba(0.085, 0.095, 0.118, 0.98))
        .border(1.0, Color::rgba(0.18, 0.21, 0.28, 0.72))
}

fn secondary_body_style() -> Style {
    Style::new()
        .flex_col()
        .flex_grow(1.0)
        .min_height(0.0)
        .gap(8.0)
        .padding_insets(Insets::new(12.0, 14.0, 12.0, 14.0))
        .background(Color::rgba(0.068, 0.074, 0.092, 1.0))
}

fn floating_dock_spec(dock_win: &irisui::dock::FloatingWindow<PanelId>) -> SecondaryWindowSpec {
    SecondaryWindowSpec::new(
        dock_floating_window_id(dock_win.id),
        dock_win.title.clone(),
        dock_win.rect.width.max(360.0),
        dock_win.rect.height.max(260.0),
    )
    .min_size(280.0, 200.0)
    .resizable(true)
    .decorations(true)
}

fn active_tab_of(dock_win: &irisui::dock::FloatingWindow<PanelId>) -> Option<PanelId> {
    dock_win.tree.iter().find_map(|(_, node)| match node {
        DockNode::Leaf { tabs, active_tab } => tabs.get(*active_tab).copied(),
        DockNode::Split { .. } => None,
    })
}

fn emit_secondary_header_controls(
    row: &mut UiScope<'_>,
    show_dock_back: bool,
    on_dock_back: &mut bool,
    on_fullscreen: &mut bool,
    on_close: &mut bool,
) {
    row.when(show_dock_back, |inner| {
        inner
            .add(
                ToolbarButton::new("Dock Back")
                    .tag(SECONDARY_WIN_TAG_DOCK_BACK)
                    .tooltip("Return this detached panel back into the main editor layout"),
            )
            .on_click(|| *on_dock_back = true);
    });
    row.add(
        ToolbarButton::new("Fullscreen")
            .tag(SECONDARY_WIN_TAG_FULLSCREEN)
            .tooltip("Toggle borderless fullscreen for this OS window"),
    )
    .on_click(|| *on_fullscreen = true);
    row.add(
        ToolbarButton::new("Close")
            .tag(SECONDARY_WIN_TAG_CLOSE)
            .tooltip("Close this window without exiting the main editor"),
    )
    .on_click(|| *on_close = true);
}

fn emit_secondary_header(
    scope: &mut UiScope<'_>,
    title: &str,
    show_dock_back: bool,
    on_dock_back: &mut bool,
    on_fullscreen: &mut bool,
    on_close: &mut bool,
) {
    scope.container_named("SecondaryWinHeader", secondary_header_style(), |bar| {
        bar.label_styled_passive(
            "SecondaryWinTitle",
            title,
            11.5,
            Color::rgba(0.86, 0.90, 0.96, 0.98),
            TextAlign::Left,
            Style::new(),
        );
        bar.row_with().gap(6.0).show(|r| {
            emit_secondary_header_controls(
                r,
                show_dock_back,
                on_dock_back,
                on_fullscreen,
                on_close,
            );
        });
    });
}

fn emit_dock_panel_content(
    body: &mut UiScope<'_>,
    tab: PanelId,
    registry: &mut irisui::workbench::ScopedPanelRegistry<
        PanelId,
        crate::ui::panel_registry::EditorPanelScope,
    >,
    data: EditorFrameData<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
    dialog_host: &mut irisui::workbench::DialogHost<EngineUiAction>,
    notifier: &mut irisui::dock::DeferredNotifier<PanelId>,
) {
    registry
        .draw(
            &tab,
            body,
            &mut EditorPanelContext {
                data,
                action_bus,
                dialog_host,
                notifier,
                blink_caret: false,
                cursor_pos: Point::default(),
                screen_size: Size::default(),
                zoom_factor: 1.0,
                status_spans: None,
            },
        )
        .ok();
}

fn sync_dock_os_windows_state(
    dock: &mut irisui::dock::DockState<PanelId>,
    promoted: &mut BTreeSet<u64>,
    commands: &mut Vec<SecondaryWindowCommand>,
) {
    promoted.retain(|dock_id| {
        if dock.floating_windows.iter().any(|w| w.id == *dock_id) {
            true
        } else {
            commands.push(SecondaryWindowCommand::Close(dock_floating_window_id(
                *dock_id,
            )));
            false
        }
    });
    for win in &dock.floating_windows {
        if promoted.insert(win.id) {
            commands.push(SecondaryWindowCommand::Open(floating_dock_spec(win)));
        }
    }
    for dock_id in promoted.iter().copied() {
        dock.set_floating_os_window(dock_id, true);
    }
}

/// Lightweight read/write domain snapshot supplied to detached OS secondary windows.
pub struct SecondaryWindowHostData<'a> {
    /// Active simulation mode (`Edit` / `Play`).
    pub mode: &'a ae_core::modules::EngineMode,
    /// Whether the editor is in 2D mode.
    pub is_2d_mode: bool,
    /// Active world camera reference.
    pub camera: &'a ae_camera::Camera,
    /// Active ECS world.
    pub world: &'a ae_ecs::World,
    /// Editor selection/undo/config state.
    pub editor_state: &'a ae_editor::editor_state::EditorState,
    /// Active graphics settings.
    pub graphics_settings: &'a ae_renderer::graphics_settings::GraphicsSettings,
    /// Active snapping settings.
    pub snapping: &'a ae_editor::snapping::SnapSettings,
    /// Enabled engine modules set.
    pub enabled_modules: &'a std::collections::HashSet<ae_core::modules::EngineModule>,
    /// Loaded texture pool.
    pub textures: &'a ae_renderer::asset::AssetStorage<ae_renderer::render::TextureAsset>,
    /// Loaded 3D model pool.
    pub models: &'a ae_renderer::asset::AssetStorage<ae_renderer::render::ModelAsset>,
    /// Scripting runtime snapshot.
    pub scripting: crate::ui::scripting_types::EditorScriptingContext<'a>,
    /// 2D physics overlay context.
    pub physics_2d: crate::ui::physics_2d_types::EditorPhysics2DContext<'a>,
    /// Whether a viewport RTT texture is currently attached.
    pub has_viewport_texture: bool,
    /// Undo stack non-empty flag.
    pub can_undo: bool,
    /// Redo stack non-empty flag.
    pub can_redo: bool,
}

struct DockOsWinFlags {
    dock_back: bool,
    toggle_fs: bool,
    close_req: bool,
}

impl EngineUi {
    /// Returns the active Iris UI theme for synchronizing secondary OS window surfaces.
    #[must_use]
    pub fn active_theme(&self) -> Theme {
        self.host.workbench.tree.theme
    }

    /// Returns `true` while an asynchronous project export is running in the detached window.
    #[must_use]
    pub const fn is_export_running(&self) -> bool {
        self.export_modal.is_running
    }

    /// Queues an OS window open/focus command for the detached `Export Project` tool window.
    pub fn open_export_window(&mut self) {
        self.pending_secondary_commands
            .push(SecondaryWindowCommand::Open(export_window_spec()));
    }

    /// Promotes any triggered `EXPORT_MODAL_TAG` modal and every detached `dock.floating_windows`
    /// entry into real OS secondary windows, closing stale OS windows cleanly.
    pub fn sync_secondary_windows(&mut self) {
        if self
            .host
            .workbench
            .tree
            .is_modal_open(EXPORT_MODAL_TAG.raw())
        {
            self.host.workbench.tree.close_modal(EXPORT_MODAL_TAG.raw());
            self.open_export_window();
        }
        self.sync_floating_dock_os_windows();
    }

    fn sync_floating_dock_os_windows(&mut self) {
        if self.host.workbench.dock_state().floating_windows.is_empty()
            && self.promoted_dock_windows.is_empty()
        {
            return;
        }
        sync_dock_os_windows_state(
            self.host.workbench.dock_state_mut(),
            &mut self.promoted_dock_windows,
            &mut self.pending_secondary_commands,
        );
    }

    /// Drains all queued OS secondary window lifecycle commands for execution by `ApplicationHandler`.
    pub fn take_secondary_window_commands(&mut self) -> Vec<SecondaryWindowCommand> {
        std::mem::take(&mut self.pending_secondary_commands)
    }

    /// Handles an OS-level `CloseRequested` event on one secondary window without exiting the app.
    pub fn handle_secondary_window_closed(&mut self, id: SecondaryWindowId) {
        parse_dock_floating_window_id(id)
            .into_iter()
            .for_each(|dock_id| {
                self.promoted_dock_windows.remove(&dock_id);
                drop(
                    self.host
                        .workbench
                        .dock_state_mut()
                        .close_floating_window(dock_id),
                );
                self.host.invalidate_all();
            });
    }

    /// Returns `true` when `id` belongs to a detached dock panel whose OS window should stay live.
    #[must_use]
    pub fn is_dock_secondary_window_open(&self, id: SecondaryWindowId) -> bool {
        parse_dock_floating_window_id(id).is_some_and(|dock_id| {
            self.host
                .workbench
                .dock_state()
                .floating_windows
                .iter()
                .any(|w| w.id == dock_id)
        })
    }

    /// Renders either the `Export Project` tool window or a detached dock panel into `scope`.
    pub fn render_secondary_window(
        &mut self,
        id: SecondaryWindowId,
        scope: &mut UiScope<'_>,
        _size: Size,
        host: SecondaryWindowHostData<'_>,
    ) -> SecondaryWindowFrameResult {
        if id == EXPORT_WINDOW_ID {
            return self.render_export_os_window(scope);
        }
        match parse_dock_floating_window_id(id) {
            Some(dock_id) => self.render_dock_os_window(id, dock_id, scope, host),
            None => SecondaryWindowFrameResult::default(),
        }
    }

    fn render_export_os_window(&mut self, scope: &mut UiScope<'_>) -> SecondaryWindowFrameResult {
        self.run_export_os_window(scope, &mut ActionBus::new(), &mut false, &mut false)
    }

    fn run_export_os_window(
        &mut self,
        scope: &mut UiScope<'_>,
        bus: &mut ActionBus<EngineUiAction>,
        toggle_fs: &mut bool,
        close_req: &mut bool,
    ) -> SecondaryWindowFrameResult {
        emit_secondary_header(
            scope,
            "Export Project",
            false,
            &mut false,
            toggle_fs,
            close_req,
        );
        scope.container_named("ExportWinBody", secondary_body_style(), |body| {
            render_export_project_body(body, &mut self.export_modal, bus, |_| *close_req = true);
        });
        if *close_req {
            self.pending_secondary_commands
                .push(SecondaryWindowCommand::Close(EXPORT_WINDOW_ID));
        }
        SecondaryWindowFrameResult {
            toggle_fullscreen: *toggle_fs,
            actions: bus.drain().collect(),
        }
    }

    fn render_dock_os_window(
        &mut self,
        id: SecondaryWindowId,
        dock_id: u64,
        scope: &mut UiScope<'_>,
        host: SecondaryWindowHostData<'_>,
    ) -> SecondaryWindowFrameResult {
        run_dock_os_window(
            DockOsWinContext {
                host: &mut self.host,
                promoted: &mut self.promoted_dock_windows,
                commands: &mut self.pending_secondary_commands,
                id,
                dock_id,
            },
            scope,
            EditorFrameData {
                is_editing: *host.mode == ae_core::modules::EngineMode::Edit,
                is_2d_mode: host.is_2d_mode,
                scripting: host.scripting,
                physics_2d: host.physics_2d,
                view_panel_mask: 0,
                can_undo: host.can_undo,
                can_redo: host.can_redo,
                has_viewport_texture: host.has_viewport_texture,
                viewport_rect: Rect::default(),
                camera: host.camera,
                world: host.world,
                editor_state: host.editor_state,
                graphics_settings: host.graphics_settings,
                snapping_settings: host.snapping,
                editor_config: &host.editor_state.config,
                enable_live_updates: host.editor_state.enable_live_editor_updates,
                enabled_modules: host.enabled_modules,
                telemetry: &self.telemetry,
                gpu_adapter_name: &self.gpu_adapter_name,
                gpu_backend: &self.gpu_backend,
                asset_browser: &mut self.asset_browser,
                ui_designer_state: &mut self.ui_designer_state,
                export_modal: &mut self.export_modal,
                textures: host.textures,
                models: host.models,
            },
            &mut ActionBus::new(),
            &mut irisui::dock::DeferredNotifier::new(),
            &mut DockOsWinFlags {
                dock_back: false,
                toggle_fs: false,
                close_req: false,
            },
        )
    }
}

struct DockOsWinContext<'a> {
    host: &'a mut irisui::workbench::WorkbenchHost<crate::ui::panel_registry::EditorPanelApp>,
    promoted: &'a mut BTreeSet<u64>,
    commands: &'a mut Vec<SecondaryWindowCommand>,
    id: SecondaryWindowId,
    dock_id: u64,
}

fn finish_dock_os_window(ctx: DockOsWinContext<'_>, dock_back: bool, close_req: bool) {
    if dock_back {
        ctx.promoted.remove(&ctx.dock_id);
        ctx.host
            .workbench
            .dock_state_mut()
            .dock_back_floating_window(ctx.dock_id)
            .ok();
        ctx.commands.push(SecondaryWindowCommand::Close(ctx.id));
        ctx.host.invalidate_all();
    } else if close_req {
        ctx.promoted.remove(&ctx.dock_id);
        drop(
            ctx.host
                .workbench
                .dock_state_mut()
                .close_floating_window(ctx.dock_id),
        );
        ctx.commands.push(SecondaryWindowCommand::Close(ctx.id));
        ctx.host.invalidate_all();
    }
}

fn run_dock_os_window(
    ctx: DockOsWinContext<'_>,
    scope: &mut UiScope<'_>,
    frame_data: EditorFrameData<'_>,
    bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut irisui::dock::DeferredNotifier<PanelId>,
    flags: &mut DockOsWinFlags,
) -> SecondaryWindowFrameResult {
    emit_secondary_header(
        scope,
        ctx.host
            .workbench
            .dock_state()
            .floating_windows
            .iter()
            .find(|w| w.id == ctx.dock_id)
            .map_or("Detached Panel", |w| w.title.as_str()),
        true,
        &mut flags.dock_back,
        &mut flags.toggle_fs,
        &mut flags.close_req,
    );
    ctx.host
        .workbench
        .dock_state()
        .floating_windows
        .iter()
        .find(|w| w.id == ctx.dock_id)
        .and_then(active_tab_of)
        .map(|tab| {
            emit_dock_panel_content(
                scope,
                tab,
                &mut ctx.host.registry,
                frame_data,
                bus,
                &mut ctx.host.workbench.dialog_host,
                notifier,
            );
        })
        .unwrap_or(());
    finish_dock_os_window(ctx, flags.dock_back, flags.close_req);
    SecondaryWindowFrameResult {
        toggle_fullscreen: flags.toggle_fs,
        actions: bus.drain().collect(),
    }
}

/// Helper alias used by tests and `EngineUi`.
pub(crate) type PromotedDockWindowSet = BTreeSet<u64>;

#[cfg(test)]
mod tests {
    use super::*;
    use irisui::dock::{DockState, DockTree};

    #[test]
    fn test_dock_floating_window_id_roundtrip_and_export_isolation() {
        for raw in [0_u64, 1, 42, 0x0FFF_FFFF_FFFF_FFFF] {
            let win_id = dock_floating_window_id(raw);
            assert_ne!(win_id, EXPORT_WINDOW_ID);
            assert_eq!(parse_dock_floating_window_id(win_id), Some(raw));
        }
        assert_eq!(parse_dock_floating_window_id(EXPORT_WINDOW_ID), None);
        assert_eq!(parse_dock_floating_window_id(SecondaryWindowId(0)), None);
        // High bits outside the 60-bit dock namespace are masked cleanly.
        assert_eq!(
            parse_dock_floating_window_id(dock_floating_window_id(u64::MAX)),
            Some(0x0FFF_FFFF_FFFF_FFFF)
        );
    }

    #[test]
    fn test_sync_dock_os_windows_promotes_dedups_and_closes_stale() {
        let mut tree = DockTree::new();
        let root = tree.create_leaf(vec![PanelId::Viewport]);
        tree.set_root(root);
        let mut dock = DockState::new(tree);
        let mut promoted = PromotedDockWindowSet::new();
        let mut commands = Vec::new();

        // Empty state emits no commands.
        sync_dock_os_windows_state(&mut dock, &mut promoted, &mut commands);
        assert!(commands.is_empty());

        // Detaching a panel queues exactly one Open and marks external OS ownership.
        let win_id = dock.open_or_focus_floating_tab(
            PanelId::Inspector,
            "Inspector",
            Rect::new(-10.0, -20.0, 0.0, -50.0),
        );
        sync_dock_os_windows_state(&mut dock, &mut promoted, &mut commands);
        assert!(dock.is_floating_os_window(win_id));
        assert_eq!(commands.len(), 1);
        match &commands[0] {
            SecondaryWindowCommand::Open(spec) => {
                assert_eq!(spec.id, dock_floating_window_id(win_id));
                assert_eq!(spec.title, "Inspector");
                // Degenerate negative/zero rects are clamped to safe OS window minimums.
                assert!(spec.width >= 360.0 && spec.height >= 260.0);
                assert!(spec.min_width >= 280.0 && spec.min_height >= 200.0);
                assert!(spec.resizable && spec.decorations);
            }
            other => panic!("expected Open command, got {other:?}"),
        }

        // Repeated sync must not duplicate Open commands.
        commands.clear();
        sync_dock_os_windows_state(&mut dock, &mut promoted, &mut commands);
        assert!(commands.is_empty());

        // Closing from dock state emits Close and drops promotion tracking.
        assert!(dock.close_floating_window(win_id).is_some());
        sync_dock_os_windows_state(&mut dock, &mut promoted, &mut commands);
        assert_eq!(
            commands,
            vec![SecondaryWindowCommand::Close(dock_floating_window_id(
                win_id
            ))]
        );
        assert!(promoted.is_empty());
    }

    #[test]
    fn test_floating_dock_spec_handles_nan_dimensions_safely() {
        let mut tree = DockTree::new();
        let root = tree.create_leaf(vec![PanelId::Console]);
        tree.set_root(root);
        let mut dock = DockState::new(tree);
        let win_id = dock.open_or_focus_floating_tab(
            PanelId::Console,
            "Console",
            Rect::new(0.0, 0.0, f32::NAN, f32::INFINITY),
        );
        let win = dock
            .floating_windows
            .iter()
            .find(|w| w.id == win_id)
            .expect("floating window");
        let spec = floating_dock_spec(win);
        assert!(spec.width.is_finite() && spec.width >= 280.0);
        assert!(spec.height.is_finite() && spec.height >= 200.0);
    }
}
