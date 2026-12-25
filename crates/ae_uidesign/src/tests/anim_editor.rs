// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless unit tests for `.aeuianim` track `EntityGuid` binding,
//! keyframe upsert/sort/rejection, `Step` and `CubicBezier` curve editing, scrubbing across wrap
//! modes, and validated JSON round-trip serialization.

use crate::editors::anim_editor::{
    UiAnimCurvePreset, UiAnimEditorState, UiAnimTargetPreset, resolve_entity_guid,
};
use ae_ecs::World;
use ae_plugin_api::EntityGuid;
use ae_ui_reactive::animation::{UiAnimValue, UiEasing, UiPlaybackWrapMode};

#[test]
fn test_keyframe_upsert_sorting_and_invalid_input_rejection() {
    let mut editor = UiAnimEditorState::default();
    let guid = EntityGuid(0xDEAD_BEEF_0001);
    let ti = editor.add_track_for_entity(guid, UiAnimTargetPreset::ElementAlpha);
    assert_eq!(ti, 0);
    assert_eq!(editor.clip.tracks[0].target_guid, guid);

    // Out-of-order insertion sorts chronologically and selects the inserted key.
    let ki_end = editor
        .upsert_keyframe(ti, 1.0, UiAnimValue::Float(0.0), UiEasing::Linear)
        .expect("end key");
    let ki_mid = editor
        .upsert_keyframe(ti, 0.5, UiAnimValue::Float(0.4), UiEasing::Step)
        .expect("mid key");
    assert_eq!(ki_end, 1);
    assert_eq!(ki_mid, 1);
    assert_eq!(editor.clip.tracks[0].keyframes.len(), 3);
    assert_eq!(editor.clip.tracks[0].keyframes[1].time_sec, 0.5);

    // Upsert within epsilon updates existing key instead of duplicating.
    let updated = editor
        .upsert_keyframe(ti, 0.500_02, UiAnimValue::Float(0.25), UiEasing::Step)
        .expect("update key");
    assert_eq!(updated, 1);
    assert_eq!(editor.clip.tracks[0].keyframes.len(), 3);
    assert_eq!(
        editor.clip.tracks[0].keyframes[1].value,
        UiAnimValue::Float(0.25)
    );

    // Reject negative and non-finite timestamps/values safely.
    assert!(
        editor
            .upsert_keyframe(ti, -0.1, UiAnimValue::Float(1.0), UiEasing::Linear)
            .is_none()
    );
    assert!(
        editor
            .upsert_keyframe(ti, f32::NAN, UiAnimValue::Float(1.0), UiEasing::Linear)
            .is_none()
    );
    assert!(
        editor
            .upsert_keyframe(ti, 0.2, UiAnimValue::Float(f32::INFINITY), UiEasing::Linear)
            .is_none()
    );
}

#[test]
fn test_step_and_cubic_bezier_curves_and_scrubbing_wrap_modes() {
    let mut editor = UiAnimEditorState::default();
    let ti = editor.add_track_for_entity(EntityGuid(42), UiAnimTargetPreset::ElementAlpha);
    editor.upsert_keyframe(ti, 1.0, UiAnimValue::Float(0.0), UiEasing::Linear);

    // Set key 0 easing to Step: midpoint holds start value 1.0 strictly.
    editor.selected_key_idx = Some(0);
    assert!(editor.set_selected_key_easing(UiEasing::Step));
    editor.set_scrub_time(0.5);
    assert_eq!(
        editor.sample_selected_track(),
        Some(UiAnimValue::Float(1.0))
    );
    editor.set_scrub_time(1.0);
    assert_eq!(
        editor.sample_selected_track(),
        Some(UiAnimValue::Float(0.0))
    );

    // Non-finite Bezier handle rejected; valid handles clamped into [0, 1] on X.
    assert!(!editor.set_selected_key_bezier(f32::NAN, 0.0, 0.5, 1.0));
    assert!(editor.set_selected_key_bezier(-0.5, 0.0, 1.5, 1.0));
    assert_eq!(
        editor.selected_keyframe().map(|k| k.easing),
        Some(UiEasing::CubicBezier {
            x1: 0.0,
            y1: 0.0,
            x2: 1.0,
            y2: 1.0,
        })
    );
    let pts = editor.sample_curve_points(16);
    assert_eq!(pts.len(), 17);
    assert!((pts[0][1] - 0.0).abs() < 1e-4);
    assert!((pts[16][1] - 1.0).abs() < 1e-4);

    // Scrubbing clamps non-finite/out-of-range inputs and advances across wrap modes.
    assert_eq!(editor.set_scrub_time(f32::NAN), 0.0);
    assert_eq!(editor.scrub_normalized(2.5), 1.0);
    editor.clip.wrap_mode = UiPlaybackWrapMode::PingPong;
    editor.playing = true;
    editor.step_preview(0.25);
    assert!((editor.scrub_time_sec - 0.75).abs() < 1e-4);

    editor.clip.wrap_mode = UiPlaybackWrapMode::Loop;
    editor.set_scrub_time(0.8);
    editor.step_preview(0.5);
    assert!((editor.scrub_time_sec - 0.3).abs() < 1e-4);

    editor.clip.wrap_mode = UiPlaybackWrapMode::Once;
    editor.set_scrub_time(0.9);
    editor.step_preview(0.5);
    assert_eq!(editor.scrub_time_sec, 1.0);
    assert!(!editor.playing);
}

#[test]
fn test_aeuianim_json_round_trip_and_entity_guid_rebinding() {
    let mut world = World::new();
    let entity_a = world.spawn((EntityGuid(0x1111_2222),));
    let entity_b = world.spawn((EntityGuid(0xAAAA_BBBB),));
    let guid_a = resolve_entity_guid(&world, entity_a).expect("guid a");
    let guid_b = resolve_entity_guid(&world, entity_b).expect("guid b");

    let mut editor = UiAnimEditorState::default();
    editor.clip.name = "FadePanel".to_string();
    editor.set_duration(2.5);
    let ti = editor.add_track_for_entity(guid_a, UiAnimTargetPreset::RenderRotationDeg);
    editor.upsert_keyframe(
        ti,
        1.25,
        UiAnimValue::Float(90.0),
        UiAnimCurvePreset::CubicBezier.to_easing(),
    );
    editor.selected_key_idx = Some(0);
    editor.set_selected_key_bezier(0.25, 0.1, 0.25, 1.0);

    // Rebind track to entity B's persistent GUID without losing keyframes.
    assert!(editor.bind_track_guid(ti, guid_b));
    let json = editor.to_aeuianim_json().expect("serialize .aeuianim");

    let mut reloaded = UiAnimEditorState::default();
    reloaded
        .load_aeuianim_json(&json)
        .expect("deserialize .aeuianim");
    assert_eq!(reloaded.clip.name, "FadePanel");
    assert_eq!(reloaded.clip.duration_sec, 2.5);
    assert_eq!(reloaded.clip.tracks.len(), 1);
    assert_eq!(reloaded.clip.tracks[0].target_guid, guid_b);
    assert_eq!(reloaded.clip.tracks[0].keyframes.len(), 2);
    assert_eq!(
        reloaded.clip.tracks[0].keyframes[0].easing,
        UiEasing::CubicBezier {
            x1: 0.25,
            y1: 0.1,
            x2: 0.25,
            y2: 1.0,
        }
    );

    // Malformed JSON must fail cleanly without clobbering existing clip state.
    assert!(reloaded.load_aeuianim_json("{ invalid json").is_err());
    assert_eq!(reloaded.clip.name, "FadePanel");
}

#[test]
fn anim_editor_reorders_dragged_key_time_edits_value_and_cycles_target() {
    let mut editor = UiAnimEditorState::default();
    let initial = editor.next_target_preset;
    assert_ne!(editor.cycle_next_target_preset(), initial);

    let ti = editor.add_track_for_entity(EntityGuid(0x77), UiAnimTargetPreset::ElementAlpha);
    editor.upsert_keyframe(ti, 0.8, UiAnimValue::Float(0.2), UiEasing::Linear);
    assert_eq!(editor.selected_key_idx, Some(1));

    // Reject non-finite time and value edits safely.
    assert!(editor.set_selected_key_time(f32::NAN).is_none());
    assert!(!editor.set_selected_key_value(UiAnimValue::Float(f32::INFINITY)));

    // Move first keyframe past the second keyframe (0.0 -> 0.95) and verify ascending re-sort.
    editor.selected_key_idx = Some(0);
    assert_eq!(editor.set_selected_key_time(0.95), Some(1));
    assert!(editor.set_selected_key_value(UiAnimValue::Float(0.65)));
    assert_eq!(editor.clip.tracks[ti].keyframes[1].time_sec, 0.95);
    assert_eq!(
        editor.clip.tracks[ti].keyframes[1].value,
        UiAnimValue::Float(0.65)
    );
}

#[test]
fn anim_editor_event_markers_and_widget_property_round_trip() {
    use ae_ui_reactive::animation::UiAnimPropertyTarget;

    let mut editor = UiAnimEditorState::default();
    editor.set_scrub_time(0.75);
    assert!(editor.add_event_marker_at_scrub("   ", "bad").is_none());
    assert!(
        editor
            .add_event_marker_at_scrub("whoosh", "ui.sfx")
            .is_some()
    );
    editor.set_scrub_time(0.25);
    assert!(editor.add_event_marker_at_scrub("start", "").is_some());
    assert_eq!(editor.clip.events[0].event_name, "start");
    assert_eq!(editor.clip.events[1].event_name, "whoosh");
    assert!(editor.select_event_marker(1));
    assert!((editor.scrub_time_sec - 0.75).abs() < 1e-4);
    assert!(editor.update_selected_event_marker("whoosh_loud", "vol=1"));
    assert!(!editor.update_selected_event_marker("", "bad"));

    // Custom WidgetProperty track rejects empty names and round-trips through JSON.
    let guid = EntityGuid(0xBEEF);
    assert!(
        editor
            .add_widget_property_track(guid, "", "value", UiAnimValue::Float(0.5))
            .is_none()
    );
    let ti = editor
        .add_widget_property_track(guid, "UiSpinBox", "value", UiAnimValue::Float(4.0))
        .expect("widget prop track");
    assert!(matches!(
        &editor.clip.tracks[ti].property,
        UiAnimPropertyTarget::WidgetProperty {
            widget_type,
            property_name,
        } if widget_type == "UiSpinBox" && property_name == "value"
    ));

    let json = editor.to_aeuianim_json().expect("serialize");
    let mut reloaded = UiAnimEditorState::default();
    reloaded.load_aeuianim_json(&json).expect("reload");
    assert_eq!(reloaded.clip.events.len(), 2);
    assert_eq!(reloaded.clip.events[1].event_name, "whoosh_loud");
    assert_eq!(reloaded.clip.events[1].payload, "vol=1");
    assert!(reloaded.select_event_marker(0));
    assert!(reloaded.remove_selected_event_marker());
    assert_eq!(reloaded.clip.events.len(), 1);
}
