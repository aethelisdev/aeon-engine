// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure-Rust PE32+ (`.exe` x86_64) post-build resource injector embedding `RT_ICON`
//! (`32x32` 32bpp DIB + `256x256` PNG), `RT_GROUP_ICON`, and `RT_VERSION` (`VS_VERSIONINFO`)
//! without external tools (`rcedit`/`windres`) or recompiling `ae_runtime`.

use crate::error::{ExportError, ExportResult};
use crate::targets::icon::{encode_rgba_png, resize_icon_square};
use std::path::Path;

const PE_DOS_SIGNATURE: u16 = 0x5A4D;
const PE_NT_SIGNATURE: u32 = 0x0000_4550;
const PE32_PLUS_MAGIC: u16 = 0x020B;
const IMAGE_SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
const IMAGE_SCN_MEM_READ: u32 = 0x4000_0000;
const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;
const LANG_EN_US: u32 = 0x0409;
const SECTION_HEADER_SIZE: usize = 40;
const RESOURCE_DATA_DIR_INDEX: usize = 2;

/// Metadata embedded into a Windows PE32+ executable's `RT_VERSION` and `RT_GROUP_ICON` resources.
#[derive(Debug, Clone)]
pub struct PeVersionMetadata<'a> {
    /// Human-readable product/application title.
    pub product_name: &'a str,
    /// Company/publisher string.
    pub company_name: &'a str,
    /// Dotted version string (e.g. `"1.2.3"`).
    pub version_name: &'a str,
    /// Monotonic build/revision number used as the 4th version component.
    pub build_number: u16,
    /// Original executable filename (e.g. `"ae_runtime.exe"`).
    pub original_filename: &'a str,
}

/// Parses `version_name` (`major.minor.patch`) into `[major, minor, patch, build_number]`.
#[must_use]
pub fn parse_pe_version_quad(version_name: &str, build_number: u16) -> [u16; 4] {
    let mut parts = version_name
        .split('.')
        .map(|p| p.trim().parse::<u16>().unwrap_or(0));
    let major = parts.next().unwrap_or(1);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    [major, minor, patch, build_number]
}

/// Encodes a square RGBA image into a 32-bit bottom-up Windows BMP DIB icon payload (with AND mask).
#[must_use]
pub fn encode_icon_dib_32bpp(img: &image::RgbaImage) -> Vec<u8> {
    let w = img.width();
    let h = img.height();
    let and_row_bytes = w.div_ceil(32) as usize * 4;
    let xor_size = (w as usize) * (h as usize) * 4;
    let and_size = and_row_bytes * (h as usize);
    let mut out = Vec::with_capacity(40 + xor_size + and_size);

    // BITMAPINFOHEADER (40 bytes); biHeight is doubled for XOR + AND masks in ICO/RT_ICON.
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&((h * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((xor_size + and_size) as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up BGRA pixels.
    for y in (0..h).rev() {
        for x in 0..w {
            let p = img.get_pixel(x, y).0;
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    // Zeroed 1-bit AND mask (alpha channel carries full transparency for 32bpp icons).
    out.resize(out.len() + and_size, 0);
    out
}

/// Builds a `GRPICONDIR` payload pointing to `RT_ICON` IDs `1` (`32x32` DIB) and `2` (`256x256` PNG).
#[must_use]
fn build_group_icon_dir(dib_len: u32, png_len: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + 2 * 14);
    out.extend_from_slice(&0u16.to_le_bytes()); // idReserved
    out.extend_from_slice(&1u16.to_le_bytes()); // idType = ICO
    out.extend_from_slice(&2u16.to_le_bytes()); // idCount = 2

    // Entry 1: 32x32 32bpp DIB -> RT_ICON id 1
    out.extend_from_slice(&[32, 32, 0, 0]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&dib_len.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());

    // Entry 2: 256x256 (0 encodes 256) PNG -> RT_ICON id 2
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&png_len.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out
}

/// Encodes a complete spec-compliant `VS_VERSIONINFO` resource blob in UTF-16LE.
#[must_use]
pub fn build_vs_version_info(meta: &PeVersionMetadata<'_>) -> Vec<u8> {
    let [v0, v1, v2, v3] = parse_pe_version_quad(meta.version_name, meta.build_number);
    let file_ver_ms = (u32::from(v0) << 16) | u32::from(v1);
    let file_ver_ls = (u32::from(v2) << 16) | u32::from(v3);
    let ver_str = format!("{v0}.{v1}.{v2}.{v3}");
    let company = if meta.company_name.trim().is_empty() {
        "Aeon Engine"
    } else {
        meta.company_name.trim()
    };
    let product = if meta.product_name.trim().is_empty() {
        "Aeon Game"
    } else {
        meta.product_name.trim()
    };

    let mut string_table_children = Vec::new();
    for (k, v) in [
        ("CompanyName", company),
        ("FileDescription", product),
        ("FileVersion", ver_str.as_str()),
        ("InternalName", meta.original_filename),
        ("OriginalFilename", meta.original_filename),
        ("ProductName", product),
        ("ProductVersion", ver_str.as_str()),
    ] {
        pad_align_4(&mut string_table_children);
        string_table_children.extend_from_slice(&build_version_string_entry(k, v));
    }

    let string_table = build_version_node("040904B0", &[], 1, &string_table_children);
    let string_file_info = build_version_node("StringFileInfo", &[], 1, &string_table);

    let translation_val: [u8; 4] = [0x09, 0x04, 0xB0, 0x04];
    let var_node = build_version_node("Translation", &translation_val, 0, &[]);
    let var_file_info = build_version_node("VarFileInfo", &[], 1, &var_node);

    let mut fixed = Vec::with_capacity(52);
    fixed.extend_from_slice(&0xFEEF_04BDu32.to_le_bytes()); // dwSignature
    fixed.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // dwStrucVersion
    fixed.extend_from_slice(&file_ver_ms.to_le_bytes());
    fixed.extend_from_slice(&file_ver_ls.to_le_bytes());
    fixed.extend_from_slice(&file_ver_ms.to_le_bytes());
    fixed.extend_from_slice(&file_ver_ls.to_le_bytes());
    fixed.extend_from_slice(&0x3Fu32.to_le_bytes()); // dwFileFlagsMask
    fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileFlags
    fixed.extend_from_slice(&0x0004_0004u32.to_le_bytes()); // VOS_NT_WINDOWS32
    fixed.extend_from_slice(&1u32.to_le_bytes()); // VFT_APP
    fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileSubtype
    fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateMS
    fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateLS

    let mut children = Vec::new();
    children.extend_from_slice(&string_file_info);
    pad_align_4(&mut children);
    children.extend_from_slice(&var_file_info);

    build_version_node("VS_VERSION_INFO", &fixed, 0, &children)
}

fn pad_align_4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn push_utf16_z(buf: &mut Vec<u8>, s: &str) {
    for unit in s.encode_utf16() {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf.extend_from_slice(&0u16.to_le_bytes());
}

fn build_version_string_entry(key: &str, value: &str) -> Vec<u8> {
    let mut val_bytes = Vec::new();
    push_utf16_z(&mut val_bytes, value);
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // wLength placeholder
    let w_value_len = (val_bytes.len() / 2) as u16;
    out.extend_from_slice(&w_value_len.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // wType = text
    push_utf16_z(&mut out, key);
    pad_align_4(&mut out);
    out.extend_from_slice(&val_bytes);
    let total_len = out.len() as u16;
    out[0..2].copy_from_slice(&total_len.to_le_bytes());
    out
}

fn build_version_node(key: &str, value: &[u8], w_type: u16, children: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // wLength placeholder
    out.extend_from_slice(&(value.len() as u16).to_le_bytes());
    out.extend_from_slice(&w_type.to_le_bytes());
    push_utf16_z(&mut out, key);
    if !value.is_empty() {
        pad_align_4(&mut out);
        out.extend_from_slice(value);
    }
    if !children.is_empty() {
        pad_align_4(&mut out);
        out.extend_from_slice(children);
    }
    let total_len = out.len() as u16;
    out[0..2].copy_from_slice(&total_len.to_le_bytes());
    out
}

struct ResourceLeaf {
    type_id: u32,
    name_id: u32,
    lang_id: u32,
    data: Vec<u8>,
}

/// Builds a sorted 3-level PE `.rsrc` section payload anchored at `section_rva`.
fn build_rsrc_section(section_rva: u32, leaves: &[ResourceLeaf]) -> Vec<u8> {
    // Group leaves by sorted type_id -> Vec<&ResourceLeaf>
    let mut types: std::collections::BTreeMap<
        u32,
        std::collections::BTreeMap<u32, Vec<&ResourceLeaf>>,
    > = std::collections::BTreeMap::new();
    for leaf in leaves {
        types
            .entry(leaf.type_id)
            .or_default()
            .entry(leaf.name_id)
            .or_default()
            .push(leaf);
    }

    let root_dir_size = 16 + types.len() * 8;
    let type_dirs_size: usize = types.values().map(|names| 16 + names.len() * 8).sum();
    let lang_dirs_size: usize = types
        .values()
        .flat_map(|names| names.values())
        .map(|langs| 16 + langs.len() * 8)
        .sum();
    let data_entries_offset = root_dir_size + type_dirs_size + lang_dirs_size;
    let data_entries_size = leaves.len() * 16;
    let mut payload_cursor = align_up(data_entries_offset + data_entries_size, 8);

    let mut out = vec![0u8; payload_cursor];
    // Root directory header
    write_dir_header(&mut out, 0, types.len() as u16);

    let mut type_dir_cursor = root_dir_size;
    let mut lang_dir_cursor = root_dir_size + type_dirs_size;
    let mut data_entry_cursor = data_entries_offset;

    for (type_idx, (&type_id, names)) in types.iter().enumerate() {
        let root_entry_off = 16 + type_idx * 8;
        write_dir_entry(
            &mut out,
            root_entry_off,
            type_id,
            0x8000_0000 | (type_dir_cursor as u32),
        );
        write_dir_header(&mut out, type_dir_cursor, names.len() as u16);

        for (name_idx, (&name_id, langs)) in names.iter().enumerate() {
            let name_entry_off = type_dir_cursor + 16 + name_idx * 8;
            write_dir_entry(
                &mut out,
                name_entry_off,
                name_id,
                0x8000_0000 | (lang_dir_cursor as u32),
            );
            write_dir_header(&mut out, lang_dir_cursor, langs.len() as u16);

            for (lang_idx, leaf) in langs.iter().enumerate() {
                let lang_entry_off = lang_dir_cursor + 16 + lang_idx * 8;
                write_dir_entry(
                    &mut out,
                    lang_entry_off,
                    leaf.lang_id,
                    data_entry_cursor as u32,
                );

                let data_rva = section_rva.saturating_add(payload_cursor as u32);
                let data_len = leaf.data.len() as u32;
                out[data_entry_cursor..data_entry_cursor + 4]
                    .copy_from_slice(&data_rva.to_le_bytes());
                out[data_entry_cursor + 4..data_entry_cursor + 8]
                    .copy_from_slice(&data_len.to_le_bytes());
                data_entry_cursor += 16;

                out.extend_from_slice(&leaf.data);
                let padded = align_up(out.len(), 8);
                out.resize(padded, 0);
                payload_cursor = out.len();
            }
            lang_dir_cursor += 16 + langs.len() * 8;
        }
        type_dir_cursor += 16 + names.len() * 8;
    }

    out
}

fn write_dir_header(buf: &mut [u8], offset: usize, id_entries: u16) {
    buf[offset + 14..offset + 16].copy_from_slice(&id_entries.to_le_bytes());
}

fn write_dir_entry(buf: &mut [u8], offset: usize, id: u32, data_or_subdir: u32) {
    buf[offset..offset + 4].copy_from_slice(&id.to_le_bytes());
    buf[offset + 4..offset + 8].copy_from_slice(&data_or_subdir.to_le_bytes());
}

const fn align_up(value: usize, alignment: usize) -> usize {
    if alignment == 0 {
        return value;
    }
    value.div_ceil(alignment) * alignment
}

fn read_u16_le(bytes: &[u8], off: usize) -> ExportResult<u16> {
    let slice = bytes.get(off..off + 2).ok_or_else(|| {
        ExportError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "Truncated PE header (u16)",
        ))
    })?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> ExportResult<u32> {
    let slice = bytes.get(off..off + 4).ok_or_else(|| {
        ExportError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "Truncated PE header (u32)",
        ))
    })?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn io_invalid(msg: impl Into<String>) -> ExportError {
    ExportError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        msg.into(),
    ))
}

/// Injects `RT_ICON`, `RT_GROUP_ICON`, and `RT_VERSION` into a PE32+ executable buffer and
/// returns the updated binary bytes.
pub fn patch_pe32_plus_resources(
    mut pe: Vec<u8>,
    icon: &image::RgbaImage,
    meta: &PeVersionMetadata<'_>,
) -> ExportResult<Vec<u8>> {
    if read_u16_le(&pe, 0)? != PE_DOS_SIGNATURE {
        return Err(io_invalid(
            "Not a valid Windows PE binary (missing MZ signature)",
        ));
    }
    let e_lfanew = read_u32_le(&pe, 0x3C)? as usize;
    if read_u32_le(&pe, e_lfanew)? != PE_NT_SIGNATURE {
        return Err(io_invalid(
            "Not a valid Windows PE binary (missing PE signature)",
        ));
    }

    let coff_off = e_lfanew + 4;
    let num_sections = read_u16_le(&pe, coff_off + 2)? as usize;
    let opt_size = read_u16_le(&pe, coff_off + 16)? as usize;
    let opt_off = coff_off + 20;
    if read_u16_le(&pe, opt_off)? != PE32_PLUS_MAGIC {
        return Err(io_invalid(
            "Only 64-bit PE32+ executables are supported for resource embedding",
        ));
    }
    let section_align = read_u32_le(&pe, opt_off + 32)? as usize;
    let file_align = read_u32_le(&pe, opt_off + 36)? as usize;
    let size_of_headers = read_u32_le(&pe, opt_off + 60)? as usize;
    let num_data_dirs = read_u32_le(&pe, opt_off + 108)? as usize;
    if section_align == 0 || file_align == 0 || num_data_dirs <= RESOURCE_DATA_DIR_INDEX {
        return Err(io_invalid(
            "Invalid PE32+ alignment or missing resource data directory",
        ));
    }

    let sect_table_off = opt_off + opt_size;
    let last_sect_off = if num_sections > 0 {
        Some(sect_table_off + (num_sections - 1) * SECTION_HEADER_SIZE)
    } else {
        None
    };

    // Reuse trailing `.rsrc` section if already present; otherwise append a new section header.
    let replace_last =
        last_sect_off.is_some_and(|off| pe.get(off..off + 8) == Some(b".rsrc\0\0\0"));
    let (rsrc_hdr_off, target_rva, raw_offset) = if replace_last && let Some(off) = last_sect_off {
        let rva = read_u32_le(&pe, off + 12)?;
        let ptr_raw = read_u32_le(&pe, off + 20)? as usize;
        pe.truncate(ptr_raw.min(pe.len()));
        (off, rva, ptr_raw)
    } else {
        let hdr_off = sect_table_off
            .checked_add(num_sections * SECTION_HEADER_SIZE)
            .ok_or_else(|| io_invalid("Section header offset overflow"))?;
        if hdr_off + SECTION_HEADER_SIZE > size_of_headers
            || hdr_off + SECTION_HEADER_SIZE > pe.len()
        {
            return Err(io_invalid(
                "PE header table has no spare slot to append a .rsrc section",
            ));
        }
        let mut max_va_end = size_of_headers;
        let mut max_raw_end = size_of_headers;
        for i in 0..num_sections {
            let s_off = sect_table_off + i * SECTION_HEADER_SIZE;
            let vsize = read_u32_le(&pe, s_off + 8)? as usize;
            let vaddr = read_u32_le(&pe, s_off + 12)? as usize;
            let raw_sz = read_u32_le(&pe, s_off + 16)? as usize;
            let raw_ptr = read_u32_le(&pe, s_off + 20)? as usize;
            max_va_end = max_va_end.max(vaddr.saturating_add(vsize));
            max_raw_end = max_raw_end.max(raw_ptr.saturating_add(raw_sz));
        }
        let raw_off = align_up(max_raw_end.max(pe.len()), file_align);
        let rva = align_up(max_va_end, section_align) as u32;
        pe.resize(raw_off, 0);
        (hdr_off, rva, raw_off)
    };

    let icon_32 = resize_icon_square(icon, 32);
    let icon_256 = resize_icon_square(icon, 256);
    let dib_bytes = encode_icon_dib_32bpp(&icon_32);
    let png_bytes = encode_rgba_png(&icon_256)?;
    let group_bytes = build_group_icon_dir(dib_bytes.len() as u32, png_bytes.len() as u32);
    let version_bytes = build_vs_version_info(meta);

    let leaves = vec![
        ResourceLeaf {
            type_id: RT_ICON,
            name_id: 1,
            lang_id: LANG_EN_US,
            data: dib_bytes,
        },
        ResourceLeaf {
            type_id: RT_ICON,
            name_id: 2,
            lang_id: LANG_EN_US,
            data: png_bytes,
        },
        ResourceLeaf {
            type_id: RT_GROUP_ICON,
            name_id: 1,
            lang_id: LANG_EN_US,
            data: group_bytes,
        },
        ResourceLeaf {
            type_id: RT_VERSION,
            name_id: 1,
            lang_id: LANG_EN_US,
            data: version_bytes,
        },
    ];

    let rsrc_payload = build_rsrc_section(target_rva, &leaves);
    let virtual_size = rsrc_payload.len() as u32;
    let raw_size = align_up(rsrc_payload.len(), file_align) as u32;

    if pe.len() < raw_offset {
        pe.resize(raw_offset, 0);
    }
    pe.extend_from_slice(&rsrc_payload);
    pe.resize(raw_offset + raw_size as usize, 0);

    // Populate `.rsrc` section header.
    pe[rsrc_hdr_off..rsrc_hdr_off + SECTION_HEADER_SIZE].fill(0);
    pe[rsrc_hdr_off..rsrc_hdr_off + 8].copy_from_slice(b".rsrc\0\0\0");
    pe[rsrc_hdr_off + 8..rsrc_hdr_off + 12].copy_from_slice(&virtual_size.to_le_bytes());
    pe[rsrc_hdr_off + 12..rsrc_hdr_off + 16].copy_from_slice(&target_rva.to_le_bytes());
    pe[rsrc_hdr_off + 16..rsrc_hdr_off + 20].copy_from_slice(&raw_size.to_le_bytes());
    pe[rsrc_hdr_off + 20..rsrc_hdr_off + 24].copy_from_slice(&(raw_offset as u32).to_le_bytes());
    let chars = IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ;
    pe[rsrc_hdr_off + 36..rsrc_hdr_off + 40].copy_from_slice(&chars.to_le_bytes());

    if !replace_last {
        let new_count = (num_sections + 1) as u16;
        pe[coff_off + 2..coff_off + 4].copy_from_slice(&new_count.to_le_bytes());
    }

    let new_image_size =
        align_up(target_rva as usize + virtual_size as usize, section_align) as u32;
    pe[opt_off + 56..opt_off + 60].copy_from_slice(&new_image_size.to_le_bytes());
    // Clear PE checksum for user-mode executable.
    pe[opt_off + 64..opt_off + 68].copy_from_slice(&0u32.to_le_bytes());

    let res_dir_off = opt_off + 112 + RESOURCE_DATA_DIR_INDEX * 8;
    pe[res_dir_off..res_dir_off + 4].copy_from_slice(&target_rva.to_le_bytes());
    pe[res_dir_off + 4..res_dir_off + 8].copy_from_slice(&virtual_size.to_le_bytes());

    Ok(pe)
}

/// Loads `exe_path`, injects icon and `VS_VERSIONINFO` resources, and writes back atomically.
pub fn embed_pe_icon_and_version(
    exe_path: &Path,
    icon: &image::RgbaImage,
    meta: &PeVersionMetadata<'_>,
) -> ExportResult<()> {
    let raw = std::fs::read(exe_path)?;
    let patched = patch_pe32_plus_resources(raw, icon, meta)?;
    let tmp = exe_path.with_extension("exe.tmp");
    std::fs::write(&tmp, patched)?;
    std::fs::rename(&tmp, exe_path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::targets::icon::generate_fallback_icon;

    fn make_synthetic_pe32_plus() -> Vec<u8> {
        let mut pe = vec![0u8; 0x400];
        pe[0..2].copy_from_slice(&PE_DOS_SIGNATURE.to_le_bytes());
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(&PE_NT_SIGNATURE.to_le_bytes());
        let coff = 0x84;
        pe[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes()); // x86_64
        pe[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        pe[coff + 16..coff + 18].copy_from_slice(&0xF0u16.to_le_bytes()); // opt header size
        let opt = coff + 20;
        pe[opt..opt + 2].copy_from_slice(&PE32_PLUS_MAGIC.to_le_bytes());
        pe[opt + 32..opt + 36].copy_from_slice(&0x1000u32.to_le_bytes()); // SectionAlignment
        pe[opt + 36..opt + 40].copy_from_slice(&0x200u32.to_le_bytes()); // FileAlignment
        pe[opt + 56..opt + 60].copy_from_slice(&0x2000u32.to_le_bytes()); // SizeOfImage
        pe[opt + 60..opt + 64].copy_from_slice(&0x200u32.to_le_bytes()); // SizeOfHeaders
        pe[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes
        let s0 = opt + 0xF0;
        pe[s0..s0 + 8].copy_from_slice(b".text\0\0\0");
        pe[s0 + 8..s0 + 12].copy_from_slice(&0x200u32.to_le_bytes());
        pe[s0 + 12..s0 + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        pe[s0 + 16..s0 + 20].copy_from_slice(&0x200u32.to_le_bytes());
        pe[s0 + 20..s0 + 24].copy_from_slice(&0x200u32.to_le_bytes());
        pe
    }

    #[test]
    fn test_patch_pe32_plus_resources_embeds_icon_and_version_and_is_idempotent() {
        let pe = make_synthetic_pe32_plus();
        let icon = generate_fallback_icon(64);
        let meta = PeVersionMetadata {
            product_name: "Star Demo",
            company_name: "Aeon Studio",
            version_name: "1.4.2",
            build_number: 9,
            original_filename: "ae_runtime.exe",
        };
        let patched = patch_pe32_plus_resources(pe, &icon, &meta).expect("patch");
        let num_sections = read_u16_le(&patched, 0x86).expect("sections");
        assert_eq!(num_sections, 2);

        let opt = 0x84 + 20;
        let res_rva = read_u32_le(&patched, opt + 112 + 16).expect("res rva");
        let res_size = read_u32_le(&patched, opt + 112 + 20).expect("res size");
        assert_eq!(res_rva, 0x2000);
        assert!(res_size > 200);

        // Verify UTF-16LE product string and PNG signature exist inside patched `.rsrc`.
        let product_utf16: Vec<u8> = "Star Demo"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(
            patched
                .windows(product_utf16.len())
                .any(|w| w == product_utf16)
        );
        assert!(patched.windows(8).any(|w| w == b"\x89PNG\r\n\x1a\n"));

        // Re-patching replaces the trailing `.rsrc` section without growing section count.
        let repatched = patch_pe32_plus_resources(patched, &icon, &meta).expect("repatch");
        assert_eq!(read_u16_le(&repatched, 0x86).expect("sections"), 2);

        // Negative cases: empty/non-PE buffers fail cleanly.
        assert!(patch_pe32_plus_resources(Vec::new(), &icon, &meta).is_err());
        assert!(patch_pe32_plus_resources(vec![0u8; 64], &icon, &meta).is_err());
    }

    #[test]
    fn test_parse_pe_version_quad_handles_partial_and_malformed_strings() {
        assert_eq!(parse_pe_version_quad("2.5.1", 7), [2, 5, 1, 7]);
        assert_eq!(parse_pe_version_quad("3.0", 1), [3, 0, 0, 1]);
        assert_eq!(parse_pe_version_quad("bad.text", 4), [0, 0, 0, 4]);
    }
}
