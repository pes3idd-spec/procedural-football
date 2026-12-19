#![forbid(unsafe_code)]
//! Minimal 2D drawing primitives and a handwritten 5×7 pixel font.
//!
//! The canvas emits triangles and contains no text or UI framework dependency.

/// One screen-space vertex in logical pixel coordinates.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiVertex {
    /// X/Y position in pixels, origin at the upper-left.
    pub position: [f32; 2],
    /// Linear RGBA color.
    pub color: [f32; 4],
}

/// CPU-side batch of rectangles and pixel glyphs.
#[derive(Clone, Debug)]
pub struct UiCanvas {
    /// Viewport width in pixels.
    pub width: f32,
    /// Viewport height in pixels.
    pub height: f32,
    /// Generated vertices.
    pub vertices: Vec<UiVertex>,
    /// Triangle indices.
    pub indices: Vec<u32>,
}

impl UiCanvas {
    /// Creates an empty canvas for a viewport.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.max(1) as f32,
            height: height.max(1) as f32,
            vertices: Vec::with_capacity(4096),
            indices: Vec::with_capacity(6144),
        }
    }

    /// Clears geometry and updates the viewport dimensions.
    pub fn reset(&mut self, width: u32, height: u32) {
        self.width = width.max(1) as f32;
        self.height = height.max(1) as f32;
        self.vertices.clear();
        self.indices.clear();
    }

    /// Adds a filled rectangle as two triangles.
    pub fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, color: [f32; 4]) {
        if !x.is_finite() || !y.is_finite() || !width.is_finite() || !height.is_finite() {
            return;
        }
        let base = self.vertices.len() as u32;
        for position in [
            [x, y],
            [x + width, y],
            [x + width, y + height],
            [x, y + height],
        ] {
            self.vertices.push(UiVertex { position, color });
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Draws uppercase 5×7 text with a solid pixel glyph atlas generated in code.
    pub fn text(&mut self, x: f32, y: f32, scale: f32, text: &str, color: [f32; 4]) {
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        let mut cursor = x;
        for ch in text.chars() {
            if ch == '\n' {
                cursor = x;
                continue;
            }
            let pattern = glyph(ch.to_ascii_uppercase());
            for (row, bits) in pattern.iter().enumerate() {
                for col in 0..5 {
                    if bits & (1 << (4 - col)) != 0 {
                        self.rect(
                            cursor + col as f32 * scale,
                            y + row as f32 * scale,
                            scale,
                            scale,
                            color,
                        );
                    }
                }
            }
            cursor += 6.0 * scale;
        }
    }
}

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 18, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        ':' => [0, 4, 4, 0, 4, 4, 0],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        ',' => [0, 0, 0, 0, 4, 4, 8],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        '!' => [4, 4, 4, 4, 4, 0, 4],
        '?' => [14, 17, 1, 2, 4, 0, 4],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_and_text_emit_valid_triangles() {
        let mut canvas = UiCanvas::new(1280, 720);
        canvas.rect(20.0, 30.0, 100.0, 40.0, [1.0; 4]);
        canvas.text(24.0, 32.0, 2.0, "GOAL 01", [1.0; 4]);
        assert_eq!(canvas.indices.len() % 3, 0);
        assert!(canvas
            .indices
            .iter()
            .all(|index| (*index as usize) < canvas.vertices.len()));
        assert!(canvas.vertices.len() > 4);
    }

    #[test]
    fn reset_reuses_allocated_capacity_and_changes_viewport() {
        let mut canvas = UiCanvas::new(800, 600);
        canvas.text(0.0, 0.0, 2.0, "MATCH", [1.0; 4]);
        let capacity = canvas.vertices.capacity();
        canvas.reset(1920, 1080);
        assert_eq!((canvas.width, canvas.height), (1920.0, 1080.0));
        assert!(canvas.vertices.is_empty());
        assert!(canvas.vertices.capacity() >= capacity);
    }
}
