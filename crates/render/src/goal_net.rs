//! Mapping and dynamic geometry for simulation-driven procedural goal nets.
use glam::Vec3;
use modelgen::Vertex;
use sim::{GoalNet, GOAL_NET_COLUMNS, GOAL_NET_ROWS};

const BACK_X: f32 = 54.7;
const HALF_WIDTH: f32 = 3.66;
const HEIGHT: f32 = 2.44;
const STRAND_WIDTH: f32 = 0.018;
const COLOR: [f32; 4] = [0.70, 0.75, 0.72, 1.0];

/// Converts simulation across/height normalized coordinates into the spring grid's bilinear sample.
pub fn sample_displacement(
    grid: &[[f32; GOAL_NET_COLUMNS]; GOAL_NET_ROWS],
    across: f32,
    height: f32,
) -> f32 {
    let x = across.clamp(0.0, 1.0) * (GOAL_NET_COLUMNS - 1) as f32;
    let y = height.clamp(0.0, 1.0) * (GOAL_NET_ROWS - 1) as f32;
    let column = (x.floor() as usize).min(GOAL_NET_COLUMNS - 2);
    let row = (y.floor() as usize).min(GOAL_NET_ROWS - 2);
    let tx = x - column as f32;
    let ty = y - row as f32;
    let top = grid[row][column] * (1.0 - tx) + grid[row][column + 1] * tx;
    let bottom = grid[row + 1][column] * (1.0 - tx) + grid[row + 1][column + 1] * tx;
    top * (1.0 - ty) + bottom * ty
}

/// Maps one simulation goal net to renderer world space. Both goals use inward (+/- X) displacement;
/// simulation columns increase with world Y, corresponding to renderer world Z.
pub fn net_point(net: &GoalNet, positive_x_goal: bool, across: f32, height: f32) -> Vec3 {
    net_point_from_grid(net.displacements(), positive_x_goal, across, height)
}

fn net_point_from_grid(
    grid: &[[f32; GOAL_NET_COLUMNS]; GOAL_NET_ROWS],
    positive_x_goal: bool,
    across: f32,
    height: f32,
) -> Vec3 {
    let sign = if positive_x_goal { 1.0 } else { -1.0 };
    let displacement = sample_displacement(grid, across, height);
    Vec3::new(
        sign * (BACK_X + displacement),
        height.clamp(0.0, 1.0) * HEIGHT,
        (across.clamp(0.0, 1.0) * 2.0 - 1.0) * HALF_WIDTH,
    )
}

/// Appends a regular strand grid to caller-owned buffers; no per-frame heap allocation occurs.
pub fn append_net_geometry(
    net: &GoalNet,
    positive_x_goal: bool,
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
) {
    for row in 0..GOAL_NET_ROWS {
        for column in 0..GOAL_NET_COLUMNS {
            let point = net_point(
                net,
                positive_x_goal,
                column as f32 / (GOAL_NET_COLUMNS - 1) as f32,
                row as f32 / (GOAL_NET_ROWS - 1) as f32,
            );
            if column + 1 < GOAL_NET_COLUMNS {
                append_ribbon(
                    point,
                    net_point(
                        net,
                        positive_x_goal,
                        (column + 1) as f32 / (GOAL_NET_COLUMNS - 1) as f32,
                        row as f32 / (GOAL_NET_ROWS - 1) as f32,
                    ),
                    vertices,
                    indices,
                );
            }
            if row + 1 < GOAL_NET_ROWS {
                append_ribbon(
                    point,
                    net_point(
                        net,
                        positive_x_goal,
                        column as f32 / (GOAL_NET_COLUMNS - 1) as f32,
                        (row + 1) as f32 / (GOAL_NET_ROWS - 1) as f32,
                    ),
                    vertices,
                    indices,
                );
            }
        }
    }
}

fn append_ribbon(a: Vec3, b: Vec3, vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let direction = b - a;
    let side = direction.cross(Vec3::X).normalize_or_zero() * (STRAND_WIDTH * 0.5);
    if side.length_squared() == 0.0 {
        return;
    }
    let normal = side.cross(direction).normalize_or_zero();
    let base = vertices.len() as u32;
    vertices.extend(
        [a - side, a + side, b + side, b - side]
            .into_iter()
            .map(|p| Vertex::new(p, normal, COLOR)),
    );
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_is_bilinear_and_clamps_endpoints() {
        let mut grid = [[0.0; GOAL_NET_COLUMNS]; GOAL_NET_ROWS];
        for (row, values) in grid.iter_mut().enumerate() {
            for (column, value) in values.iter_mut().enumerate() {
                *value = (row * 10 + column) as f32;
            }
        }
        assert_eq!(sample_displacement(&grid, 0.0, 0.0), 0.0);
        assert_eq!(sample_displacement(&grid, 1.0, 1.0), 48.0);
        assert!((sample_displacement(&grid, 0.5, 0.5) - 24.0).abs() < 1e-5);
        assert_eq!(sample_displacement(&grid, -1.0, 4.0), 40.0);
    }

    #[test]
    fn both_goal_sides_map_across_and_inward_displacement_consistently() {
        let net = GoalNet::default();
        let mut grid = *net.displacements();
        grid[2][4] = 0.5;
        let across = 4.0 / (GOAL_NET_COLUMNS - 1) as f32;
        let height = 2.0 / (GOAL_NET_ROWS - 1) as f32;
        assert_eq!(
            net_point_from_grid(&grid, true, across, height).x,
            BACK_X + 0.5
        );
        assert_eq!(
            net_point_from_grid(&grid, false, across, height).x,
            -(BACK_X + 0.5)
        );
        assert_eq!(
            net_point(&net, true, 0.0, 0.0),
            Vec3::new(BACK_X, 0.0, -HALF_WIDTH)
        );
        assert_eq!(
            net_point(&net, false, 1.0, 1.0),
            Vec3::new(-BACK_X, HEIGHT, HALF_WIDTH)
        );
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        append_net_geometry(&net, true, &mut vertices, &mut indices);
        assert_eq!(
            vertices.len(),
            (GOAL_NET_ROWS * (GOAL_NET_COLUMNS - 1) + (GOAL_NET_ROWS - 1) * GOAL_NET_COLUMNS) * 4
        );
        assert_eq!(indices.len(), vertices.len() / 4 * 6);
        assert!(vertices
            .iter()
            .all(|v| v.position.iter().all(|p| p.is_finite())));
        assert!(vertices.iter().all(|v| v.position[0] > 0.0));
        vertices.clear();
        indices.clear();
        append_net_geometry(&net, false, &mut vertices, &mut indices);
        assert!(vertices.iter().all(|v| v.position[0] < 0.0));
    }
}
