// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Aeon Studio custom frameless chrome and declarative body wiring for detached secondary windows
//! (`Export Project` and torn-off dock panes). Window lifecycle, ID namespacing, drag/resize,
//! and GPU surface management live in `irisui-winit` and `irisui-workbench`.

use crate::ui::editor_ui::EngineUi;
use crate::ui::iris_bridge::export_modal::{
    EXPORT_MODAL_TAG, EXPORT_WINDOW_ID, export_window_spec, render_export_project_body,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::panel_registry::EditorPanelContext;
use crate::ui::types::{EditorFrameData, EngineUiAction};
use irisui::dock::DockNode;
use irisui::prelude::*;
use irisui::winit::{
    SecondaryWindowCommand, SecondaryWindowId, SecondaryWindowSpec, WindowChromeMode,
};
use irisui::workbench::{
    ActionBus, SecondaryWindowFrameCtx, dock_floating_window_id, parse_dock_floating_window_id,
};

/// Height of Aeon's custom frameless titlebar on detached windows.
pub const SECONDARY_TITLEBAR_HEIGHT: f32 = 32.0;

/// Outer shell border thickness on detached custom frameless windows.
pub const SECONDARY_SHELL_BORDER: f32 = 1.0;

/// Width reserved for one frameless window control button.
const CONTROL_BUTTON_WIDTH: f32 = 34.0;

/// Tag for the custom titlebar `Dock Back` control button.
pub const SECONDARY_WIN_TAG_DOCK_BACK: u64 = UiTag::from_str("secondary_win.dock_back").raw();
/// Tag for the custom titlebar `Fullscreen` toggle control button.
pub const SECONDARY_WIN_TAG_FULLSCREEN: u64 = UiTag::from_str("secondary_win.fullscreen").raw();
/// Tag for the custom titlebar `Minimize` control button.
pub const SECONDARY_WIN_TAG_MINIMIZE: u64 = UiTag::from_str("secondary_win.minimize").raw();
/// Tag for the custom titlebar `Maximize / Restore` control button.
pub const SECONDARY_WIN_TAG_MAXIMIZE: u64 = UiTag::from_str("secondary_win.maximize").raw();
/// Tag for the custom titlebar `Close` control button.
pub const SECONDARY_WIN_TAG_CLOSE: u64 = UiTag::from_str("secondary_win.close").raw();

fn frame_shell_style(theme: &Theme, size: Size) -> Style {
    Style::new()
        .flex_col()
        .width(size.width)
        .height(size.height)
        .background(theme.panel_bg)
        .border(SECONDARY_SHELL_BORDER, theme.panel_border)
}

fn titlebar_style(theme: &Theme) -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::SpaceBetween)
        .height(SECONDARY_TITLEBAR_HEIGHT)
        .flex_shrink(0.0)
        .padding_insets(Insets::new(0.0, 0.0, 0.0, 12.0))
        .background(theme.toolbar_bg)
        .border(1.0, theme.toolbar_border)
}

fn control_btn_style(is_close: bool, hovered: bool, theme: &Theme) -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .width(CONTROL_BUTTON_WIDTH)
        .height(SECONDARY_TITLEBAR_HEIGHT - 2.0)
        .background(if hovered && is_close {
            Color::hex("#dc2626")
        } else if hovered {
            theme.button_hover_bg
        } else {
            Color::TRANSPARENT
        })
}

fn dock_body_style(theme: &Theme) -> Style {
    Style::new()
        .flex_col()
        .flex_grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .background(theme.panel_bg)
}

fn tool_body_style(theme: &Theme) -> Style {
    Style::new()
        .flex_col()
        .flex_grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .background(theme.panel_bg)
}

fn sanitize_dim(value: f32, min_val: f32) -> f32 {
    if value.is_finite() {
        value.max(min_val)
    } else {
        min_val
    }
}

fn floating_dock_spec(dock_win: &irisui::dock::FloatingWindow<PanelId>) -> SecondaryWindowSpec {
    SecondaryWindowSpec::new(
        dock_floating_window_id(dock_win.id),
        dock_win.title.clone(),
        sanitize_dim(dock_win.rect.width, 720.0),
        sanitize_dim(dock_win.rect.height, 480.0),
    )
    .min_size(420.0, 300.0)
    .resizable(true)
    .chrome(WindowChromeMode::CustomFrameless)
}

fn active_tab_of(dock_win: &irisui::dock::FloatingWindow<PanelId>) -> Option<PanelId> {
    dock_win.tree.iter().find_map(|(_, node)| match node {
        DockNode::Leaf { tabs, active_tab } => tabs.get(*active_tab).copied(),
        DockNode::Split { .. } => None,
    })
}

fn emit_control_button(
    row: &mut UiScope<'_>,
    tag: u64,
    icon_uv: Option<[f32; 4]>,
    glyph: &str,
    is_close: bool,
    on_click: impl FnOnce(),
) {
    row.container_tagged_resp(
        glyph,
        control_btn_style(is_close, row.is_tag_hovered(tag), &row.theme()),
        WidgetRole::Button,
        tag,
        |cell| {
            cell.when_some(icon_uv, |c, uv| {
                c.icon(
                    uv,
                    if is_close && c.is_tag_hovered(tag) {
                        Color::WHITE
                    } else {
                        c.theme().text_secondary
                    },
                    12.0,
                );
            });
            cell.when(icon_uv.is_none(), |c| {
                c.label_styled_passive(
                    glyph,
                    glyph,
                    11.0,
                    if is_close && c.is_tag_hovered(tag) {
                        Color::WHITE
                    } else {
                        c.theme().text_secondary
                    },
                    TextAlign::Center,
                    Style::new(),
                );
            });
        },
    )
    .on_click(on_click);
}

fn emit_aeon_titlebar(
    scope: &mut UiScope<'_>,
    title: &str,
    show_dock_back: bool,
    frame_ctx: &mut SecondaryWindowFrameCtx,
    on_dock_back: &mut bool,
) {
    frame_ctx.set_drag_region(Some(Rect::new(
        0.0,
        0.0,
        (frame_ctx.logical_size.width
            - CONTROL_BUTTON_WIDTH * if show_dock_back { 5.0 } else { 4.0 })
        .max(0.0),
        SECONDARY_TITLEBAR_HEIGHT,
    )));
    scope.container_named(
        "AeonSecondaryTitleBar",
        titlebar_style(&scope.theme()),
        |bar| {
            bar.label_styled_passive(
                "AeonSecondaryTitle",
                title,
                11.5,
                bar.theme().text_primary,
                TextAlign::Left,
                Style::new(),
            );
            bar.row_with().gap(0.0).show(|r| {
                r.when(show_dock_back, |inner| {
                    emit_control_button(
                        inner,
                        SECONDARY_WIN_TAG_DOCK_BACK,
                        None,
                        "↙",
                        false,
                        || {
                            *on_dock_back = true;
                        },
                    );
                });
                emit_control_button(
                    r,
                    SECONDARY_WIN_TAG_FULLSCREEN,
                    Some(if frame_ctx.is_fullscreen {
                        crate::ui::iris_bridge::icons::ICON_WINDOW_RESTORE
                    } else {
                        crate::ui::iris_bridge::icons::ICON_FULLSCREEN
                    }),
                    "Fullscreen",
                    false,
                    || frame_ctx.request_toggle_fullscreen(),
                );
                emit_control_button(
                    r,
                    SECONDARY_WIN_TAG_MINIMIZE,
                    Some(crate::ui::iris_bridge::icons::ICON_WINDOW_MINIMIZE),
                    "Minimize",
                    false,
                    || frame_ctx.request_minimize(),
                );
                emit_control_button(
                    r,
                    SECONDARY_WIN_TAG_MAXIMIZE,
                    Some(if frame_ctx.is_maximized {
                        crate::ui::iris_bridge::icons::ICON_WINDOW_RESTORE
                    } else {
                        crate::ui::iris_bridge::icons::ICON_WINDOW_MAXIMIZE
                    }),
                    "Maximize",
                    false,
                    || frame_ctx.request_toggle_maximize(),
                );
                emit_control_button(
                    r,
                    SECONDARY_WIN_TAG_CLOSE,
                    Some(crate::ui::iris_bridge::icons::ICON_CLOSE),
                    "Close",
                    true,
                    || frame_ctx.request_close(),
                );
            });
        },
    );
}

struct DockPanelDrawArgs<'a, 'b> {
    tab: PanelId,
    registry: &'a mut irisui::workbench::ScopedPanelRegistry<
        PanelId,
        crate::ui::panel_registry::EditorPanelScope,
    >,
    data: EditorFrameData<'b>,
    action_bus: &'a mut ActionBus<EngineUiAction>,
    dialog_host: &'a mut irisui::workbench::DialogHost<EngineUiAction>,
    notifier: &'a mut irisui::dock::DeferredNotifier<PanelId>,
    frame_ctx: &'a SecondaryWindowFrameCtx,
}

fn emit_dock_panel_content(body: &mut UiScope<'_>, args: DockPanelDrawArgs<'_, '_>) {
    args.registry
        .draw_detached(
            &args.tab,
            body,
            &mut EditorPanelContext {
                data: args.data,
                action_bus: args.action_bus,
                dialog_host: args.dialog_host,
                notifier: args.notifier,
                blink_caret: args.frame_ctx.blink_caret,
                cursor_pos: args.frame_ctx.cursor_pos,
                screen_size: Size::new(
                    args.frame_ctx.logical_size.width,
                    (args.frame_ctx.logical_size.height - SECONDARY_TITLEBAR_HEIGHT).max(1.0),
                ),
                zoom_factor: args.frame_ctx.zoom_factor,
                status_spans: None,
            },
        )
        .ok();
}

/// Borrowed domain snapshot supplied to detached secondary windows on redraw.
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

impl EngineUi {
    /// Returns the active Iris UI theme for synchronizing secondary window surfaces.
    #[must_use]
    pub fn active_theme(&self) -> Theme {
        self.host.workbench.tree.theme
    }

    /// Returns `true` while an asynchronous project export is running in the detached window.
    #[must_use]
    pub const fn is_export_running(&self) -> bool {
        self.export_modal.is_running
    }

    /// Returns `true` and clears the pending redraw flag when export UI state changed off-frame.
    pub fn take_export_window_dirty(&mut self) -> bool {
        self.export_modal.is_running || self.export_modal.take_window_redraw()
    }

    /// Queues an open/focus command for the detached `Export Project` tool window.
    pub fn open_export_window(&mut self) {
        self.export_modal.needs_env_refresh = true;
        self.secondary_windows.queue_open(export_window_spec());
    }

    /// Promotes any triggered `EXPORT_MODAL_TAG` modal and every detached `dock.floating_windows`
    /// entry into custom frameless secondary windows via [`irisui::workbench::DetachedDockSync`].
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
        self.secondary_windows
            .sync(self.host.workbench.dock_state_mut(), floating_dock_spec);
    }

    /// Drains all queued secondary window lifecycle commands for the platform event loop.
    pub fn take_secondary_window_commands(&mut self) -> Vec<SecondaryWindowCommand> {
        self.secondary_windows.take_commands()
    }

    /// Handles an OS-level `CloseRequested` event on one secondary window without exiting the app.
    pub fn handle_secondary_window_closed(&mut self, id: SecondaryWindowId) {
        if self
            .secondary_windows
            .on_os_window_closed(self.host.workbench.dock_state_mut(), id)
        {
            self.host.invalidate_all();
        }
    }

    /// Returns `true` when `id` belongs to a live detached dock panel window.
    #[must_use]
    pub fn is_dock_secondary_window_open(&self, id: SecondaryWindowId) -> bool {
        irisui::workbench::DetachedDockSync::is_dock_window_open(
            self.host.workbench.dock_state(),
            id,
        )
    }

    /// Returns `true` when `id` hosts a continuously animated/live panel (`Viewport`, `Stats`,
    /// `AnimationTimeline`, or `Animator`).
    #[must_use]
    pub fn is_live_secondary_window(&self, id: SecondaryWindowId) -> bool {
        parse_dock_floating_window_id(id)
            .and_then(|dock_id| {
                self.host
                    .workbench
                    .dock_state()
                    .floating_windows
                    .iter()
                    .find(|w| w.id == dock_id)
                    .and_then(active_tab_of)
            })
            .is_some_and(|tab| {
                matches!(
                    tab,
                    PanelId::Viewport
                        | PanelId::Stats
                        | PanelId::AnimationTimeline
                        | PanelId::Animator
                )
            })
    }

    /// Returns `true` when any detached OS window currently hosts [`PanelId::Viewport`].
    #[must_use]
    pub fn is_any_viewport_detached(&self) -> bool {
        self.host
            .workbench
            .dock_state()
            .floating_windows
            .iter()
            .any(|w| active_tab_of(w) == Some(PanelId::Viewport))
    }

    /// Returns `true` when `id` hosts the detached `Viewport` panel (requiring the live 3D RTT).
    #[must_use]
    pub fn is_viewport_secondary_window(&self, id: SecondaryWindowId) -> bool {
        parse_dock_floating_window_id(id)
            .and_then(|dock_id| {
                self.host
                    .workbench
                    .dock_state()
                    .floating_windows
                    .iter()
                    .find(|w| w.id == dock_id)
                    .and_then(active_tab_of)
            })
            .is_some_and(|tab| tab == PanelId::Viewport)
    }

    /// Renders Aeon's custom frameless titlebar plus either `Export Project` or a detached dock
    /// panel into the empty root `UiScope` supplied by `irisui-workbench`.
    pub fn render_secondary_window(
        &mut self,
        id: SecondaryWindowId,
        scope: &mut UiScope<'_>,
        frame_ctx: &mut SecondaryWindowFrameCtx,
        host: SecondaryWindowHostData<'_>,
    ) -> Vec<EngineUiAction> {
        if id == EXPORT_WINDOW_ID {
            return self.render_export_window(scope, frame_ctx, &mut ActionBus::new());
        }
        parse_dock_floating_window_id(id)
            .map(|dock_id| self.render_dock_window(id, dock_id, scope, frame_ctx, host))
            .unwrap_or_default()
    }

    fn render_export_window(
        &mut self,
        scope: &mut UiScope<'_>,
        frame_ctx: &mut SecondaryWindowFrameCtx,
        bus: &mut ActionBus<EngineUiAction>,
    ) -> Vec<EngineUiAction> {
        scope.container_passive_named(
            "AeonExportWindowShell",
            frame_shell_style(&scope.theme(), frame_ctx.logical_size),
            |shell| {
                emit_aeon_titlebar(shell, "Export Project", false, frame_ctx, &mut false);
                shell.container_passive_named(
                    "AeonExportWindowBody",
                    tool_body_style(&shell.theme()),
                    |body| {
                        render_export_project_body(body, &mut self.export_modal, bus, |_| {
                            frame_ctx.request_close();
                        });
                    },
                );
            },
        );
        bus.drain().collect()
    }

    fn render_dock_window(
        &mut self,
        id: SecondaryWindowId,
        dock_id: u64,
        scope: &mut UiScope<'_>,
        frame_ctx: &mut SecondaryWindowFrameCtx,
        host: SecondaryWindowHostData<'_>,
    ) -> Vec<EngineUiAction> {
        run_dock_window(
            DockWindowCtx {
                host: &mut self.host,
                sync: &mut self.secondary_windows,
                id,
                dock_id,
            },
            scope,
            frame_ctx,
            EditorFrameData {
                is_editing: *host.mode == ae_core::modules::EngineMode::Edit,
                is_2d_mode: host.is_2d_mode,
                scripting: host.scripting,
                physics_2d: host.physics_2d,
                view_panel_mask: 0,
                can_undo: host.can_undo,
                can_redo: host.can_redo,
                has_viewport_texture: host.has_viewport_texture,
                viewport_rect: Rect::new(
                    0.0,
                    0.0,
                    (frame_ctx.logical_size.width - SECONDARY_SHELL_BORDER * 2.0).max(1.0),
                    (frame_ctx.logical_size.height
                        - SECONDARY_TITLEBAR_HEIGHT
                        - SECONDARY_SHELL_BORDER * 2.0)
                        .max(1.0),
                ),
                camera: host.camera,
                world: host.world,
                loaded_scenes: &[],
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
            &mut false,
        )
    }
}

struct DockWindowCtx<'a> {
    host: &'a mut irisui::workbench::WorkbenchHost<crate::ui::panel_registry::EditorPanelApp>,
    sync: &'a mut irisui::workbench::DetachedDockSync,
    id: SecondaryWindowId,
    dock_id: u64,
}

fn run_dock_window(
    ctx: DockWindowCtx<'_>,
    scope: &mut UiScope<'_>,
    frame_ctx: &mut SecondaryWindowFrameCtx,
    frame_data: EditorFrameData<'_>,
    bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut irisui::dock::DeferredNotifier<PanelId>,
    dock_back: &mut bool,
) -> Vec<EngineUiAction> {
    scope.container_passive_named(
        "AeonDockWindowShell",
        frame_shell_style(&scope.theme(), frame_ctx.logical_size),
        |shell| {
            emit_aeon_titlebar(
                shell,
                ctx.host
                    .workbench
                    .dock_state()
                    .floating_windows
                    .iter()
                    .find(|w| w.id == ctx.dock_id)
                    .map_or("Detached Panel", |w| w.title.as_str()),
                true,
                frame_ctx,
                dock_back,
            );
            shell.container_passive_named(
                "AeonDockWindowBody",
                dock_body_style(&shell.theme()),
                |body| {
                    ctx.host
                        .workbench
                        .dock_state()
                        .floating_windows
                        .iter()
                        .find(|w| w.id == ctx.dock_id)
                        .and_then(active_tab_of)
                        .map(|tab| {
                            emit_dock_panel_content(
                                body,
                                DockPanelDrawArgs {
                                    tab,
                                    registry: &mut ctx.host.registry,
                                    data: frame_data,
                                    action_bus: bus,
                                    dialog_host: &mut ctx.host.workbench.dialog_host,
                                    notifier,
                                    frame_ctx,
                                },
                            );
                        })
                        .unwrap_or(());
                },
            );
        },
    );
    if *dock_back {
        ctx.sync
            .dock_back(ctx.host.workbench.dock_state_mut(), ctx.id);
        ctx.host.invalidate_all();
    }
    bus.drain().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui::dock::{DockState, DockTree};

    #[test]
    fn test_floating_dock_spec_is_frameless_and_sanitizes_nan() {
        let mut tree = DockTree::new();
        let root = tree.create_leaf(vec![PanelId::Preferences]);
        tree.set_root(root);
        let mut dock = DockState::new(tree);
        let win_id = dock.open_or_focus_floating_tab(
            PanelId::Preferences,
            "Preferences",
            Rect::new(0.0, 0.0, f32::NAN, f32::INFINITY),
        );
        let win = dock
            .floating_windows
            .iter()
            .find(|w| w.id == win_id)
            .expect("floating window");
        let spec = floating_dock_spec(win);
        assert_eq!(spec.chrome, WindowChromeMode::CustomFrameless);
        assert!(!spec.decorations);
        assert!(spec.width.is_finite() && spec.width >= 720.0);
        assert!(spec.height.is_finite() && spec.height >= 480.0);
    }

    #[test]
    fn test_custom_titlebar_stacks_above_row_body_and_excludes_controls_from_drag_rect() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let logical = Size::new(800.0, 560.0);
        let mut frame_ctx = SecondaryWindowFrameCtx::new(logical, 1.0, Point::default(), true);
        {
            let mut scope = UiScope::new(&mut tree, root);
            let theme = scope.theme();
            scope.container_passive_named(
                "AeonDockWindowShell",
                frame_shell_style(&theme, logical),
                |shell| {
                    emit_aeon_titlebar(shell, "Preferences", true, &mut frame_ctx, &mut false);
                    shell.container_passive_named(
                        "AeonDockWindowBody",
                        dock_body_style(&theme),
                        |body| {
                            body.empty_box_passive_named(
                                "SidebarProbe",
                                Style::new().width(160.0).flex_shrink(0.0),
                            );
                            body.empty_box_passive_named(
                                "ContentProbe",
                                Style::new().flex_grow(1.0),
                            );
                        },
                    );
                },
            );
            scope.finish_layout(Rect::new(0.0, 0.0, logical.width, logical.height));
        }

        let rect_of = |name: &str| {
            tree.iter()
                .find(|(_, n)| n.name.as_deref() == Some(name))
                .map(|(_, n)| n.computed_rect)
                .expect(name)
        };
        let title_r = rect_of("AeonSecondaryTitleBar");
        let body_r = rect_of("AeonDockWindowBody");
        let sidebar_r = rect_of("SidebarProbe");
        let content_r = rect_of("ContentProbe");

        assert!((title_r.height - SECONDARY_TITLEBAR_HEIGHT).abs() < 2.0);
        assert!(body_r.y >= title_r.y + title_r.height - 2.0);
        assert!(body_r.height > 480.0);
        // Shell and body must be passive so clicks/drags reach detached 3D Viewport.
        for name in ["AeonDockWindowShell", "AeonDockWindowBody"] {
            let interactive = tree
                .iter()
                .find(|(_, n)| n.name.as_deref() == Some(name))
                .map(|(_, n)| n.interactive)
                .expect(name);
            assert!(!interactive, "{name} must not steal Viewport pointer input");
        }
        // Detached dock shell is neutral flex_col so panels supply their own surface direction.
        assert!(sidebar_r.width >= 158.0);
        assert!(content_r.y >= sidebar_r.y - 1.0);
        let drag = frame_ctx.drag_region().expect("drag region");
        assert_eq!(drag.height, SECONDARY_TITLEBAR_HEIGHT);
        assert!((drag.width - (800.0 - CONTROL_BUTTON_WIDTH * 5.0)).abs() < 0.5);
    }

    #[test]
    fn test_draw_detached_applies_panel_surface_direction_for_preferences_and_ui_designer() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let logical = Size::new(800.0, 560.0);
        let pref_surface = PanelId::Preferences.surface().expect("preferences surface");
        let designer_surface = PanelId::UiDesigner.surface().expect("ui designer surface");
        {
            let mut scope = UiScope::new(&mut tree, root);
            scope.container_named(
                "Shell",
                Style::new().flex_col().width(800.0).height(560.0),
                |s| {
                    pref_surface.show(s, |p| {
                        p.empty_box_passive_named(
                            "PrefSide",
                            Style::new().width(160.0).flex_shrink(0.0),
                        );
                        p.empty_box_passive_named("PrefMain", Style::new().flex_grow(1.0));
                    });
                    designer_surface.show(s, |d| {
                        d.empty_box_passive_named(
                            "DesBar",
                            Style::new().height(34.0).flex_shrink(0.0),
                        );
                        d.empty_box_passive_named("DesCanvas", Style::new().flex_grow(1.0));
                    });
                },
            );
            scope.finish_layout(Rect::new(0.0, 0.0, logical.width, logical.height));
        }
        let rect_of = |name: &str| {
            tree.iter()
                .find(|(_, n)| n.name.as_deref() == Some(name))
                .map(|(_, n)| n.computed_rect)
                .expect(name)
        };
        // Preferences uses flex_row (sidebar beside content).
        let pref_side = rect_of("PrefSide");
        let pref_main = rect_of("PrefMain");
        assert!(pref_main.x >= pref_side.x + pref_side.width - 2.0);
        // UiDesigner uses flex_col (toolbar above canvas).
        let des_bar = rect_of("DesBar");
        let des_canvas = rect_of("DesCanvas");
        assert!(des_canvas.y >= des_bar.y + des_bar.height - 2.0);
        assert!(des_bar.height <= 38.0);
    }
}
