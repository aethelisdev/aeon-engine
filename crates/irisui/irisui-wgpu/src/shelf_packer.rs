// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure-CPU 2D shelf rectangle packer with transparent padding and LRU-based atlas reset support.
//!
//! Designed for mixed-size UI icon caching inside a single `Texture2D` shelf atlas where each
//! allocation reserves a 1-pixel gutter around its interior pixel bounds so neighbor icons never
//! bleed across boundaries.

/// Allocated interior rectangle inside a shelf atlas (excluding its surrounding padding gutter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShelfRect {
    /// Left pixel coordinate of the drawable icon content.
    pub x: u32,
    /// Top pixel coordinate of the drawable icon content.
    pub y: u32,
    /// Interior width in physical pixels.
    pub width: u32,
    /// Interior height in physical pixels.
    pub height: u32,
}

impl ShelfRect {
    /// Converts this pixel rectangle into normalized `[u0, v0, u1, v1]` UV bounds for an atlas of
    /// dimensions `(atlas_w, atlas_h)`.
    #[inline]
    #[must_use]
    pub fn to_uv(self, atlas_w: u32, atlas_h: u32) -> [f32; 4] {
        let inv_w = if atlas_w > 0 {
            1.0 / atlas_w as f32
        } else {
            0.0
        };
        let inv_h = if atlas_h > 0 {
            1.0 / atlas_h as f32
        } else {
            0.0
        };
        [
            self.x as f32 * inv_w,
            self.y as f32 * inv_h,
            (self.x + self.width) as f32 * inv_w,
            (self.y + self.height) as f32 * inv_h,
        ]
    }
}

/// Deterministic row-based 2D shelf packer with explicit border padding.
#[derive(Debug, Clone)]
pub struct ShelfPacker {
    width: u32,
    height: u32,
    padding: u32,
    cursor_x: u32,
    shelf_y: u32,
    shelf_height: u32,
}

impl ShelfPacker {
    /// Creates an empty packer covering `width x height` pixels with `padding` gutter between slots.
    #[must_use]
    pub const fn new(width: u32, height: u32, padding: u32) -> Self {
        Self {
            width,
            height,
            padding,
            cursor_x: padding,
            shelf_y: padding,
            shelf_height: 0,
        }
    }

    /// Returns the atlas width in pixels.
    #[inline]
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Returns the atlas height in pixels.
    #[inline]
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Returns the transparent gutter size in pixels placed between adjacent allocations.
    #[inline]
    #[must_use]
    pub const fn padding(&self) -> u32 {
        self.padding
    }

    /// Clears all placed rectangles back to an empty atlas without changing dimensions.
    pub fn reset(&mut self) {
        self.cursor_x = self.padding;
        self.shelf_y = self.padding;
        self.shelf_height = 0;
    }

    /// Attempts to allocate an interior `item_w x item_h` slot with guaranteed border padding.
    ///
    /// Returns `None` for zero-sized items or when no shelf can accommodate the padded rectangle.
    pub fn allocate(&mut self, item_w: u32, item_h: u32) -> Option<ShelfRect> {
        if item_w == 0 || item_h == 0 || self.width == 0 || self.height == 0 {
            return None;
        }
        let max_w = self.width.checked_sub(self.padding.saturating_mul(2))?;
        let max_h = self.height.checked_sub(self.padding.saturating_mul(2))?;
        if item_w > max_w || item_h > max_h {
            return None;
        }

        if self
            .cursor_x
            .saturating_add(item_w)
            .saturating_add(self.padding)
            > self.width
        {
            self.shelf_y = self
                .shelf_y
                .saturating_add(self.shelf_height)
                .saturating_add(self.padding);
            self.cursor_x = self.padding;
            self.shelf_height = 0;
        }

        if self
            .shelf_y
            .saturating_add(item_h)
            .saturating_add(self.padding)
            > self.height
        {
            return None;
        }

        let rect = ShelfRect {
            x: self.cursor_x,
            y: self.shelf_y,
            width: item_w,
            height: item_h,
        };
        self.cursor_x = self
            .cursor_x
            .saturating_add(item_w)
            .saturating_add(self.padding);
        self.shelf_height = self.shelf_height.max(item_h);
        Some(rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects_overlap_with_padding(a: ShelfRect, b: ShelfRect, pad: u32) -> bool {
        let ax1 = a.x + a.width + pad;
        let ay1 = a.y + a.height + pad;
        let bx1 = b.x + b.width + pad;
        let by1 = b.y + b.height + pad;
        a.x < bx1 && ax1 > b.x && a.y < by1 && ay1 > b.y
    }

    #[test]
    fn test_shelf_packer_non_overlapping_with_1px_padding_and_uv_math() {
        let mut packer = ShelfPacker::new(128, 128, 1);
        let mut placed = Vec::new();
        for size in [16u32, 20, 24, 16, 16, 32, 12] {
            let r = packer.allocate(size, size).expect("must fit in 128x128");
            assert!(r.x >= 1 && r.y >= 1);
            assert!(r.x + r.width < 128 && r.y + r.height < 128);
            for prev in &placed {
                assert!(!rects_overlap_with_padding(r, *prev, 1));
            }
            placed.push(r);
        }
        let uv = placed[0].to_uv(128, 128);
        assert_eq!(uv, [1.0 / 128.0, 1.0 / 128.0, 17.0 / 128.0, 17.0 / 128.0]);
    }

    #[test]
    fn test_shelf_packer_exhaustion_reset_and_invalid_inputs() {
        let mut packer = ShelfPacker::new(40, 40, 1);
        assert_eq!(packer.allocate(0, 16), None);
        assert_eq!(packer.allocate(16, 0), None);
        assert_eq!(packer.allocate(39, 16), None); // 39 + 2*pad = 41 > 40
        assert!(packer.allocate(38, 38).is_some());
        assert_eq!(packer.allocate(8, 8), None);

        packer.reset();
        assert!(packer.allocate(16, 16).is_some());
        assert_eq!(
            ShelfRect {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            }
            .to_uv(0, 0),
            [0.0; 4]
        );
    }
}
