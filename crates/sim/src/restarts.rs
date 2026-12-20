//! Deterministic release profiles for awarded set pieces.

use super::gameplay::GOALKEEPER_POST_CLEARANCE;
use super::possession::PLAYER_BALL_COLLISION_RADIUS;
use super::referees::{PENALTY_AREA_DEPTH, PENALTY_AREA_HALF_WIDTH};
use super::{Input, Match, RestartKind, RestartState, Side};
use glam::Vec3;

const FREE_KICK_WALL_DISTANCE: f32 = 9.15;
const FREE_KICK_WALL_SPACING: f32 = 1.1;
pub(super) const FREE_KICK_WALL_FORMATION_MAX_SPACING: f32 = 1.5;
const FREE_KICK_STAGING_RADIAL_STEP: f32 = 0.25;
const FREE_KICK_STAGING_DIRECTION_COUNT: usize = 32;
const FREE_KICK_STAGING_MAX_DISTANCE: f32 = 32.0;
const THROW_IN_RELEASE_HEIGHT: f32 = 1.95;
const THROW_IN_FOOT_PLACEMENT_TOLERANCE: f32 = 0.12;
const THROW_IN_AI_MIN_RECEIVER_RANGE: f32 = 4.0;
const THROW_IN_AI_MAX_RECEIVER_RANGE: f32 = 18.0;
const THROW_IN_AI_PREFERRED_RECEIVER_RANGE: f32 = 10.0;
const THROW_IN_OPPONENT_CLEARANCE: f32 = 2.0;
const GOAL_KICK_OPPONENT_CLEARANCE: f32 = 0.5;
const CORNER_ARC_RADIUS: f32 = 1.0;
const CORNER_OPPONENT_CLEARANCE: f32 = 9.15;
pub(super) const CORNER_OPPONENT_MIN_FLAGPOST_DISTANCE: f32 =
    CORNER_ARC_RADIUS + CORNER_OPPONENT_CLEARANCE;

impl Match {
    pub(super) fn stage_direct_free_kick_wall(&mut self, awarded_to: Side, position: Vec3) {
        let attack_sign = self.attacking_sign(awarded_to);
        let field_x = self.settings.field_length * 0.5;
        let field_y = self.settings.field_width * 0.5;
        let available_depth = (field_x - position.x * attack_sign - 0.5).max(0.0);
        let wall_distance = FREE_KICK_WALL_DISTANCE.min(available_depth);
        let spacing = FREE_KICK_WALL_SPACING.min(wall_distance);
        let offsets = [-spacing, 0.0, spacing];
        let wall_positions = offsets.map(|offset| {
            let y = (position.y + offset).clamp(-field_y + 0.5, field_y - 0.5);
            let lateral_distance = y - position.y;
            let forward_distance = (wall_distance * wall_distance
                - lateral_distance * lateral_distance)
                .max(0.0)
                .sqrt();
            Vec3::new(
                (position.x + attack_sign * forward_distance).clamp(-field_x + 0.5, field_x - 0.5),
                y,
                0.0,
            )
        });
        let wall_side = awarded_to.opponent();
        let team = if wall_side == Side::Home {
            &mut self.home
        } else {
            &mut self.away
        };
        for (player_id, wall_position) in (1..=3).zip(wall_positions) {
            if let Some(player) = team.iter_mut().find(|player| player.id == player_id) {
                if player.sent_off {
                    continue;
                }
                player.position = wall_position;
                player.velocity = Vec3::ZERO;
            }
        }
    }

    pub(super) fn stage_free_kick_opponents_outside_distance(
        &mut self,
        awarded_to: Side,
        position: Vec3,
    ) {
        let attack_sign = self.attacking_sign(awarded_to);
        let field_x = self.settings.field_length * 0.5;
        let field_y = self.settings.field_width * 0.5;
        let opponent_goal_line_x = attack_sign * field_x;
        let restart_inside_opponent_area = {
            let depth = (opponent_goal_line_x - position.x) * attack_sign;
            (0.0..=PENALTY_AREA_DEPTH).contains(&depth)
                && position.y.abs() <= PENALTY_AREA_HALF_WIDTH
        };
        let is_inside_opponent_area = |point: Vec3| {
            let depth = (opponent_goal_line_x - point.x) * attack_sign;
            (0.0..=PENALTY_AREA_DEPTH).contains(&depth) && point.y.abs() <= PENALTY_AREA_HALF_WIDTH
        };
        let minimum_distance = FREE_KICK_WALL_DISTANCE - 1.0e-4;
        let minimum_distance_squared = minimum_distance * minimum_distance;
        let opponents = if awarded_to == Side::Home {
            &mut self.away
        } else {
            &mut self.home
        };

        for player in opponents.iter_mut().filter(|player| !player.sent_off) {
            let offset = Vec3::new(
                player.position.x - position.x,
                player.position.y - position.y,
                0.0,
            );
            let already_clear = offset.length_squared() >= minimum_distance_squared;
            let inside_area =
                restart_inside_opponent_area && is_inside_opponent_area(player.position);
            let on_own_goal_line_between_posts = !restart_inside_opponent_area
                && (player.position.x - opponent_goal_line_x).abs() <= 0.5
                && player.position.y.abs() <= self.settings.goal_width * 0.5;
            if (already_clear && !inside_area) || on_own_goal_line_between_posts {
                continue;
            }

            let mut staged_position = None;
            let radial_steps = ((FREE_KICK_STAGING_MAX_DISTANCE - FREE_KICK_WALL_DISTANCE)
                / FREE_KICK_STAGING_RADIAL_STEP)
                .ceil() as usize;
            'radius: for step in 0..=radial_steps {
                let radius = FREE_KICK_WALL_DISTANCE + step as f32 * FREE_KICK_STAGING_RADIAL_STEP;
                let mut best_candidate = None;
                for direction_index in 0..FREE_KICK_STAGING_DIRECTION_COUNT {
                    let angle = std::f32::consts::TAU * direction_index as f32
                        / FREE_KICK_STAGING_DIRECTION_COUNT as f32;
                    let candidate = Vec3::new(
                        position.x + radius * angle.cos(),
                        position.y + radius * angle.sin(),
                        0.0,
                    );
                    if candidate.x.abs() > field_x - 0.5
                        || candidate.y.abs() > field_y - 0.5
                        || (restart_inside_opponent_area && is_inside_opponent_area(candidate))
                    {
                        continue;
                    }
                    let candidate_offset =
                        Vec3::new(candidate.x - position.x, candidate.y - position.y, 0.0);
                    if candidate_offset.length_squared() < minimum_distance_squared {
                        continue;
                    }
                    let movement = candidate - player.position;
                    let movement_squared = movement.x * movement.x + movement.y * movement.y;
                    if best_candidate.is_none_or(|(best_movement_squared, _)| {
                        movement_squared < best_movement_squared
                    }) {
                        best_candidate = Some((movement_squared, candidate));
                    }
                }
                if let Some((_, candidate)) = best_candidate {
                    staged_position = Some(candidate);
                    break 'radius;
                }
            }

            if let Some(candidate) = staged_position {
                player.position = candidate;
                player.velocity = Vec3::ZERO;
            }
        }
    }

    pub(super) fn stage_throw_in_opponents_outside_distance(
        &mut self,
        awarded_to: Side,
        position: Vec3,
    ) {
        let restart_point = Vec3::new(position.x, position.y, 0.0);
        let field_x = self.settings.field_length * 0.5 - 0.5;
        let field_y = self.settings.field_width * 0.5 - 0.5;
        let minimum_distance = THROW_IN_OPPONENT_CLEARANCE - 1.0e-4;
        let minimum_distance_squared = minimum_distance * minimum_distance;
        let clearance = THROW_IN_OPPONENT_CLEARANCE;
        let opponents = if awarded_to == Side::Home {
            &mut self.away
        } else {
            &mut self.home
        };

        for player in opponents.iter_mut().filter(|player| !player.sent_off) {
            let offset = Vec3::new(
                player.position.x - restart_point.x,
                player.position.y - restart_point.y,
                0.0,
            );
            if offset.length_squared() >= minimum_distance_squared {
                continue;
            }

            let mut best_candidate = None;
            for direction_index in 0..FREE_KICK_STAGING_DIRECTION_COUNT {
                let angle = std::f32::consts::TAU * direction_index as f32
                    / FREE_KICK_STAGING_DIRECTION_COUNT as f32;
                let candidate = restart_point
                    + Vec3::new(angle.cos() * clearance, angle.sin() * clearance, 0.0);
                if candidate.x.abs() > field_x || candidate.y.abs() > field_y {
                    continue;
                }
                let candidate_offset = Vec3::new(
                    candidate.x - restart_point.x,
                    candidate.y - restart_point.y,
                    0.0,
                );
                if candidate_offset.length_squared() < minimum_distance_squared {
                    continue;
                }
                let movement = candidate - player.position;
                let movement_squared = movement.x * movement.x + movement.y * movement.y;
                if best_candidate.is_none_or(|(best_movement_squared, _)| {
                    movement_squared < best_movement_squared
                }) {
                    best_candidate = Some((movement_squared, candidate));
                }
            }

            if let Some((_, candidate)) = best_candidate {
                player.position = candidate;
                player.velocity = Vec3::ZERO;
            }
        }
    }

    pub(super) fn stage_goal_kick_opponents_outside_penalty_area(&mut self, awarded_to: Side) {
        let goal_direction = -self.attacking_sign(awarded_to);
        let goal_line_x = goal_direction * self.settings.field_length * 0.5;
        let staging_x =
            goal_line_x - goal_direction * (PENALTY_AREA_DEPTH + GOAL_KICK_OPPONENT_CLEARANCE);
        let opponents = if awarded_to == Side::Home {
            &mut self.away
        } else {
            &mut self.home
        };
        for player in opponents.iter_mut().filter(|player| !player.sent_off) {
            let depth = (goal_line_x - player.position.x) * goal_direction;
            if (0.0..=PENALTY_AREA_DEPTH).contains(&depth)
                && player.position.y.abs() <= PENALTY_AREA_HALF_WIDTH
            {
                player.position.x = staging_x;
                player.velocity = Vec3::ZERO;
            }
        }
    }

    /// Detects a player-ball contact that the live-play collision path would record.
    /// Challenges without contact and the no-time-to-leave exception are not modeled.
    pub(super) fn goal_kick_opponent_contacts_ball_before_play(&self, awarded_to: Side) -> bool {
        let goal_direction = -self.attacking_sign(awarded_to);
        let goal_line_x = goal_direction * self.settings.field_length * 0.5;
        let contact_distance = self.ball.radius + PLAYER_BALL_COLLISION_RADIUS;
        let contact_distance_squared = contact_distance * contact_distance;
        let opponents = if awarded_to == Side::Home {
            &self.away
        } else {
            &self.home
        };

        opponents
            .iter()
            .filter(|player| !player.sent_off)
            .any(|player| {
                let depth = (goal_line_x - player.position.x) * goal_direction;
                (0.0..=PENALTY_AREA_DEPTH).contains(&depth)
                    && player.position.y.abs() <= PENALTY_AREA_HALF_WIDTH
                    && player.position.distance_squared(self.ball.position)
                        < contact_distance_squared
            })
    }

    pub(super) fn stage_penalty_goalkeeper_on_line(&mut self, awarded_to: Side) {
        let goal_direction = -self.attacking_sign(awarded_to);
        let goal_line_x = goal_direction * self.settings.field_length * 0.5;
        let lateral_limit = (self.settings.goal_width * 0.5 - GOALKEEPER_POST_CLEARANCE).max(0.0);
        let defending_team = if awarded_to == Side::Home {
            &mut self.away
        } else {
            &mut self.home
        };
        if let Some(goalkeeper) = defending_team
            .iter_mut()
            .find(|player| player.id == 0 && !player.sent_off)
        {
            goalkeeper.position.x = goal_line_x;
            goalkeeper.position.y = goalkeeper.position.y.clamp(-lateral_limit, lateral_limit);
            goalkeeper.position.z = 0.0;
            goalkeeper.velocity = Vec3::ZERO;
        }
    }

    pub(super) fn stage_corner_opponents_outside_arc(&mut self, awarded_to: Side, position: Vec3) {
        let corner = Vec3::new(position.x, position.y, 0.0);
        let minimum_distance_squared = CORNER_OPPONENT_MIN_FLAGPOST_DISTANCE.powi(2);
        let opponents = if awarded_to == Side::Home {
            &mut self.away
        } else {
            &mut self.home
        };
        for player in opponents.iter_mut().filter(|player| !player.sent_off) {
            let offset = Vec3::new(
                player.position.x - corner.x,
                player.position.y - corner.y,
                0.0,
            );
            if offset.length_squared() >= minimum_distance_squared {
                continue;
            }
            let inward = if offset.length_squared() > 1.0e-6 {
                offset.normalize()
            } else {
                Vec3::new(-corner.x.signum(), -corner.y.signum(), 0.0).normalize()
            };
            let staged = corner + inward * CORNER_OPPONENT_MIN_FLAGPOST_DISTANCE;
            player.position = Vec3::new(staged.x, staged.y, 0.0);
            player.velocity = Vec3::ZERO;
        }
    }

    fn direct_free_kick_wall_offence_position(&self, awarded_to: Side) -> Option<Vec3> {
        let (attackers, defenders) = if awarded_to == Side::Home {
            (&self.home, &self.away)
        } else {
            (&self.away, &self.home)
        };
        let wall_positions = [1, 2, 3].map(|player_id| {
            defenders
                .iter()
                .find(|player| player.id == player_id && !player.sent_off)
                .map(|player| player.position)
        });
        let [Some(first), Some(middle), Some(last)] = wall_positions else {
            return None;
        };
        let wall = [first, middle, last];
        let maximum_spacing_squared = FREE_KICK_WALL_FORMATION_MAX_SPACING.powi(2);
        if planar_distance_squared(first, middle) > maximum_spacing_squared
            || planar_distance_squared(middle, last) > maximum_spacing_squared
        {
            return None;
        }

        let minimum_distance_squared = 1.0_f32.powi(2) - 1.0e-4;
        let offender = attackers
            .iter()
            .filter(|player| !player.sent_off)
            .find(|player| {
                planar_distance_squared_to_wall(player.position, wall) < minimum_distance_squared
            })?;
        let field_half_length = self.settings.field_length * 0.5;
        let field_half_width = self.settings.field_width * 0.5;
        Some(Vec3::new(
            offender
                .position
                .x
                .clamp(-field_half_length, field_half_length),
            offender
                .position
                .y
                .clamp(-field_half_width, field_half_width),
            self.ball.radius,
        ))
    }

    pub(super) fn release_pending_restart(&mut self, restart: RestartState, input: Input) {
        let Some(owner) = self
            .possession
            .filter(|owner| owner.side == restart.awarded_to)
        else {
            return;
        };
        let team = if owner.side == Side::Home {
            &self.home
        } else {
            &self.away
        };
        let Some(taker_position) = team
            .iter()
            .find(|player| player.id == owner.player_id && !player.sent_off)
            .map(|player| player.position)
        else {
            return;
        };

        if restart.kind == RestartKind::DirectFreeKick {
            if let Some(position) = self.direct_free_kick_wall_offence_position(restart.awarded_to)
            {
                self.start_dead_ball_restart(
                    RestartKind::IndirectFreeKick,
                    restart.awarded_to.opponent(),
                    position,
                    input,
                );
                return;
            }
        }

        if restart.kind == RestartKind::ThrowIn {
            let field_y = self.settings.field_width * 0.5;
            let on_touchline = restart.position.y.abs() >= field_y - 1.0e-3;
            let inward_sign = -restart.position.y.signum();
            let foot_anchor_inside_distance = (taker_position.y - restart.position.y) * inward_sign;
            if on_touchline && foot_anchor_inside_distance > THROW_IN_FOOT_PLACEMENT_TOLERANCE {
                self.start_dead_ball_restart(
                    RestartKind::ThrowIn,
                    owner.side.opponent(),
                    restart.position,
                    input,
                );
                return;
            }
        }

        let attack_sign = self.attacking_sign(owner.side);
        let (position, direction, horizontal_speed, vertical_speed) = match restart.kind {
            RestartKind::ThrowIn => {
                let inward_y = if restart.position.y >= 0.0 { -1.0 } else { 1.0 };
                let direction = if owner.side == Side::Away {
                    self.away_throw_in_distribution_direction(owner, restart.position, attack_sign)
                } else {
                    Vec3::new(attack_sign * 0.45, inward_y, 0.0).normalize()
                };
                (
                    restart.position + Vec3::Z * THROW_IN_RELEASE_HEIGHT,
                    direction,
                    9.0,
                    5.5,
                )
            }
            RestartKind::Corner => {
                let direction = if owner.side == Side::Away {
                    self.away_corner_distribution_direction(owner, restart.position, attack_sign)
                } else {
                    let field_y = self.settings.field_width * 0.5;
                    let target = Vec3::new(
                        restart.position.x - attack_sign * 10.0,
                        (input.movement.y.clamp(-1.0, 1.0) * 8.0)
                            .clamp(-field_y + 0.5, field_y - 0.5),
                        0.0,
                    );
                    (target - restart.position).normalize_or_zero()
                };
                (restart.position, direction, 18.0, 6.0)
            }
            RestartKind::GoalKick => {
                let direction = if owner.side == Side::Away {
                    self.goal_kick_distribution_direction(owner, restart.position, attack_sign)
                } else {
                    Vec3::new(attack_sign, input.movement.y.clamp(-1.0, 1.0) * 0.35, 0.0)
                        .normalize()
                };
                (restart.position, direction, 24.0, 6.0)
            }
            RestartKind::IndirectFreeKick => {
                let direction =
                    Vec3::new(attack_sign, input.movement.y.clamp(-1.0, 1.0) * 0.25, 0.0)
                        .normalize();
                (restart.position, direction, 11.0, 0.25)
            }
            RestartKind::DirectFreeKick => {
                let direction =
                    Vec3::new(attack_sign, input.movement.y.clamp(-1.0, 1.0) * 0.3, 0.0)
                        .normalize();
                (restart.position, direction, 22.0, 5.0)
            }
            RestartKind::Penalty => {
                let direction = if owner.side == Side::Away {
                    self.away_penalty_kick_direction(restart.position, attack_sign)
                } else {
                    Vec3::new(attack_sign, input.movement.y.clamp(-1.0, 1.0) * 0.25, 0.0)
                        .normalize()
                };
                (restart.position, direction, 27.0, 1.5)
            }
            RestartKind::KickOff => return,
        };

        if direction.length_squared() <= 1.0e-6 {
            return;
        }
        self.ball.position = position;
        self.ball.velocity = direction * horizontal_speed + Vec3::Z * vertical_speed;
        self.ball.spin = Vec3::ZERO;
        self.last_touch = Some(owner);
        self.restart_taker = Some(owner);
        self.restart_taker_since_step = Some(self.steps);
        self.throw_in_handling_restriction =
            (restart.kind == RestartKind::ThrowIn).then_some(owner);
        self.indirect_free_kick_goal_restriction =
            (restart.kind == RestartKind::IndirectFreeKick).then_some(owner);
        self.direct_free_kick_own_goal_restriction =
            (restart.kind == RestartKind::DirectFreeKick).then_some(owner);
        self.corner_own_goal_restriction = (restart.kind == RestartKind::Corner).then_some(owner);
        self.goal_kick_own_goal_restriction =
            (restart.kind == RestartKind::GoalKick).then_some(owner);
        self.kickoff_taker = None;
        self.possession = None;
        self.pending_pass = None;
        self.pending_restart = None;
        self.kick_controller.cancel_for_dead_ball(input);
        if restart.kind == RestartKind::Penalty {
            self.arm_goalkeeper_dive_response(restart.awarded_to.opponent());
        }
    }

    fn away_throw_in_distribution_direction(
        &self,
        owner: super::Possession,
        from: Vec3,
        attack_sign: f32,
    ) -> Vec3 {
        let (team, opposition) = match owner.side {
            Side::Home => (&self.home, &self.away),
            Side::Away => (&self.away, &self.home),
        };
        let field_y = self.settings.field_width * 0.5;
        let inward_sign = -from.y.signum();
        let receiver = team
            .iter()
            .filter(|player| player.id != owner.player_id && !player.sent_off)
            .filter_map(|candidate| {
                let planar = Vec3::new(
                    candidate.position.x - from.x,
                    candidate.position.y - from.y,
                    0.0,
                );
                let distance = planar.length();
                let infield_depth = planar.y * inward_sign;
                if !(THROW_IN_AI_MIN_RECEIVER_RANGE..=THROW_IN_AI_MAX_RECEIVER_RANGE)
                    .contains(&distance)
                    || infield_depth < 1.5
                    || candidate.position.y.abs() > field_y - 0.5
                {
                    return None;
                }
                let nearest_defender = opposition
                    .iter()
                    .filter(|player| !player.sent_off)
                    .map(|player| {
                        let delta = player.position - candidate.position;
                        Vec3::new(delta.x, delta.y, 0.0).length()
                    })
                    .fold(20.0_f32, f32::min);
                let space_fit = (nearest_defender / 12.0).clamp(0.0, 1.0);
                let range_fit = (1.0
                    - ((distance - THROW_IN_AI_PREFERRED_RECEIVER_RANGE)
                        / THROW_IN_AI_MAX_RECEIVER_RANGE)
                        .abs())
                .clamp(0.0, 1.0);
                let forward_fit = (planar.x * attack_sign / distance).clamp(-1.0, 1.0);
                Some((
                    space_fit * 3.0 + range_fit * 2.0 + forward_fit * 0.25,
                    candidate,
                ))
            })
            .max_by(|(score_a, player_a), (score_b, player_b)| {
                score_a
                    .total_cmp(score_b)
                    .then_with(|| player_b.id.cmp(&player_a.id))
            })
            .map(|(_, player)| player);

        let fallback = Vec3::new(attack_sign * 0.45, inward_sign, 0.0).normalize_or_zero();
        let Some(receiver) = receiver else {
            return fallback;
        };
        let predicted_target = receiver.position + receiver.velocity * 0.4;
        let direction = Vec3::new(
            predicted_target.x - from.x,
            predicted_target.y - from.y,
            0.0,
        )
        .normalize_or_zero();
        if direction.length_squared() > 1.0e-6 {
            direction
        } else {
            fallback
        }
    }

    fn away_corner_distribution_direction(
        &self,
        owner: super::Possession,
        from: Vec3,
        attack_sign: f32,
    ) -> Vec3 {
        let (team, opposition) = match owner.side {
            Side::Home => (&self.home, &self.away),
            Side::Away => (&self.away, &self.home),
        };
        let goal_line_x = attack_sign * self.settings.field_length * 0.5;
        let receiver = team
            .iter()
            .filter(|player| player.id != owner.player_id && !player.sent_off)
            .filter_map(|candidate| {
                let planar = Vec3::new(
                    candidate.position.x - from.x,
                    candidate.position.y - from.y,
                    0.0,
                );
                let distance = planar.length();
                let goal_depth = (goal_line_x - candidate.position.x) * attack_sign;
                if !(6.0..=36.0).contains(&distance)
                    || !(2.0..=22.0).contains(&goal_depth)
                    || !(0.0..=20.15).contains(&candidate.position.y.abs())
                {
                    return None;
                }
                let nearest_defender = opposition
                    .iter()
                    .filter(|player| !player.sent_off)
                    .map(|player| {
                        let delta = player.position - candidate.position;
                        Vec3::new(delta.x, delta.y, 0.0).length()
                    })
                    .fold(20.0_f32, f32::min);
                let space_fit = (nearest_defender / 12.0).clamp(0.0, 1.0);
                let goal_fit = (1.0 - ((goal_depth - 9.0).abs() / 20.0)).clamp(0.0, 1.0);
                let range_fit = (1.0 - ((distance - 20.0).abs() / 20.0)).clamp(0.0, 1.0);
                Some((space_fit * 3.0 + goal_fit + range_fit * 0.5, candidate))
            })
            .max_by(|(score_a, player_a), (score_b, player_b)| {
                score_a
                    .total_cmp(score_b)
                    .then_with(|| player_b.id.cmp(&player_a.id))
            })
            .map(|(_, player)| player);

        let fallback_target = Vec3::new(from.x - attack_sign * 10.0, 0.0, 0.0);
        let fallback = (fallback_target - from).normalize_or_zero();
        let Some(receiver) = receiver else {
            return fallback;
        };
        let predicted_target = receiver.position + receiver.velocity * 0.4;
        let direction = Vec3::new(
            predicted_target.x - from.x,
            predicted_target.y - from.y,
            0.0,
        )
        .normalize_or_zero();
        if direction.length_squared() > 1.0e-6 {
            direction
        } else {
            fallback
        }
    }

    fn goal_kick_distribution_direction(
        &self,
        owner: super::Possession,
        from: Vec3,
        attack_sign: f32,
    ) -> Vec3 {
        let (team, opposition) = match owner.side {
            Side::Home => (&self.home, &self.away),
            Side::Away => (&self.away, &self.home),
        };
        let receiver = team
            .iter()
            .filter(|player| player.id != owner.player_id && !player.sent_off)
            .filter_map(|candidate| {
                let planar = Vec3::new(
                    candidate.position.x - from.x,
                    candidate.position.y - from.y,
                    0.0,
                );
                let distance = planar.length();
                let progress = planar.x * attack_sign;
                if !(8.0..=40.0).contains(&distance) || progress <= 0.0 {
                    return None;
                }
                let nearest_defender = opposition
                    .iter()
                    .filter(|player| !player.sent_off)
                    .map(|player| {
                        let delta = player.position - candidate.position;
                        Vec3::new(delta.x, delta.y, 0.0).length()
                    })
                    .fold(20.0_f32, f32::min);
                let range_fit = 1.0 - ((distance - 26.0).abs() / 26.0).min(1.0);
                let space_fit = (nearest_defender / 20.0).clamp(0.0, 1.0);
                let forward_fit = (progress / distance).clamp(0.0, 1.0);
                Some((range_fit * 3.0 + space_fit * 2.0 + forward_fit, candidate))
            })
            .max_by(|(score_a, player_a), (score_b, player_b)| {
                score_a
                    .total_cmp(score_b)
                    .then_with(|| player_a.id.cmp(&player_b.id))
            })
            .map(|(_, player)| player);
        let Some(receiver) = receiver else {
            return Vec3::X * attack_sign;
        };
        let predicted_target = receiver.position + receiver.velocity * 0.6;
        let direction = Vec3::new(
            predicted_target.x - from.x,
            predicted_target.y - from.y,
            0.0,
        )
        .normalize_or_zero();
        if direction.length_squared() > 1.0e-6 {
            direction
        } else {
            Vec3::X * attack_sign
        }
    }

    fn away_penalty_kick_direction(&self, from: Vec3, attack_sign: f32) -> Vec3 {
        let goalkeeper_y = self
            .home
            .iter()
            .find(|player| player.id == 0 && !player.sent_off)
            .map_or(0.0, |goalkeeper| goalkeeper.position.y);
        let target_side = if goalkeeper_y > 0.0 { -1.0 } else { 1.0 };
        let half_goal_width = self.settings.goal_width * 0.5;
        let target_offset = (half_goal_width * 0.5).min((half_goal_width - 0.5).max(0.0));
        let target = Vec3::new(
            attack_sign * self.settings.field_length * 0.5,
            target_side * target_offset,
            0.0,
        );
        Vec3::new(target.x - from.x, target.y - from.y, 0.0).normalize_or_zero()
    }
}

fn planar_distance_squared(first: Vec3, second: Vec3) -> f32 {
    let offset = Vec3::new(first.x - second.x, first.y - second.y, 0.0);
    offset.length_squared()
}

fn planar_distance_squared_to_segment(point: Vec3, start: Vec3, end: Vec3) -> f32 {
    let segment = Vec3::new(end.x - start.x, end.y - start.y, 0.0);
    let segment_length_squared = segment.length_squared();
    let projection = if segment_length_squared > 1.0e-6 {
        let offset = Vec3::new(point.x - start.x, point.y - start.y, 0.0);
        (offset.dot(segment) / segment_length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let closest = start + segment * projection;
    planar_distance_squared(point, closest)
}

pub(super) fn planar_distance_squared_to_wall(point: Vec3, wall: [Vec3; 3]) -> f32 {
    planar_distance_squared_to_segment(point, wall[0], wall[1])
        .min(planar_distance_squared_to_segment(point, wall[1], wall[2]))
}
