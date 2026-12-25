// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Regression tests covering raw, PackBits RLE, and zlib/ZIP predictor decoding for PSD layers.

use super::parser::{PSD_MAGIC, import_psd_bytes};
use super::pixel_decode::decode_packbits_rle;

fn build_synthetic_psd(
    width: u32,
    height: u32,
    compression: u16,
    pixel_planes: &[(i16, Vec<u8>)],
    clipping: u8,
    blend_mode: &[u8; 4],
    mask_flags: Option<u8>,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(PSD_MAGIC);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&[0u8; 6]);
    out.extend_from_slice(&4u16.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&8u16.to_be_bytes());
    out.extend_from_slice(&3u16.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); // color mode len
    out.extend_from_slice(&0u32.to_be_bytes()); // image resources len

    let mut layer_info = Vec::new();
    layer_info.extend_from_slice(&1i16.to_be_bytes());
    layer_info.extend_from_slice(&0i32.to_be_bytes());
    layer_info.extend_from_slice(&0i32.to_be_bytes());
    layer_info.extend_from_slice(&(height as i32).to_be_bytes());
    layer_info.extend_from_slice(&(width as i32).to_be_bytes());
    layer_info.extend_from_slice(&(pixel_planes.len() as u16).to_be_bytes());

    let mut channel_blobs = Vec::new();
    for (id, payload) in pixel_planes {
        let mut blob = Vec::with_capacity(2 + payload.len());
        blob.extend_from_slice(&compression.to_be_bytes());
        blob.extend_from_slice(payload);
        layer_info.extend_from_slice(&id.to_be_bytes());
        layer_info.extend_from_slice(&(blob.len() as u32).to_be_bytes());
        channel_blobs.extend_from_slice(&blob);
    }

    layer_info.extend_from_slice(b"8BIM");
    layer_info.extend_from_slice(blend_mode);
    layer_info.push(200);
    layer_info.push(clipping);
    layer_info.push(0);
    layer_info.push(0);

    let mut extra = Vec::new();
    if let Some(flags) = mask_flags {
        extra.extend_from_slice(&20u32.to_be_bytes());
        extra.extend_from_slice(&0i32.to_be_bytes());
        extra.extend_from_slice(&0i32.to_be_bytes());
        extra.extend_from_slice(&(height as i32).to_be_bytes());
        extra.extend_from_slice(&(width as i32).to_be_bytes());
        extra.push(0);
        extra.push(flags);
        extra.extend_from_slice(&[0, 0]);
    } else {
        extra.extend_from_slice(&0u32.to_be_bytes());
    }
    // Blending ranges (composite gray src/dst + 1 channel pair).
    extra.extend_from_slice(&16u32.to_be_bytes());
    extra.extend_from_slice(&[0, 0, 255, 255, 10, 20, 240, 250]);
    extra.extend_from_slice(&[0, 0, 255, 255, 0, 0, 255, 255]);
    // Pascal name "Bg" padded to 4 bytes.
    extra.extend_from_slice(&[2, b'B', b'g', 0]);

    layer_info.extend_from_slice(&(extra.len() as u32).to_be_bytes());
    layer_info.extend_from_slice(&extra);
    layer_info.extend_from_slice(&channel_blobs);

    let lm_len = 4 + layer_info.len();
    out.extend_from_slice(&(lm_len as u32).to_be_bytes());
    out.extend_from_slice(&(layer_info.len() as u32).to_be_bytes());
    out.extend_from_slice(&layer_info);
    out
}

#[test]
fn test_psd_decodes_raw_rgba_mask_clipping_blend_mode_and_ranges() {
    let planes = vec![
        (0i16, vec![255, 0, 128, 64]),
        (1i16, vec![10, 20, 30, 40]),
        (2i16, vec![5, 15, 25, 35]),
        (-1i16, vec![255, 200, 150, 100]),
        (-2i16, vec![0, 128, 255, 64]),
    ];
    let bytes = build_synthetic_psd(2, 2, 0, &planes, 1, b"mul ", Some(0x04));
    let imported = import_psd_bytes("Card", &bytes).expect("parse psd");

    assert_eq!(imported.layer_count, 1);
    assert_eq!(imported.mask_count, 1);
    assert!(imported.warnings.is_empty());

    let (&guid, meta) = imported.layer_meta.iter().next().expect("meta");
    assert_eq!(&meta.blend_mode, b"mul ");
    assert!(meta.clipping);
    let br = meta.blend_ranges.expect("blend ranges");
    assert_eq!(br.composite_src, [0, 0, 255, 255]);
    assert_eq!(br.composite_dst, [10, 20, 240, 250]);
    assert_eq!(br.channel_range_count, 1);
    assert!(meta.mask.expect("mask").inverted());

    let px = imported.layer_pixels.get(&guid).expect("layer pixels");
    assert_eq!(px.width, 2);
    assert_eq!(px.height, 2);
    assert_eq!(&px.rgba[0..4], &[255, 10, 5, 255]);
    assert_eq!(&px.rgba[12..16], &[64, 40, 35, 100]);

    let mb = imported.mask_bitmaps.get(&guid).expect("mask bitmap");
    assert_eq!(mb.alpha, vec![0, 128, 255, 64]);
    assert!(mb.inverted);
    assert!(!mb.disabled);
}

#[test]
fn test_psd_decodes_packbits_rle_and_warns_on_truncated_plane() {
    // 2x2 plane encoded via PackBits: row0 = repeat 0xAA x2, row1 = literal [0x11, 0x22].
    let mut rle = Vec::new();
    rle.extend_from_slice(&2u16.to_be_bytes());
    rle.extend_from_slice(&3u16.to_be_bytes());
    rle.extend_from_slice(&[(-1i8) as u8, 0xAA]);
    rle.extend_from_slice(&[1u8, 0x11, 0x22]);

    let planes = vec![(0i16, rle)];
    let bytes = build_synthetic_psd(2, 2, 1, &planes, 0, b"norm", None);
    let imported = import_psd_bytes("Rle", &bytes).expect("parse rle psd");
    assert!(imported.warnings.is_empty());
    let px = imported.layer_pixels.values().next().expect("pixels");
    assert_eq!(&px.rgba[0..4], &[0xAA, 0xAA, 0xAA, 255]);
    assert_eq!(&px.rgba[8..12], &[0x11, 0x11, 0x11, 255]);

    // Negative case: truncated raw channel emits warning without panicking.
    let bad_planes = vec![(0i16, vec![1, 2])];
    let bad_bytes = build_synthetic_psd(2, 2, 0, &bad_planes, 0, b"norm", None);
    let bad_imported = import_psd_bytes("Bad", &bad_bytes).expect("graceful warning");
    assert!(!bad_imported.warnings.is_empty());
    assert!(bad_imported.layer_pixels.is_empty());

    // Negative case: malformed PackBits expansion fails cleanly.
    assert!(decode_packbits_rle(&[5u8, 0x01], 2).is_err());
}

fn zlib_stored_block(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01]; // zlib CMF/FLG (CM=8, valid mod 31 check)
    out.push(0x01); // BFINAL=1, BTYPE=00 stored
    let len = raw.len() as u16;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&(!len).to_le_bytes());
    out.extend_from_slice(raw);
    out.extend_from_slice(&super::zlib::adler32(raw).to_be_bytes());
    out
}

#[test]
fn test_psd_zlib_rejects_corrupt_adler32_and_decodes_dynamic_huffman() {
    // Negative case: tampered non-zero Adler-32 checksum is rejected cleanly.
    let mut corrupt = zlib_stored_block(&[10, 20, 30, 40]);
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0xFF;
    assert!(super::zlib::decode_zlib_stream(&corrupt, 4).is_err());

    // Negative case: zeroed Adler-32 trailer is no longer bypassed.
    let mut zero_adler = zlib_stored_block(&[10, 20, 30, 40]);
    let len = zero_adler.len();
    zero_adler[len - 4..len].copy_from_slice(&0u32.to_be_bytes());
    assert!(super::zlib::decode_zlib_stream(&zero_adler, 4).is_err());

    // BTYPE=2 (dynamic Huffman) decoding 4 literal bytes: [10, 20, 10, 30]
    let mut bits = Vec::<bool>::new();
    let push_lsb = |dst: &mut Vec<bool>, val: u32, count: u8| {
        for i in 0..count {
            dst.push(((val >> i) & 1) != 0);
        }
    };
    let push_msb = |dst: &mut Vec<bool>, val: u32, count: u8| {
        for i in (0..count).rev() {
            dst.push(((val >> i) & 1) != 0);
        }
    };
    // Assign 2-bit code lengths to symbols 10, 20, 30, 256 (all length 2 -> codes 00, 01, 10, 11).
    let mut lit_lens = [0u8; 257];
    lit_lens[10] = 2;
    lit_lens[20] = 2;
    lit_lens[30] = 2;
    lit_lens[256] = 2;
    let hlit = (lit_lens.len() - 257) as u32;
    let hdist = 0u32; // 1 distance code (unused)
    // Code length alphabet uses order [16, 17, 18, 0, 8, ...] where symbol 0 and 2 both have length 1.
    let hclen = 15u32; // 19 entries (hclen + 4)
    push_lsb(&mut bits, 1, 1); // BFINAL = 1
    push_lsb(&mut bits, 2, 2); // BTYPE = 10 (dynamic Huffman)
    push_lsb(&mut bits, hlit, 5);
    push_lsb(&mut bits, hdist, 5);
    push_lsb(&mut bits, hclen, 4);
    // Code-length alphabet order: [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]
    // Give 0 -> len 1 (code 0), 2 -> len 1 (code 1); all others 0.
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    for sym in ORDER {
        let len = if sym == 0 || sym == 2 { 1 } else { 0 };
        push_lsb(&mut bits, len, 3);
    }
    for &l in &lit_lens {
        push_msb(&mut bits, if l == 2 { 1 } else { 0 }, 1);
    }
    // Single distance code length = 0 (encoded as symbol 0 -> bit 0).
    push_msb(&mut bits, 0, 1);
    // Encoded literals in canonical order (10->00, 20->01, 30->10, 256->11).
    for code in [0b00, 0b01, 0b00, 0b10, 0b11] {
        push_msb(&mut bits, code, 2);
    }
    let mut deflate = Vec::new();
    for chunk in bits.chunks(8) {
        let mut b = 0u8;
        for (i, &bit) in chunk.iter().enumerate() {
            if bit {
                b |= 1 << i;
            }
        }
        deflate.push(b);
    }
    let expected = [10u8, 20, 10, 30];
    let mut zlib = vec![0x78u8, 0x9C];
    zlib.extend_from_slice(&deflate);
    zlib.extend_from_slice(&super::zlib::adler32(&expected).to_be_bytes());
    let decoded = super::zlib::decode_zlib_stream(&zlib, 4).expect("decode BTYPE=2 dynamic");
    assert_eq!(decoded, expected);
}

#[test]
fn test_psd_decodes_zip_compression_raw_and_predicted() {
    let plane_zip = zlib_stored_block(&[10, 20, 30, 40]);
    let psd_zip = build_synthetic_psd(2, 2, 2, &[(0i16, plane_zip)], 0, b"norm", None);
    let parsed_zip = import_psd_bytes("ZipRaw", &psd_zip).expect("parse zip psd");
    assert!(parsed_zip.warnings.is_empty());
    let px_zip = parsed_zip.layer_pixels.values().next().expect("zip pixels");
    assert_eq!(&px_zip.rgba[0..4], &[10, 10, 10, 255]);
    assert_eq!(&px_zip.rgba[8..12], &[30, 30, 30, 255]);

    // Compression 3 (ZIP + horizontal delta predictor): row0=[10, +5 -> 15], row1=[30, +10 -> 40]
    let plane_pred = zlib_stored_block(&[10, 5, 30, 10]);
    let psd_pred = build_synthetic_psd(2, 2, 3, &[(0i16, plane_pred)], 0, b"norm", None);
    let parsed_pred = import_psd_bytes("ZipPred", &psd_pred).expect("parse predicted zip psd");
    assert!(parsed_pred.warnings.is_empty());
    let px_pred = parsed_pred
        .layer_pixels
        .values()
        .next()
        .expect("pred pixels");
    assert_eq!(&px_pred.rgba[0..4], &[10, 10, 10, 255]);
    assert_eq!(&px_pred.rgba[4..8], &[15, 15, 15, 255]);
    assert_eq!(&px_pred.rgba[8..12], &[30, 30, 30, 255]);

    // Negative case: unsupported bit depth in PSD header returns Err.
    let mut bad_depth = psd_pred.clone();
    bad_depth[22..24].copy_from_slice(&12u16.to_be_bytes());
    assert!(import_psd_bytes("BadDepth", &bad_depth).is_err());

    // Negative case: compression 3 on a 16-bit PSD records a decode error warning and skips pixels.
    let mut depth_16 = psd_pred;
    depth_16[22..24].copy_from_slice(&16u16.to_be_bytes());
    let parsed_16 = import_psd_bytes("ZipPred16", &depth_16).expect("header parsed");
    assert!(parsed_16.layer_pixels.is_empty());
    assert!(
        parsed_16
            .warnings
            .iter()
            .any(|w| w.contains("requires 8-bit"))
    );
    assert_eq!(&px_pred.rgba[12..16], &[40, 40, 40, 255]);
}

#[test]
fn test_psd_decodes_fixed_huffman_deflate_zip_compression() {
    // Valid fixed-Huffman (BTYPE=01) zlib stream decoding 4 bytes: [10, 5, 30, 10]
    // BFINAL=1, BTYPE=01; fixed literals 10 (00111010), 5 (00110101), 30 (01001110), 10, EOB (0000000)
    // Pre-encoded bit-exact zlib payload for [10, 5, 30, 10] under BTYPE=01:
    let mut bits = Vec::<bool>::new();
    let push_bits_lsb = |dst: &mut Vec<bool>, val: u32, count: u8| {
        for i in 0..count {
            dst.push(((val >> i) & 1) != 0);
        }
    };
    let push_code_msb = |dst: &mut Vec<bool>, val: u32, count: u8| {
        for i in (0..count).rev() {
            dst.push(((val >> i) & 1) != 0);
        }
    };
    push_bits_lsb(&mut bits, 1, 1); // BFINAL = 1
    push_bits_lsb(&mut bits, 1, 2); // BTYPE = 01 (Fixed Huffman)
    for byte in [10u32, 5, 30, 10] {
        // Fixed Huffman symbols 0..=143 map to 8-bit codes 0x30 + byte (00110000..)
        push_code_msb(&mut bits, 0x30 + byte, 8);
    }
    push_code_msb(&mut bits, 0, 7); // End-of-block symbol 256 (0000000)

    let mut deflate = Vec::new();
    for chunk in bits.chunks(8) {
        let mut b = 0u8;
        for (i, &bit) in chunk.iter().enumerate() {
            if bit {
                b |= 1 << i;
            }
        }
        deflate.push(b);
    }
    let mut zlib_stream = vec![0x78u8, 0x9C];
    zlib_stream.extend_from_slice(&deflate);
    zlib_stream.extend_from_slice(
        &crate::ui_assets::psd_import::zlib::adler32(&[10, 5, 30, 10]).to_be_bytes(),
    );

    let psd = build_synthetic_psd(2, 2, 3, &[(0i16, zlib_stream)], 0, b"norm", None);
    let parsed = import_psd_bytes("ZipFixedHuffman", &psd).expect("parse fixed huffman psd");
    let px = parsed.layer_pixels.values().next().expect("pixels");
    assert_eq!(&px.rgba[0..4], &[10, 10, 10, 255]);
    assert_eq!(&px.rgba[4..8], &[15, 15, 15, 255]);
    assert_eq!(&px.rgba[8..12], &[30, 30, 30, 255]);
    assert_eq!(&px.rgba[12..16], &[40, 40, 40, 255]);
}
