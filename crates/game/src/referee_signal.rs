use ui::UiCanvas;

const SIGNAL_LABEL: &str = "REFEREE ARM UP";
const SIGNAL_COLOR: [f32; 4] = [1.0, 0.82, 0.16, 1.0];
const HAND_RECTS: [(f32, f32, f32, f32); 7] = [
    (5.0, 9.0, 12.0, 8.0),  // palm
    (8.0, 17.0, 6.0, 13.0), // forearm
    (5.0, 3.0, 3.0, 7.0),   // little finger
    (8.0, 0.0, 3.0, 10.0),  // middle finger
    (11.0, 1.0, 3.0, 9.0),  // ring finger
    (14.0, 4.0, 3.0, 6.0),  // index finger
    (1.0, 10.0, 5.0, 3.0),  // thumb
];

/// Draws a procedural HUD symbol and label for the referee's raised-hand warning.
pub(crate) fn draw_referee_raised_hand_signal(canvas: &mut UiCanvas, x: f32, y: f32) {
    draw_raised_hand_icon(canvas, x, y, SIGNAL_COLOR);
    canvas.text(x + 24.0, y + 11.0, 1.0, SIGNAL_LABEL, SIGNAL_COLOR);
}

fn draw_raised_hand_icon(canvas: &mut UiCanvas, x: f32, y: f32, color: [f32; 4]) {
    for (offset_x, offset_y, width, height) in HAND_RECTS {
        canvas.rect(x + offset_x, y + offset_y, width, height, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raised_hand_icon_is_procedural_and_has_valid_triangle_geometry() {
        let mut canvas = UiCanvas::new(320, 100);
        draw_raised_hand_icon(&mut canvas, 10.0, 12.0, SIGNAL_COLOR);

        assert_eq!(canvas.indices.len(), HAND_RECTS.len() * 6);
        assert!(canvas
            .indices
            .iter()
            .all(|index| (*index as usize) < canvas.vertices.len()));
        assert!(canvas.vertices.iter().all(|vertex| {
            (11.0..28.0).contains(&vertex.position[0])
                && (12.0..=42.0).contains(&vertex.position[1])
                && vertex.color == SIGNAL_COLOR
        }));
    }

    #[test]
    fn raised_hand_signal_adds_pixel_text_geometry() {
        let mut canvas = UiCanvas::new(320, 100);
        draw_referee_raised_hand_signal(&mut canvas, 10.0, 12.0);

        assert!(canvas.vertices.len() > HAND_RECTS.len() * 4);
        assert!(canvas.indices.len().is_multiple_of(3));
        assert!(canvas
            .indices
            .iter()
            .all(|index| (*index as usize) < canvas.vertices.len()));
    }
}
