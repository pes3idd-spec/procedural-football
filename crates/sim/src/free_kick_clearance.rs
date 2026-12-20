//! Law 13 positioning for attacking players around a staged free-kick wall.

use super::restarts::{planar_distance_squared_to_wall, FREE_KICK_WALL_FORMATION_MAX_SPACING};
use super::{Match, Side};
use glam::Vec3;

const ATTACKER_WALL_CLEARANCE: f32 = 1.0;
const ATTACKER_STAGING_MAX_DISTANCE: f32 = 4.0;
const STAGING_RADIAL_STEP: f32 = 0.25;
const STAGING_DIRECTION_COUNT: usize = 32;

impl Match {
    pub(super) fn stage_direct_free_kick_attackers_clear_of_wall(&mut self, awarded_to: Side) {
        let (attackers, defenders) = if awarded_to == Side::Home {
            (&mut self.home, &self.away)
        } else {
            (&mut self.away, &self.home)
        };
        let wall_positions = [1, 2, 3].map(|player_id| {
            defenders
                .iter()
                .find(|player| player.id == player_id && !player.sent_off)
                .map(|player| player.position)
        });
        let [Some(first), Some(middle), Some(last)] = wall_positions else {
            return;
        };
        let wall = [first, middle, last];
        let maximum_spacing_squared = FREE_KICK_WALL_FORMATION_MAX_SPACING.powi(2);
        if planar_distance_squared(first, middle) > maximum_spacing_squared
            || planar_distance_squared(middle, last) > maximum_spacing_squared
        {
            return;
        }

        let field_x = self.settings.field_length * 0.5 - 0.5;
        let field_y = self.settings.field_width * 0.5 - 0.5;
        let minimum_distance_squared = ATTACKER_WALL_CLEARANCE.powi(2) - 1.0e-4;
        let radial_steps = (ATTACKER_STAGING_MAX_DISTANCE / STAGING_RADIAL_STEP).ceil() as usize;

        for player in attackers.iter_mut().filter(|player| !player.sent_off) {
            if planar_distance_squared_to_wall(player.position, wall) >= minimum_distance_squared {
                continue;
            }

            let origin = player.position;
            let mut staged_position = None;
            'radius: for step in 1..=radial_steps {
                let radius = step as f32 * STAGING_RADIAL_STEP;
                for direction_index in 0..STAGING_DIRECTION_COUNT {
                    let angle = std::f32::consts::TAU * direction_index as f32
                        / STAGING_DIRECTION_COUNT as f32;
                    let candidate = Vec3::new(
                        origin.x + radius * angle.cos(),
                        origin.y + radius * angle.sin(),
                        0.0,
                    );
                    if candidate.x.abs() > field_x
                        || candidate.y.abs() > field_y
                        || planar_distance_squared_to_wall(candidate, wall)
                            < minimum_distance_squared
                    {
                        continue;
                    }
                    staged_position = Some(candidate);
                    break 'radius;
                }
            }

            if let Some(position) = staged_position {
                player.position = position;
                player.velocity = Vec3::ZERO;
            }
        }
    }
}

fn planar_distance_squared(first: Vec3, second: Vec3) -> f32 {
    let offset = Vec3::new(first.x - second.x, first.y - second.y, 0.0);
    offset.length_squared()
}
