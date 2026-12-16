// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests verifying `EntityGuid`-targeted `.aeuianim` playback surviving hierarchy reparenting,
//! `ReduceMotion = true` instant settlement across springs/tweens/state machines/morph/glyph FX,
//! interruptible state machine blends, and malformed input rejection.

use ae_ecs::World;
use ae_plugin_api::{
    EntityGuid, Parent, UiAssetHeader, UiAssetHeaderError, UiAssetKind, UiDirtyFlags, UiRect,
    UiRenderTransform,
};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, UiWidgetRegistry, get_prop_from_table, set_prop_in_table,
};
use ae_ui_reactive::animation::{
    UiAnimClipAsset, UiAnimError, UiAnimEventMarker, UiAnimPlayer, UiAnimPropertyTarget,
    UiAnimTrack, UiAnimValue, UiEasing, UiKeyframe, UiPerGlyphEffectKind, UiPerGlyphSample,
    UiSharedElementMorph, UiSpring, UiSpring2D, UiSpringConfig, UiStaggerConfig, UiStateMachine,
    UiStateSnapshot, UiStateTransitionSpec, UiTextAnimator, UiTween, UiVisualState, eval_easing,
};
use ae_ui_widgets::{
    UiResolvedWidgetStyle, UiSemanticRole, UiSemantics, UiWidget, UiWidgetContext,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
struct MockAnimBadge {
    tint: [f32; 4],
}

const BADGE_PROPS: &[UiPropertyDescriptor] =
    &[UiPropertyDescriptor::new("tint", UiPropertyKind::Color)];

const BADGE_ACCESSORS: &[UiPropertyAccessor<MockAnimBadge>] = &[UiPropertyAccessor {
    name: "tint",
    getter: |w| UiPropertyValue::Color(w.tint),
    setter: |w, v| {
        if let UiPropertyValue::Color(c) = v {
            w.tint = *c;
        }
    },
}];

impl UiWidget for MockAnimBadge {
    fn static_type_name() -> &'static str {
        "MockAnimBadge"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, _ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Image)
    }

    fn apply_style(&mut self, _resolved: &UiResolvedWidgetStyle) {}

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        BADGE_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, BADGE_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            BADGE_PROPS,
            BADGE_ACCESSORS,
            name,
            value,
        )
    }
}

#[test]
fn test_aeuianim_entity_guid_target_survives_hierarchy_reparent_and_fires_events() {
    let badge_guid = EntityGuid(777);
    let mut clip = UiAnimClipAsset::new("badge_pop", 1.0);
    clip.tracks.push(UiAnimTrack {
        target_guid: badge_guid,
        property: UiAnimPropertyTarget::RenderTranslation,
        keyframes: vec![
            UiKeyframe {
                time_sec: 0.0,
                value: UiAnimValue::Vec2([0.0, 0.0]),
                easing: UiEasing::Linear,
            },
            UiKeyframe {
                time_sec: 1.0,
                value: UiAnimValue::Vec2([100.0, -40.0]),
                easing: UiEasing::Linear,
            },
        ],
    });
    clip.tracks.push(UiAnimTrack {
        target_guid: badge_guid,
        property: UiAnimPropertyTarget::WidgetProperty {
            widget_type: "MockAnimBadge".to_string(),
            property_name: "tint".to_string(),
        },
        keyframes: vec![
            UiKeyframe {
                time_sec: 0.0,
                value: UiAnimValue::Color([1.0, 0.0, 0.0, 1.0]),
                easing: UiEasing::CubicBezier {
                    x1: 0.25,
                    y1: 0.1,
                    x2: 0.25,
                    y2: 1.0,
                },
            },
            UiKeyframe {
                time_sec: 1.0,
                value: UiAnimValue::Color([0.0, 1.0, 0.0, 1.0]),
                easing: UiEasing::Linear,
            },
        ],
    });
    clip.events.push(UiAnimEventMarker {
        time_sec: 0.4,
        event_name: "mid_whoosh".to_string(),
        payload: "loud".to_string(),
    });
    clip.events.push(UiAnimEventMarker {
        time_sec: 1.0,
        event_name: "clip_done".to_string(),
        payload: String::new(),
    });

    let json = clip.to_pretty_json().expect("valid .aeuianim JSON");
    let decoded = UiAnimClipAsset::from_json_str(&json).expect("roundtrip .aeuianim");
    assert_eq!(clip, decoded);

    let mut registry = UiWidgetRegistry::new();
    registry.register::<MockAnimBadge>(1);

    let mut world = World::new();
    let parent_a = world.spawn((EntityGuid(1),));
    let parent_b = world.spawn((EntityGuid(2),));
    let badge = world.spawn((
        Parent(parent_a),
        badge_guid,
        UiRenderTransform::default(),
        MockAnimBadge::default(),
        UiDirtyFlags::clean(),
    ));

    let mut dirty = UiDirtyTracker::new();
    let mut player = UiAnimPlayer::new(decoded);

    // Step 0.5s: hits "mid_whoosh" and reaches x = 50.0.
    let rep1 = player.step(0.5, false, &mut world, &registry, Some(&mut dirty));
    assert!(!rep1.finished);
    assert_eq!(rep1.fired_events.len(), 1);
    assert_eq!(rep1.fired_events[0].event_name, "mid_whoosh");
    assert!(
        dirty
            .record_for(badge)
            .is_some_and(|r| r.reasons.contains(&DirtyReason::RenderTransformChanged))
    );
    world
        .inspect::<UiRenderTransform, _>(badge, |rt| {
            assert!((rt.translation[0] - 50.0).abs() < 1e-4);
        })
        .unwrap();

    // Reparent target node cleanly from `parent_a` to `parent_b` mid-animation!
    world
        .mutate::<Parent, _>(badge, |p| *p = Parent(parent_b))
        .unwrap();

    // Continue stepping 0.5s -> EntityGuid(777) target never breaks and finishes cleanly at [100, -40]!
    let rep2 = player.step(0.5, false, &mut world, &registry, Some(&mut dirty));
    assert!(rep2.finished);
    assert_eq!(rep2.fired_events.len(), 1);
    assert_eq!(rep2.fired_events[0].event_name, "clip_done");
    world
        .inspect::<UiRenderTransform, _>(badge, |rt| {
            assert_eq!(rt.translation, [100.0, -40.0]);
        })
        .unwrap();
    assert_eq!(
        registry
            .get_prop(&world, badge, "MockAnimBadge", "tint")
            .unwrap(),
        UiPropertyValue::Color([0.0, 1.0, 0.0, 1.0])
    );
}

#[test]
fn test_reduce_motion_snaps_springs_state_machine_timeline_morph_stagger_and_glyph_fx() {
    // 1. UiSpring & UiSpring2D snap instantaneously on tiny dt when reduce_motion = true.
    let mut spring = UiSpring::new(0.0, UiSpringConfig::bouncy());
    spring.set_target(120.0);
    assert!(spring.step(0.001, true));
    assert_eq!(spring.value, 120.0);
    assert_eq!(spring.velocity, 0.0);
    assert!(spring.is_settled());

    let mut spring2 = UiSpring2D::new([0.0, 0.0], UiSpringConfig::snappy());
    spring2.set_target([40.0, -20.0]);
    spring2.step(0.0, true);
    assert_eq!(spring2.value(), [40.0, -20.0]);

    // 2. UiTween & UiStateMachine snap cleanly when reduce_motion = true.
    let mut tween = UiTween::settled(0.0);
    tween.retarget(10.0, 0.5, UiEasing::CubicOut, false);
    tween.step(0.01, true);
    assert_eq!(tween.current, 10.0);
    assert!(!tween.active);

    let mut sm = UiStateMachine::new(UiStateSnapshot::default());
    sm.define_state(
        UiVisualState::Hover,
        UiStateSnapshot {
            scale: [1.2, 1.2],
            alpha: 0.9,
            ..UiStateSnapshot::default()
        },
    );
    sm.transition_to(UiVisualState::Hover, true);
    assert_eq!(sm.current_snapshot().scale, [1.2, 1.2]);
    assert_eq!(sm.current_snapshot().alpha, 0.9);

    // 3. Stagger & Shared-Element Morph snap when reduce_motion = true.
    let stagger = UiStaggerConfig::default();
    assert_eq!(stagger.item_progress(5, 0.0, true), 1.0);

    let mut morph = UiSharedElementMorph::new(
        UiRect::new(0.0, 0.0, 100.0, 50.0),
        UiRect::new(300.0, 200.0, 500.0, 320.0),
        0.3,
        UiEasing::CubicInOut,
    );
    assert_eq!(
        morph.step_rect(0.01, true),
        UiRect::new(300.0, 200.0, 500.0, 320.0)
    );

    // 4. UiAnimPlayer snaps immediately to clip end under reduce_motion = true.
    let mut clip = UiAnimClipAsset::new("snap_clip", 2.0);
    clip.tracks.push(UiAnimTrack {
        target_guid: EntityGuid(50),
        property: UiAnimPropertyTarget::RenderRotationDeg,
        keyframes: vec![
            UiKeyframe {
                time_sec: 0.0,
                value: UiAnimValue::Float(0.0),
                easing: UiEasing::Linear,
            },
            UiKeyframe {
                time_sec: 2.0,
                value: UiAnimValue::Float(90.0),
                easing: UiEasing::Linear,
            },
        ],
    });
    let mut world = World::new();
    let ent = world.spawn((EntityGuid(50), UiRenderTransform::default()));
    let registry = UiWidgetRegistry::new();
    let mut player = UiAnimPlayer::new(clip);
    let rep = player.step(0.01, true, &mut world, &registry, None);
    assert!(rep.finished);
    assert_eq!(
        world
            .inspect::<UiRenderTransform, _>(ent, |rt| rt.rotation_deg)
            .unwrap(),
        90.0
    );

    // 5. UiTextAnimator suppresses Wave/Shake offsets and reveals full text under reduce_motion = true.
    let fx = UiTextAnimator::with_effects(vec![
        UiPerGlyphEffectKind::Typewriter { chars_per_sec: 5.0 },
        UiPerGlyphEffectKind::Wave {
            amplitude_px: 8.0,
            frequency_hz: 2.0,
            phase_per_glyph: 0.4,
        },
        UiPerGlyphEffectKind::Shake {
            intensity_px: 4.0,
            speed_hz: 30.0,
            seed: 42,
        },
    ]);
    let mut samples: Vec<UiPerGlyphSample> = Vec::new();
    fx.evaluate(0.3, 10, false, &mut samples);
    assert!(!samples[9].visible);
    assert!(samples[0].offset[0].abs() > 0.0 || samples[0].offset[1].abs() > 0.0);

    fx.evaluate(0.3, 10, true, &mut samples);
    assert_eq!(samples.len(), 10);
    assert!(samples.iter().all(|s| s.visible && s.offset == [0.0, 0.0]));
}

#[test]
fn test_interruptible_state_machine_and_negative_validation_guards() {
    let mut sm = UiStateMachine::new(UiStateSnapshot::default());
    sm.define_state(
        UiVisualState::Hover,
        UiStateSnapshot {
            translation: [0.0, -10.0],
            ..UiStateSnapshot::default()
        },
    );
    sm.define_state(
        UiVisualState::Pressed,
        UiStateSnapshot {
            translation: [0.0, 4.0],
            ..UiStateSnapshot::default()
        },
    );
    sm.add_transition(UiStateTransitionSpec {
        from: None,
        to: UiVisualState::Hover,
        duration_sec: 0.2,
        easing: UiEasing::Linear,
    });
    sm.add_transition(UiStateTransitionSpec {
        from: None,
        to: UiVisualState::Pressed,
        duration_sec: 0.2,
        easing: UiEasing::Linear,
    });

    // Advance Hover transition halfway -> y reaches -5.0.
    assert!(sm.transition_to(UiVisualState::Hover, false));
    let mid = sm.step(0.1, false);
    assert!((mid.translation[1] - (-5.0)).abs() < 1e-4);

    // Interrupt mid-flight into Pressed -> must start from y = -5.0 without teleporting back to 0.0!
    assert!(sm.transition_to(UiVisualState::Pressed, false));
    let start_pressed = sm.current_snapshot();
    assert!((start_pressed.translation[1] - (-5.0)).abs() < 1e-4);
    let end_pressed = sm.step(0.2, false);
    assert!((end_pressed.translation[1] - 4.0).abs() < 1e-4);

    // Negative / malformed checks:
    assert_eq!(eval_easing(UiEasing::CubicOut, f32::NAN), 0.0);
    let mut spring = UiSpring::new(f32::NAN, UiSpringConfig::default());
    assert!(!spring.step(f32::NAN, false));
    assert!(spring.value.is_finite());

    let mut bad_clip = UiAnimClipAsset::new("bad", -1.0);
    bad_clip.duration_sec = -5.0;
    assert_eq!(
        bad_clip.validate_and_sort(),
        Err(UiAnimError::InvalidDuration)
    );

    bad_clip.duration_sec = 1.0;
    bad_clip.header = UiAssetHeader::new(UiAssetKind::Style);
    assert!(matches!(
        bad_clip.validate_and_sort(),
        Err(UiAnimError::InvalidHeader(
            UiAssetHeaderError::KindMismatch { .. }
        ))
    ));

    bad_clip.header = UiAssetHeader::new(UiAssetKind::Animation);
    bad_clip.tracks.push(UiAnimTrack {
        target_guid: EntityGuid(1),
        property: UiAnimPropertyTarget::ElementAlpha,
        keyframes: vec![UiKeyframe {
            time_sec: 0.0,
            value: UiAnimValue::Float(f32::NAN),
            easing: UiEasing::Linear,
        }],
    });
    assert!(matches!(
        bad_clip.validate_and_sort(),
        Err(UiAnimError::NonFiniteKeyframe { .. })
    ));

    let mut empty_samples = Vec::new();
    UiTextAnimator::new().evaluate(1.0, 0, false, &mut empty_samples);
    assert!(empty_samples.is_empty());
}
