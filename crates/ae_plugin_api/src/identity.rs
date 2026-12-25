// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Persistent binary identity types (`EntityGuid`, `AssetGuid`) and deterministic component
//! type hashing shared across the engine, ECS registry, world archive, and plugin boundary.

pub use ae_ecs::component_type_hash;
use core::fmt;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// Stable 128-bit persistent identifier assigned to serialized ECS entities.
///
/// Replaces fragile name-based references (`parent_name`) across world archives,
/// spatial partition chunks, prefabs, and runtime delta save slots.
/// A value of `0` ([`EntityGuid::NIL`]) denotes an unassigned or null reference.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct EntityGuid(pub u128);

impl Serialize for EntityGuid {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serialize_guid_u128(self.0, serializer)
    }
}

impl<'de> Deserialize<'de> for EntityGuid {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_guid_u128(deserializer).map(Self)
    }
}

impl EntityGuid {
    /// Sentinel zero GUID representing an unassigned or missing entity reference.
    pub const NIL: Self = Self(0);

    /// Wraps a raw 128-bit unsigned integer into an `EntityGuid`.
    #[must_use]
    pub const fn from_raw(raw: u128) -> Self {
        Self(raw)
    }

    /// Returns the underlying raw 128-bit integer value.
    #[must_use]
    pub const fn as_u128(self) -> u128 {
        self.0
    }

    /// Returns `true` when this identifier equals [`EntityGuid::NIL`].
    #[must_use]
    pub const fn is_nil(self) -> bool {
        self.0 == 0
    }

    /// Encodes the identifier into a little-endian 16-byte array for portable binary I/O.
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 16] {
        self.0.to_le_bytes()
    }

    /// Decodes an `EntityGuid` from a little-endian 16-byte array.
    #[must_use]
    pub const fn from_le_bytes(bytes: [u8; 16]) -> Self {
        Self(u128::from_le_bytes(bytes))
    }

    /// Parses either a 32-character hexadecimal string or a canonical `8-4-4-4-12` UUID string.
    ///
    /// # Errors
    /// Returns an error string when the input length, hyphen placement, or hex digits are invalid.
    pub fn parse_hex(input: &str) -> Result<Self, &'static str> {
        parse_u128_uuid_hex(input).map(Self)
    }
}

/// Scans `world` for the first entity carrying an [`EntityGuid`] equal to `target`.
///
/// Returns `None` when `target` is [`EntityGuid::NIL`] or no matching entity exists.
#[must_use]
pub fn find_entity_by_guid(world: &ae_ecs::World, target: EntityGuid) -> Option<ae_ecs::Entity> {
    if target.is_nil() {
        return None;
    }
    world
        .query::<(ae_ecs::Entity, &EntityGuid)>()
        .iter()
        .find(|(_, candidate)| **candidate == target)
        .map(|(entity, _)| entity)
}

impl fmt::Display for EntityGuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        format_u128_uuid(self.0, f)
    }
}

/// Stable 128-bit persistent identifier assigned to engine assets and resource entries.
///
/// Decouples world archives, prefabs, and packed bundles from mutable host filesystem paths
/// across desktop and mobile targets. A value of `0` ([`AssetGuid::NIL`]) denotes no asset.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct AssetGuid(pub u128);

impl Serialize for AssetGuid {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serialize_guid_u128(self.0, serializer)
    }
}

impl<'de> Deserialize<'de> for AssetGuid {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_guid_u128(deserializer).map(Self)
    }
}

impl AssetGuid {
    /// Sentinel zero GUID representing a missing or unset asset reference.
    pub const NIL: Self = Self(0);

    /// Wraps a raw 128-bit unsigned integer into an `AssetGuid`.
    #[must_use]
    pub const fn from_raw(raw: u128) -> Self {
        Self(raw)
    }

    /// Returns the underlying raw 128-bit integer value.
    #[must_use]
    pub const fn as_u128(self) -> u128 {
        self.0
    }

    /// Returns `true` when this identifier equals [`AssetGuid::NIL`].
    #[must_use]
    pub const fn is_nil(self) -> bool {
        self.0 == 0
    }

    /// Encodes the asset identifier into a little-endian 16-byte array for portable binary I/O.
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 16] {
        self.0.to_le_bytes()
    }

    /// Decodes an `AssetGuid` from a little-endian 16-byte array.
    #[must_use]
    pub const fn from_le_bytes(bytes: [u8; 16]) -> Self {
        Self(u128::from_le_bytes(bytes))
    }

    /// Parses either a 32-character hexadecimal string or a canonical `8-4-4-4-12` UUID string.
    ///
    /// # Errors
    /// Returns an error string when the input length, hyphen placement, or hex digits are invalid.
    pub fn parse_hex(input: &str) -> Result<Self, &'static str> {
        parse_u128_uuid_hex(input).map(Self)
    }
}

impl fmt::Display for AssetGuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        format_u128_uuid(self.0, f)
    }
}

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

fn encode_u128_uuid_stack(value: u128, buf: &mut [u8; 36]) -> &str {
    let bytes = value.to_be_bytes();
    let mut out_idx = 0usize;
    for (idx, &byte) in bytes.iter().enumerate() {
        if matches!(idx, 4 | 6 | 8 | 10) {
            buf[out_idx] = b'-';
            out_idx += 1;
        }
        buf[out_idx] = HEX_LOWER[usize::from(byte >> 4)];
        buf[out_idx + 1] = HEX_LOWER[usize::from(byte & 0x0f)];
        out_idx += 2;
    }
    core::str::from_utf8(buf).unwrap_or("00000000-0000-0000-0000-000000000000")
}

fn format_u128_uuid(value: u128, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let mut buf = [0u8; 36];
    f.write_str(encode_u128_uuid_stack(value, &mut buf))
}

fn serialize_guid_u128<S: Serializer>(value: u128, serializer: S) -> Result<S::Ok, S::Error> {
    if serializer.is_human_readable() {
        let mut buf = [0u8; 36];
        serializer.serialize_str(encode_u128_uuid_stack(value, &mut buf))
    } else {
        serializer.serialize_u128(value)
    }
}

struct GuidStrVisitor;

impl de::Visitor<'_> for GuidStrVisitor {
    type Value = u128;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a canonical 36-character UUID or 32-character hex string")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        parse_u128_uuid_hex(v).map_err(de::Error::custom)
    }
}

fn deserialize_guid_u128<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u128, D::Error> {
    if deserializer.is_human_readable() {
        deserializer.deserialize_str(GuidStrVisitor)
    } else {
        u128::deserialize(deserializer)
    }
}

fn parse_u128_uuid_hex(input: &str) -> Result<u128, &'static str> {
    let trimmed = input.trim();
    let bytes = trimmed.as_bytes();
    let expect_hyphens = match bytes.len() {
        32 => false,
        36 => true,
        _ => return Err("GUID hex string must be 32 or 36 (8-4-4-4-12) characters"),
    };

    if expect_hyphens
        && (bytes[8] != b'-' || bytes[13] != b'-' || bytes[18] != b'-' || bytes[23] != b'-')
    {
        return Err("Hyphenated GUID must use canonical 8-4-4-4-12 layout");
    }

    let mut out: u128 = 0;
    let mut digits = 0usize;
    for (idx, &ch) in bytes.iter().enumerate() {
        if expect_hyphens && matches!(idx, 8 | 13 | 18 | 23) {
            continue;
        }
        let nibble = match ch {
            b'0'..=b'9' => u128::from(ch - b'0'),
            b'a'..=b'f' => u128::from(ch - b'a' + 10),
            b'A'..=b'F' => u128::from(ch - b'A' + 10),
            _ => return Err("GUID contains non-hexadecimal character"),
        };
        out = (out << 4) | nibble;
        digits += 1;
    }

    if digits != 32 {
        return Err("GUID must contain exactly 32 hexadecimal digits");
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_entity_guid_nil_and_byte_roundtrip() {
        assert!(EntityGuid::NIL.is_nil());
        assert_eq!(EntityGuid::default(), EntityGuid::NIL);
        assert_eq!(EntityGuid::NIL.as_u128(), 0);

        let sample = EntityGuid::from_raw(0x0123_4567_89ab_cdef_fedc_ba98_7654_3210);
        assert!(!sample.is_nil());
        assert_eq!(EntityGuid::from_le_bytes(sample.to_le_bytes()), sample);
        assert_eq!(
            EntityGuid::from_le_bytes(EntityGuid::from_raw(u128::MAX).to_le_bytes()).as_u128(),
            u128::MAX
        );
    }

    #[test]
    fn test_guid_hex_display_and_parse_invariants() {
        let entity = EntityGuid::from_raw(0x0011_2233_4455_6677_8899_aabb_ccdd_eeff);
        let formatted = entity.to_string();
        assert_eq!(formatted, "00112233-4455-6677-8899-aabbccddeeff");
        assert_eq!(EntityGuid::parse_hex(&formatted), Ok(entity));
        assert_eq!(
            EntityGuid::parse_hex("00112233445566778899AABBCCDDEEFF"),
            Ok(entity)
        );

        let asset = AssetGuid::from_raw(0xfedc_ba98_7654_3210_0123_4567_89ab_cdef);
        assert_eq!(AssetGuid::parse_hex(&asset.to_string()), Ok(asset));
        assert!(AssetGuid::NIL.is_nil());
    }

    #[test]
    fn test_guid_parse_rejects_malformed_inputs() {
        assert!(EntityGuid::parse_hex("").is_err());
        assert!(EntityGuid::parse_hex("00112233").is_err());
        assert!(EntityGuid::parse_hex("00112233-4455-6677-8899-aabbccddeefg").is_err());
        assert!(EntityGuid::parse_hex("001122334-455-6677-8899-aabbccddeeff").is_err());
        assert!(AssetGuid::parse_hex("00112233_4455_6677_8899_aabbccddeeff").is_err());
    }

    #[test]
    fn test_component_type_hash_determinism_and_sensitivity() {
        const HASH_POS: u64 = component_type_hash("Position");
        assert_eq!(HASH_POS, component_type_hash("Position"));
        assert_ne!(HASH_POS, component_type_hash("position"));
        assert_ne!(HASH_POS, component_type_hash("Rotation"));
        assert_ne!(component_type_hash(""), 0);
        assert_ne!(
            component_type_hash("EntityGuid"),
            component_type_hash("AssetGuid")
        );
    }

    #[test]
    fn test_guid_json_preserves_full_128_bit_precision_and_postcard_binary_parity() {
        let raw_entity = 0xf4a1_b2c3_d4e5_f607_1122_3344_5566_7789_u128;
        let entity = EntityGuid::from_raw(raw_entity);

        // JSON through serde_json::Value must emit canonical UUID string (zero f64 truncation)
        let json_str = serde_json::to_string(&entity).expect("serialize EntityGuid JSON");
        let parsed_value: serde_json::Value =
            serde_json::from_str(&json_str).expect("parse EntityGuid into serde_json::Value");
        assert!(
            parsed_value.is_string(),
            "EntityGuid must serialize as canonical UUID string in JSON, got {parsed_value}"
        );
        let decoded: EntityGuid =
            serde_json::from_value(parsed_value).expect("deserialize EntityGuid from JSON Value");
        assert_eq!(decoded, entity);

        // Postcard binary layout must remain raw 128-bit parity for .aeworld / .aesave archives
        let bin_guid = postcard::to_stdvec(&entity).expect("serialize EntityGuid postcard");
        let bin_raw = postcard::to_stdvec(&raw_entity).expect("serialize raw u128 postcard");
        assert_eq!(bin_guid, bin_raw);
        let decoded_bin: EntityGuid =
            postcard::from_bytes(&bin_guid).expect("deserialize EntityGuid postcard");
        assert_eq!(decoded_bin, entity);

        // AssetGuid must follow the same lossless JSON string and Postcard binary invariants
        let asset = AssetGuid::from_raw(u128::MAX - 17);
        let asset_json: serde_json::Value =
            serde_json::to_value(asset).expect("serialize AssetGuid JSON Value");
        assert_eq!(asset_json, serde_json::json!(asset.to_string()));
        assert_eq!(
            serde_json::from_value::<AssetGuid>(asset_json).expect("decode AssetGuid"),
            asset
        );
        assert_eq!(
            postcard::to_stdvec(&asset).expect("encode AssetGuid postcard"),
            postcard::to_stdvec(&asset.as_u128()).expect("encode raw asset u128")
        );

        // Strict string-only JSON contract (no legacy integer fallback, no lossy float)
        assert!(serde_json::from_str::<EntityGuid>("0").is_err());
        assert!(serde_json::from_str::<EntityGuid>("42").is_err());
        assert!(serde_json::from_str::<EntityGuid>("3.2517121655003356e+38").is_err());
        assert!(serde_json::from_str::<EntityGuid>("-1").is_err());
        assert!(serde_json::from_str::<AssetGuid>("\"bad-guid\"").is_err());
        assert_eq!(
            serde_json::from_str::<EntityGuid>("\"00112233445566778899AABBCCDDEEFF\"").unwrap(),
            EntityGuid::from_raw(0x0011_2233_4455_6677_8899_aabb_ccdd_eeff)
        );
    }
}
