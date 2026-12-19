//! Deterministic release profiles for awarded set pieces.

use super::{Input, Match, RestartKind, RestartState, Side};
use glam::Vec3;

const FREE_KICK_WALL_DISTANCE: f32 = 9.15;
const FREE_KICK_WALL_SPACING: f32 = 1.1;
const THROW_IN_RELEASE_HEIGHT: f32 = 1.95;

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
                let field_y = self.settings.field_width * 0.5;
                let target = Vec3::new(
                    restart.position.x - attack_sign * 10.0,
                    (input.movement.y.clamp(-1.0, 1.0) * 8.0).clamp(-field_y + 0.5, field_y - 0.5),
                    0.0,
                );
                let direction = (target - restart.position).normalize_or_zero();
                (restart.position, direction, 18.0, 6.0)
            }
            RestartKind::GoalKick => {
                let direction =
                    Vec3::new(attack_sign, input.movement.y.clamp(-1.0, 1.0) * 0.35, 0.0)
                        .normalize();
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
        self.kickoff_taker = None;
        self.possession = None;
        self.pending_pass = None;
        self.pending_restart = None;
        self.kick_controller.cancel_for_dead_ball(input);
    }
}
