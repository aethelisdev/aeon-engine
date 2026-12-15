// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use crate::SpriteAnimation;

#[test]
fn test_sprite_animation_grid_and_playback() {
    let mut anim = SpriteAnimation::from_grid(4, 2, 8, 10.0);
    assert_eq!(anim.frames.len(), 8);
    assert_eq!(anim.frames[0], [0.0, 0.0, 0.25, 0.5]);
    assert_eq!(anim.current_frame, 0);

    // 10 FPS = 0.1s per frame
    anim.update(0.05);
    assert_eq!(anim.current_frame, 0);

    anim.update(0.06); // total 0.11s -> advances to frame 1
    assert_eq!(anim.current_frame, 1);

    // Advance past all frames
    anim.update(1.0);
    assert_eq!(anim.current_frame, 3); // 1 + 10 = 11 -> 11 % 8 = 3 (looping)

    anim.reset();
    assert_eq!(anim.current_frame, 0);
    assert_eq!(anim.elapsed_time, 0.0);
}

#[test]
fn test_sprite_animation_handles_non_finite_delta_huge_step_and_one_shot_clamp() {
    let mut anim = SpriteAnimation::from_grid(2, 2, 4, f32::NAN);
    assert!((anim.frame_rate - 12.0).abs() < 1e-4);

    // Non-finite or negative dt must not hang or poison state.
    assert!(anim.update(f32::INFINITY).is_some());
    assert!(anim.update(f32::NAN).is_some());
    assert!(anim.update(-1.0).is_some());
    assert_eq!(anim.current_frame, 0);
    assert!(anim.elapsed_time.is_finite());

    // Corrupted runtime frame_rate/elapsed_time are sanitized in update().
    anim.frame_rate = f32::INFINITY;
    anim.elapsed_time = f32::NAN;
    assert!(anim.update(1e6).is_some());
    assert!(anim.current_frame < anim.frames.len());
    assert!(anim.elapsed_time.is_finite());

    // Non-looping animation stops cleanly at the last frame on large dt jumps.
    let mut one_shot =
        SpriteAnimation::new(vec![[0.0; 4], [0.25; 4], [0.5; 4], [0.75; 4]], 10.0, false);
    one_shot.update(5.0);
    assert_eq!(one_shot.current_frame, 3);
    assert!(!one_shot.is_playing);
}
