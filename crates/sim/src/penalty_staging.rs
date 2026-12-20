//! Deterministic player placement for penalty-kick setup.

use super::referees::{PENALTY_AREA_DEPTH, PENALTY_AREA_HALF_WIDTH};
use super::{Match, Possession, Side, PLAYERS_PER_TEAM};
use glam::Vec3;

const PENALTY_PLAYER_MINIMUM_DISTANCE: f32 = 9.15;
const PENALTY_PLAYER_STAGING_SPACING: f32 = 0.8;
const PENALTY_STAGING_RADIAL_STEP: f32 = 0.25;
const PENALTY_STAGING_DIRECTION_COUNT: usize = 32;
const PENALTY_STAGING_MAX_RADIUS: f32 = 32.0;
const FIELD_MARGIN: f32 = 0.5;
const POSITION_EPSILON: f32 = 1.0e-4;

impl Match {
    /// Keep active non-kicker players outside the penalty area, behind the mark,
    /// and at least 9.15 m away while a penalty restart is being set up.
    pub(super) fn stage_penalty_players(&mut self, awarded_to: Side, penalty_spot: Vec3) {
        let attack_sign = self.attacking_sign(awarded_to);
        let defending_goalkeeper = Possession {
            side: awarded_to.opponent(),
            player_id: 0,
        };
        let assigned_kicker = self
            .possession
            .filter(|owner| owner.side == awarded_to && self.has_active_player(*owner));
        let kicker =
            assigned_kicker.or_else(|| self.closest_active_player(awarded_to, penalty_spot));
        let field_half_length = self.settings.field_length * 0.5;
        let field_half_width = self.settings.field_width * 0.5;
        let mark = Vec3::new(penalty_spot.x, penalty_spot.y, 0.0);
        let mut staged_positions = [Vec3::ZERO; PLAYERS_PER_TEAM * 2];
        let mut staged_count = 0;

        // Preserve already compliant positions and reserve the kicker/keeper spots.
        for side in [Side::Home, Side::Away] {
            let team = match side {
                Side::Home => &self.home,
                Side::Away => &self.away,
            };
            for player in team.iter().filter(|player| !player.sent_off) {
                let identity = Possession {
                    side,
                    player_id: player.id,
                };
                if identity == defending_goalkeeper
                    || Some(identity) == kicker
                    || penalty_position_is_legal(
                        player.position,
                        mark,
                        attack_sign,
                        field_half_length,
                        field_half_width,
                    )
                {
                    staged_positions[staged_count] = player.position;
                    staged_count += 1;
                }
            }
        }

        // Reposition only players who violate one of Law 14's pre-kick locations.
        for side in [Side::Home, Side::Away] {
            let team = match side {
                Side::Home => &mut self.home,
                Side::Away => &mut self.away,
            };
            for player in team.iter_mut().filter(|player| !player.sent_off) {
                let identity = Possession {
                    side,
                    player_id: player.id,
                };
                if identity == defending_goalkeeper
                    || Some(identity) == kicker
                    || penalty_position_is_legal(
                        player.position,
                        mark,
                        attack_sign,
                        field_half_length,
                        field_half_width,
                    )
                {
                    continue;
                }

                if let Some(position) = find_penalty_position(
                    player.position,
                    mark,
                    attack_sign,
                    field_half_length,
                    field_half_width,
                    &staged_positions[..staged_count],
                ) {
                    player.position = position;
                    player.velocity = Vec3::ZERO;
                    staged_positions[staged_count] = position;
                    staged_count += 1;
                }
            }
        }
    }

    fn has_active_player(&self, owner: Possession) -> bool {
        let team = match owner.side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        };
        team.iter()
            .any(|player| player.id == owner.player_id && !player.sent_off)
    }

    fn closest_active_player(&self, side: Side, position: Vec3) -> Option<Possession> {
        let team = match side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        };
        team.iter()
            .filter(|player| !player.sent_off)
            .min_by(|first, second| {
                planar_distance_squared(first.position, position)
                    .total_cmp(&planar_distance_squared(second.position, position))
                    .then_with(|| first.id.cmp(&second.id))
            })
            .map(|player| Possession {
                side,
                player_id: player.id,
            })
    }
}

fn penalty_position_is_legal(
    position: Vec3,
    mark: Vec3,
    attack_sign: f32,
    field_half_length: f32,
    field_half_width: f32,
) -> bool {
    if position.x.abs() > field_half_length - FIELD_MARGIN + POSITION_EPSILON
        || position.y.abs() > field_half_width - FIELD_MARGIN + POSITION_EPSILON
        || position.x * attack_sign > mark.x * attack_sign + POSITION_EPSILON
        || planar_distance_squared(position, mark)
            < PENALTY_PLAYER_MINIMUM_DISTANCE.powi(2) - POSITION_EPSILON
    {
        return false;
    }

    let distance_from_goal_line = field_half_length - position.x * attack_sign;
    let inside_penalty_area = (0.0..=PENALTY_AREA_DEPTH).contains(&distance_from_goal_line)
        && position.y.abs() <= PENALTY_AREA_HALF_WIDTH;
    !inside_penalty_area
}

fn find_penalty_position(
    current: Vec3,
    mark: Vec3,
    attack_sign: f32,
    field_half_length: f32,
    field_half_width: f32,
    reserved_positions: &[Vec3],
) -> Option<Vec3> {
    let radial_steps = ((PENALTY_STAGING_MAX_RADIUS - PENALTY_PLAYER_MINIMUM_DISTANCE)
        / PENALTY_STAGING_RADIAL_STEP)
        .floor() as usize;
    let minimum_spacing_squared = PENALTY_PLAYER_STAGING_SPACING.powi(2);
    let mut first_legal_position = None;

    for radial_step in 0..=radial_steps {
        let radius =
            PENALTY_PLAYER_MINIMUM_DISTANCE + radial_step as f32 * PENALTY_STAGING_RADIAL_STEP;
        let mut best_position = None;
        for direction_index in 0..PENALTY_STAGING_DIRECTION_COUNT {
            let angle = std::f32::consts::TAU * direction_index as f32
                / PENALTY_STAGING_DIRECTION_COUNT as f32;
            let candidate = mark + Vec3::new(radius * angle.cos(), radius * angle.sin(), 0.0);
            if !penalty_position_is_legal(
                candidate,
                mark,
                attack_sign,
                field_half_length,
                field_half_width,
            ) {
                continue;
            }
            first_legal_position.get_or_insert(candidate);
            if reserved_positions.iter().any(|reserved| {
                planar_distance_squared(candidate, *reserved)
                    < minimum_spacing_squared - POSITION_EPSILON
            }) {
                continue;
            }

            let movement_squared = planar_distance_squared(candidate, current);
            if best_position
                .is_none_or(|(best_movement, _)| movement_squared.total_cmp(&best_movement).is_lt())
            {
                best_position = Some((movement_squared, candidate));
            }
        }
        if let Some((_, candidate)) = best_position {
            return Some(candidate);
        }
    }

    // The pitch and penalty-area dimensions always leave a legal point behind the mark.
    first_legal_position
}

fn planar_distance_squared(first: Vec3, second: Vec3) -> f32 {
    let offset = Vec3::new(first.x - second.x, first.y - second.y, 0.0);
    offset.length_squared()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn penalty_position_requires_all_law_14_conditions() {
        let mark = Vec3::new(41.5, 0.0, 0.11);
        let ground_mark = Vec3::new(mark.x, mark.y, 0.0);
        let field_half_length = 52.5;
        let field_half_width = 34.0;

        assert!(penalty_position_is_legal(
            Vec3::new(31.5, 0.0, 0.0),
            ground_mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(!penalty_position_is_legal(
            Vec3::new(42.0, 0.0, 0.0),
            ground_mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(!penalty_position_is_legal(
            Vec3::new(35.0, 0.0, 0.0),
            ground_mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(!penalty_position_is_legal(
            Vec3::new(31.5, 0.0, 0.0),
            ground_mark,
            -1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(!penalty_position_is_legal(
            Vec3::new(31.5, 34.0, 0.0),
            ground_mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
    }

    #[test]
    fn penalty_position_checks_exact_law_14_distance_and_pitch_boundaries() {
        let mark = Vec3::new(41.5, 0.0, 0.0);
        let field_half_length = 52.5;
        let field_half_width = 34.0;

        assert!(penalty_position_is_legal(
            Vec3::new(mark.x - PENALTY_PLAYER_MINIMUM_DISTANCE, 0.0, 0.0),
            mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(!penalty_position_is_legal(
            Vec3::new(mark.x - PENALTY_PLAYER_MINIMUM_DISTANCE + 0.001, 0.0, 0.0),
            mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(!penalty_position_is_legal(
            Vec3::new(36.0, 10.0, 0.0),
            mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(penalty_position_is_legal(
            Vec3::new(35.999, 10.0, 0.0),
            mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(!penalty_position_is_legal(
            Vec3::new(36.0, PENALTY_AREA_HALF_WIDTH, 0.0),
            mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(penalty_position_is_legal(
            Vec3::new(36.0, PENALTY_AREA_HALF_WIDTH + 0.001, 0.0),
            mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(penalty_position_is_legal(
            Vec3::new(-field_half_length + FIELD_MARGIN, 0.0, 0.0),
            mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(!penalty_position_is_legal(
            Vec3::new(-field_half_length + FIELD_MARGIN - 0.001, 0.0, 0.0),
            mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(!penalty_position_is_legal(
            Vec3::new(mark.x + 0.5, 21.0, 0.0),
            mark,
            1.0,
            field_half_length,
            field_half_width,
        ));
        assert!(penalty_position_is_legal(
            Vec3::new(-mark.x + PENALTY_PLAYER_MINIMUM_DISTANCE, 0.0, 0.0),
            Vec3::new(-mark.x, 0.0, 0.0),
            -1.0,
            field_half_length,
            field_half_width,
        ));
    }

    #[test]
    fn penalty_position_search_finds_a_spaced_legal_location() {
        let mark = Vec3::new(41.5, 0.0, 0.0);
        let reserved = [Vec3::new(31.5, 0.0, 0.0)];
        let position = find_penalty_position(mark, mark, 1.0, 52.5, 34.0, &reserved)
            .expect("a legal penalty staging location exists");
        assert_eq!(
            position,
            find_penalty_position(mark, mark, 1.0, 52.5, 34.0, &reserved)
                .expect("repeat the deterministic search")
        );
        assert!(penalty_position_is_legal(position, mark, 1.0, 52.5, 34.0));
        assert!(
            planar_distance_squared(position, reserved[0]) >= 0.8_f32.powi(2) - POSITION_EPSILON
        );
    }
}
