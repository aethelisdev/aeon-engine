// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Thin engine-facing UI facade wrapping [`irisui::workbench::WorkbenchHost`].

use crate::ui::iris_bridge::{
    VIEWPORT_TEXTURE_ID, assets::AssetsPanelState, console::ConsolePanelState,
    editor_dock_style_with_tokens, icons::ICON_ROCKET,
    inspector::state::sync_inspector_live_changes, menubar::VIEW_PANEL_IDS,
    preferences::PreferencesDialogState, theme::ThemePreset, viewport_hud::sync_viewport_play_hud,
};
use crate::ui::{
    panel_layout::PanelId,
    panel_registry::{EditorPanelApp, build_editor_workbench_host},
    types::{
        EditorFrameData, EditorTelemetrySnapshot, EditorUiRenderParams, EngineUiAction,
        ExportDialogState,
    },
};
use irisui::prelude::{Color, UiIcon};
use irisui::workbench::{ProgressModalDescriptor, WorkbenchHost, WorkbenchHostFrameParams};

/// Engine-facing editor UI coordinator wrapping [`WorkbenchHost<EditorPanelApp>`].
pub struct EngineUi {
    pub(crate) telemetry: EditorTelemetrySnapshot,
    pub(crate) gpu_adapter_name: String,
    pub(crate) gpu_backend: String,
    /// Measured engine frames per second displayed in stats and status readouts.
    pub fps: f32,
    /// Persistent Content / Asset Browser state.
    pub asset_browser: ae_assets::AssetBrowserState,
    asset_scanner: ae_assets::scanner::BackgroundAssetScanner,
    /// Persistent 2D Visual UI Designer canvas state.
    pub ui_designer_state: ae_uidesign::UiDesignerState,
    pub(crate) export_modal: ExportDialogState,
    pub(crate) host: WorkbenchHost<EditorPanelApp>,
    pub(crate) secondary_windows: irisui::workbench::DetachedDockSync,
    domain_sync: crate::ui::iris_bridge::hierarchy::panel::DomainRevisionTracker,
}

impl EngineUi {
    /// Initializes the editor UI subsystem backed by Iris UI's retained [`WorkbenchHost`].
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        output_color_format: wgpu::TextureFormat,
        dpi_scale: f32,
    ) -> Self {
        Self {
            host: build_editor_workbench_host(device, queue, output_color_format, dpi_scale),
            telemetry: EditorTelemetrySnapshot::default(),
            gpu_adapter_name: String::new(),
            gpu_backend: String::new(),
            fps: 60.0,
            asset_browser: ae_assets::AssetBrowserState::new(),
            asset_scanner: ae_assets::scanner::BackgroundAssetScanner::new(),
            ui_designer_state: ae_uidesign::UiDesignerState::default(),
            export_modal: ExportDialogState::default(),
            secondary_windows: irisui::workbench::DetachedDockSync::new(),
            domain_sync: crate::ui::iris_bridge::hierarchy::panel::DomainRevisionTracker::default(),
        }
    }

    /// Installs the shared application [`ae_ui::core::reflection::UiWidgetRegistry`] into the
    /// Scene Inspector panel so `#[derive(UiWidget)]` components reflect identically to runtime.
    pub fn set_ui_widget_registry(
        &mut self,
        registry: std::sync::Arc<ae_ui::core::reflection::UiWidgetRegistry>,
    ) {
        self.host
            .registry
            .panel_state_mut::<crate::ui::iris_bridge::inspector::InspectorPanelState>(
                &PanelId::Inspector,
            )
            .map(|inspector| inspector.ui_widget_registry = Some(registry))
            .unwrap_or_default();
    }

    /// Returns whether the given docked panel is currently visible.
    #[must_use]
    pub fn is_panel_visible(&self, panel: PanelId) -> bool {
        self.host.is_panel_visible(&panel)
    }

    /// Registers or replaces an external GPU texture view on the editor Iris UI surface.
    pub fn set_external_texture(
        &mut self,
        device: &wgpu::Device,
        texture_id: u64,
        view: Option<&wgpu::TextureView>,
    ) {
        self.host.set_external_texture(
            device,
            irisui::prelude::ExternalTextureId(texture_id),
            view,
        );
    }

    /// Executes one full retained UI update and WGPU render pass, returning the resolved 3D viewport rect.
    pub fn render(&mut self, params: EditorUiRenderParams<'_>) -> ae_camera::ViewportRect {
        self.fps = params.fps;
        self.host.set_loading_progress(
            params.editor_state.is_loading_assets,
            Self::loading_assets_modal,
        );
        if self.asset_scanner.poll_rescan(
            &mut self.asset_browser,
            params.models,
            params.textures,
            params.shaders,
        ) && self.host.is_panel_visible(&PanelId::Assets)
        {
            self.host.tag_redraw(PanelId::Assets);
        }
        if self.host.is_panel_visible(&PanelId::Console)
            && self
                .host
                .panel_state_mut::<ConsolePanelState>(&PanelId::Console)
                .is_some_and(ConsolePanelState::sync_from_logger)
        {
            self.host.tag_redraw(PanelId::Console);
        }
        sync_inspector_live_changes(&mut self.host, &params);
        sync_viewport_play_hud(&mut self.host, &params);
        self.sync_secondary_windows();
        self.ensure_asset_thumbnails(params.queue);
        self.host.set_external_texture(
            params.device,
            VIEWPORT_TEXTURE_ID,
            params.viewport_texture_view,
        );
        self.render_host_pass(self.host.tab_visibility_mask(&VIEW_PANEL_IDS), params)
    }

    fn loading_assets_modal() -> ProgressModalDescriptor<EngineUiAction> {
        ProgressModalDescriptor::new("Loading Assets")
            .with_icon(UiIcon::Atlas(ICON_ROCKET))
            .with_progress(0.65)
            .with_cancellable(false)
            .with_size(360.0, 140.0)
            .with_status_message("Processing geometry, materials & textures")
    }

    fn ensure_asset_thumbnails(&mut self, queue: &wgpu::Queue) {
        if self.host.is_panel_visible(&PanelId::Assets)
            && self.sync_asset_thumbnails_opt(queue).unwrap_or(false)
        {
            self.host.tag_redraw(PanelId::Assets);
        }
    }

    fn sync_asset_thumbnails_opt(&mut self, queue: &wgpu::Queue) -> Option<bool> {
        Some(
            self.host
                .registry
                .panel_state_mut::<AssetsPanelState>(&PanelId::Assets)?
                .ensure_thumbnails(
                    &mut self.host.surface,
                    queue,
                    &self.asset_browser.cached_items,
                ),
        )
    }

    fn primary_selection_id(editor_state: &ae_editor::editor_state::EditorState) -> Option<u64> {
        editor_state.primary_selected().map(|e| e.to_bits().get())
    }

    fn render_host_pass(
        &mut self,
        view_panel_mask: u64,
        mut params: EditorUiRenderParams<'_>,
    ) -> ae_camera::ViewportRect {
        self.domain_sync.update(
            self.host.is_panel_visible(&PanelId::Hierarchy)
                || self.host.is_panel_visible(&PanelId::Inspector),
            params.world,
            params.editor_state,
            *params.mode,
            std::time::Instant::now(),
        );
        Self::run_pass(
            &mut self.host,
            WorkbenchHostFrameParams {
                device: params.device,
                queue: params.queue,
                encoder: params.encoder,
                target_view: params.window_surface_view,
                window: &mut params.window,
                physical_size: params.surface_size,
                selection_id: Self::primary_selection_id(params.editor_state),
                domain_revision: self.domain_sync.last_revision,
                drag_active: self.asset_browser.drag_payload.is_some(),
                surface_revision: u64::from(params.viewport_texture_view.is_some()),
            },
            EditorFrameData {
                is_editing: *params.mode == ae_core::modules::EngineMode::Edit,
                is_2d_mode: params.is_2d_mode,
                scripting: params.scripting,
                physics_2d: params.physics_2d,
                loaded_scenes: params.loaded_scenes,
                view_panel_mask,
                can_undo: !params.undo_stack.is_empty(),
                can_redo: !params.redo_stack.is_empty(),
                has_viewport_texture: params.viewport_texture_view.is_some(),
                viewport_rect: irisui::core::Rect::default(),
                camera: params.camera,
                world: params.world,
                editor_state: params.editor_state,
                graphics_settings: params.graphics_settings,
                snapping_settings: params.snapping,
                editor_config: &params.editor_state.config,
                enable_live_updates: params.editor_state.enable_live_editor_updates,
                enabled_modules: params.enabled_modules,
                telemetry: &self.telemetry,
                gpu_adapter_name: &self.gpu_adapter_name,
                gpu_backend: &self.gpu_backend,
                asset_browser: &mut self.asset_browser,
                ui_designer_state: &mut self.ui_designer_state,
                export_modal: &mut self.export_modal,
                textures: params.textures,
                models: params.models,
            },
        );
        self.host
            .dispatch_actions(|_, action| params.ui_actions.push(action));
        ae_camera::ViewportRect {
            min_x: self.host.last_viewport_rect().x,
            min_y: self.host.last_viewport_rect().y,
            max_x: self.host.last_viewport_rect().right(),
            max_y: self.host.last_viewport_rect().bottom(),
        }
    }

    fn run_pass<W: irisui::winit::WindowInterface>(
        host: &mut WorkbenchHost<EditorPanelApp>,
        frame_params: WorkbenchHostFrameParams<'_, W>,
        data: EditorFrameData<'_>,
    ) {
        drop(host.render_frame_with(frame_params, |pass| {
            pass.execute_with(|vp| EditorFrameData {
                viewport_rect: vp,
                ..data
            })
        }));
    }

    #[inline]
    /// Routes an input event through [`WorkbenchHost::handle_event`] and applies host outcomes.
    pub fn handle_ui_event(
        &mut self,
        window: &winit::window::Window,
        ui_event: &irisui::core::UiEvent,
    ) -> bool {
        match self.host.handle_event(
            &mut { window },
            (window.inner_size().width, window.inner_size().height),
            ui_event,
        ) {
            res if res.close_requested => {
                self.host.emit_action(EngineUiAction::Exit);
                res.consumed
            }
            res => res.consumed,
        }
    }

    /// Renders the retained UI tree into an offscreen target texture view (e.g. MCP screenshots).
    pub fn render_offscreen_snapshot(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        physical_screen_size: (u32, u32),
        zoom_factor: f32,
    ) {
        self.host.render_offscreen_snapshot(
            device,
            queue,
            encoder,
            target_view,
            physical_screen_size,
            zoom_factor,
        );
    }

    /// Applies `preset` to the workbench theme, dock chrome style, and Preferences panel state.
    pub fn apply_theme_preset(&mut self, preset: ThemePreset) {
        self.host
            .panel_state_mut::<PreferencesDialogState>(&PanelId::Preferences)
            .into_iter()
            .for_each(|prefs| prefs.theme_preset = preset);
        self.host.set_theme_and_dock_style(
            preset.tokens().to_iris_theme(),
            editor_dock_style_with_tokens(&preset.tokens()),
        );
    }

    /// Displays a temporary colored status bar notification for 2.5 seconds.
    pub fn set_status_message(&mut self, text: impl Into<String>, color: Color) {
        self.host.set_status_text(text, color);
    }

    /// Active UI scale factor managed by [`WorkbenchHost`].
    #[must_use]
    pub fn scale_factor(&self) -> f32 {
        self.host.scale_factor()
    }

    /// Sets the active UI scale factor on [`WorkbenchHost`] clamped to `[0.6, 2.0]` and returns the resolved factor.
    pub fn set_ui_scale(&mut self, scale: f32) -> f32 {
        self.host.set_scale_factor(scale)
    }

    /// Clears transient UI widget undo, text edit, and popup state across scene reloads or mode transitions.
    pub fn clear_interaction_history(&mut self) {
        self.host.clear_interaction_history();
    }

    /// Clears all retained tree caches (expansion, selection, and flattened DFS rows) when replacing the active world.
    pub fn clear_retained_trees(&mut self) {
        self.host.clear_retained_trees();
    }

    /// Steps the active UI scale preset up or down and returns the updated factor.
    pub fn step_ui_scale(&mut self, increase: bool) -> f32 {
        self.host.step_zoom(increase)
    }

    /// Resets the UI scale factor back to `1.0`.
    pub fn reset_ui_scale(&mut self) -> f32 {
        self.host.reset_zoom()
    }

    /// Returns `true` when any modal or focused text field captures keyboard input.
    #[must_use]
    pub fn wants_keyboard_input(&self) -> bool {
        self.host.wants_keyboard_input()
    }

    /// Returns `true` when pointer events are captured by UI panels or chrome.
    #[must_use]
    pub fn wants_pointer_input(&self) -> bool {
        self.host.wants_pointer_input()
    }

    /// Returns `true` when `pos` lands over an interactive UI surface rather than the 3D viewport.
    #[must_use]
    pub fn wants_pointer_at(&self, pos: [f32; 2]) -> bool {
        self.host.wants_pointer_at(pos)
    }

    /// Synchronizes logical UI bounds when the host OS window resizes.
    pub fn on_window_resized(&mut self, physical_width: u32, physical_height: u32) {
        self.host.resize(physical_width, physical_height);
    }

    /// Returns `true` while an external OS file drag is hovering over the window.
    #[must_use]
    pub const fn is_file_drop_hovered(&self) -> bool {
        self.host.is_file_drop_hovered()
    }

    /// Updates cached CPU/GPU frame telemetry snapshot.
    pub fn update_telemetry(&mut self, snapshot: EditorTelemetrySnapshot) {
        self.telemetry = snapshot;
    }

    /// Returns `true` once physical GPU adapter metadata has been cached.
    #[must_use]
    pub fn has_gpu_adapter_info(&self) -> bool {
        !self.gpu_adapter_name.is_empty()
    }

    /// Caches physical GPU adapter name and rendering backend identifier.
    pub fn set_gpu_adapter_info(&mut self, adapter: impl Into<String>, backend: impl Into<String>) {
        self.gpu_adapter_name = adapter.into();
        self.gpu_backend = backend.into();
    }

    /// Returns mutable access to Export Project modal dialog state.
    pub fn export_modal_mut(&mut self) -> &mut ExportDialogState {
        &mut self.export_modal
    }

    /// Dismisses any open Quick Asset Preview modal inside Assets panel state.
    pub fn clear_asset_preview_modal(&mut self) {
        self.host
            .panel_state_mut::<AssetsPanelState>(&PanelId::Assets)
            .into_iter()
            .for_each(|assets| assets.preview_modal = None);
    }

    /// Marks the full retained UI tree dirty for redraw on the next frame.
    pub fn invalidate_all(&mut self) {
        self.host.invalidate_all();
    }

    /// Tags selection-sensitive panels (`Inspector` and `Hierarchy`) dirty for redraw.
    pub fn refresh_selection_panels(&mut self) {
        self.host.tag_redraw(PanelId::Inspector);
        self.host.tag_redraw(PanelId::Hierarchy);
    }

    /// Activates or brings `panel` into focus within the workbench dock tree.
    pub fn open_or_focus_panel(&mut self, panel: PanelId) {
        self.host.open_or_focus_panel(panel);
    }

    /// Toggles `panel` visibility in the workbench dock tree.
    pub fn toggle_panel(&mut self, panel: PanelId) {
        self.host.toggle_panel(panel);
    }

    /// Resets the workbench dock tree to the default editor layout.
    pub fn reset_dock_layout(&mut self) {
        self.host
            .reset_dock_state(crate::ui::panel_layout::create_default_dock_state());
    }

    /// Marks `panel` dirty for redraw on the next UI pass.
    pub fn tag_panel_redraw(&mut self, panel: PanelId) {
        self.host.tag_redraw(panel);
    }

    /// Clears transient asset/designer/modal interaction states before entering Play mode.
    pub fn prepare_for_play_mode(&mut self) {
        self.open_or_focus_panel(PanelId::Viewport);
        self.asset_browser.selected_asset = None;
        self.clear_asset_preview_modal();
        self.host.close_modal();
        self.asset_browser.drag_payload = None;
        self.ui_designer_state.drag_state = None;
    }

    /// Clears cached Asset Browser items after file drops or filesystem mutations and redraws the panel.
    pub fn refresh_asset_browser(&mut self, clear_selected_matching: Option<&std::path::Path>) {
        if clear_selected_matching.is_some()
            && self.asset_browser.selected_asset.as_deref() == clear_selected_matching
        {
            self.asset_browser.selected_asset = None;
        }
        self.asset_browser.cached_items.clear();
        self.host.tag_redraw(PanelId::Assets);
    }
}
