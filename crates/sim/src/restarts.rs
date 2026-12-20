//! Deterministic release profiles for awarded set pieces.

use super::referees::{PENALTY_AREA_DEPTH, PENALTY_AREA_HALF_WIDTH};
use super::{Input, Match, RestartKind, RestartState, Side};
use glam::Vec3;

const FREE_KICK_WALL_DISTANCE: f32 = 9.15;
const FREE_KICK_WALL_SPACING: f32 = 1.1;
const THROW_IN_RELEASE_HEIGHT: f32 = 1.95;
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
        if !team
            .iter()
            .any(|player| player.id == owner.player_id && !player.sent_off)
        {
            return;
        }

        let attack_sign = self.attacking_sign(owner.side);
        let (position, direction, horizontal_speed, vertical_speed) = match restart.kind {
            RestartKind::ThrowIn => {
                let inward_y = if restart.position.y >= 0.0 { -1.0 } else { 1.0 };
                let direction = Vec3::new(attack_sign * 0.45, inward_y, 0.0).normalize();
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
                let direction =
                    Vec3::new(attack_sign, input.movement.y.clamp(-1.0, 1.0) * 0.25, 0.0)
                        .normalize();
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
}
