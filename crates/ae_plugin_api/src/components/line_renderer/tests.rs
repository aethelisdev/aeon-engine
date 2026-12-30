// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests verifying [`LineRenderer`] invariants, curve/gradient sampling, cache contracts,
//! serialization round-trips, and `ComponentRegistry` integration.

use super::*;
use crate::registry::engine_component_registry;
use ae_ecs::World;

#[test]
fn test_width_curve_linear_hermite_and_negative_inputs() {
    let linear = LineWidthCurve::endpoints(2.0, 6.0);
    assert!((linear.sample(0.0) - 2.0).abs() < 1e-6);
    assert!((linear.sample(0.25) - 3.0).abs() < 1e-6);
    assert!((linear.sample(1.0) - 6.0).abs() < 1e-6);
    // Out-of-range and non-finite inputs clamp deterministically.
    assert!((linear.sample(-5.0) - 2.0).abs() < 1e-6);
    assert!((linear.sample(9.0) - 6.0).abs() < 1e-6);
    assert!((linear.sample(f32::NAN) - 2.0).abs() < 1e-6);

    // Cubic Hermite golden reference: p0=0, m0=4, p1=1, m1=0 at t=0.5:
    // h00=0.5, h10=0.125, h01=0.5, h11=-0.125 => 0.5*0 + 0.125*4 + 0.5*1 + 0 = 1.0.
    let hermite = LineWidthCurve {
        keys: vec![
            WidthKey {
                t: 0.0,
                value: 0.0,
                in_tangent: 0.0,
                out_tangent: 4.0,
            },
            WidthKey {
                t: 1.0,
                value: 1.0,
                in_tangent: 0.0,
                out_tangent: 0.0,
            },
        ],
    };
    assert!((hermite.sample(0.5) - 1.0).abs() < 1e-5);

    // Unsorted / negative / NaN keys sanitize cleanly.
    let mut dirty = LineWidthCurve {
        keys: vec![
            WidthKey::new(1.5, -3.0),
            WidthKey::new(f32::NAN, f32::INFINITY),
        ],
    };
    dirty.sanitize();
    assert_eq!(dirty.keys[0].t, 0.0);
    assert_eq!(dirty.keys[0].value, 1.0);
    assert_eq!(dirty.keys[1].t, 1.0);
    assert_eq!(dirty.keys[1].value, 0.0);

    // Empty curve falls back to neutral 1.0.
    let empty = LineWidthCurve { keys: Vec::new() };
    assert_eq!(empty.sample(0.5), 1.0);

    // Unsanitized NaN-leading curve must never panic with idx - 1 underflow;
    // NaN key sanitizes to t=0.0 and interpolates smoothly toward t=1.0.
    let nan_leading = LineWidthCurve {
        keys: vec![WidthKey::new(f32::NAN, 3.0), WidthKey::new(1.0, 5.0)],
    };
    assert!((nan_leading.sample(0.5) - 4.0).abs() < 1e-6);

    // Negative Hermite overshoot clamps cleanly to 0.0.
    let neg_hermite = LineWidthCurve {
        keys: vec![
            WidthKey {
                t: 0.0,
                value: 0.0,
                in_tangent: 0.0,
                out_tangent: -10.0,
            },
            WidthKey {
                t: 1.0,
                value: 0.0,
                in_tangent: 10.0,
                out_tangent: 0.0,
            },
        ],
    };
    assert_eq!(neg_hermite.sample(0.5), 0.0);
}

#[test]
fn test_color_gradient_sampling_and_sanitization() {
    let grad = LineColorGradient::endpoints([1.0, 0.0, 0.0, 1.0], [0.0, 2.0, 1.0, 0.0]);
    let mid = grad.sample(0.5);
    assert!((mid[0] - 0.5).abs() < 1e-6);
    assert!((mid[1] - 1.0).abs() < 1e-6); // HDR green preserved (> 1.0).
    assert!((mid[2] - 0.5).abs() < 1e-6);
    assert!((mid[3] - 0.5).abs() < 1e-6);

    let mut dirty = LineColorGradient {
        stops: vec![
            ColorStop::new(0.8, [-1.0, 0.5, f32::NAN, 2.0]),
            ColorStop::new(0.2, [0.2, 0.3, 0.4, -0.5]),
        ],
    };
    dirty.sanitize();
    assert_eq!(dirty.stops[0].t, 0.2);
    assert_eq!(dirty.stops[0].color[3], 0.0);
    assert_eq!(dirty.stops[1].t, 0.8);
    assert_eq!(dirty.stops[1].color, [0.0, 0.5, 1.0, 1.0]);

    let empty = LineColorGradient { stops: Vec::new() };
    assert_eq!(empty.sample(0.3), [1.0, 1.0, 1.0, 1.0]);

    // Unsanitized NaN-leading gradient must never panic with idx - 1 underflow;
    // NaN stop sanitizes to t=0.0 and interpolates smoothly toward t=1.0.
    let nan_leading = LineColorGradient {
        stops: vec![
            ColorStop::new(f32::NAN, [0.2, 0.4, 0.6, 0.8]),
            ColorStop::new(1.0, [1.0, 1.0, 1.0, 1.0]),
        ],
    };
    let nan_mid = nan_leading.sample(0.5);
    assert!((nan_mid[0] - 0.6).abs() < 1e-6);
    assert!((nan_mid[1] - 0.7).abs() < 1e-6);
    assert!((nan_mid[2] - 0.8).abs() < 1e-6);
    assert!((nan_mid[3] - 0.9).abs() < 1e-6);
}

#[test]
fn test_static_cacheable_and_render_shadow_mode_contracts() {
    let mut line = LineRenderer::default();
    // Default alignment is View -> never statically cacheable.
    assert!(!line.is_static_cacheable());

    line.alignment = LineAlignment::TransformZ;
    assert!(line.is_static_cacheable());

    line.alignment = LineAlignment::ParallelTransport {
        initial_normal: [0.0, 1.0, 0.0],
    };
    assert!(line.is_static_cacheable());

    // Screen-space floor or ScreenPixels disables static cache to prevent stale width.
    line.min_screen_width_px = 1.25;
    assert!(!line.is_static_cacheable());
    line.min_screen_width_px = 0.0;
    line.width_mode = LineWidthMode::ScreenPixels;
    assert!(!line.is_static_cacheable());

    // Depth-writing vs transparent classification.
    assert!(LineRenderMode::Opaque.writes_depth());
    assert!(!LineRenderMode::Opaque.is_transparent());
    assert!(LineRenderMode::Cutout { alpha_cutoff: 0.4 }.writes_depth());
    assert_eq!(
        LineRenderMode::Cutout { alpha_cutoff: 2.5 }.cutout_threshold(),
        Some(1.0)
    );
    assert_eq!(
        LineRenderMode::Cutout {
            alpha_cutoff: f32::NAN
        }
        .cutout_threshold(),
        Some(0.5)
    );
    assert!(LineRenderMode::Alpha.is_transparent());
    assert!(LineRenderMode::Premultiplied.is_premultiplied_mode());
    assert!(!LineRenderMode::Additive.is_premultiplied_mode());

    // Shadow modes.
    assert!(!LineShadowMode::Off.casts_shadows());
    assert!(LineShadowMode::TwoSided.is_two_sided_shadow());
    assert!(LineShadowMode::ShadowsOnly.is_shadows_only());
}

#[test]
fn test_revision_bump_structural_hash_and_repeat_sampler_rules() {
    let mut line = LineRenderer::default();
    let h0 = line.structural_geometry_hash();
    let r0 = line.geometry_revision;

    // Shader-only uniforms (including texture_scale) must NOT alter structural_geometry_hash.
    line.uv_scroll = [0.0, 2.0];
    assert!(!line.requires_repeat_u_sampler());
    line.uv_scroll = [1.5, 0.0];
    line.texture_scale = [3.0, 4.0];
    line.emissive_intensity = 4.0;
    line.shadow_bias = 0.01;
    line.sorting_fudge = -2.0;
    assert_eq!(line.structural_geometry_hash(), h0);
    assert!(line.requires_repeat_u_sampler());

    line.uv_scroll = [0.0, 0.0];
    assert!(!line.requires_repeat_u_sampler());
    line.texture_mode = LineTextureMode::Tile {
        units_per_repeat: 2.0,
    };
    assert!(line.requires_repeat_u_sampler());

    // Empty clear_points is a no-op; geometry setters bump revision and hash.
    line.clear_points();
    assert_eq!(line.geometry_revision, r0);
    line.push_point([1.0, 2.0, 3.0]);
    assert_eq!(line.geometry_revision, r0 + 1);
    assert_ne!(line.structural_geometry_hash(), h0);
    assert!(!line.set_point(99, [0.0, 0.0, 0.0]));
    assert!(line.set_point(0, [4.0, 5.0, 6.0]));
    assert_eq!(line.geometry_revision, r0 + 2);
    line.set_width_curve(LineWidthCurve::endpoints(1.0, 0.2));
    line.set_color_gradient(LineColorGradient::solid([1.0, 0.0, 0.0, 1.0]));
    line.set_space(LineSpace::World);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 0.0]));
    assert_eq!(line.alignment, LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    line.set_closed_loop(true);
    line.set_scale_width_with_transform(true);
    line.set_subdivision(LineSubdivision::CatmullRom {
        subdivisions_per_segment: 4,
        alpha: 0.5,
    });
    assert_eq!(line.geometry_revision, r0 + 9);
    line.clear_points();
    assert_eq!(line.geometry_revision, r0 + 10);
}

#[test]
fn test_sanitize_clamps_malformed_parameters() {
    let mut line = LineRenderer {
        width_multiplier: -2.0,
        min_screen_width_px: f32::NEG_INFINITY,
        emissive_intensity: f32::NAN,
        shadow_bias: -1.0,
        depth_fade_distance: -0.5,
        sorting_fudge: f32::INFINITY,
        edge_softness_px: -3.0,
        texture_scale: [f32::NAN, 2.0],
        uv_scroll: [f32::INFINITY, -0.25],
        render_mode: LineRenderMode::Cutout { alpha_cutoff: -0.4 },
        corner_style: LineCornerStyle::Round { segments: 99 },
        cap_style: LineCapStyle::Round { segments: 0 },
        texture_mode: LineTextureMode::Tile {
            units_per_repeat: 0.0,
        },
        subdivision: LineSubdivision::CatmullRom {
            subdivisions_per_segment: 0,
            alpha: 5.0,
        },
        ..LineRenderer::default()
    };
    line.sanitize();
    assert_eq!(line.width_multiplier, 0.0);
    assert_eq!(line.min_screen_width_px, 0.0);
    assert_eq!(line.emissive_intensity, 1.0);
    assert_eq!(line.shadow_bias, 0.0);
    assert_eq!(line.depth_fade_distance, 0.0);
    assert_eq!(line.sorting_fudge, 0.0);
    assert_eq!(line.edge_softness_px, 0.0);
    assert_eq!(line.texture_scale, [1.0, 2.0]);
    assert_eq!(line.uv_scroll, [0.0, -0.25]);
    assert_eq!(
        line.render_mode,
        LineRenderMode::Cutout { alpha_cutoff: 0.0 }
    );
    assert_eq!(line.corner_style, LineCornerStyle::Round { segments: 16 });
    assert_eq!(line.cap_style, LineCapStyle::Round { segments: 1 });
    assert_eq!(
        line.texture_mode,
        LineTextureMode::Tile {
            units_per_repeat: 1.0
        }
    );
    assert_eq!(
        line.subdivision,
        LineSubdivision::CatmullRom {
            subdivisions_per_segment: 1,
            alpha: 1.0
        }
    );
    let rev_after_fix = line.geometry_revision;
    assert_eq!(rev_after_fix, 1);

    // Re-running sanitize on an already clean LineRenderer must NOT bump geometry_revision.
    line.sanitize();
    assert_eq!(line.geometry_revision, rev_after_fix);

    // Zero/NaN alignment normals fall back cleanly.
    line.alignment = LineAlignment::ParallelTransport {
        initial_normal: [f32::NAN, 0.0, 0.0],
    };
    line.sanitize();
    assert_eq!(
        line.alignment,
        LineAlignment::ParallelTransport {
            initial_normal: [0.0, 1.0, 0.0]
        }
    );
    assert_eq!(line.geometry_revision, rev_after_fix + 1);
}

#[test]
fn test_component_registry_roundtrip_and_serialization() {
    let handler = engine_component_registry()
        .get_by_name("LineRenderer")
        .expect("LineRenderer must be registered in engine_component_registry");
    assert_eq!(handler.schema_version(), LINE_RENDERER_SCHEMA_VERSION);

    let mut src_world = World::new();
    let src = src_world.spawn(());
    handler
        .add_default(&mut src_world, src)
        .expect("add_default must succeed");
    let src_guid = crate::EntityGuid::from_raw(0x1234_5678_9ABC_DEF0_u128);
    let mut shader_pool = slotmap::SlotMap::<crate::AssetHandle, ()>::with_key();
    let custom_shader = shader_pool.insert(());
    src_world
        .mutate::<LineRenderer, _>(src, |l| {
            l.set_points(vec![[0.0, 0.0, 0.0], [1.0, 2.0, 0.0]]);
            l.render_mode = LineRenderMode::Cutout { alpha_cutoff: 0.35 };
            l.shadow_mode = LineShadowMode::TwoSided;
            l.alignment = LineAlignment::ParallelTransport {
                initial_normal: [0.0, 1.0, 0.0],
            };
            l.material_source = Some(src_guid);
            l.custom_shader = Some(custom_shader);
            l.mask_interaction = LineMaskInteraction::VisibleInsideMask;
            l.reflection_probe_mode = LineReflectionProbeMode::Single(src_guid);
            l.width_curve = LineWidthCurve::endpoints(0.5, 2.0);
            l.color_gradient =
                LineColorGradient::endpoints([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.0]);
            l.subdivision = LineSubdivision::CatmullRom {
                subdivisions_per_segment: 6,
                alpha: 0.5,
            };
            l.texture_is_premultiplied = true;
            l.texture_scale = [2.0, 0.5];
            l.geometry_revision = 42;
        })
        .expect("mutate LineRenderer");

    let bytes = handler
        .capture(&src_world, src)
        .expect("capture LineRenderer");
    let mut dst_world = World::new();
    let dst = dst_world.spawn(());
    handler
        .apply_versioned(&mut dst_world, dst, LINE_RENDERER_SCHEMA_VERSION, &bytes)
        .expect("apply_versioned LineRenderer");

    let restored = dst_world
        .get_cloned::<LineRenderer>(dst)
        .expect("restored LineRenderer");
    assert_eq!(restored.points, vec![[0.0, 0.0, 0.0], [1.0, 2.0, 0.0]]);
    assert_eq!(
        restored.render_mode,
        LineRenderMode::Cutout { alpha_cutoff: 0.35 }
    );
    assert_eq!(restored.shadow_mode, LineShadowMode::TwoSided);
    assert_eq!(restored.material_source, Some(src_guid));
    assert_eq!(restored.custom_shader, Some(custom_shader));
    assert_eq!(
        restored.mask_interaction,
        LineMaskInteraction::VisibleInsideMask
    );
    assert_eq!(
        restored.reflection_probe_mode,
        LineReflectionProbeMode::Single(src_guid)
    );
    assert_eq!(restored.width_curve, LineWidthCurve::endpoints(0.5, 2.0));
    assert_eq!(
        restored.color_gradient,
        LineColorGradient::endpoints([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.0])
    );
    assert_eq!(
        restored.subdivision,
        LineSubdivision::CatmullRom {
            subdivisions_per_segment: 6,
            alpha: 0.5,
        }
    );
    assert!(restored.texture_is_premultiplied);
    assert_eq!(restored.texture_scale, [2.0, 0.5]);
    // geometry_revision is skipped during serialization.
    assert_eq!(restored.geometry_revision, 0);

    // Re-applying an unchanged payload onto an existing entity must preserve its revision.
    let mut existing = restored;
    existing.geometry_revision = 7;
    let same_world = {
        let mut w = World::new();
        let e = w.spawn((existing.clone(),));
        handler.apply(&mut w, e, &bytes).expect("re-apply same");
        assert_eq!(
            w.get_cloned::<LineRenderer>(e)
                .expect("read same")
                .geometry_revision,
            7,
            "unchanged registry apply must preserve geometry_revision"
        );
        // Changing geometry must increment geometry_revision even though postcard skips it.
        let mut changed = existing;
        changed.width_multiplier = 2.5;
        let changed_bytes = postcard::to_stdvec(&changed).expect("encode changed");
        handler
            .apply(&mut w, e, &changed_bytes)
            .expect("apply changed");
        w.get_cloned::<LineRenderer>(e)
            .expect("read changed")
            .geometry_revision
    };
    assert_eq!(same_world, 8);

    // Negative: malformed bytes safely error without attaching component.
    let bad = dst_world.spawn(());
    assert!(
        handler
            .apply_versioned(&mut dst_world, bad, LINE_RENDERER_SCHEMA_VERSION, &[0xFF])
            .is_err()
    );
    assert!(!dst_world.has::<LineRenderer>(bad));

    // Serde JSON backward-compat defaults from empty object.
    let from_empty: LineRenderer = serde_json::from_str("{}").expect("empty JSON defaults");
    assert!(from_empty.enabled);
    assert_eq!(from_empty.render_mode, LineRenderMode::Alpha);
}

#[test]
fn test_all_geometry_setters_sanitize_inputs_and_skip_noop_set_point() {
    let mut line = LineRenderer::default();
    line.set_points(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    let rev0 = line.geometry_revision;
    assert!(line.set_point(0, [0.0, 0.0, 0.0]));
    assert_eq!(line.geometry_revision, rev0);
    assert!(line.set_point(0, [2.0, 0.0, 0.0]));
    assert_eq!(line.geometry_revision, rev0 + 1);

    line.set_lighting_mode(LineLightingMode::Lit);
    assert_eq!(line.lighting_mode, LineLightingMode::Lit);
    line.set_width_mode(LineWidthMode::ScreenPixels);
    assert_eq!(line.width_mode, LineWidthMode::ScreenPixels);
    line.set_min_screen_width_px(f32::NAN);
    assert_eq!(line.min_screen_width_px, 0.0);
    line.set_corner_style(LineCornerStyle::Miter { limit: f32::NAN });
    assert_eq!(line.corner_style, LineCornerStyle::Miter { limit: 4.0 });
    line.set_corner_style(LineCornerStyle::Round { segments: 99 });
    assert_eq!(line.corner_style, LineCornerStyle::Round { segments: 16 });
    line.set_cap_style(LineCapStyle::Round { segments: 0 });
    assert_eq!(line.cap_style, LineCapStyle::Round { segments: 1 });
    line.set_texture_mode(LineTextureMode::Tile {
        units_per_repeat: -5.0,
    });
    assert_eq!(
        line.texture_mode,
        LineTextureMode::Tile {
            units_per_repeat: 1.0
        }
    );
    line.set_subdivision(LineSubdivision::CatmullRom {
        subdivisions_per_segment: 200,
        alpha: 2.0,
    });
    assert_eq!(
        line.subdivision,
        LineSubdivision::CatmullRom {
            subdivisions_per_segment: 32,
            alpha: 1.0,
        }
    );
    assert!(line.geometry_revision >= rev0 + 8);
}

#[test]
fn test_line_renderer_v1_to_v2_postcard_migration_via_registry() {
    let v1 = LineRendererV1 {
        enabled: true,
        points: vec![[0.0, 1.0, 0.0], [3.0, 2.0, 0.0]],
        space: LineSpace::World,
        scale_width_with_transform: false,
        closed_loop: true,
        alignment: LineAlignment::TransformZ,
        width_mode: LineWidthMode::World,
        width_multiplier: 1.75,
        min_screen_width_px: 1.5,
        width_curve: LineWidthCurve::endpoints(0.5, 1.5),
        color_gradient: LineColorGradient::endpoints([1.0, 0.2, 0.0, 1.0], [0.0, 0.5, 1.0, 0.5]),
        emissive_intensity: 2.0,
        render_mode: LineRenderMode::Cutout { alpha_cutoff: 0.4 },
        lighting_mode: LineLightingMode::Lit,
        shadow_mode: LineShadowMode::TwoSided,
        shadow_bias: 0.02,
        receive_shadows: false,
        material_source: None,
        custom_shader: None,
        corner_style: LineCornerStyle::Bevel,
        cap_style: LineCapStyle::Flat,
        texture: None,
        texture_is_premultiplied: true,
        texture_scale: [2.0, 1.0],
        texture_mode: LineTextureMode::Tile {
            units_per_repeat: 0.5,
        },
        uv_scroll: [0.1, 0.0],
        depth_test: true,
        depth_fade_distance: 0.75,
        sorting_fudge: 0.25,
        subdivision: LineSubdivision::None,
        sorting_layer: 3,
        order_in_layer: -2,
        edge_softness_px: 1.25,
        mask_interaction: LineMaskInteraction::VisibleInsideMask,
        reflection_probe_mode: LineReflectionProbeMode::BlendProbes,
    };

    let v1_bytes = postcard::to_stdvec(&v1).expect("encode v1");
    let registry = engine_component_registry();
    let handler = registry
        .get_by_name("LineRenderer")
        .expect("LineRenderer handler");
    assert_eq!(handler.schema_version(), LINE_RENDERER_SCHEMA_VERSION);
    assert_eq!(LINE_RENDERER_SCHEMA_VERSION, 2);

    let mut world = World::new();
    let entity = world.spawn(());
    handler
        .apply_versioned(&mut world, entity, 1, &v1_bytes)
        .expect("migrate v1 -> v2");

    let upgraded = world
        .get_cloned::<LineRenderer>(entity)
        .expect("upgraded component");
    assert!(upgraded.enabled);
    assert_eq!(upgraded.points, v1.points);
    assert!(upgraded.closed_loop);
    assert_eq!(upgraded.width_multiplier, 1.75);
    assert_eq!(upgraded.emissive_intensity, 2.0);
    assert_eq!(upgraded.render_mode, v1.render_mode);
    assert_eq!(upgraded.lighting_mode, LineLightingMode::Lit);
    assert_eq!(upgraded.shadow_mode, LineShadowMode::TwoSided);
    assert_eq!(upgraded.sorting_layer, 3);
    assert_eq!(upgraded.order_in_layer, -2);
    assert_eq!(upgraded.cross_section, LineCrossSection::Planar);
    assert!(upgraded.point_attributes.is_empty());
    assert_eq!(upgraded.twist_curve, LineTwistCurve::default());
    assert_eq!(upgraded.uv1, LineUvChannel::default());

    // Negative: malformed v1 bytes return Err without inserting component.
    let bad = world.spawn(());
    assert!(
        handler
            .apply_versioned(&mut world, bad, 1, &[0xFF])
            .is_err()
    );
    assert!(!world.has::<LineRenderer>(bad));
}
