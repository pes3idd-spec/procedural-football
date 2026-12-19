//! Procedural RGBA football-kit atlas generation with no external image or font assets.
//!
//! Each atlas contains front and back shirt panels side by side. Shirt numbers are
//! rendered as compact five-row bitmap glyphs in both panels.

/// Jersey color pattern applied to both the front and back shirt panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KitPattern {
    /// A single uninterrupted primary-color field.
    Solid,
    /// Alternating vertical bands of primary and secondary color.
    VerticalStripes,
    /// Alternating horizontal bands of primary and secondary color.
    Hoops,
    /// Primary and secondary colors divided into left and right halves.
    Halves,
    /// A diagonal secondary-color band crossing the primary-color field.
    Sash,
}

/// Errors returned when an atlas cannot be generated from the supplied dimensions or number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KitAtlasError {
    /// Either dimension is zero, or the RGBA allocation size overflows `usize`.
    InvalidDimensions,
    /// Shirt numbers must be in the inclusive range 1 through 99.
    InvalidShirtNumber,
}

/// A row-major, tightly packed, 8-bit RGBA image containing front and back kits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitAtlas {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl KitAtlas {
    /// Generates a deterministic side-by-side front/back kit atlas.
    ///
    /// `primary_rgba` and `secondary_rgba` are 8-bit RGBA colors. `shirt_number`
    /// must be between 1 and 99 inclusive. Both shirt panels are drawn in the
    /// requested pattern, with the number placed in the chest area of each.
    pub fn generate(
        width: usize,
        height: usize,
        primary_rgba: [u8; 4],
        secondary_rgba: [u8; 4],
        pattern: KitPattern,
        shirt_number: u8,
    ) -> Result<Self, KitAtlasError> {
        if shirt_number == 0 || shirt_number > 99 {
            return Err(KitAtlasError::InvalidShirtNumber);
        }
        let len = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(4))
            .filter(|_| width != 0 && height != 0)
            .ok_or(KitAtlasError::InvalidDimensions)?;
        let mut atlas = Self {
            width,
            height,
            pixels: vec![0; len],
        };
        let split = width / 2;
        for y in 0..height {
            for x in 0..width {
                let side = if x < split { 0 } else { 1 };
                let panel_width = if side == 0 { split } else { width - split };
                let local_x = x - if side == 0 { 0 } else { split };
                let color = match pattern {
                    KitPattern::Solid => primary_rgba,
                    KitPattern::VerticalStripes => {
                        if local_x.saturating_mul(6) / panel_width.max(1) % 2 == 0 {
                            primary_rgba
                        } else {
                            secondary_rgba
                        }
                    }
                    KitPattern::Hoops => {
                        if (y.saturating_mul(6) / height.max(1)).is_multiple_of(2) {
                            primary_rgba
                        } else {
                            secondary_rgba
                        }
                    }
                    KitPattern::Halves => {
                        if local_x.saturating_mul(2) < panel_width {
                            primary_rgba
                        } else {
                            secondary_rgba
                        }
                    }
                    KitPattern::Sash => {
                        let nx = local_x.saturating_mul(height);
                        let ny = y.saturating_mul(panel_width);
                        let distance = nx.abs_diff(ny);
                        if distance < panel_width.saturating_mul(height).saturating_mul(14) / 100 {
                            secondary_rgba
                        } else {
                            primary_rgba
                        }
                    }
                };
                atlas.set_pixel(x, y, color);
            }
        }
        let ink = if u32::from(primary_rgba[0]) * 299
            + u32::from(primary_rgba[1]) * 587
            + u32::from(primary_rgba[2]) * 114
            > 127_500
        {
            [0, 0, 0, 255]
        } else {
            [255, 255, 255, 255]
        };
        let digits = if shirt_number >= 10 {
            vec![shirt_number / 10, shirt_number % 10]
        } else {
            vec![shirt_number]
        };
        for (start, panel_width) in [(0, split), (split, width - split)] {
            if panel_width == 0 {
                continue;
            }
            let scale = (panel_width / (digits.len() * 4 + 1))
                .min(height / 7)
                .max(1);
            let glyph_w = 3 * scale;
            let gap = scale;
            let total_w = digits.len() * glyph_w + (digits.len() - 1) * gap;
            let origin_x = start + panel_width.saturating_sub(total_w) / 2;
            let origin_y = height / 3;
            for (idx, digit) in digits.iter().enumerate() {
                let glyph = DIGITS[*digit as usize];
                for (gy, row) in glyph.iter().enumerate() {
                    for gx in 0..3 {
                        if row & (1 << (2 - gx)) != 0 {
                            for sy in 0..scale {
                                for sx in 0..scale {
                                    let px = origin_x + idx * (glyph_w + gap) + gx * scale + sx;
                                    let py = origin_y + gy * scale + sy;
                                    if px < start + panel_width && py < height {
                                        atlas.set_pixel(px, py, ink);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(atlas)
    }

    /// Image width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }
    /// Image height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }
    /// Borrow the tightly packed row-major RGBA bytes.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    /// Return a pixel as `[red, green, blue, alpha]`, or `None` outside the image.
    pub fn pixel(&self, x: usize, y: usize) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y * self.width + x) * 4;
        Some([
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ])
    }
    fn set_pixel(&mut self, x: usize, y: usize, rgba: [u8; 4]) {
        let i = (y * self.width + x) * 4;
        self.pixels[i..i + 4].copy_from_slice(&rgba);
    }
}

// 3x5 bitmap numerals, row bits ordered left-to-right in the low three bits.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

#[cfg(test)]
mod tests {
    use super::*;
    const P: [u8; 4] = [20, 80, 200, 255];
    const S: [u8; 4] = [230, 190, 30, 255];

    #[test]
    fn dimensions_and_storage_are_consistent() {
        let a = KitAtlas::generate(64, 32, P, S, KitPattern::Solid, 7).unwrap();
        assert_eq!((a.width(), a.height()), (64, 32));
        assert_eq!(a.pixels().len(), 64 * 32 * 4);
        assert_eq!(a.pixel(0, 0), Some(P));
        assert_eq!(a.pixel(64, 0), None);
        assert_eq!(
            KitAtlas::generate(0, 32, P, S, KitPattern::Solid, 7),
            Err(KitAtlasError::InvalidDimensions)
        );
        assert_eq!(
            KitAtlas::generate(32, 32, P, S, KitPattern::Solid, 0),
            Err(KitAtlasError::InvalidShirtNumber)
        );
        assert_eq!(
            KitAtlas::generate(32, 32, P, S, KitPattern::Solid, 100),
            Err(KitAtlasError::InvalidShirtNumber)
        );
    }

    #[test]
    fn all_patterns_produce_distinct_atlases() {
        let patterns = [
            KitPattern::Solid,
            KitPattern::VerticalStripes,
            KitPattern::Hoops,
            KitPattern::Halves,
            KitPattern::Sash,
        ];
        let images: Vec<_> = patterns
            .into_iter()
            .map(|p| KitAtlas::generate(96, 64, P, S, p, 12).unwrap())
            .collect();
        for i in 0..images.len() {
            for j in i + 1..images.len() {
                assert_ne!(images[i], images[j]);
            }
        }
    }

    #[test]
    fn number_pixels_are_visible_and_generation_is_deterministic() {
        let a = KitAtlas::generate(64, 48, P, S, KitPattern::Solid, 42).unwrap();
        let b = KitAtlas::generate(64, 48, P, S, KitPattern::Solid, 42).unwrap();
        assert_eq!(a, b);
        let white_pixels = a
            .pixels()
            .chunks_exact(4)
            .filter(|px| *px == [255, 255, 255, 255])
            .count();
        assert!(white_pixels > 0);
        assert!(
            a.pixels()
                .chunks_exact(4)
                .filter(|px| *px == [255, 255, 255, 255])
                .count()
                > 5
        );
    }
}
