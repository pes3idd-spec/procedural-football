//! Procedural goal-net response state: a compact damped spring lattice.

/// Number of horizontal nodes in the procedural net grid.
pub const GOAL_NET_COLUMNS: usize = 9;
/// Number of vertical nodes in the procedural net grid.
pub const GOAL_NET_ROWS: usize = 5;

/// Damped spring displacement for one goal net, in metres from its resting plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GoalNet {
    displacements: [[f32; GOAL_NET_COLUMNS]; GOAL_NET_ROWS],
    velocities: [[f32; GOAL_NET_COLUMNS]; GOAL_NET_ROWS],
}

impl Default for GoalNet {
    fn default() -> Self {
        Self {
            displacements: [[0.0; GOAL_NET_COLUMNS]; GOAL_NET_ROWS],
            velocities: [[0.0; GOAL_NET_COLUMNS]; GOAL_NET_ROWS],
        }
    }
}

impl GoalNet {
    /// Returns the net-node displacement grid, indexed by row then column.
    pub fn displacements(&self) -> &[[f32; GOAL_NET_COLUMNS]; GOAL_NET_ROWS] {
        &self.displacements
    }

    pub(super) fn impact(&mut self, across: f32, height: f32, speed: f32) {
        if !across.is_finite() || !height.is_finite() || !speed.is_finite() || speed <= 0.0 {
            return;
        }
        let x = across.clamp(0.0, 1.0) * (GOAL_NET_COLUMNS - 1) as f32;
        let y = height.clamp(0.0, 1.0) * (GOAL_NET_ROWS - 1) as f32;
        let col = (x.floor() as usize).clamp(1, GOAL_NET_COLUMNS - 3);
        let row = (y.floor() as usize).clamp(1, GOAL_NET_ROWS - 3);
        let fx = (x - col as f32).clamp(0.0, 1.0);
        let fy = (y - row as f32).clamp(0.0, 1.0);
        let impulse = speed.clamp(0.0, 35.0) * 0.08;
        for row_offset in 0..=1 {
            for col_offset in 0..=1 {
                let weight_y = if row_offset == 0 { 1.0 - fy } else { fy };
                let weight_x = if col_offset == 0 { 1.0 - fx } else { fx };
                self.velocities[row + row_offset][col + col_offset] +=
                    impulse * weight_x * weight_y;
            }
        }
    }

    pub(super) fn step(&mut self, dt: f32) {
        let mut next_displacements = [[0.0; GOAL_NET_COLUMNS]; GOAL_NET_ROWS];
        let mut next_velocities = [[0.0; GOAL_NET_COLUMNS]; GOAL_NET_ROWS];
        for row in 1..GOAL_NET_ROWS - 1 {
            for column in 1..GOAL_NET_COLUMNS - 1 {
                let displacement = self.displacements[row][column];
                let velocity = self.velocities[row][column];
                let neighbors = self.displacements[row - 1][column]
                    + self.displacements[row + 1][column]
                    + self.displacements[row][column - 1]
                    + self.displacements[row][column + 1];
                let spring_acceleration = (neighbors - 4.0 * displacement) * 34.0;
                let anchor_acceleration = -displacement * 52.0;
                let damping_acceleration = -velocity * 13.0;
                let next_velocity = (velocity
                    + (spring_acceleration + anchor_acceleration + damping_acceleration) * dt)
                    .clamp(-10.0, 10.0);
                next_velocities[row][column] = next_velocity;
                next_displacements[row][column] =
                    (displacement + next_velocity * dt).clamp(-0.75, 0.75);
            }
        }
        self.displacements = next_displacements;
        self.velocities = next_velocities;
    }

    pub(super) fn state_values(&self) -> impl Iterator<Item = f32> + '_ {
        self.displacements
            .iter()
            .flatten()
            .chain(self.velocities.iter().flatten())
            .copied()
    }

    #[cfg(test)]
    pub(super) fn energy(&self) -> f32 {
        let displacement_energy = self
            .displacements
            .iter()
            .flatten()
            .map(|value| value * value)
            .sum::<f32>();
        let velocity_energy = self
            .velocities
            .iter()
            .flatten()
            .map(|value| value * value)
            .sum::<f32>();
        displacement_energy + velocity_energy * 0.01
    }
}
