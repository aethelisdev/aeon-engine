// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure safe Rust zlib (RFC 1950) + DEFLATE (RFC 1951) decompressor supporting stored (`BTYPE=0`),
//! static Huffman (`BTYPE=1`), and dynamic Huffman (`BTYPE=2`) streams for PSD ZIP layers.

const FIXED_LIT_LENS: [u8; 288] = build_fixed_lit_lens();
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

const fn build_fixed_lit_lens() -> [u8; 288] {
    let mut lens = [0u8; 288];
    let mut i = 0;
    while i < 288 {
        lens[i] = if i <= 143 {
            8
        } else if i <= 255 {
            9
        } else if i <= 279 {
            7
        } else {
            8
        };
        i += 1;
    }
    lens
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u32,
    bit_cnt: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    fn ensure(&mut self, bits: u8) -> Result<(), String> {
        while self.bit_cnt < bits {
            let b = *self
                .data
                .get(self.byte_pos)
                .ok_or_else(|| "Unexpected end of DEFLATE bitstream".to_owned())?;
            self.byte_pos += 1;
            self.bit_buf |= u32::from(b) << self.bit_cnt;
            self.bit_cnt += 8;
        }
        Ok(())
    }

    fn read_bits(&mut self, bits: u8) -> Result<u32, String> {
        if bits == 0 {
            return Ok(0);
        }
        self.ensure(bits)?;
        let mask = (1u32 << bits) - 1;
        let val = self.bit_buf & mask;
        self.bit_buf >>= bits;
        self.bit_cnt -= bits;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_cnt % 8;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }

    fn read_u16_le_aligned(&mut self) -> Result<u16, String> {
        self.align_byte();
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }

    fn read_bytes_aligned(
        &mut self,
        len: usize,
        out: &mut Vec<u8>,
        max_out: usize,
    ) -> Result<usize, String> {
        self.align_byte();
        if out.len().saturating_add(len) > max_out {
            return Err("DEFLATE output exceeds expected unpacked size".to_owned());
        }
        let mut pushed = 0usize;
        while self.bit_cnt >= 8 && pushed < len {
            let b = self.read_bits(8)? as u8;
            out.push(b);
            pushed += 1;
        }
        Ok(pushed)
    }
}

struct HuffmanTree {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffmanTree {
    fn from_lengths(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len > 15 {
                return Err("Huffman code length exceeds 15 bits".to_owned());
            }
            if len > 0 {
                counts[usize::from(len)] += 1;
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..=15 {
            offsets[bits] = total;
            total = total.saturating_add(counts[bits]);
        }
        let mut symbols = vec![0u16; usize::from(total)];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = usize::from(offsets[usize::from(len)]);
                if idx >= symbols.len() {
                    return Err("Corrupt Huffman table offsets".to_owned());
                }
                symbols[idx] = sym as u16;
                offsets[usize::from(len)] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, String> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..=15 {
            code |= reader.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let sym_idx = (index + (code - first)) as usize;
                return self
                    .symbols
                    .get(sym_idx)
                    .copied()
                    .ok_or_else(|| "Invalid Huffman symbol index".to_owned());
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err("Invalid Huffman prefix code in DEFLATE stream".to_owned())
    }
}

fn read_dynamic_trees(reader: &mut BitReader<'_>) -> Result<(HuffmanTree, HuffmanTree), String> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 32 {
        return Err("Invalid dynamic Huffman alphabet size".to_owned());
    }
    let mut cl_lens = [0u8; 19];
    for i in 0..hclen {
        cl_lens[CL_ORDER[i]] = reader.read_bits(3)? as u8;
    }
    let cl_tree = HuffmanTree::from_lengths(&cl_lens)?;
    let total = hlit + hdist;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = cl_tree.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths
                    .last()
                    .ok_or_else(|| "DEFLATE code-length repeat at index 0".to_owned())?;
                let rep = reader.read_bits(2)? as usize + 3;
                lengths.resize(lengths.len().saturating_add(rep).min(total), prev);
            }
            17 => {
                let rep = reader.read_bits(3)? as usize + 3;
                lengths.resize(lengths.len().saturating_add(rep).min(total), 0);
            }
            18 => {
                let rep = reader.read_bits(7)? as usize + 11;
                lengths.resize(lengths.len().saturating_add(rep).min(total), 0);
            }
            _ => return Err("Invalid code-length symbol".to_owned()),
        }
    }
    Ok((
        HuffmanTree::from_lengths(&lengths[..hlit])?,
        HuffmanTree::from_lengths(&lengths[hlit..hlit + hdist])?,
    ))
}

fn inflate_block_codes(
    reader: &mut BitReader<'_>,
    lit_tree: &HuffmanTree,
    dist_tree: &HuffmanTree,
    out: &mut Vec<u8>,
    max_out: usize,
) -> Result<(), String> {
    loop {
        let sym = lit_tree.decode(reader)?;
        match sym {
            0..=255 => {
                if out.len() >= max_out {
                    return Err("DEFLATE stream exceeds expected byte limit".to_owned());
                }
                out.push(sym as u8);
            }
            256 => return Ok(()),
            257..=285 => {
                let len_idx = usize::from(sym - 257);
                let length =
                    usize::from(LEN_BASE[len_idx]) + reader.read_bits(LEN_EXTRA[len_idx])? as usize;
                let dist_sym = usize::from(dist_tree.decode(reader)?);
                if dist_sym >= DIST_BASE.len() {
                    return Err("Invalid DEFLATE distance symbol".to_owned());
                }
                let dist = usize::from(DIST_BASE[dist_sym])
                    + reader.read_bits(DIST_EXTRA[dist_sym])? as usize;
                if dist == 0 || dist > out.len() {
                    return Err("Invalid DEFLATE back-reference distance".to_owned());
                }
                if out.len().saturating_add(length) > max_out {
                    return Err("DEFLATE back-reference exceeds expected byte limit".to_owned());
                }
                for _ in 0..length {
                    let b = out[out.len() - dist];
                    out.push(b);
                }
            }
            _ => return Err("Invalid literal/length DEFLATE symbol".to_owned()),
        }
    }
}

/// Decompresses a zlib-wrapped (`RFC 1950` + `RFC 1951`) byte stream up to `expected_len` bytes.
pub(crate) fn decode_zlib_stream(data: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("Truncated zlib stream".to_owned());
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0F) != 8 || !u16::from_be_bytes([cmf, flg]).is_multiple_of(31) {
        return Err("Invalid zlib header".to_owned());
    }
    let start = if (flg & 0x20) != 0 { 6 } else { 2 };
    let deflate_bytes = data
        .get(start..)
        .ok_or_else(|| "Truncated zlib payload".to_owned())?;
    let mut reader = BitReader::new(deflate_bytes);
    let mut out = Vec::with_capacity(expected_len);

    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                let len = usize::from(reader.read_u16_le_aligned()?);
                let nlen = usize::from(reader.read_u16_le_aligned()?);
                if len ^ 0xFFFF != nlen {
                    return Err("Corrupt stored DEFLATE block length".to_owned());
                }
                let pushed = reader.read_bytes_aligned(len, &mut out, expected_len)?;
                for _ in pushed..len {
                    if reader.byte_pos >= reader.data.len() {
                        return Err("Truncated stored DEFLATE block".to_owned());
                    }
                    out.push(reader.data[reader.byte_pos]);
                    reader.byte_pos += 1;
                }
            }
            1 => {
                let lit_tree = HuffmanTree::from_lengths(&FIXED_LIT_LENS)?;
                let dist_lens = [5u8; 32];
                let dist_tree = HuffmanTree::from_lengths(&dist_lens)?;
                inflate_block_codes(&mut reader, &lit_tree, &dist_tree, &mut out, expected_len)?;
            }
            2 => {
                let (lit_tree, dist_tree) = read_dynamic_trees(&mut reader)?;
                inflate_block_codes(&mut reader, &lit_tree, &dist_tree, &mut out, expected_len)?;
            }
            _ => return Err("Reserved DEFLATE block type".to_owned()),
        }
        if bfinal == 1 {
            break;
        }
    }
    if out.len() < expected_len {
        return Err(format!(
            "Truncated PSD zlib channel plane ({} < {expected_len})",
            out.len()
        ));
    }
    reader.align_byte();
    let trail_pos = reader
        .byte_pos
        .saturating_sub(usize::from(reader.bit_cnt / 8));
    if let Some(crc_bytes) = deflate_bytes.get(trail_pos..trail_pos + 4) {
        let expected_adler =
            u32::from_be_bytes([crc_bytes[0], crc_bytes[1], crc_bytes[2], crc_bytes[3]]);
        if adler32(&out) != expected_adler {
            return Err("PSD zlib Adler-32 checksum mismatch".to_owned());
        }
    }
    Ok(out)
}

pub(crate) fn adler32(bytes: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in bytes {
        a = (a + u32::from(byte)) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}
