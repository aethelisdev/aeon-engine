// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # UI Designer `.aeuianim` Timeline & Keyframe Curve Editor Pane
//!
//! Renders the bottom dock strip for authoring persistent [`EntityGuid`](ae_plugin_api::EntityGuid)-bound
//! `.aeuianim` animation tracks, scrubbing time via [`UiScope::time_ruler`] +
//! [`UiScope::scrubber_track`], jumping to keyframes, and previewing normalized easing /
//! `CubicBezier` / `Step` curves inside [`UiScope::pan_zoom_viewport`].
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::super::panes::audit::label_text;
use super::super::panes::splitter::emit_horizontal_drawer_splitter;
use super::super::types::{
    UiDesignerAssetKind, UiDesignerDraftInputs, UiDesignerHostAction, UiDesignerPanelState,
    UiDesignerState,
};
use super::anim_curve::{emit_curve_preview, emit_selected_key_editor};
use super::anim_event_bar::{emit_event_marker_strip, emit_widget_prop_inputs};
use crate::ui::iris_bridge::icons::{ICON_PAUSE, ICON_PLAY, ICON_REDO, ICON_STOP, ICON_UNDO};
use crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_SPLIT_ANIM;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{
    UiAnimCurvePreset, UiAnimEditorState, UiEasing, format_target_label, next_wrap_mode,
    resolve_entity_guid, wrap_mode_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const TRACK_LIST_WIDTH: f32 = 196.0;

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_ANIM_ADD_KEY, UI_DESIGNER_TAG_ANIM_ADD_TRACK, UI_DESIGNER_TAG_ANIM_APPLY,
    UI_DESIGNER_TAG_ANIM_BIND_GUID, UI_DESIGNER_TAG_ANIM_DEL_KEY, UI_DESIGNER_TAG_ANIM_DEL_TRACK,
    UI_DESIGNER_TAG_ANIM_DUR_MINUS, UI_DESIGNER_TAG_ANIM_DUR_PLUS, UI_DESIGNER_TAG_ANIM_EASING,
    UI_DESIGNER_TAG_ANIM_OPEN, UI_DESIGNER_TAG_ANIM_PANEL, UI_DESIGNER_TAG_ANIM_PLAY,
    UI_DESIGNER_TAG_ANIM_REDO, UI_DESIGNER_TAG_ANIM_RULER, UI_DESIGNER_TAG_ANIM_SAVE,
    UI_DESIGNER_TAG_ANIM_SCRUBBER, UI_DESIGNER_TAG_ANIM_STOP, UI_DESIGNER_TAG_ANIM_TARGET_PRESET,
    UI_DESIGNER_TAG_ANIM_TOGGLE_BTN, UI_DESIGNER_TAG_ANIM_UNDO, UI_DESIGNER_TAG_ANIM_WRAP,
    make_anim_key_tag, make_anim_track_tag,
};

#[must_use]
fn timeline_panel_style(height: f32) -> Style {
    Style::new()
        .height(height)
        .flex_shrink(0.0)
        .flex_col()
        .clip_children(true)
        .background(Color::rgba(0.068, 0.074, 0.094, 0.98))
        .border(1.0, Color::rgba(0.18, 0.21, 0.28, 0.90))
}

#[must_use]
fn transport_style() -> Style {
    Style::new()
        .height(34.0)
        .flex_shrink(0.0)
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(6.0)
        .padding_insets(Insets::new(4.0, 10.0, 4.0, 10.0))
        .clip_children(true)
        .background(Color::rgba(0.088, 0.098, 0.124, 0.98))
        .border(1.0, Color::rgba(0.18, 0.21, 0.28, 0.85))
}

#[must_use]
fn track_list_style() -> Style {
    Style::new()
        .width(TRACK_LIST_WIDTH)
        .flex_shrink(0.0)
        .flex_col()
        .gap(3.0)
        .padding_insets(Insets::new(4.0, 6.0, 4.0, 6.0))
        .border(1.0, Color::rgba(0.16, 0.19, 0.26, 0.70))
}

#[must_use]
fn easing_label(editor: &UiAnimEditorState) -> &'static str {
    editor.selected_keyframe().map_or("CubicOut", |k| {
        UiAnimCurvePreset::from_easing(k.easing).label()
    })
}

#[must_use]
fn keyframe_to_marker(time: f32) -> ScrubberMarker {
    ScrubberMarker {
        time,
        color: Some(Color::rgba(0.96, 0.76, 0.24, 1.0)),
    }
}

#[must_use]
fn active_key_markers(editor: &UiAnimEditorState) -> Vec<ScrubberMarker> {
    editor
        .selected_track_idx
        .and_then(|ti| editor.clip.tracks.get(ti))
        .map_or_else(Vec::new, |track| {
            track
                .keyframes
                .iter()
                .map(|kf| keyframe_to_marker(kf.time_sec))
                .collect()
        })
        .into_iter()
        .chain(editor.clip.events.iter().map(|evt| ScrubberMarker {
            time: evt.time_sec,
            color: Some(Color::rgba(0.32, 0.86, 0.96, 1.0)),
        }))
        .collect()
}

fn selected_entity_guid_or_nil(
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
) -> ae_plugin_api::EntityGuid {
    selected
        .first()
        .and_then(|&ent| resolve_entity_guid(world, ent))
        .unwrap_or(ae_plugin_api::EntityGuid::NIL)
}

fn add_track_from_selection(
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiAnimEditorState,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if editor.next_target_preset == ae_uidesign::UiAnimTargetPreset::WidgetProperty {
        if editor
            .add_widget_property_track(
                selected_entity_guid_or_nil(world, selected),
                drafts.anim_widget_type.text(),
                drafts.anim_widget_prop.text(),
                editor.next_target_preset.default_value(),
            )
            .is_some()
        {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
        return;
    }
    editor.add_track_for_entity(
        selected_entity_guid_or_nil(world, selected),
        editor.next_target_preset,
    );
    notifier.tag_redraw(PanelId::UiDesigner);
}

fn rebind_active_track_guid(
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiAnimEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor.selected_track_idx.into_iter().for_each(|ti| {
        selected
            .first()
            .and_then(|&ent| resolve_entity_guid(world, ent))
            .into_iter()
            .for_each(|guid| {
                editor.bind_track_guid(ti, guid);
                notifier.tag_redraw(PanelId::UiDesigner);
            });
    });
}

fn add_key_at_scrub(editor: &mut UiAnimEditorState, notifier: &mut DeferredNotifier<PanelId>) {
    editor.selected_track_idx.into_iter().for_each(|ti| {
        editor.upsert_keyframe(
            ti,
            editor.scrub_time_sec,
            editor
                .sample_selected_track()
                .unwrap_or_else(|| editor.next_target_preset.default_value()),
            editor
                .selected_keyframe()
                .map_or(UiEasing::CubicOut, |k| k.easing),
        );
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_transport_buttons(
    tb: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiAnimEditorState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    tb.add(
        ToolbarButton::new("")
            .icon(if editor.playing {
                ICON_PAUSE
            } else {
                ICON_PLAY
            })
            .active(editor.playing)
            .tag(UI_DESIGNER_TAG_ANIM_PLAY)
            .tooltip("Toggle preview playback"),
    )
    .on_click(|| {
        editor.toggle_play();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("")
            .icon(ICON_STOP)
            .tag(UI_DESIGNER_TAG_ANIM_STOP)
            .tooltip("Stop and rewind to 0.00s"),
    )
    .on_click(|| {
        editor.stop_and_rewind();
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::ApplyAnimPreview,
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new(wrap_mode_label(editor.clip.wrap_mode))
            .tag(UI_DESIGNER_TAG_ANIM_WRAP)
            .tooltip("Cycle playback wrap mode (Once / Loop / PingPong)"),
    )
    .on_click(|| {
        editor.clip.wrap_mode = next_wrap_mode(editor.clip.wrap_mode);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    emit_transport_authoring(tb, world, selected, editor, drafts, notifier);
    emit_transport_io(tb, editor, action_bus, notifier);
}

fn emit_transport_io(
    tb: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    tb.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    tb.add(
        ToolbarButton::new("Apply")
            .tag(UI_DESIGNER_TAG_ANIM_APPLY)
            .tooltip("Apply current scrub-time animation values onto matching ECS entities"),
    )
    .on_click(|| {
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::ApplyAnimPreview,
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Save")
            .tag(UI_DESIGNER_TAG_ANIM_SAVE)
            .tooltip("Save active timeline clip as .aeuianim JSON"),
    )
    .on_click(|| {
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::OpenSaveDialog(UiDesignerAssetKind::Anim),
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("")
            .icon(ICON_UNDO)
            .tag(UI_DESIGNER_TAG_ANIM_UNDO)
            .tooltip("Undo animation clip edit"),
    )
    .on_click(|| {
        if editor.undo() {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
    tb.add(
        ToolbarButton::new("")
            .icon(ICON_REDO)
            .tag(UI_DESIGNER_TAG_ANIM_REDO)
            .tooltip("Redo animation clip edit"),
    )
    .on_click(|| {
        if editor.redo() {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
    tb.add(
        ToolbarButton::new("Open")
            .tag(UI_DESIGNER_TAG_ANIM_OPEN)
            .tooltip("Open an existing .aeuianim JSON clip"),
    )
    .on_click(|| {
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::OpenLoadDialog(UiDesignerAssetKind::Anim),
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_transport_authoring(
    tb: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiAnimEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    label_text(
        tb,
        "UiAnimTimeReadout",
        StackString::<32>::from_args(format_args!(
            "{:.2}s / {:.2}s",
            editor.scrub_time_sec, editor.clip.duration_sec
        ))
        .as_str(),
        10.0,
        Color::rgba(0.68, 0.84, 0.96, 0.95),
    );
    tb.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    tb.add(
        ToolbarButton::from_args(format_args!("Ch: {}", editor.next_target_preset.label()))
            .tag(UI_DESIGNER_TAG_ANIM_TARGET_PRESET)
            .tooltip("Cycle target property channel preset for newly added tracks"),
    )
    .on_click(|| {
        editor.cycle_next_target_preset();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    emit_widget_prop_inputs(tb, editor, drafts);
    tb.add(
        ToolbarButton::new("+ Track")
            .tag(UI_DESIGNER_TAG_ANIM_ADD_TRACK)
            .tooltip("Create a new EntityGuid-bound animation track"),
    )
    .on_click(|| add_track_from_selection(world, selected, editor, drafts, notifier));
    tb.add(
        ToolbarButton::new("- Track")
            .tag(UI_DESIGNER_TAG_ANIM_DEL_TRACK)
            .tooltip("Remove the currently selected animation track"),
    )
    .on_click(|| {
        editor.selected_track_idx.into_iter().for_each(|ti| {
            editor.remove_track(ti);
            notifier.tag_redraw(PanelId::UiDesigner);
        })
    });
    tb.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    tb.add(
        ToolbarButton::new("Dur -")
            .tag(UI_DESIGNER_TAG_ANIM_DUR_MINUS)
            .tooltip("Shorten clip duration by 0.5s"),
    )
    .on_click(|| {
        editor.set_duration((editor.clip.duration_sec - 0.5).max(0.1));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.add(
        ToolbarButton::new("Dur +")
            .tag(UI_DESIGNER_TAG_ANIM_DUR_PLUS)
            .tooltip("Extend clip duration by 0.5s"),
    )
    .on_click(|| {
        editor.set_duration(editor.clip.duration_sec + 0.5);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    tb.add(
        ToolbarButton::new("Bind GUID")
            .tag(UI_DESIGNER_TAG_ANIM_BIND_GUID)
            .tooltip("Rebind active track to the selected entity's persistent EntityGuid"),
    )
    .on_click(|| rebind_active_track_guid(world, selected, editor, notifier));
    tb.add(
        ToolbarButton::new("+ Key")
            .tag(UI_DESIGNER_TAG_ANIM_ADD_KEY)
            .tooltip("Insert or update a keyframe at the current scrub time"),
    )
    .on_click(|| add_key_at_scrub(editor, notifier));
    tb.add(
        ToolbarButton::new("- Key")
            .tag(UI_DESIGNER_TAG_ANIM_DEL_KEY)
            .tooltip("Remove the currently selected keyframe"),
    )
    .on_click(|| {
        editor.remove_selected_key();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    tb.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    tb.add(
        ToolbarButton::from_args(format_args!("Curve: {}", easing_label(editor)))
            .tag(UI_DESIGNER_TAG_ANIM_EASING)
            .tooltip("Cycle active keyframe easing curve (Linear/Step/QuadOut/Cubic/Back/Bezier)"),
    )
    .on_click(|| {
        editor.cycle_selected_key_easing();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_track_row(
    list: &mut UiScope<'_>,
    idx: usize,
    editor: &mut UiAnimEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    list.add(
        ToolbarButton::from_args(format_args!(
            "{} · {:04x} ({})",
            format_target_label(&editor.clip.tracks[idx].property),
            (editor.clip.tracks[idx].target_guid.0 & 0xFFFF) as u16,
            editor.clip.tracks[idx].keyframes.len(),
        ))
        .active(editor.selected_track_idx == Some(idx))
        .tag(make_anim_track_tag(idx)),
    )
    .on_click(|| {
        editor.selected_track_idx = Some(idx);
        editor.selected_key_idx = (!editor.clip.tracks[idx].keyframes.is_empty()).then_some(0);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_track_sidebar(
    body: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    body.container_named("UiAnimTrackList", track_list_style(), |list| {
        label_text(
            list,
            "UiAnimTracksTitle",
            "TRACKS (EntityGuid)",
            10.0,
            Color::rgba(0.68, 0.74, 0.86, 0.95),
        );
        list.when(editor.clip.tracks.is_empty(), |s| {
            label_text(
                s,
                "UiAnimNoTracks",
                "No tracks. Click + Track.",
                10.0,
                Color::rgba(0.54, 0.58, 0.66, 0.90),
            );
        });
        (0..editor.clip.tracks.len()).for_each(|idx| emit_track_row(list, idx, editor, notifier));
    });
}

fn emit_key_pill(
    row: &mut UiScope<'_>,
    idx: usize,
    time_sec: f32,
    editor: &mut UiAnimEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    row.add(
        ToolbarButton::from_args(format_args!("{time_sec:.2}s"))
            .active(editor.selected_key_idx == Some(idx))
            .tag(make_anim_key_tag(idx))
            .tooltip("Click to jump, drag horizontally to shift keyframe time"),
    )
    .on_click(|| {
        editor.selected_key_idx = Some(idx);
        editor.set_scrub_time(time_sec);
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::ApplyAnimPreview,
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    row.tag_drag_delta(make_anim_key_tag(idx))
        .filter(|d| d.x.abs() > 0.5)
        .into_iter()
        .for_each(|d| {
            editor.selected_key_idx = Some(idx);
            editor.set_selected_key_time(time_sec + d.x * 0.005);
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::ScrubAnimPreview,
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_ruler_and_scrubber(
    center: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    center.time_ruler(
        TimeRulerSpec::new(
            UI_DESIGNER_TAG_ANIM_RULER,
            editor.clip.duration_sec.max(0.1),
        )
        .sidebar_width(82.0)
        .sidebar_title("TIME (s)"),
    );
    center
        .scrubber_track(
            ScrubberTrackSpec::new(
                UI_DESIGNER_TAG_ANIM_SCRUBBER,
                editor.clip.duration_sec.max(0.1),
            )
            .sidebar_width(82.0)
            .sidebar_badge("CLIP")
            .markers(&active_key_markers(editor)),
            &mut editor.scrub_time_sec,
        )
        .scrubbed_time
        .into_iter()
        .for_each(|_| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::ScrubAnimPreview,
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    emit_keyframe_strip(center, editor, action_bus, notifier);
    emit_event_marker_strip(center, editor, drafts, notifier);
    emit_selected_key_editor(center, editor, action_bus, notifier);
}

fn emit_timeline_center(
    body: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    body.container_named(
        "UiAnimTimelineCenter",
        Style::new().flex_col().flex_grow(1.0).min_width(0.0),
        |center| emit_ruler_and_scrubber(center, editor, drafts, action_bus, notifier),
    );
}

fn emit_keyframe_strip(
    center: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    center.container_named(
        "UiAnimKeyframeStrip",
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .gap(4.0)
            .padding_insets(Insets::new(4.0, 8.0, 4.0, 8.0)),
        |row| {
            label_text(
                row,
                "UiAnimKeysLabel",
                "Keys:",
                10.0,
                Color::rgba(0.60, 0.68, 0.80, 0.90),
            );
            emit_keyframe_buttons(row, editor, action_bus, notifier);
        },
    );
}

fn emit_keyframe_buttons(
    row: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor
        .selected_track_idx
        .and_then(|ti| editor.clip.tracks.get(ti))
        .map(|track| {
            track
                .keyframes
                .iter()
                .map(|k| k.time_sec)
                .collect::<Vec<_>>()
        })
        .into_iter()
        .flatten()
        .enumerate()
        .for_each(|(idx, t)| emit_key_pill(row, idx, t, editor, action_bus, notifier));
}

fn emit_timeline_body(
    body: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    emit_track_sidebar(body, editor, notifier);
    emit_timeline_center(body, editor, drafts, action_bus, notifier);
    emit_curve_preview(body, editor, notifier);
}

/// Renders the bottom `.aeuianim` timeline & curve editor pane when `state.anim_editor.show_panel`
/// is `true`.
pub fn build_anim_timeline_pane(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    designer: &mut UiDesignerPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !state.anim_editor.show_panel {
        return;
    }
    emit_horizontal_drawer_splitter(
        scope,
        UI_DESIGNER_TAG_SPLIT_ANIM,
        &mut designer.drawer_heights.anim,
        notifier,
    );
    scope.container_tagged(
        "UiDesignerAnimPanel",
        timeline_panel_style(designer.drawer_heights.anim),
        WidgetRole::Default,
        UI_DESIGNER_TAG_ANIM_PANEL,
        |panel| {
            emit_anim_panel_inner(
                panel,
                world,
                selected,
                &mut state.anim_editor,
                &mut designer.drafts,
                action_bus,
                notifier,
            )
        },
    );
}

fn emit_anim_panel_inner(
    panel: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    editor: &mut UiAnimEditorState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named("UiAnimTransport", transport_style(), |tb| {
        emit_transport_buttons(tb, world, selected, editor, drafts, action_bus, notifier)
    });
    panel.container_named(
        "UiAnimBodyRow",
        Style::new().flex_row().flex_grow(1.0).min_height(0.0),
        |body| emit_timeline_body(body, editor, drafts, action_bus, notifier),
    );
}
