// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data-driven Play-mode camera controller supporting ECS [`CameraRig`] entities
//! (first-person, third-person orbit, 2D/3D planar follow, fixed cameras, and manual override)
//! as well as fallback tracking for scenes without an explicit camera entity.

use ae_camera::{Camera, ProjectionMode};
use ae_plugin_api::{
    CameraFollowMode, CameraProjectionMode, CameraRig, CharacterController, PlayerTag, Position,
    Rotation,
};
use cgmath::{InnerSpace, Point3, Quaternion, Rad, Vector3};

/// Configuration for fallback Play-mode camera tracking when no active [`CameraRig`] exists.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FollowCameraConfig {
    /// Angular look sensitivity applied to incoming pointer deltas (radians per pixel).
    pub mouse_sensitivity: f32,
    /// Third-person spring-arm standoff distance behind the target in Perspective mode.
    pub arm_distance: f32,
    /// Vertical eye-height offset added to the player entity's origin in Perspective mode.
    pub eye_height_offset: f32,
    /// Fixed camera Z coordinate maintained in Orthographic 2D follow mode.
    pub ortho_camera_z: f32,
    /// Maximum vertical look pitch angle in radians (`0.0..FRAC_PI_2`).
    pub max_pitch_rad: f32,
}

impl Default for FollowCameraConfig {
    fn default() -> Self {
        Self {
            mouse_sensitivity: 0.0021,
            arm_distance: 6.0,
            eye_height_offset: 1.5,
            ortho_camera_z: 10.0,
            max_pitch_rad: 75.0_f32.to_radians(),
        }
    }
}

/// Outcome returned by [`update_play_camera`] describing active camera behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraControllerOutcome {
    /// Whether the active camera rig requests Play-mode OS cursor locking.
    pub wants_cursor_lock: bool,
    /// `true` when an active [`CameraRig`] component in the world drove the camera.
    pub controlled_by_rig: bool,
}

/// Updates the active Play-mode viewport camera from an ECS [`CameraRig`] entity when present,
/// falling back to [`update_follow_camera`] when no active rig exists in `world`.
pub fn update_play_camera(
    world: &mut ae_ecs::World,
    camera: &mut Camera,
    mouse_delta: &mut (f32, f32),
    fallback: FollowCameraConfig,
    dt: f32,
) -> CameraControllerOutcome {
    let active_rig = find_active_camera_rig(world);
    let Some((rig_entity, rig, rig_pos, rig_rot)) = active_rig else {
        update_follow_camera(world, camera, mouse_delta, fallback);
        return CameraControllerOutcome {
            wants_cursor_lock: camera.mode != ProjectionMode::Orthographic,
            controlled_by_rig: false,
        };
    };

    apply_rig_projection(camera, &rig);

    if rig.mode == CameraFollowMode::Manual {
        return CameraControllerOutcome {
            wants_cursor_lock: rig.lock_cursor,
            controlled_by_rig: true,
        };
    }

    if rig.mode == CameraFollowMode::Fixed {
        apply_fixed_camera(camera, rig_pos, rig_rot);
        *mouse_delta = (0.0, 0.0);
        return CameraControllerOutcome {
            wants_cursor_lock: rig.lock_cursor,
            controlled_by_rig: true,
        };
    }

    let prefer_controller = rig.mode != CameraFollowMode::PlanarFollow;
    let target_pos = if rig.follow_player {
        find_play_target_pos_excluding(world, prefer_controller, Some(rig_entity))
            .or_else(|| rig_pos.map(|p| Point3::new(p.x, p.y, p.z)))
    } else {
        rig_pos.map(|p| Point3::new(p.x, p.y, p.z))
    };

    match rig.mode {
        CameraFollowMode::FirstPerson => {
            let max_pitch = rig.max_pitch_deg.clamp(1.0, 89.5).to_radians();
            let sensitivity = fallback.mouse_sensitivity * rig.sensitivity_scale.max(0.0);
            apply_look_deltas(camera, mouse_delta, sensitivity, max_pitch);
            if let Some(base) = target_pos {
                let eye = Point3::new(
                    base.x + rig.target_offset[0],
                    base.y + rig.target_offset[1],
                    base.z + rig.target_offset[2],
                );
                camera.position = eye;
                camera.target = eye + camera.get_forward();
            } else {
                camera.target = camera.position + camera.get_forward();
            }
        }
        CameraFollowMode::ThirdPersonOrbit => {
            let max_pitch = rig.max_pitch_deg.clamp(1.0, 89.5).to_radians();
            let sensitivity = fallback.mouse_sensitivity * rig.sensitivity_scale.max(0.0);
            apply_look_deltas(camera, mouse_delta, sensitivity, max_pitch);
            if let Some(base) = target_pos {
                let pivot = Point3::new(
                    base.x + rig.target_offset[0],
                    base.y + rig.target_offset[1],
                    base.z + rig.target_offset[2],
                );
                let forward = camera.get_forward();
                camera.position = pivot - forward * rig.arm_distance.max(0.1);
                camera.target = pivot;
            } else {
                camera.target = camera.position + camera.get_forward();
            }
        }
        CameraFollowMode::PlanarFollow => {
            *mouse_delta = (0.0, 0.0);
            apply_planar_follow(camera, &rig, target_pos, dt);
        }
        CameraFollowMode::Fixed | CameraFollowMode::Manual => {}
    }

    CameraControllerOutcome {
        wants_cursor_lock: rig.lock_cursor,
        controlled_by_rig: true,
    }
}

/// Updates fallback Play-mode camera tracking (orthographic 2D follow or 3D orbit rig).
///
/// Consumes `mouse_delta` and resets it to `(0.0, 0.0)` after applying orientation.
pub fn update_follow_camera(
    world: &mut ae_ecs::World,
    camera: &mut Camera,
    mouse_delta: &mut (f32, f32),
    config: FollowCameraConfig,
) {
    if camera.mode == ProjectionMode::Orthographic {
        camera.yaw = Rad(-std::f32::consts::FRAC_PI_2);
        camera.pitch = Rad(0.0);
        *mouse_delta = (0.0, 0.0);

        if let Some(target_pos) = find_play_target_pos(world, false) {
            camera.position.x = target_pos.x;
            camera.position.y = target_pos.y;
            camera.position.z = config.ortho_camera_z;
            camera.target.x = target_pos.x;
            camera.target.y = target_pos.y;
            camera.target.z = 0.0;
        } else {
            camera.target = camera.position + camera.get_forward();
        }
        return;
    }

    let max_pitch = config
        .max_pitch_rad
        .clamp(0.01, std::f32::consts::FRAC_PI_2 - 0.01);
    apply_look_deltas(camera, mouse_delta, config.mouse_sensitivity, max_pitch);

    if let Some(mut target_pos) = find_play_target_pos(world, true) {
        target_pos.y += config.eye_height_offset;
        let forward = camera.get_forward();
        camera.position = target_pos - forward * config.arm_distance.max(0.1);
        camera.target = target_pos;
    } else {
        camera.target = camera.position + camera.get_forward();
    }
}

fn apply_rig_projection(camera: &mut Camera, rig: &CameraRig) {
    match rig.projection {
        CameraProjectionMode::Auto => {}
        CameraProjectionMode::Perspective => camera.mode = ProjectionMode::Perspective,
        CameraProjectionMode::Orthographic => camera.mode = ProjectionMode::Orthographic,
    }
    if rig.fov_y.is_finite() && rig.fov_y > 1.0 && rig.fov_y < 179.0 {
        camera.fovy = rig.fov_y;
    }
    if rig.ortho_scale.is_finite() && rig.ortho_scale > 0.01 {
        camera.ortho_scale = rig.ortho_scale;
    }
    if rig.z_near.is_finite() && rig.z_near > 0.0001 {
        camera.znear = rig.z_near;
    }
    if rig.z_far.is_finite() && rig.z_far > camera.znear + 0.01 {
        camera.zfar = rig.z_far;
    }
}

fn apply_fixed_camera(camera: &mut Camera, pos: Option<Position>, rot: Option<Rotation>) {
    if let Some(p) = pos {
        camera.position = Point3::new(p.x, p.y, p.z);
    }
    if let Some(r) = rot {
        let q = Quaternion::new(r.w, r.x, r.y, r.z);
        let fwd = q * Vector3::new(0.0, 0.0, -1.0);
        let len_sq = fwd.magnitude2();
        if len_sq > 1e-6 && len_sq.is_finite() {
            let dir = fwd / len_sq.sqrt();
            camera.pitch = Rad(dir.y.clamp(-0.999, 0.999).asin());
            camera.yaw = Rad(dir.z.atan2(dir.x));
        }
    }
    camera.target = camera.position + camera.get_forward();
}

fn apply_planar_follow(
    camera: &mut Camera,
    rig: &CameraRig,
    target_pos: Option<Point3<f32>>,
    dt: f32,
) {
    let Some(base) = target_pos else {
        camera.target = camera.position + camera.get_forward();
        return;
    };

    let raw_target = [base.x + rig.follow_offset[0], base.y + rig.follow_offset[1]];
    let target_xy = apply_planar_deadzone(
        [camera.position.x, camera.position.y],
        raw_target,
        rig.deadzone_half_extents,
    );
    let desired_z = base.z + rig.follow_offset[2];
    let alpha = if rig.smooth_speed > 0.0 && dt > 0.0 && dt.is_finite() {
        (1.0 - (-rig.smooth_speed * dt).exp()).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let next_xy = [
        camera.position.x + (target_xy[0] - camera.position.x) * alpha,
        camera.position.y + (target_xy[1] - camera.position.y) * alpha,
    ];
    let clamped_xy = clamp_planar_bounds(next_xy, rig, camera);
    camera.position = Point3::new(
        clamped_xy[0],
        clamped_xy[1],
        camera.position.z + (desired_z - camera.position.z) * alpha,
    );

    if camera.mode == ProjectionMode::Orthographic {
        camera.yaw = Rad(-std::f32::consts::FRAC_PI_2);
        camera.pitch = Rad(0.0);
        camera.target = Point3::new(camera.position.x, camera.position.y, 0.0);
    } else {
        let look_at = Point3::new(
            base.x + rig.target_offset[0],
            base.y + rig.target_offset[1],
            base.z + rig.target_offset[2],
        );
        let to_target = look_at - camera.position;
        let len = to_target.magnitude();
        if len > 1e-5 && len.is_finite() {
            let dir = to_target / len;
            camera.pitch = Rad(dir.y.clamp(-0.999, 0.999).asin());
            camera.yaw = Rad(dir.z.atan2(dir.x));
        }
        camera.target = look_at;
    }
}

fn resolve_deadzone_axis(cam: f32, target: f32, half_dz: f32) -> f32 {
    if !cam.is_finite() || !target.is_finite() || !half_dz.is_finite() || half_dz <= 0.0 {
        return target;
    }
    let delta = target - cam;
    if delta > half_dz {
        target - half_dz
    } else if delta < -half_dz {
        target + half_dz
    } else {
        cam
    }
}

fn apply_planar_deadzone(cam_xy: [f32; 2], target_xy: [f32; 2], half_dz: [f32; 2]) -> [f32; 2] {
    [
        resolve_deadzone_axis(cam_xy[0], target_xy[0], half_dz[0]),
        resolve_deadzone_axis(cam_xy[1], target_xy[1], half_dz[1]),
    ]
}

fn clamp_bounds_axis(val: f32, raw_min: f32, raw_max: f32, half_view: f32) -> f32 {
    if !val.is_finite() || !raw_min.is_finite() || !raw_max.is_finite() {
        return val;
    }
    let lo = raw_min.min(raw_max);
    let hi = raw_min.max(raw_max);
    let margin = if half_view.is_finite() && half_view > 0.0 {
        half_view
    } else {
        0.0
    };
    let eff_lo = lo + margin;
    let eff_hi = hi - margin;
    if eff_lo >= eff_hi {
        (lo + hi) * 0.5
    } else {
        val.clamp(eff_lo, eff_hi)
    }
}

fn clamp_planar_bounds(pos_xy: [f32; 2], rig: &CameraRig, camera: &Camera) -> [f32; 2] {
    if !rig.bounds_enabled {
        return pos_xy;
    }
    let (half_w, half_h) =
        if camera.mode == ProjectionMode::Orthographic && rig.bounds_clamp_viewport {
            let hh = camera.ortho_scale.max(0.0001) * 0.5;
            let hw = hh * camera.aspect.max(0.0001);
            (hw, hh)
        } else {
            (0.0, 0.0)
        };
    [
        clamp_bounds_axis(pos_xy[0], rig.bounds_min[0], rig.bounds_max[0], half_w),
        clamp_bounds_axis(pos_xy[1], rig.bounds_min[1], rig.bounds_max[1], half_h),
    ]
}

fn apply_look_deltas(
    camera: &mut Camera,
    mouse_delta: &mut (f32, f32),
    sensitivity: f32,
    max_pitch_rad: f32,
) {
    let (dx, dy) = *mouse_delta;
    if dx.is_finite()
        && dy.is_finite()
        && sensitivity.is_finite()
        && (dx.abs() > 0.001 || dy.abs() > 0.001)
    {
        camera.yaw += Rad(dx * sensitivity);
        camera.pitch -= Rad(dy * sensitivity);

        let max_pitch = Rad(max_pitch_rad);
        if camera.pitch > max_pitch {
            camera.pitch = max_pitch;
        } else if camera.pitch < -max_pitch {
            camera.pitch = -max_pitch;
        }
    }
    *mouse_delta = (0.0, 0.0);
}

fn find_active_camera_rig(
    world: &mut ae_ecs::World,
) -> Option<(
    ae_ecs::Entity,
    CameraRig,
    Option<Position>,
    Option<Rotation>,
)> {
    world
        .query_mut::<(
            ae_ecs::Entity,
            &CameraRig,
            Option<&Position>,
            Option<&Rotation>,
        )>()
        .into_iter()
        .find(|(_, rig, _, _)| rig.is_active)
        .map(|(e, rig, pos, rot)| (e, *rig, pos.copied(), rot.copied()))
}

fn find_play_target_pos(world: &mut ae_ecs::World, prefer_controller: bool) -> Option<Point3<f32>> {
    find_play_target_pos_excluding(world, prefer_controller, None)
}

fn find_play_target_pos_excluding(
    world: &mut ae_ecs::World,
    prefer_controller: bool,
    exclude: Option<ae_ecs::Entity>,
) -> Option<Point3<f32>> {
    if prefer_controller {
        if let Some(pos) = query_controller_pos(world, exclude) {
            return Some(pos);
        }
        return query_player_tag_pos(world, exclude);
    }
    if let Some(pos) = query_player_tag_pos(world, exclude) {
        return Some(pos);
    }
    query_controller_pos(world, exclude)
}

fn query_player_tag_pos(
    world: &mut ae_ecs::World,
    exclude: Option<ae_ecs::Entity>,
) -> Option<Point3<f32>> {
    world
        .query_mut::<(ae_ecs::Entity, &PlayerTag, &Position)>()
        .into_iter()
        .find(|(e, _, _)| Some(*e) != exclude)
        .map(|(_, _, pos)| Point3::new(pos.x, pos.y, pos.z))
}

fn query_controller_pos(
    world: &mut ae_ecs::World,
    exclude: Option<ae_ecs::Entity>,
) -> Option<Point3<f32>> {
    world
        .query_mut::<(ae_ecs::Entity, &CharacterController, &Position)>()
        .into_iter()
        .find(|(e, _, _)| Some(*e) != exclude)
        .map(|(_, _, pos)| Point3::new(pos.x, pos.y, pos.z))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_camera(mode: ProjectionMode) -> Camera {
        Camera {
            position: Point3::new(0.0, 0.0, 0.0),
            yaw: Rad(1.23),
            pitch: Rad(-0.25),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 100.0,
            mode,
            ortho_scale: 10.0,
            target: Point3::new(0.0, 0.0, 0.0),
        }
    }

    #[test]
    fn test_follow_camera_zero_delta_and_nan_delta_preserves_orientation() {
        let mut world = ae_ecs::World::new();
        let _player = world.spawn((PlayerTag, Position::new(10.0, 0.0, 5.0)));

        let mut camera = make_test_camera(ProjectionMode::Perspective);
        let mut delta = (0.0, 0.0);
        let cfg = FollowCameraConfig::default();

        update_follow_camera(&mut world, &mut camera, &mut delta, cfg);
        let init_pos = camera.position;
        let init_target = camera.target;
        let init_yaw = camera.yaw;
        let init_pitch = camera.pitch;

        // NaN deltas must safely zero out without corrupting yaw/pitch
        delta = (f32::NAN, f32::INFINITY);
        update_follow_camera(&mut world, &mut camera, &mut delta, cfg);

        assert_eq!(camera.yaw, init_yaw);
        assert_eq!(camera.pitch, init_pitch);
        assert_eq!(camera.position, init_pos);
        assert_eq!(camera.target, init_target);
        assert_eq!(delta, (0.0, 0.0));
    }

    #[test]
    fn test_follow_camera_orthographic_locks_planar() {
        let mut world = ae_ecs::World::new();
        let _player = world.spawn((PlayerTag, Position::new(5.0, 3.0, 0.0)));

        let mut camera = make_test_camera(ProjectionMode::Orthographic);
        camera.yaw = Rad(0.0);
        camera.pitch = Rad(0.5);
        let mut delta = (25.0, -15.0);

        update_follow_camera(
            &mut world,
            &mut camera,
            &mut delta,
            FollowCameraConfig::default(),
        );

        assert_eq!(camera.yaw, Rad(-std::f32::consts::FRAC_PI_2));
        assert_eq!(camera.pitch, Rad(0.0));
        assert_eq!(camera.position.x, 5.0);
        assert_eq!(camera.position.y, 3.0);
        assert_eq!(camera.position.z, 10.0);
        assert_eq!(delta, (0.0, 0.0));
    }

    #[test]
    fn test_play_camera_first_person_fixed_and_manual_rigs() {
        let mut world = ae_ecs::World::new();
        let player = world.spawn((
            PlayerTag,
            Position::new(2.0, 1.0, 4.0),
            CameraRig {
                mode: CameraFollowMode::FirstPerson,
                target_offset: [0.0, 1.7, 0.0],
                fov_y: 90.0,
                lock_cursor: true,
                ..Default::default()
            },
        ));

        let mut camera = make_test_camera(ProjectionMode::Perspective);
        let mut delta = (10.0, 0.0);
        let out = update_play_camera(
            &mut world,
            &mut camera,
            &mut delta,
            FollowCameraConfig::default(),
            0.016,
        );
        assert!(out.controlled_by_rig);
        assert!(out.wants_cursor_lock);
        assert_eq!(camera.fovy, 90.0);
        assert_eq!(camera.position, Point3::new(2.0, 2.7, 4.0));
        assert_eq!(delta, (0.0, 0.0));

        // Switch to Fixed rig on a stationary camera entity
        world.despawn(player).expect("despawn player");
        let _fixed_cam = world.spawn((
            Position::new(12.0, 8.0, 12.0),
            Rotation::identity(),
            CameraRig {
                mode: CameraFollowMode::Fixed,
                lock_cursor: false,
                ..Default::default()
            },
        ));
        let out_fixed = update_play_camera(
            &mut world,
            &mut camera,
            &mut delta,
            FollowCameraConfig::default(),
            0.016,
        );
        assert!(out_fixed.controlled_by_rig);
        assert!(!out_fixed.wants_cursor_lock);
        assert_eq!(camera.position, Point3::new(12.0, 8.0, 12.0));

        // Manual rig preserves mouse_delta and leaves camera position untouched
        let _ = world.spawn((CameraRig {
            mode: CameraFollowMode::Manual,
            lock_cursor: false,
            ..Default::default()
        },));
        // Deactivate fixed cam by despawning it so Manual rig is active
        let fixed_entities: Vec<_> = world
            .query::<(ae_ecs::Entity, &CameraRig)>()
            .iter()
            .filter(|(_, r)| r.mode == CameraFollowMode::Fixed)
            .map(|(e, _)| e)
            .collect();
        for e in fixed_entities {
            let _ = world.despawn(e);
        }
        let prev_pos = camera.position;
        delta = (5.0, -3.0);
        let out_manual = update_play_camera(
            &mut world,
            &mut camera,
            &mut delta,
            FollowCameraConfig::default(),
            0.016,
        );
        assert!(out_manual.controlled_by_rig);
        assert!(!out_manual.wants_cursor_lock);
        assert_eq!(camera.position, prev_pos);
        assert_eq!(delta, (5.0, -3.0));
    }

    #[test]
    fn test_planar_follow_deadzone_and_viewport_clamped_bounds() {
        let mut world = ae_ecs::World::new();
        let player = world.spawn((
            PlayerTag,
            Position::new(1.0, 0.5, 0.0),
            CameraRig {
                mode: CameraFollowMode::PlanarFollow,
                projection: CameraProjectionMode::Orthographic,
                ortho_scale: 10.0, // half_h = 5.0, half_w = 5.0 * (16/9) = 8.888...
                deadzone_half_extents: [2.0, 1.5],
                bounds_enabled: true,
                bounds_min: [-20.0, -10.0],
                bounds_max: [20.0, 10.0],
                bounds_clamp_viewport: true,
                smooth_speed: 0.0,
                ..Default::default()
            },
        ));

        let mut camera = make_test_camera(ProjectionMode::Orthographic);
        camera.aspect = 1.6; // half_w = 5.0 * 1.6 = 8.0, eff_x in [-12, 12], eff_y in [-5, 5]
        camera.position = Point3::new(0.0, 0.0, 10.0);
        let mut delta = (0.0, 0.0);

        // Inside deadzone ([1.0, 0.5] within +-2.0, +-1.5): camera holds steady at (0, 0).
        let _ = update_play_camera(
            &mut world,
            &mut camera,
            &mut delta,
            FollowCameraConfig::default(),
            0.016,
        );
        assert!((camera.position.x - 0.0).abs() < 1e-5);
        assert!((camera.position.y - 0.0).abs() < 1e-5);

        // Outside deadzone (+X = 5.0 -> pulls camera to 5.0 - 2.0 = 3.0).
        world
            .mutate::<Position, _>(player, |p| p.x = 5.0)
            .expect("mutate pos");
        let _ = update_play_camera(
            &mut world,
            &mut camera,
            &mut delta,
            FollowCameraConfig::default(),
            0.016,
        );
        assert!((camera.position.x - 3.0).abs() < 1e-5);

        // Beyond world bounds (+X = 30.0 -> clamped to 20.0 - 8.0 = 12.0; -Y = -20.0 -> -5.0).
        world
            .mutate::<Position, _>(player, |p| {
                p.x = 30.0;
                p.y = -20.0;
            })
            .expect("mutate pos");
        let _ = update_play_camera(
            &mut world,
            &mut camera,
            &mut delta,
            FollowCameraConfig::default(),
            0.016,
        );
        assert!((camera.position.x - 12.0).abs() < 1e-5);
        assert!((camera.position.y + 5.0).abs() < 1e-5);
    }

    #[test]
    fn test_planar_follow_narrow_inverted_and_non_finite_bounds_remain_safe() {
        let mut world = ae_ecs::World::new();
        let player = world.spawn((
            PlayerTag,
            Position::new(100.0, 4.0, 0.0),
            CameraRig {
                mode: CameraFollowMode::PlanarFollow,
                projection: CameraProjectionMode::Orthographic,
                ortho_scale: 12.0, // half_h = 6.0 -> taller than bounds span [-4, 4]
                bounds_enabled: true,
                bounds_min: [15.0, 4.0], // intentionally inverted min/max
                bounds_max: [5.0, -4.0], // width = 10.0 < 2*half_w -> centers at 10.0; y centers at 0.0
                bounds_clamp_viewport: true,
                ..Default::default()
            },
        ));
        let mut camera = make_test_camera(ProjectionMode::Orthographic);
        camera.aspect = 1.5;
        let mut delta = (0.0, 0.0);

        let _ = update_play_camera(
            &mut world,
            &mut camera,
            &mut delta,
            FollowCameraConfig::default(),
            0.016,
        );
        assert!((camera.position.x - 10.0).abs() < 1e-5);
        assert!((camera.position.y - 0.0).abs() < 1e-5);

        // Negative: NaN bounds & negative deadzone do not produce NaN camera positions.
        world
            .mutate::<CameraRig, _>(player, |r| {
                r.deadzone_half_extents = [-3.0, f32::NAN];
                r.bounds_min = [f32::NAN, f32::NEG_INFINITY];
            })
            .expect("mutate rig");
        let _ = update_play_camera(
            &mut world,
            &mut camera,
            &mut delta,
            FollowCameraConfig::default(),
            0.016,
        );
        assert!(camera.position.x.is_finite() && camera.position.y.is_finite());
        assert!((camera.position.x - 100.0).abs() < 1e-4);
        assert!((camera.position.y - 4.0).abs() < 1e-4);
    }
}
