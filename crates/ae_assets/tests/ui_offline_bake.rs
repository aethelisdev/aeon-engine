// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Verification tests for static UI atlas shelf packing, Unicode font subset extraction,
//! and offline 1-bit CPU alpha hit-mask encoding in `ae_assets`.

use ae_assets::{
    UiAtlasInput, UiAtlasManifest, bake_alpha_hit_mask_bytes, collect_font_subset_from_locales,
    collect_font_subset_from_texts, pack_static_ui_atlas,
};
use ae_ui_core::alpha_mask::CpuAlphaHitMask;
use ae_ui_reactive::localization::UiLocaleAsset;

fn solid_sprite(id: &str, w: u32, h: u32, color: [u8; 4]) -> UiAtlasInput {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        rgba.extend_from_slice(&color);
    }
    UiAtlasInput {
        id: id.to_string(),
        width: w,
        height: h,
        rgba,
    }
}

#[test]
fn static_ui_atlas_packs_deterministically_with_exact_pixels_and_uv_manifest() {
    let a = solid_sprite("icon.play", 6, 8, [255, 0, 0, 255]);
    let b = solid_sprite("icon.pause", 4, 4, [0, 255, 0, 255]);

    let packed_1 = pack_static_ui_atlas(&[a.clone(), b.clone()], 64, 1).expect("pack atlas 1");
    let packed_2 = pack_static_ui_atlas(&[b, a], 64, 1).expect("pack atlas 2");
    assert_eq!(packed_1.manifest, packed_2.manifest);
    assert_eq!(packed_1.rgba, packed_2.rgba);
    assert!(packed_1.manifest.width.is_power_of_two());
    assert_eq!(packed_1.manifest.width, packed_1.manifest.height);

    let play = packed_1.manifest.find_region("icon.play").expect("play");
    let stride = (packed_1.manifest.width as usize) * 4;
    let px_offset = (play.y as usize) * stride + (play.x as usize) * 4;
    assert_eq!(&packed_1.rgba[px_offset..px_offset + 4], &[255, 0, 0, 255]);
    assert!(play.uv_min[0] > 0.0 && play.uv_max[0] <= 1.0);
    assert!(play.uv_min[1] > 0.0 && play.uv_max[1] <= 1.0);

    let json = packed_1.manifest.to_pretty_json().expect("serialize");
    let parsed = UiAtlasManifest::from_json_str(&json).expect("deserialize");
    assert_eq!(parsed, packed_1.manifest);
}

#[test]
fn static_ui_atlas_rejects_empty_duplicate_mismatch_and_overflow() {
    assert!(pack_static_ui_atlas(&[], 64, 1).is_err());
    assert!(pack_static_ui_atlas(&[solid_sprite("a", 2, 2, [0; 4])], 0, 0).is_err());
    assert!(pack_static_ui_atlas(&[solid_sprite("", 2, 2, [0; 4])], 16, 0).is_err());

    let dup = solid_sprite("dup", 2, 2, [0; 4]);
    assert!(pack_static_ui_atlas(&[dup.clone(), dup], 16, 0).is_err());

    let bad_len = UiAtlasInput {
        id: "bad".to_string(),
        width: 2,
        height: 2,
        rgba: vec![0; 4],
    };
    assert!(pack_static_ui_atlas(&[bad_len], 16, 0).is_err());

    let huge = solid_sprite("huge", 9, 9, [255; 4]);
    assert!(pack_static_ui_atlas(&[huge], 8, 0).is_err());
}

#[test]
fn font_subset_collects_sorted_unicode_ranges_from_locales_and_texts() {
    let mut tr = UiLocaleAsset::new("tr-TR");
    tr.insert("ok", "Çalıştır\n");
    let mut jp = UiLocaleAsset::new("ja-JP");
    jp.insert("hi", "漢字");

    let spec = collect_font_subset_from_locales(&[&tr, &jp], false);
    assert!(!spec.codepoints.contains(&('\n' as u32)));
    assert!(spec.codepoints.contains(&('Ç' as u32)));
    assert!(!spec.codepoints.contains(&('ğ' as u32)));
    assert!(spec.codepoints.contains(&('漢' as u32)));
    assert!(spec.glyph_count() > 0);

    let ranges = collect_font_subset_from_texts(["ABC", "E"], false).encode_unicode_ranges();
    assert_eq!(ranges, "U+0041-0043,U+0045");
    assert_eq!(
        collect_font_subset_from_texts(["\n\t"], false).encode_unicode_ranges(),
        ""
    );
    let with_ascii = collect_font_subset_from_texts(["İ"], true);
    assert!(
        with_ascii
            .encode_unicode_ranges()
            .starts_with("U+0020-007E,")
    );
}

#[test]
fn offline_hit_mask_bake_matches_cpu_decoder_and_rejects_invalid_buffers() {
    let rgba = [
        0, 0, 0, 0, // (0,0) transparent
        255, 0, 0, 255, // (1,0) opaque
        0, 255, 0, 255, // (0,1) opaque
        0, 0, 255, 0, // (1,1) transparent
    ];
    let bytes = bake_alpha_hit_mask_bytes(2, 2, &rgba, 0.5).expect("bake hitmask");
    let mask = CpuAlphaHitMask::decode_binary(&bytes).expect("decode hitmask");
    assert!(!mask.sample_uv(0.25, 0.25));
    assert!(mask.sample_uv(0.75, 0.25));
    assert!(mask.sample_uv(0.25, 0.75));
    assert!(!mask.sample_uv(0.75, 0.75));

    assert!(bake_alpha_hit_mask_bytes(0, 2, &rgba, 0.5).is_err());
    assert!(bake_alpha_hit_mask_bytes(2, 2, &rgba[..4], 0.5).is_err());
    assert!(bake_alpha_hit_mask_bytes(2, 2, &rgba, f32::NAN).is_err());
}
