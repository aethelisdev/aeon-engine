// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Build size budget policies and measured byte-breakdown reports enforced during `.aepak`
//! cooking so oversized textures, hit masks, audio clips, meshes, or final archives fail fast
//! before overwriting an existing release bundle.

use crate::error::{ExportError, ExportResult};
use ae_world::AssetKind;
use serde::{Deserialize, Serialize};

/// Type-safe budget bucket assigned to each entry written into `game.aepak`.
///
/// Avoids fragile path-string matching during build budget accounting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PakEntryBudgetRole {
    /// Standard asset classified by [`AssetKind`].
    #[default]
    Standard,
    /// Companion baked 1-bit CPU alpha hit-test mask (`.hitmask`).
    HitMask,
    /// Pre-packed static UI sprite atlas texture or manifest.
    UiAtlas,
}

/// Optional byte-size ceilings enforced by [`crate::cook_and_pack_project`].
///
/// A `None` field disables the ceiling for that category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BuildSizeBudget {
    /// Maximum allowed total size of the final `game.aepak` archive on disk.
    pub max_total_pak_bytes: Option<u64>,
    /// Maximum allowed sum of cooked texture entry bytes.
    pub max_texture_bytes: Option<u64>,
    /// Maximum allowed sum of static UI atlas bytes.
    pub max_ui_atlas_bytes: Option<u64>,
    /// Maximum allowed sum of offline baked `.hitmask` bytes.
    pub max_hit_mask_bytes: Option<u64>,
    /// Maximum allowed sum of cooked audio bytes.
    pub max_audio_bytes: Option<u64>,
    /// Maximum allowed sum of cooked mesh bytes.
    pub max_mesh_bytes: Option<u64>,
    /// Maximum allowed byte length of any single entry payload.
    pub max_single_asset_bytes: Option<u64>,
}

/// Copyable byte-accounting summary collected while cooking and packing `game.aepak`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BuildSizeReport {
    /// Final `.aepak` file size in bytes on disk.
    pub total_pak_bytes: u64,
    /// Sum of uncompressed payload bytes across standard texture entries.
    pub texture_bytes: u64,
    /// Sum of uncompressed payload bytes across UI atlas entries.
    pub ui_atlas_bytes: u64,
    /// Sum of uncompressed payload bytes across baked `.hitmask` entries.
    pub hit_mask_bytes: u64,
    /// Sum of uncompressed payload bytes across audio entries.
    pub audio_bytes: u64,
    /// Sum of uncompressed payload bytes across mesh entries.
    pub mesh_bytes: u64,
    /// Largest single packed asset payload observed during this run.
    pub largest_asset_bytes: u64,
}

impl BuildSizeReport {
    /// Accumulates one entry's payload byte length into its type-safe budget bucket.
    pub fn record_entry(&mut self, kind: AssetKind, role: PakEntryBudgetRole, byte_len: u64) {
        self.largest_asset_bytes = self.largest_asset_bytes.max(byte_len);
        match role {
            PakEntryBudgetRole::HitMask => {
                self.hit_mask_bytes = self.hit_mask_bytes.saturating_add(byte_len);
            }
            PakEntryBudgetRole::UiAtlas => {
                self.ui_atlas_bytes = self.ui_atlas_bytes.saturating_add(byte_len);
            }
            PakEntryBudgetRole::Standard => match kind {
                AssetKind::Texture => {
                    self.texture_bytes = self.texture_bytes.saturating_add(byte_len);
                }
                AssetKind::Audio => {
                    self.audio_bytes = self.audio_bytes.saturating_add(byte_len);
                }
                AssetKind::Model => {
                    self.mesh_bytes = self.mesh_bytes.saturating_add(byte_len);
                }
                _ => {}
            },
        }
    }
}

impl BuildSizeBudget {
    /// Validates every configured ceiling in `self` against measured `report` bytes.
    ///
    /// # Errors
    /// Returns [`ExportError::BudgetExceeded`] on the first category exceeding its limit.
    pub fn validate(&self, report: &BuildSizeReport) -> ExportResult<()> {
        check_limit(
            "single_asset",
            report.largest_asset_bytes,
            self.max_single_asset_bytes,
        )?;
        check_limit("textures", report.texture_bytes, self.max_texture_bytes)?;
        check_limit("ui_atlases", report.ui_atlas_bytes, self.max_ui_atlas_bytes)?;
        check_limit("hit_masks", report.hit_mask_bytes, self.max_hit_mask_bytes)?;
        check_limit("audio", report.audio_bytes, self.max_audio_bytes)?;
        check_limit("meshes", report.mesh_bytes, self.max_mesh_bytes)?;
        check_limit(
            "total_pak",
            report.total_pak_bytes,
            self.max_total_pak_bytes,
        )?;
        Ok(())
    }
}

fn check_limit(category: &str, actual_bytes: u64, limit: Option<u64>) -> ExportResult<()> {
    if let Some(limit_bytes) = limit
        && actual_bytes > limit_bytes
    {
        return Err(ExportError::BudgetExceeded {
            category: category.to_string(),
            actual_bytes,
            limit_bytes,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_size_budget_validates_category_and_total_ceilings() {
        let mut report = BuildSizeReport::default();
        report.record_entry(AssetKind::Texture, PakEntryBudgetRole::Standard, 1024);
        report.record_entry(AssetKind::Texture, PakEntryBudgetRole::UiAtlas, 512);
        report.record_entry(AssetKind::Unknown, PakEntryBudgetRole::HitMask, 64);
        report.record_entry(AssetKind::Audio, PakEntryBudgetRole::Standard, 2048);
        report.record_entry(AssetKind::Model, PakEntryBudgetRole::Standard, 4096);
        report.total_pak_bytes = 8192;

        assert_eq!(report.largest_asset_bytes, 4096);
        assert!(BuildSizeBudget::default().validate(&report).is_ok());

        let passing = BuildSizeBudget {
            max_total_pak_bytes: Some(8192),
            max_texture_bytes: Some(1024),
            max_ui_atlas_bytes: Some(512),
            max_hit_mask_bytes: Some(64),
            max_audio_bytes: Some(2048),
            max_mesh_bytes: Some(4096),
            max_single_asset_bytes: Some(4096),
        };
        assert!(passing.validate(&report).is_ok());

        let fail_hit = BuildSizeBudget {
            max_hit_mask_bytes: Some(63),
            ..BuildSizeBudget::default()
        };
        assert!(matches!(
            fail_hit.validate(&report),
            Err(ExportError::BudgetExceeded {
                category,
                actual_bytes: 64,
                limit_bytes: 63,
            }) if category == "hit_masks"
        ));

        let fail_total = BuildSizeBudget {
            max_total_pak_bytes: Some(4096),
            ..BuildSizeBudget::default()
        };
        assert!(matches!(
            fail_total.validate(&report),
            Err(ExportError::BudgetExceeded { category, .. }) if category == "total_pak"
        ));
    }
}
