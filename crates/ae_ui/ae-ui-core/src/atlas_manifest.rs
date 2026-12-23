// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pixel-free headless UI sprite atlas manifest contract shared across asset packing
//! (`ae_assets`), standalone export/budgeting (`ae_export`), and runtime UI rendering (`ae_ui`)
//! without leaking GPU (`wgpu`) dependencies into offline tooling.

use serde::{Deserialize, Serialize};

/// Canonical file extension for serialized [`UiAtlasManifest`] documents.
pub const UI_ATLAS_MANIFEST_EXTENSION: &str = "uiatlas";

/// Packed pixel rectangle and normalized UV bounds for one sprite inside a static UI atlas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiAtlasRegion {
    /// Unique identifier matching the source sprite key.
    pub id: String,
    /// Left pixel offset inside the atlas sheet.
    pub x: u32,
    /// Top pixel offset inside the atlas sheet.
    pub y: u32,
    /// Region width in pixels.
    pub width: u32,
    /// Region height in pixels.
    pub height: u32,
    /// Normalized `(u_min, v_min)` texture coordinates.
    pub uv_min: [f32; 2],
    /// Normalized `(u_max, v_max)` texture coordinates.
    pub uv_max: [f32; 2],
}

/// Pixel-free JSON manifest describing regions inside a cooked static UI atlas texture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiAtlasManifest {
    /// Atlas sheet width in pixels.
    pub width: u32,
    /// Atlas sheet height in pixels.
    pub height: u32,
    /// Deterministically ordered sprite region records.
    pub regions: Vec<UiAtlasRegion>,
}

impl UiAtlasManifest {
    /// Looks up a region descriptor by identifier.
    #[must_use]
    pub fn find_region(&self, id: &str) -> Option<&UiAtlasRegion> {
        self.regions.iter().find(|r| r.id == id)
    }

    /// Serializes this atlas manifest into pretty JSON.
    pub fn to_pretty_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|err| err.to_string())
    }

    /// Parses and validates a JSON payload back into a [`UiAtlasManifest`].
    ///
    /// Rejects zero sheet dimensions, zero-sized regions, out-of-bounds rectangles, or empty IDs.
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let parsed: Self = serde_json::from_str(raw).map_err(|err| err.to_string())?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Validates structural bounds and identifiers for all packed regions.
    pub fn validate(&self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 {
            return Err("UI atlas manifest dimensions must be non-zero".to_string());
        }
        for region in &self.regions {
            if region.id.trim().is_empty() {
                return Err("UI atlas region id cannot be empty".to_string());
            }
            if region.width == 0 || region.height == 0 {
                return Err(format!("UI atlas region '{}' has zero size", region.id));
            }
            let right = region
                .x
                .checked_add(region.width)
                .ok_or_else(|| format!("UI atlas region '{}' x overflow", region.id))?;
            let bottom = region
                .y
                .checked_add(region.height)
                .ok_or_else(|| format!("UI atlas region '{}' y overflow", region.id))?;
            if right > self.width || bottom > self.height {
                return Err(format!(
                    "UI atlas region '{}' exceeds sheet bounds {}x{}",
                    region.id, self.width, self.height
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ui_atlas_manifest_round_trip_and_bounds_rejection() {
        let manifest = UiAtlasManifest {
            width: 256,
            height: 128,
            regions: vec![UiAtlasRegion {
                id: "btn_ok".to_string(),
                x: 4,
                y: 8,
                width: 64,
                height: 32,
                uv_min: [4.0 / 256.0, 8.0 / 128.0],
                uv_max: [68.0 / 256.0, 40.0 / 128.0],
            }],
        };
        let json = manifest.to_pretty_json().expect("serialize");
        let decoded = UiAtlasManifest::from_json_str(&json).expect("deserialize");
        assert_eq!(decoded, manifest);
        assert!(decoded.find_region("btn_ok").is_some());

        // Negative cases: zero dimensions and out-of-bounds region rejected.
        let bad = UiAtlasManifest {
            width: 32,
            height: 32,
            regions: manifest.regions,
        };
        assert!(bad.validate().is_err());
        assert!(UiAtlasManifest::from_json_str(r#"{"width":0,"height":32,"regions":[]}"#).is_err());
    }
}
