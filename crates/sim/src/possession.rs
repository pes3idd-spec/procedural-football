//! Ball control, receiving, dribbling attachment, and player contact resolution.

use super::referees::{PENALTY_AREA_DEPTH, PENALTY_AREA_HALF_WIDTH};
use super::{Input, Match, Possession, RestartKind, Side};
use glam::Vec3;

const CONTROL_RADIUS: f32 = 0.92;
const CONTROL_HEIGHT: f32 = 0.72;
const MAX_CONTROL_RELATIVE_SPEED: f32 = 12.5;
const DRIBBLE_OFFSET: f32 = 0.58;
pub(super) const PLAYER_BALL_COLLISION_RADIUS: f32 = 0.42;
const GOALKEEPER_CATCH_RADIUS: f32 = 1.25;
const GOALKEEPER_CATCH_MAX_BALL_SPEED: f32 = 4.0;
const GOALKEEPER_CATCH_MAX_BALL_HEIGHT: f32 = 0.72;
const GOALKEEPER_HIGH_CATCH_MAX_BALL_SPEED: f32 = 8.0;
const GOALKEEPER_HIGH_CATCH_MAX_BALL_HEIGHT: f32 = 2.1;
const GOALKEEPER_HIGH_CATCH_PLANAR_RADIUS: f32 = 1.25;
const GOALKEEPER_HAND_CONTROL_SECONDS: f64 = 8.0;
const GOALKEEPER_DISTRIBUTION_DELAY_SECONDS: f32 = 0.5;
const GOALKEEPER_HELD_BALL_HEIGHT: f32 = 1.6;
const GOALKEEPER_DISTRIBUTION_HORIZONTAL_SPEED: f32 = 16.0;
const GOALKEEPER_DISTRIBUTION_VERTICAL_SPEED: f32 = 4.5;

impl Match {
    /// Returns the visible whole-second hand-control countdown during its final five seconds.
    pub fn goalkeeper_hand_control_countdown_seconds(&self) -> Option<u8> {
        let ticks = self.goalkeeper_hand_control_ticks?;
        let remaining =
            GOALKEEPER_HAND_CONTROL_SECONDS - ticks as f64 * f64::from(self.settings.fixed_dt);
        if !remaining.is_finite() || remaining <= 0.0 || remaining > 5.0 {
            return None;
        }
        Some(remaining.ceil() as u8)
    }

    pub(super) fn sync_possession_ball(&mut self) {
        let Some(owner) = self.possession else {
            return;
        };
        let player_state = match owner.side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        }
        .iter()
        .find(|player| player.id == owner.player_id && !player.sent_off)
        .map(|player| (player.position, player.velocity));
        let Some((position, velocity)) = player_state else {
            self.possession = None;
            self.goalkeeper_hand_control_ticks = None;
            return;
        };
        if owner.player_id == 0 && self.goalkeeper_hand_control_ticks.is_some() {
            self.ball.position = position + Vec3::Z * GOALKEEPER_HELD_BALL_HEIGHT;
            self.ball.velocity = Vec3::ZERO;
            self.ball.spin = Vec3::ZERO;
            return;
        }
        let planar_velocity = Vec3::new(velocity.x, velocity.y, 0.0);
        let direction = if planar_velocity.length_squared() > 0.04 {
            planar_velocity.normalize()
        } else {
            Vec3::new(self.attacking_sign(owner.side), 0.0, 0.0)
        };
        self.ball.position = position + direction * DRIBBLE_OFFSET + Vec3::Z * self.ball.radius;
        self.ball.velocity = planar_velocity * 0.55;
        self.ball.spin *= 0.55;
    }

    pub(super) fn resolve_player_ball_collisions(&mut self, input: Input) {
        if self.restart.is_some()
            || self.pending_restart.is_some()
            || self.goal_pause > 0
            || self.phase == super::MatchPhase::Finished
        {
            return;
        }
        if self.possession.is_some() {
            self.sync_possession_ball();
            if self.possession.is_some() {
                return;
            }
        }

        if self.ball.position.z > CONTROL_HEIGHT {
            let ball_position = self.ball.position;
            let ball_velocity = self.ball.velocity;
            if let Some((_, receiver)) =
                self.goalkeeper_high_catch_candidate(ball_position, ball_velocity)
            {
                if !self.goalkeeper_inside_own_penalty_area(receiver.side, ball_position) {
                    self.award_goalkeeper_outside_area_handling(receiver, ball_position, input);
                    return;
                }
                self.set_possession(receiver, input, true);
                self.begin_goalkeeper_hand_control(receiver);
                self.sync_possession_ball();
                return;
            }
        }

        if self.ball.position.z <= CONTROL_HEIGHT {
            let ball_position = self.ball.position;
            let ball_velocity = self.ball.velocity;
            let pass_origin = self.pending_pass;
            let receiver = self
                .home
                .iter()
                .chain(self.away.iter())
                .filter(|player| !player.sent_off)
                .filter_map(|player| {
                    let offset = ball_position - player.position;
                    let distance = offset.length();
                    let relative_speed = (ball_velocity - player.velocity).length();
                    let is_recent_passer = pass_origin.is_some_and(|pass| {
                        pass.side == player.side && pass.player_id == player.id && distance < 1.5
                    });
                    if distance > CONTROL_RADIUS
                        || relative_speed > MAX_CONTROL_RELATIVE_SPEED
                        || is_recent_passer
                    {
                        return None;
                    }
                    Some((
                        distance,
                        Possession {
                            side: player.side,
                            player_id: player.id,
                        },
                    ))
                })
                .min_by(|(distance_a, owner_a), (distance_b, owner_b)| {
                    distance_a
                        .total_cmp(distance_b)
                        .then_with(|| owner_a.side.index().cmp(&owner_b.side.index()))
                        .then_with(|| owner_a.player_id.cmp(&owner_b.player_id))
                });
            let keeper_receiver = self.goalkeeper_catch_candidate(ball_position, ball_velocity);
            let receiver = receiver
                .map(|(distance, owner)| (distance, owner, false))
                .into_iter()
                .chain(keeper_receiver.map(|(distance, owner)| (distance, owner, true)))
                .min_by(
                    |(distance_a, owner_a, keeper_catch_a),
                     (distance_b, owner_b, keeper_catch_b)| {
                        distance_a
                            .total_cmp(distance_b)
                            .then_with(|| owner_a.side.index().cmp(&owner_b.side.index()))
                            .then_with(|| owner_a.player_id.cmp(&owner_b.player_id))
                            .then_with(|| keeper_catch_a.cmp(keeper_catch_b))
                    },
                )
                .map(|(_, owner, is_goalkeeper_catch)| (owner, is_goalkeeper_catch));
            if let Some((receiver, is_goalkeeper_catch)) = receiver {
                if is_goalkeeper_catch
                    && !self.goalkeeper_inside_own_penalty_area(receiver.side, ball_position)
                {
                    self.award_goalkeeper_outside_area_handling(receiver, ball_position, input);
                    return;
                }
                self.set_possession(receiver, input, is_goalkeeper_catch);
                if is_goalkeeper_catch {
                    self.begin_goalkeeper_hand_control(receiver);
                }
                self.sync_possession_ball();
                return;
            }
        }

        let total_players = self.home.len() + self.away.len();
        for player_index in 0..total_players {
            let (side, player_id, player_position) = if player_index < self.home.len() {
                let player = &self.home[player_index];
                if player.sent_off {
                    continue;
                }
                (player.side, player.id, player.position)
            } else {
                let player = &self.away[player_index - self.home.len()];
                if player.sent_off {
                    continue;
                }
                (player.side, player.id, player.position)
            };
            let offset = self.ball.position - player_position;
            let distance = offset.length();
            let minimum = self.ball.radius + PLAYER_BALL_COLLISION_RADIUS;
            if distance < minimum && distance > 1.0e-5 && self.ball.position.z < 1.6 {
                let normal = offset / distance;
                let touch = Possession { side, player_id };
                if self.record_live_ball_touch(touch, input) {
                    return;
                }
                if self.is_offside_candidate(touch) {
                    self.call_offside(touch, player_position, input);
                    return;
                }
                // A non-controlling body contact is modeled as a deflection,
                // so the original pass-time offside window remains active.
                self.ball.position = player_position + normal * minimum;
                let inward = self.ball.velocity.dot(normal);
                if inward < 0.0 {
                    self.ball.velocity -= normal * (1.35 * inward);
                }
            }
        }
        self.ball.position.z = self.ball.position.z.max(self.ball.radius);
    }

    fn goalkeeper_catch_candidate(
        &self,
        ball_position: Vec3,
        ball_velocity: Vec3,
    ) -> Option<(f32, Possession)> {
        if ball_position.z < self.ball.radius
            || ball_position.z > GOALKEEPER_CATCH_MAX_BALL_HEIGHT
            || ball_velocity.length_squared()
                > GOALKEEPER_CATCH_MAX_BALL_SPEED * GOALKEEPER_CATCH_MAX_BALL_SPEED
        {
            return None;
        }
        self.home
            .iter()
            .chain(self.away.iter())
            .filter(|player| player.id == 0 && !player.sent_off)
            .filter_map(|keeper| {
                let distance = keeper.position.distance(ball_position);
                (distance <= GOALKEEPER_CATCH_RADIUS).then_some((
                    distance,
                    Possession {
                        side: keeper.side,
                        player_id: keeper.id,
                    },
                ))
            })
            .min_by(|(distance_a, owner_a), (distance_b, owner_b)| {
                distance_a
                    .total_cmp(distance_b)
                    .then_with(|| owner_a.side.index().cmp(&owner_b.side.index()))
                    .then_with(|| owner_a.player_id.cmp(&owner_b.player_id))
            })
    }

    fn goalkeeper_high_catch_candidate(
        &self,
        ball_position: Vec3,
        ball_velocity: Vec3,
    ) -> Option<(f32, Possession)> {
        if ball_position.z <= CONTROL_HEIGHT
            || ball_position.z > GOALKEEPER_HIGH_CATCH_MAX_BALL_HEIGHT
            || ball_velocity.length_squared()
                > GOALKEEPER_HIGH_CATCH_MAX_BALL_SPEED * GOALKEEPER_HIGH_CATCH_MAX_BALL_SPEED
        {
            return None;
        }
        self.home
            .iter()
            .chain(self.away.iter())
            .filter(|player| player.id == 0 && !player.sent_off)
            .filter_map(|keeper| {
                let offset = ball_position - keeper.position;
                let planar_distance = Vec3::new(offset.x, offset.y, 0.0).length();
                (planar_distance <= GOALKEEPER_HIGH_CATCH_PLANAR_RADIUS).then_some((
                    planar_distance,
                    Possession {
                        side: keeper.side,
                        player_id: keeper.id,
                    },
                ))
            })
            .min_by(|(distance_a, owner_a), (distance_b, owner_b)| {
                distance_a
                    .total_cmp(distance_b)
                    .then_with(|| owner_a.side.index().cmp(&owner_b.side.index()))
                    .then_with(|| owner_a.player_id.cmp(&owner_b.player_id))
            })
    }

    fn begin_goalkeeper_hand_control(&mut self, owner: Possession) {
        if owner.player_id != 0 || self.possession != Some(owner) {
            return;
        }
        if self.goalkeeper_inside_own_penalty_area(owner.side, self.ball.position) {
            self.goalkeeper_hand_control_ticks = Some(0);
        }
    }

    fn goalkeeper_inside_own_penalty_area(&self, side: Side, position: Vec3) -> bool {
        let goal_direction = -self.attacking_sign(side);
        let goal_line_x = goal_direction * self.settings.field_length * 0.5;
        let depth = (goal_line_x - position.x) * goal_direction;
        (0.0..=PENALTY_AREA_DEPTH).contains(&depth) && position.y.abs() <= PENALTY_AREA_HALF_WIDTH
    }

    fn award_goalkeeper_outside_area_handling(
        &mut self,
        keeper: Possession,
        contact_position: Vec3,
        input: Input,
    ) {
        self.last_touch = Some(keeper);
        let field_half_length = self.settings.field_length * 0.5;
        let field_half_width = self.settings.field_width * 0.5;
        let restart_position = Vec3::new(
            contact_position.x.clamp(
                -field_half_length + self.ball.radius,
                field_half_length - self.ball.radius,
            ),
            contact_position.y.clamp(
                -field_half_width + self.ball.radius,
                field_half_width - self.ball.radius,
            ),
            self.ball.radius,
        );
        self.start_dead_ball_restart(
            RestartKind::DirectFreeKick,
            keeper.side.opponent(),
            restart_position,
            input,
        );
    }

    pub(super) fn advance_goalkeeper_hand_control(&mut self, input: Input) -> bool {
        let Some(ticks) = self.goalkeeper_hand_control_ticks else {
            return false;
        };
        if !matches!(
            self.phase,
            super::MatchPhase::FirstHalf | super::MatchPhase::SecondHalf
        ) || self.restart.is_some()
            || self.pending_restart.is_some()
            || self.goal_pause > 0
        {
            self.goalkeeper_hand_control_ticks = None;
            return false;
        }
        let Some(owner) = self.possession.filter(|owner| owner.player_id == 0) else {
            self.goalkeeper_hand_control_ticks = None;
            return false;
        };
        let keeper_position = match owner.side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        }
        .iter()
        .find(|player| player.id == owner.player_id && !player.sent_off)
        .map(|player| player.position);
        let Some(keeper_position) = keeper_position else {
            self.goalkeeper_hand_control_ticks = None;
            return false;
        };
        let contact_position = self.ball.position;
        if !self.goalkeeper_inside_own_penalty_area(owner.side, contact_position) {
            self.award_goalkeeper_outside_area_handling(owner, contact_position, input);
            return true;
        }

        let next_ticks = ticks.saturating_add(1);
        let exact_limit = GOALKEEPER_HAND_CONTROL_SECONDS / f64::from(self.settings.fixed_dt);
        let nearest_integer = exact_limit.round();
        let allowed_ticks = (if (exact_limit - nearest_integer).abs() <= exact_limit.abs() * 1.0e-6
        {
            nearest_integer
        } else {
            exact_limit.floor()
        }) as u64;
        if next_ticks > allowed_ticks {
            let field_x = self.settings.field_length * 0.5;
            let field_y = self.settings.field_width * 0.5;
            let goal_direction = -self.attacking_sign(owner.side);
            let corner_y = if keeper_position.y >= 0.0 {
                field_y
            } else {
                -field_y
            };
            self.start_dead_ball_restart(
                RestartKind::Corner,
                owner.side.opponent(),
                Vec3::new(goal_direction * field_x, corner_y, self.ball.radius),
                input,
            );
            return true;
        }
        let distribution_ticks =
            (GOALKEEPER_DISTRIBUTION_DELAY_SECONDS / self.settings.fixed_dt).ceil() as u64;
        let user_controls_home_keeper =
            owner.side == Side::Home && self.controlled_player == owner.player_id;
        if next_ticks >= distribution_ticks && !user_controls_home_keeper {
            self.ball.position = keeper_position + Vec3::Z * GOALKEEPER_HELD_BALL_HEIGHT;
            self.apply_kick(
                owner.side,
                owner.player_id,
                super::gameplay::KickAction::Pass,
                Input::default(),
            );
            if self
                .pending_pass
                .is_some_and(|pass| pass.side == owner.side && pass.player_id == owner.player_id)
            {
                let direction =
                    Vec3::new(self.ball.velocity.x, self.ball.velocity.y, 0.0).normalize_or_zero();
                self.ball.velocity = direction * GOALKEEPER_DISTRIBUTION_HORIZONTAL_SPEED
                    + Vec3::Z * GOALKEEPER_DISTRIBUTION_VERTICAL_SPEED;
                self.ball.spin = Vec3::ZERO;
            }
            return self.restart.is_some() || self.pending_restart.is_some();
        }
        self.goalkeeper_hand_control_ticks = Some(next_ticks);
        false
    }

    fn set_possession(&mut self, owner: Possession, input: Input, is_goalkeeper_catch: bool) {
        self.goalkeeper_hand_control_ticks = None;
        if is_goalkeeper_catch
            && owner.player_id == 0
            && (self.pending_pass.is_some_and(|pass| {
                pass.side == owner.side
                    && self.last_touch
                        == Some(Possession {
                            side: pass.side,
                            player_id: pass.player_id,
                        })
            }) || self
                .throw_in_handling_restriction
                .is_some_and(|taker| taker.side == owner.side))
        {
            self.last_touch = Some(owner);
            let field_x = self.settings.field_length * 0.5;
            let field_y = self.settings.field_width * 0.5;
            let restart_position = Vec3::new(
                self.ball.position.x.clamp(-field_x + 0.5, field_x - 0.5),
                self.ball.position.y.clamp(-field_y + 0.5, field_y - 0.5),
                self.ball.radius,
            );
            self.start_dead_ball_restart(
                RestartKind::IndirectFreeKick,
                owner.side.opponent(),
                restart_position,
                input,
            );
            return;
        }
        if self.record_live_ball_touch(owner, input) {
            return;
        }
        if self.is_offside_candidate(owner) {
            let position = match owner.side {
                Side::Home => &self.home,
                Side::Away => &self.away,
            }
            .iter()
            .find(|player| player.id == owner.player_id)
            .map(|player| player.position)
            .unwrap_or(self.ball.position);
            self.call_offside(owner, position, input);
            return;
        }
        self.offside_candidates = [0; 2];
        if let Some(pass) = self.pending_pass.take() {
            if pass.side == owner.side && pass.player_id != owner.player_id {
                match pass.side {
                    Side::Home => {
                        self.stats.home_passes = self.stats.home_passes.saturating_add(1);
                    }
                    Side::Away => {
                        self.stats.away_passes = self.stats.away_passes.saturating_add(1);
                    }
                }
            }
        }
        self.possession = Some(owner);
        self.ball.velocity *= 0.18;
        self.ball.spin *= 0.35;
    }

    pub(super) fn record_live_ball_touch(&mut self, touch: Possession, input: Input) -> bool {
        let team = if touch.side == Side::Home {
            &self.home
        } else {
            &self.away
        };
        if team
            .iter()
            .any(|player| player.id == touch.player_id && player.sent_off)
        {
            return true;
        }
        if self
            .throw_in_handling_restriction
            .is_some_and(|taker| taker != touch)
        {
            self.throw_in_handling_restriction = None;
        }
        if self
            .indirect_free_kick_goal_restriction
            .is_some_and(|taker| taker != touch)
        {
            self.indirect_free_kick_goal_restriction = None;
        }
        if self
            .direct_free_kick_own_goal_restriction
            .is_some_and(|taker| taker != touch)
        {
            self.direct_free_kick_own_goal_restriction = None;
        }
        if self
            .corner_own_goal_restriction
            .is_some_and(|taker| taker != touch)
        {
            self.corner_own_goal_restriction = None;
        }
        if self
            .goal_kick_own_goal_restriction
            .is_some_and(|taker| taker != touch)
        {
            self.goal_kick_own_goal_restriction = None;
        }
        if self
            .kickoff_own_goal_restriction
            .is_some_and(|taker| taker != touch)
        {
            self.kickoff_own_goal_restriction = None;
        }
        if let Some(kickoff_taker) = self.kickoff_taker.take() {
            if kickoff_taker == touch {
                self.kickoff_own_goal_restriction = Some(touch);
                self.restart_taker = Some(touch);
                self.restart_taker_since_step = Some(self.steps);
                self.last_touch = Some(touch);
                return false;
            }
            self.restart_taker = None;
            self.restart_taker_since_step = None;
        }
        if self.restart_taker == Some(touch) {
            if self.restart_taker_since_step == Some(self.steps) {
                self.last_touch = Some(touch);
                return false;
            }
            self.last_touch = Some(touch);
            let field_x = self.settings.field_length * 0.5;
            let field_y = self.settings.field_width * 0.5;
            let restart_position = Vec3::new(
                self.ball.position.x.clamp(-field_x + 0.5, field_x - 0.5),
                self.ball.position.y.clamp(-field_y + 0.5, field_y - 0.5),
                self.ball.radius,
            );
            self.start_dead_ball_restart(
                RestartKind::IndirectFreeKick,
                touch.side.opponent(),
                restart_position,
                input,
            );
            return true;
        }
        self.restart_taker = None;
        self.restart_taker_since_step = None;
        self.last_touch = Some(touch);
        false
    }

    pub(super) fn call_offside_at_boundary(&mut self, crossing: Vec3, input: Input) -> bool {
        let candidate = self
            .home
            .iter()
            .chain(self.away.iter())
            .filter(|player| !player.sent_off)
            .filter_map(|player| {
                let owner = Possession {
                    side: player.side,
                    player_id: player.id,
                };
                if !self.is_offside_candidate(owner) {
                    return None;
                }
                let distance = player.position.distance(crossing);
                let relative_speed = (self.ball.velocity - player.velocity).length();
                let can_control = crossing.z <= CONTROL_HEIGHT
                    && distance <= CONTROL_RADIUS
                    && relative_speed <= MAX_CONTROL_RELATIVE_SPEED;
                let physical_contact =
                    crossing.z < 1.6 && distance <= self.ball.radius + PLAYER_BALL_COLLISION_RADIUS;
                (can_control || physical_contact).then_some((distance, owner, player.position))
            })
            .min_by(|(distance_a, owner_a, _), (distance_b, owner_b, _)| {
                distance_a
                    .total_cmp(distance_b)
                    .then_with(|| owner_a.side.index().cmp(&owner_b.side.index()))
                    .then_with(|| owner_a.player_id.cmp(&owner_b.player_id))
            });
        if let Some((_, owner, position)) = candidate {
            self.call_offside(owner, position, input);
            true
        } else {
            false
        }
    }
}
