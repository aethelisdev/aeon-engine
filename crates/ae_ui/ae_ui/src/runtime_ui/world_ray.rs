// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 3D `WorldSpace` canvas model matrix extraction and inverse-view-projection ray mapping
//! shared by [`crate::runtime_ui::input::RuntimeUiInputState`].

use ae_ecs::{Entity, World};
use ae_plugin_api::{GlobalTransform, Position, Rotation, Scale};
use ae_ui_flow::{WorldSpaceCanvasPlane, WorldSpaceRay, project_world_ray_to_canvas_px};

/// Unprojects a full-screen logical pointer through `view_proj_col_major` onto a 3D `WorldSpace`
/// canvas quad using the exact `local_to_meters` mapping of `UiCanvasProjection::WorldSpace`.
///
/// Returns `None` on non-finite dimensions, singular matrices, or rays missing the canvas bounds.
pub(super) fn project_screen_to_world_canvas_px(
    screen_pos: [f32; 2],
    logical_size: [f32; 2],
    view_proj_col_major: [f32; 16],
    world_model_col_major: [f32; 16],
    canvas_size_px: [f32; 2],
    pixels_per_unit: f32,
) -> Option<[f32; 2]> {
    if !logical_size[0].is_finite()
        || !logical_size[1].is_finite()
        || logical_size[0] <= 1.0
        || logical_size[1] <= 1.0
        || !pixels_per_unit.is_finite()
        || pixels_per_unit <= 0.0
        || !view_proj_col_major.iter().all(|v| v.is_finite())
        || !world_model_col_major.iter().all(|v| v.is_finite())
    {
        return None;
    }
    let vp = glam::Mat4::from_cols_array(&view_proj_col_major);
    if vp.determinant().abs() < 1e-8 {
        return None;
    }
    let inv_vp = vp.inverse();
    let ndc_x = (screen_pos[0] / logical_size[0]) * 2.0 - 1.0;
    let ndc_y = 1.0 - (screen_pos[1] / logical_size[1]) * 2.0;
    let near_w = inv_vp * glam::Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
    let far_w = inv_vp * glam::Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
    if near_w.w.abs() < 1e-6 || far_w.w.abs() < 1e-6 {
        return None;
    }
    let near = near_w.truncate() / near_w.w;
    let far = far_w.truncate() / far_w.w;
    let direction = (far - near).try_normalize()?;
    let model = glam::Mat4::from_cols_array(&world_model_col_major);
    let meter_scale = 1.0 / pixels_per_unit;
    let top_left = model.transform_point3(glam::Vec3::new(
        -0.5 * canvas_size_px[0] * meter_scale,
        0.5 * canvas_size_px[1] * meter_scale,
        0.0,
    ));
    let right_axis = model.transform_vector3(glam::Vec3::X);
    let down_axis = model.transform_vector3(-glam::Vec3::Y);
    let hit = project_world_ray_to_canvas_px(
        &WorldSpaceRay {
            origin: near.to_array(),
            direction: direction.to_array(),
            max_distance: 1000.0,
        },
        &WorldSpaceCanvasPlane {
            top_left_world: top_left.to_array(),
            right_axis: right_axis.to_array(),
            down_axis: down_axis.to_array(),
            pixels_per_unit,
            canvas_size_px,
            double_sided: true,
        },
    )?;
    Some(hit.canvas_px)
}

/// Resolves the column-major world model matrix for a `WorldSpace` canvas entity, preferring
/// [`GlobalTransform`] when present and falling back to local `Position`/`Rotation`/`Scale`.
pub(super) fn canvas_world_model_matrix(world: &World, canvas_entity: Entity) -> [f32; 16] {
    if let Ok(global) = world.get_copied::<GlobalTransform>(canvas_entity) {
        let m = global.0;
        return [
            m.x.x, m.x.y, m.x.z, m.x.w, m.y.x, m.y.y, m.y.z, m.y.w, m.z.x, m.z.y, m.z.z, m.z.w,
            m.w.x, m.w.y, m.w.z, m.w.w,
        ];
    }
    let pos = world
        .get_copied::<Position>(canvas_entity)
        .unwrap_or_default();
    let rot = world
        .get_copied::<Rotation>(canvas_entity)
        .unwrap_or_default();
    let scl = world.get_copied::<Scale>(canvas_entity).unwrap_or_default();
    let quat = glam::Quat::from_xyzw(rot.x, rot.y, rot.z, rot.w);
    let norm_quat = if quat.is_finite() && quat.length_squared() > 1e-6 {
        quat.normalize()
    } else {
        glam::Quat::IDENTITY
    };
    glam::Mat4::from_scale_rotation_translation(
        glam::Vec3::new(scl.x, scl.y, scl.z),
        norm_quat,
        glam::Vec3::new(pos.x, pos.y, pos.z),
    )
    .to_cols_array()
}
