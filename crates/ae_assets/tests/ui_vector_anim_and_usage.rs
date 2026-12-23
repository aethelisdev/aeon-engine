// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests for vector keyframe JSON import, binary `"AEVS"` state-machine import,
//! and cross-asset UI reference/usage dependency scanning.

use ae_assets::{
    encode_vector_state_machine_bytes, import_vector_keyframes_json,
    import_vector_state_machine_bytes, scan_ui_asset_usage_graph,
};
use ae_ui_reactive::animation::{
    UiAnimClipAsset, UiAnimValue, UiEasing, UiStateSnapshot, UiStateTransitionSpec, UiVisualState,
};

#[test]
fn test_vector_keyframe_json_roundtrip_and_negative_validation() {
    let json = r#"{
      "name": "FadeIn",
      "duration_sec": 0.5,
      "wrap_mode": "Once",
      "tracks": [
        {
          "target_id": "panel_root",
          "property": "ElementAlpha",
          "keyframes": [
            { "time_sec": 0.5, "value": { "Float": 1.0 }, "easing": "Linear" },
            { "time_sec": 0.0, "value": { "Float": 0.0 }, "easing": "CubicOut" }
          ]
        }
      ]
    }"#;
    let mut clip = import_vector_keyframes_json(json).expect("valid keyframe json");
    assert_eq!(clip.name, "FadeIn");
    assert_eq!(clip.tracks.len(), 1);
    // Verify ascending timestamp sort.
    assert_eq!(clip.tracks[0].keyframes[0].time_sec, 0.0);
    assert_eq!(clip.tracks[0].keyframes[1].time_sec, 0.5);
    assert_eq!(clip.tracks[0].sample(0.0), Some(UiAnimValue::Float(0.0)));

    // Round-trip through canonical .aeuianim JSON.
    let encoded = clip.to_pretty_json().expect("encode aeuianim");
    let decoded = UiAnimClipAsset::from_json_str(&encoded).expect("decode aeuianim");
    assert_eq!(decoded, clip);

    // Negative cases rejected cleanly.
    assert!(import_vector_keyframes_json("{bad").is_err());
    assert!(
        import_vector_keyframes_json(r#"{"name":" ","duration_sec":1.0,"tracks":[]}"#).is_err()
    );
    assert!(
        import_vector_keyframes_json(r#"{"name":"Neg","duration_sec":-0.5,"tracks":[]}"#).is_err()
    );
}

#[test]
fn test_binary_vector_state_machine_roundtrip_and_corruption_safety() {
    let states = vec![
        (
            UiVisualState::Normal,
            UiStateSnapshot {
                translation: [0.0, 0.0],
                scale: [1.0, 1.0],
                rotation_deg: 0.0,
                alpha: 1.0,
                color: [1.0, 1.0, 1.0, 1.0],
            },
        ),
        (
            UiVisualState::Hover,
            UiStateSnapshot {
                translation: [0.0, -2.0],
                scale: [1.05, 1.05],
                rotation_deg: 0.0,
                alpha: 1.0,
                color: [1.0, 1.0, 1.0, 1.0],
            },
        ),
    ];
    let transitions = vec![UiStateTransitionSpec {
        from: None,
        to: UiVisualState::Hover,
        duration_sec: 0.15,
        easing: UiEasing::CubicOut,
    }];
    let blob = encode_vector_state_machine_bytes(&states, &transitions, 0.15);
    let (mut machine, clip) =
        import_vector_state_machine_bytes("HoverBtn", &blob).expect("import state machine");
    assert_eq!(clip.name, "HoverBtn");
    assert_eq!(clip.tracks.len(), 2);
    machine.transition_to(UiVisualState::Hover, false);
    assert_eq!(machine.active_state(), &UiVisualState::Hover);

    // Bad magic, version mismatch, and truncation rejected safely.
    assert!(import_vector_state_machine_bytes("bad", b"").is_err());
    assert!(import_vector_state_machine_bytes("bad", b"NOPE\x00\x01").is_err());
    let mut bad_ver = blob.clone();
    bad_ver[5] = 9;
    assert!(import_vector_state_machine_bytes("v9", &bad_ver).is_err());
    assert!(import_vector_state_machine_bytes("trunc", &blob[..blob.len() - 5]).is_err());
}

#[test]
fn test_ui_asset_usage_graph_forward_reverse_and_unused() {
    let docs = [
        (
            "MainMenu.aeuitree",
            r#"{"template":"Button.aeuitemplate","theme":"Dark.aeuitheme","self":"MainMenu.aeuitree"}"#,
        ),
        ("Button.aeuitemplate", r#"{"theme":"Dark.aeuitheme"}"#),
        ("Dark.aeuitheme", r#"{"tokens":{}}"#),
        ("Orphan.aeuistyle", r#"{"rules":[]}"#),
    ];
    let graph = scan_ui_asset_usage_graph(&docs);
    assert_eq!(
        graph.references_of("MainMenu.aeuitree"),
        &["Button.aeuitemplate", "Dark.aeuitheme"]
    );
    assert_eq!(
        graph.usages_of("Dark.aeuitheme"),
        &["Button.aeuitemplate", "MainMenu.aeuitree"]
    );
    assert_eq!(
        graph.unused_assets(),
        vec!["MainMenu.aeuitree", "Orphan.aeuistyle"]
    );
}
