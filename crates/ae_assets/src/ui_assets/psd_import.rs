// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Binary PSD (version 1, `"8BPS"`) layer, blending, mask, and channel-pixel importer mapping
//! layer hierarchies into versioned `.aeuitree` documents plus optional RGBA and mask bitmaps.

mod parser;
mod pixel_decode;
#[cfg(test)]
mod tests;
mod zlib;

pub use parser::{
    ImportedPsdTree, PsdBlendRanges, PsdLayerMeta, PsdLayerPixels, PsdMaskBitmap, PsdMaskData,
    import_psd_bytes, import_psd_file,
};
pub use pixel_decode::decode_packbits_rle;
