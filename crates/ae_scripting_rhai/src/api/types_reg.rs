// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai `CustomType` registrations for `EntityHandle`, `Vec3`, `ColorRgba`, `EntityGuid`,
//! `AssetPath`, `EnumValue`, `BatchTransform`, and `RaycastHit`.

use super::helpers::{dyn_to_f32, dyn_to_vec2, dyn_to_vec3, dyn_to_vec4, runtime_err};
use crate::types::{
    BatchTransform, EntityHandle, RhaiAssetPath, RhaiColorRgba, RhaiEntityGuid, RhaiEnumValue,
    RhaiRaycastHit, RhaiRaycastHit2D, RhaiVec2, RhaiVec3,
};
use rhai::{Array, CustomType, Dynamic, Engine, EvalAltResult, TypeBuilder};

impl CustomType for EntityHandle {
    fn build(mut builder: TypeBuilder<Self>) {
        builder
            .with_name("EntityHandle")
            .on_print(|e| format!("Entity({})", e.bits))
            .with_fn("is_valid", |e: &mut Self| e.is_valid())
            .with_fn("bits", |e: &mut Self| e.bits as i64)
            .with_fn("==", |a: Self, b: Self| a == b)
            .with_fn("!=", |a: Self, b: Self| a != b);
    }
}

impl CustomType for RhaiVec3 {
    fn build(mut builder: TypeBuilder<Self>) {
        builder
            .with_name("Vec3")
            .on_print(|v| format!("Vec3({}, {}, {})", v.x, v.y, v.z))
            .with_get_set(
                "x",
                |v: &mut Self| f64::from(v.x),
                |v: &mut Self, val: f64| {
                    if val.is_finite() {
                        v.x = val as f32;
                    }
                },
            )
            .with_get_set(
                "y",
                |v: &mut Self| f64::from(v.y),
                |v: &mut Self, val: f64| {
                    if val.is_finite() {
                        v.y = val as f32;
                    }
                },
            )
            .with_get_set(
                "z",
                |v: &mut Self| f64::from(v.z),
                |v: &mut Self, val: f64| {
                    if val.is_finite() {
                        v.z = val as f32;
                    }
                },
            )
            .with_fn("length", |v: &mut Self| f64::from(v.length()))
            .with_fn("normalized", |v: &mut Self| v.normalized())
            .with_fn("dot", |a: &mut Self, b: Self| f64::from(a.dot(b)))
            .with_fn("cross", |a: &mut Self, b: Self| a.cross(b))
            .with_fn(
                "lerp",
                |a: &mut Self, b: Self, t: Dynamic| -> Result<Self, Box<EvalAltResult>> {
                    Ok(a.lerp(b, dyn_to_f32(t)?))
                },
            )
            .with_fn("+", |a: Self, b: Self| {
                Self::new(a.x + b.x, a.y + b.y, a.z + b.z)
            })
            .with_fn("-", |a: Self, b: Self| {
                Self::new(a.x - b.x, a.y - b.y, a.z - b.z)
            })
            .with_fn("-", |a: Self| Self::new(-a.x, -a.y, -a.z))
            .with_fn(
                "*",
                |a: Self, s: Dynamic| -> Result<Self, Box<EvalAltResult>> {
                    let k = dyn_to_f32(s)?;
                    Ok(Self::new(a.x * k, a.y * k, a.z * k))
                },
            )
            .with_fn(
                "*",
                |s: Dynamic, a: Self| -> Result<Self, Box<EvalAltResult>> {
                    let k = dyn_to_f32(s)?;
                    Ok(Self::new(a.x * k, a.y * k, a.z * k))
                },
            )
            .with_fn(
                "/",
                |a: Self, s: Dynamic| -> Result<Self, Box<EvalAltResult>> {
                    let k = dyn_to_f32(s)?;
                    if k.abs() <= 1e-12 {
                        return Err(runtime_err("Division by zero in Vec3 scaling"));
                    }
                    Ok(Self::new(a.x / k, a.y / k, a.z / k))
                },
            )
            .with_fn("==", |a: Self, b: Self| a == b)
            .with_fn("!=", |a: Self, b: Self| a != b);
    }
}

impl CustomType for RhaiColorRgba {
    fn build(mut builder: TypeBuilder<Self>) {
        builder
            .with_name("ColorRgba")
            .with_get_set(
                "r",
                |c: &mut Self| f64::from(c.r),
                |c: &mut Self, v: f64| {
                    if v.is_finite() {
                        c.r = v as f32;
                    }
                },
            )
            .with_get_set(
                "g",
                |c: &mut Self| f64::from(c.g),
                |c: &mut Self, v: f64| {
                    if v.is_finite() {
                        c.g = v as f32;
                    }
                },
            )
            .with_get_set(
                "b",
                |c: &mut Self| f64::from(c.b),
                |c: &mut Self, v: f64| {
                    if v.is_finite() {
                        c.b = v as f32;
                    }
                },
            )
            .with_get_set(
                "a",
                |c: &mut Self| f64::from(c.a),
                |c: &mut Self, v: f64| {
                    if v.is_finite() {
                        c.a = v as f32;
                    }
                },
            );
    }
}

impl CustomType for RhaiEntityGuid {
    fn build(mut builder: TypeBuilder<Self>) {
        builder
            .with_name("EntityGuid")
            .on_print(|g| format!("{:032x}", g.raw))
            .with_fn("is_nil", |g: &mut Self| g.raw == 0);
    }
}

impl CustomType for RhaiAssetPath {
    fn build(mut builder: TypeBuilder<Self>) {
        builder.with_name("AssetPath").with_get_set(
            "path",
            |a: &mut Self| a.path.clone(),
            |a: &mut Self, v: String| a.path = v,
        );
    }
}

impl CustomType for RhaiEnumValue {
    fn build(mut builder: TypeBuilder<Self>) {
        builder
            .with_name("EnumValue")
            .with_get_set(
                "selected",
                |e: &mut Self| i64::from(e.selected),
                |e: &mut Self, idx: i64| {
                    e.selected = u32::try_from(idx.max(0)).unwrap_or(0);
                },
            )
            .with_fn("variant_name", |e: &mut Self| {
                e.variants
                    .get(e.selected as usize)
                    .cloned()
                    .unwrap_or_default()
            });
    }
}

impl CustomType for BatchTransform {
    fn build(mut builder: TypeBuilder<Self>) {
        builder
            .with_name("BatchTransform")
            .with_get_set(
                "entity",
                |b: &mut Self| b.entity,
                |b: &mut Self, v: EntityHandle| b.entity = v,
            )
            .with_get_set(
                "position",
                |b: &mut Self| b.position,
                |b: &mut Self, v: RhaiVec3| b.position = v,
            )
            .with_get_set(
                "scale",
                |b: &mut Self| b.scale,
                |b: &mut Self, v: RhaiVec3| b.scale = v,
            )
            .with_get_set(
                "rotation_quat",
                |b: &mut Self| {
                    vec![
                        Dynamic::from(f64::from(b.rotation_quat[0])),
                        Dynamic::from(f64::from(b.rotation_quat[1])),
                        Dynamic::from(f64::from(b.rotation_quat[2])),
                        Dynamic::from(f64::from(b.rotation_quat[3])),
                    ]
                },
                |b: &mut Self, arr: Array| {
                    if arr.len() == 4
                        && let (Ok(x), Ok(y), Ok(z), Ok(w)) = (
                            dyn_to_f32(arr[0].clone()),
                            dyn_to_f32(arr[1].clone()),
                            dyn_to_f32(arr[2].clone()),
                            dyn_to_f32(arr[3].clone()),
                        )
                    {
                        b.rotation_quat = [x, y, z, w];
                    }
                },
            );
    }
}

impl CustomType for RhaiRaycastHit {
    fn build(mut builder: TypeBuilder<Self>) {
        builder
            .with_name("RaycastHit")
            .with_get("hit", |h: &mut Self| h.hit)
            .with_get("entity", |h: &mut Self| h.entity)
            .with_get("point", |h: &mut Self| h.point)
            .with_get("normal", |h: &mut Self| h.normal)
            .with_get("distance", |h: &mut Self| f64::from(h.distance));
    }
}

impl CustomType for RhaiVec2 {
    fn build(mut builder: TypeBuilder<Self>) {
        builder
            .with_name("Vec2")
            .on_print(|v| format!("Vec2({}, {})", v.x, v.y))
            .with_get_set(
                "x",
                |v: &mut Self| f64::from(v.x),
                |v: &mut Self, val: f64| {
                    if val.is_finite() {
                        v.x = val as f32;
                    }
                },
            )
            .with_get_set(
                "y",
                |v: &mut Self| f64::from(v.y),
                |v: &mut Self, val: f64| {
                    if val.is_finite() {
                        v.y = val as f32;
                    }
                },
            )
            .with_fn("length", |v: &mut Self| f64::from(v.length()))
            .with_fn("+", |a: Self, b: Self| Self {
                x: a.x + b.x,
                y: a.y + b.y,
            })
            .with_fn("-", |a: Self, b: Self| Self {
                x: a.x - b.x,
                y: a.y - b.y,
            })
            .with_fn(
                "*",
                |v: Self, s: Dynamic| -> Result<Self, Box<EvalAltResult>> {
                    let k = dyn_to_f32(s)?;
                    Ok(Self {
                        x: v.x * k,
                        y: v.y * k,
                    })
                },
            );
    }
}

impl CustomType for RhaiRaycastHit2D {
    fn build(mut builder: TypeBuilder<Self>) {
        builder
            .with_name("RaycastHit2D")
            .on_print(|h| format!("RaycastHit2D(hit={}, dist={})", h.hit, h.distance))
            .with_get("hit", |h: &mut Self| h.hit)
            .with_get("entity", |h: &mut Self| h.entity)
            .with_get("body", |h: &mut Self| h.body)
            .with_get("point", |h: &mut Self| h.point)
            .with_get("normal", |h: &mut Self| h.normal)
            .with_get("centroid", |h: &mut Self| h.centroid)
            .with_get("distance", |h: &mut Self| f64::from(h.distance))
            .with_get("fraction", |h: &mut Self| f64::from(h.fraction));
    }
}

pub(super) fn register_types(engine: &mut Engine) {
    engine
        .build_type::<EntityHandle>()
        .build_type::<RhaiVec2>()
        .build_type::<RhaiVec3>()
        .build_type::<RhaiColorRgba>()
        .build_type::<RhaiEntityGuid>()
        .build_type::<RhaiAssetPath>()
        .build_type::<RhaiEnumValue>()
        .build_type::<BatchTransform>()
        .build_type::<RhaiRaycastHit>()
        .build_type::<RhaiRaycastHit2D>();

    engine.register_fn("entity_invalid", || EntityHandle::INVALID);
    engine.register_fn(
        "vec2",
        |x: Dynamic, y: Dynamic| -> Result<RhaiVec2, Box<EvalAltResult>> {
            Ok(RhaiVec2::from_array(dyn_to_vec2(x, y)?))
        },
    );
    engine.register_fn("vec2_zero", || RhaiVec2::ZERO);
    engine.register_fn("vec2_one", || RhaiVec2::ONE);
    engine.register_fn(
        "vec3",
        |x: Dynamic, y: Dynamic, z: Dynamic| -> Result<RhaiVec3, Box<EvalAltResult>> {
            Ok(RhaiVec3::from_array(dyn_to_vec3(x, y, z)?))
        },
    );
    engine.register_fn("vec3_zero", || RhaiVec3::ZERO);
    engine.register_fn("vec3_one", || RhaiVec3::ONE);
    engine.register_fn(
        "color_rgba",
        |r: Dynamic,
         g: Dynamic,
         b: Dynamic,
         a: Dynamic|
         -> Result<RhaiColorRgba, Box<EvalAltResult>> {
            let [cr, cg, cb, ca] = dyn_to_vec4(r, g, b, a)?;
            Ok(RhaiColorRgba::new(cr, cg, cb, ca))
        },
    );
    engine.register_fn(
        "entity_guid",
        |hex: &str| -> Result<RhaiEntityGuid, Box<EvalAltResult>> {
            let cleaned = hex.trim().replace('-', "");
            let raw = u128::from_str_radix(&cleaned, 16)
                .map_err(|e| runtime_err(format!("Invalid EntityGuid hex '{hex}': {e}")))?;
            Ok(RhaiEntityGuid { raw })
        },
    );
    engine.register_fn("asset_path", |path: &str| RhaiAssetPath {
        path: path.to_owned(),
    });
    engine.register_fn("enum_value", |selected: i64, variants: Array| {
        let list: Vec<String> = variants
            .into_iter()
            .filter_map(|v| v.into_string().ok())
            .collect();
        RhaiEnumValue {
            selected: u32::try_from(selected.max(0)).unwrap_or(0),
            variants: list,
        }
    });
    engine.register_fn(
        "batch_transform",
        |entity: EntityHandle, position: RhaiVec3, scale: RhaiVec3| BatchTransform {
            entity,
            position,
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale,
        },
    );
}
