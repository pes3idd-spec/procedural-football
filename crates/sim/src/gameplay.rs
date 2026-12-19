//! Player movement, keyboard kick behavior, formation data, and simple team steering.

use super::{Input, Match, Player, Side};
use glam::Vec3;

impl Match {
    pub(super) fn update_players(&mut self, input: Input) {
        let width = self.settings.field_width;
        let length = self.settings.field_length;
        let ball_pos = self.ball.position;
        let controlled = self.controlled_player;
        let dt = self.settings.fixed_dt;
        for (team_side, team) in [(Side::Home, &mut self.home), (Side::Away, &mut self.away)] {
            for player in team.iter_mut() {
                let target = if team_side == Side::Home && player.id == controlled {
                    let mut move_dir = Vec3::new(input.movement.x, input.movement.y, 0.0);
                    if move_dir.length_squared() > 1.0 {
                        move_dir = move_dir.normalize();
                    }
                    player.position
                        + move_dir * player.speed * if input.sprint { 1.45 } else { 1.0 } * dt
                } else {
                    ai_target(player, ball_pos, length)
                };
                let delta = target - player.position;
                let desired = if delta.length() > 0.15 {
                    delta.normalize() * player.speed
                } else {
                    Vec3::ZERO
                };
                player.velocity = player.velocity.lerp(desired, (8.0 * dt).clamp(0.0, 1.0));
                player.position += player.velocity * dt;
                player.position.x = player
                    .position
                    .x
                    .clamp(-length * 0.5 + 0.5, length * 0.5 - 0.5);
                player.position.y = player
                    .position
                    .y
                    .clamp(-width * 0.5 + 0.5, width * 0.5 - 0.5);
                player.position.z = 0.0;
            }
        }
    }

    pub(super) fn apply_kick(&mut self, input: Input) {
        let idx = self
            .controlled_player
            .min(self.home.len().saturating_sub(1));
        let player = &self.home[idx];
        if player.position.distance(self.ball.position) > 2.2 || self.ball.position.z > 1.6 {
            return;
        }
        if input.shoot {
            let goal = Vec3::new(self.settings.field_length * 0.5, 0.0, 0.9);
            let aim = (goal - self.ball.position).normalize();
            let spread = (self.rng.unit_f32() - 0.5) * 0.10;
            let direction = Vec3::new(aim.x, aim.y + spread, aim.z.max(0.04)).normalize();
            self.ball.velocity = direction * 24.0;
            self.ball.spin = Vec3::Z * input.movement.y.clamp(-1.0, 1.0) * 22.0;
            self.stats.home_shots = self.stats.home_shots.saturating_add(1);
        } else if input.pass {
            let receiver = self
                .home
                .iter()
                .filter(|candidate| candidate.id != idx)
                .min_by(|a, b| {
                    let distance_a = (a.position - player.position).length();
                    let distance_b = (b.position - player.position).length();
                    distance_a.total_cmp(&distance_b)
                });
            let direction = receiver
                .map(|receiver| (receiver.position - player.position).normalize_or_zero())
                .filter(|vector| vector.length_squared() > 0.0)
                .unwrap_or(Vec3::X);
            self.ball.velocity = direction * 13.0 + Vec3::Z * 1.8;
            self.ball.spin = Vec3::Z * input.movement.y.clamp(-1.0, 1.0) * 12.0;
            self.stats.home_passes = self.stats.home_passes.saturating_add(1);
        }
    }
}

pub(super) fn formation(id: usize) -> (f32, f32) {
    match id {
        0 => (-0.88, 0.0),
        1 => (-0.62, -0.76),
        2 => (-0.68, -0.26),
        3 => (-0.68, 0.26),
        4 => (-0.62, 0.76),
        5 => (-0.23, -0.56),
        6 => (-0.28, 0.0),
        7 => (-0.23, 0.56),
        8 => (0.25, -0.55),
        9 => (0.34, 0.0),
        10 => (0.25, 0.55),
        _ => (0.0, 0.0),
    }
}

fn ai_target(player: &Player, ball: Vec3, length: f32) -> Vec3 {
    let is_nearest = (player.position - ball).length() < 19.0;
    if is_nearest {
        let goal_x = length * 0.5 * player.side.sign();
        let goal = Vec3::new(goal_x, 0.0, 0.0);
        let intercept = ball + (goal - ball).normalize_or_zero() * 1.2;
        Vec3::new(intercept.x, intercept.y, 0.0)
    } else {
        let ball_shift = Vec3::new(ball.x * 0.16, ball.y * 0.14, 0.0);
        let mut target = player.home_position + ball_shift;
        target.x += player.side.sign() * 0.5;
        target
    }
}
