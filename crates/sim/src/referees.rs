//! Tackle contests and narrow deterministic foul decisions.

use super::{Input, Match, PendingAdvantage, Possession, RestartKind, Side};
use glam::Vec3;

const STANDING_TACKLE_REACH: f32 = 1.2;
const SLIDE_TACKLE_REACH: f32 = 1.6;
const SLIDE_BALL_REACH: f32 = 0.9;
pub(super) const PENALTY_AREA_DEPTH: f32 = 16.5;
pub(super) const PENALTY_AREA_HALF_WIDTH: f32 = 20.15;
const ADVANTAGE_DURATION_TICKS: u16 = 120;
const PERSISTENT_FOUL_CAUTION_THRESHOLD: u8 = 3;
const DOGSO_MAX_GOAL_DISTANCE: f32 = 22.0;
const DOGSO_MIN_GOALWARD_SPEED: f32 = 0.25;
const DOGSO_MAX_OFFENDER_ADVANCE: f32 = 0.5;
const DOGSO_DEFENDER_CORRIDOR_HALF_WIDTH: f32 = 3.0;

impl Match {
    pub(super) fn resolve_tackle(
        &mut self,
        tackle_edge: bool,
        slide_tackle_edge: bool,
        input: Input,
    ) -> bool {
        if !tackle_edge && !slide_tackle_edge {
            return false;
        }
        let Some(carrier) = self.possession.filter(|owner| {
            owner.side == Side::Away
                && self
                    .away
                    .iter()
                    .any(|player| player.id == owner.player_id && !player.sent_off)
        }) else {
            return false;
        };
        let Some(tackler) = self
            .home
            .get(self.controlled_player)
            .filter(|player| !player.sent_off)
        else {
            return false;
        };
        let tackler = Possession {
            side: Side::Home,
            player_id: tackler.id,
        };
        self.resolve_tackle_attempt(tackler, carrier, slide_tackle_edge, input)
    }

    pub(super) fn resolve_away_ai_tackle(&mut self, input: Input) -> bool {
        if self.pending_advantage.is_some() {
            return false;
        }
        let Some(carrier) = self.possession.filter(|owner| {
            owner.side == Side::Home
                && self
                    .home
                    .iter()
                    .any(|player| player.id == owner.player_id && !player.sent_off)
        }) else {
            return false;
        };
        let Some(carrier_position) = self
            .home
            .iter()
            .find(|player| player.id == carrier.player_id && !player.sent_off)
            .map(|player| player.position)
        else {
            return false;
        };
        let standing_reach_squared = STANDING_TACKLE_REACH * STANDING_TACKLE_REACH;
        let slide_reach_squared = SLIDE_TACKLE_REACH * SLIDE_TACKLE_REACH;
        let Some((tackler_id, slide_tackle)) = self
            .away
            .iter()
            .filter(|player| player.id != 0 && !player.sent_off)
            .filter_map(|player| {
                let distance_squared = carrier_position.distance_squared(player.position);
                (distance_squared <= slide_reach_squared).then_some((distance_squared, player.id))
            })
            .min_by(|(distance_a, id_a), (distance_b, id_b)| {
                distance_a
                    .total_cmp(distance_b)
                    .then_with(|| id_a.cmp(id_b))
            })
            .map(|(distance_squared, player_id)| {
                (player_id, distance_squared > standing_reach_squared)
            })
        else {
            return false;
        };
        let tackler = Possession {
            side: Side::Away,
            player_id: tackler_id,
        };
        self.resolve_tackle_attempt(tackler, carrier, slide_tackle, input)
    }

    fn resolve_tackle_attempt(
        &mut self,
        tackler: Possession,
        carrier: Possession,
        slide_tackle: bool,
        input: Input,
    ) -> bool {
        let carrier_team = match carrier.side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        };
        let tackler_team = match tackler.side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        };
        let Some(carrier_position) = carrier_team
            .iter()
            .find(|player| player.id == carrier.player_id && !player.sent_off)
            .map(|player| player.position)
        else {
            return false;
        };
        let Some(tackler_position) = tackler_team
            .iter()
            .find(|player| player.id == tackler.player_id && !player.sent_off)
            .map(|player| player.position)
        else {
            return false;
        };
        let player_distance = carrier_position.distance(tackler_position);
        let ball_distance = self.ball.position.distance(tackler_position);

        if slide_tackle && player_distance <= SLIDE_TACKLE_REACH {
            if ball_distance <= SLIDE_BALL_REACH {
                self.win_tackle(tackler);
                return true;
            }
            self.award_missed_tackle_foul(tackler, carrier, self.ball.position, input, true);
            return true;
        }

        if !slide_tackle && player_distance <= STANDING_TACKLE_REACH {
            if ball_distance <= STANDING_TACKLE_REACH {
                self.win_tackle(tackler);
            } else {
                self.award_missed_tackle_foul(tackler, carrier, self.ball.position, input, false);
            }
            return true;
        }
        false
    }

    fn win_tackle(&mut self, tackler: Possession) {
        self.pending_pass = None;
        self.offside_candidates = [0; 2];
        self.possession = Some(tackler);
        self.last_touch = Some(tackler);
        self.ball.velocity = Vec3::ZERO;
        self.ball.spin = Vec3::ZERO;
        self.sync_possession_ball();
    }

    fn inside_penalty_area(&self, attacking_side: Side, position: Vec3) -> bool {
        let goal_distance =
            self.settings.field_length * 0.5 - position.x * self.attacking_sign(attacking_side);
        goal_distance <= PENALTY_AREA_DEPTH && position.y.abs() <= PENALTY_AREA_HALF_WIDTH
    }

    fn is_dogso_missed_tackle(&self, fouler: Possession, victim: Possession, foul: Vec3) -> bool {
        if fouler.side != victim.side.opponent() || self.possession != Some(victim) {
            return false;
        }
        let victim_team = match victim.side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        };
        let Some(carrier) = victim_team
            .iter()
            .find(|player| player.id == victim.player_id && !player.sent_off)
        else {
            return false;
        };

        let attack_sign = self.attacking_sign(victim.side);
        let goal = Vec3::new(attack_sign * self.settings.field_length * 0.5, 0.0, 0.0);
        let foul_ground = Vec3::new(foul.x, foul.y, 0.0);
        if foul_ground.distance_squared(goal) > DOGSO_MAX_GOAL_DISTANCE.powi(2)
            || carrier.velocity.x * attack_sign <= DOGSO_MIN_GOALWARD_SPEED
        {
            return false;
        }

        let fouler_team = match fouler.side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        };
        let Some(offender) = fouler_team
            .iter()
            .find(|player| player.id == fouler.player_id && !player.sent_off)
        else {
            return false;
        };
        if (offender.position.x - carrier.position.x) * attack_sign > DOGSO_MAX_OFFENDER_ADVANCE {
            return false;
        }

        let defenders = match fouler.side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        };
        !defenders.iter().any(|defender| {
            defender.id != 0
                && defender.id != fouler.player_id
                && !defender.sent_off
                && point_is_on_goal_corridor(
                    defender.position,
                    carrier.position,
                    goal,
                    DOGSO_DEFENDER_CORRIDOR_HALF_WIDTH,
                )
        })
    }

    fn award_missed_tackle_foul(
        &mut self,
        fouler: Possession,
        victim: Possession,
        position: Vec3,
        input: Input,
        bookable_slide: bool,
    ) {
        let inside_area = self.inside_penalty_area(victim.side, position);
        let dogso = self.is_dogso_missed_tackle(fouler, victim, position);
        let direct_red = dogso && !inside_area;
        self.record_foul(fouler, bookable_slide || (dogso && inside_area), direct_red);
        if inside_area {
            self.award_penalty(victim, input);
        } else if direct_red {
            self.award_direct_free_kick(victim, position, input);
        } else if position.x * self.attacking_sign(victim.side) >= self.settings.field_length * 0.1
            && self.possession == Some(victim)
        {
            self.last_touch = Some(victim);
            self.pending_advantage = Some(PendingAdvantage {
                victim,
                position,
                ticks_remaining: ADVANTAGE_DURATION_TICKS,
            });
        } else {
            self.award_direct_free_kick(victim, position, input);
        }
    }

    fn award_direct_free_kick(&mut self, victim: Possession, position: Vec3, input: Input) {
        self.last_touch = Some(victim);
        let field_x = self.settings.field_length * 0.5;
        let field_y = self.settings.field_width * 0.5;
        let restart_position = Vec3::new(
            position.x.clamp(-field_x + 0.5, field_x - 0.5),
            position.y.clamp(-field_y + 0.5, field_y - 0.5),
            self.ball.radius,
        );
        self.start_dead_ball_restart(
            RestartKind::DirectFreeKick,
            victim.side,
            restart_position,
            input,
        );
    }

    fn award_penalty(&mut self, victim: Possession, input: Input) {
        self.last_touch = Some(victim);
        let penalty_mark = self.settings.field_length * 0.5 - 11.0;
        let position = Vec3::new(
            self.attacking_sign(victim.side) * penalty_mark,
            0.0,
            self.ball.radius,
        );
        self.start_dead_ball_restart(RestartKind::Penalty, victim.side, position, input);
    }

    fn record_foul(&mut self, fouler: Possession, bookable_slide: bool, direct_red: bool) {
        match fouler.side {
            Side::Home => {
                self.stats.home_fouls = self.stats.home_fouls.saturating_add(1);
            }
            Side::Away => {
                self.stats.away_fouls = self.stats.away_fouls.saturating_add(1);
            }
        }
        if direct_red {
            {
                let team = if fouler.side == Side::Home {
                    &mut self.home
                } else {
                    &mut self.away
                };
                let Some(player) = team.iter_mut().find(|player| player.id == fouler.player_id)
                else {
                    return;
                };
                if player.sent_off {
                    return;
                }
                player.sent_off = true;
                player.velocity = Vec3::ZERO;
            }
            match fouler.side {
                Side::Home => {
                    self.stats.home_red_cards = self.stats.home_red_cards.saturating_add(1);
                }
                Side::Away => {
                    self.stats.away_red_cards = self.stats.away_red_cards.saturating_add(1);
                }
            }
            self.ensure_controlled_home_player_active();
            return;
        }
        let persistent_foul = {
            let team = if fouler.side == Side::Home {
                &mut self.home
            } else {
                &mut self.away
            };
            let Some(player) = team.iter_mut().find(|player| player.id == fouler.player_id) else {
                return;
            };
            if player.sent_off {
                return;
            }
            player.fouls_since_last_caution = player.fouls_since_last_caution.saturating_add(1);
            player.fouls_since_last_caution >= PERSISTENT_FOUL_CAUTION_THRESHOLD
        };
        if !bookable_slide && !persistent_foul {
            return;
        }
        let dismissed_now = {
            let team = if fouler.side == Side::Home {
                &mut self.home
            } else {
                &mut self.away
            };
            let Some(player) = team.iter_mut().find(|player| player.id == fouler.player_id) else {
                return;
            };
            if player.sent_off || player.yellow_cards >= 2 {
                return;
            }
            player.fouls_since_last_caution = 0;
            player.yellow_cards += 1;
            let dismissed_now = player.yellow_cards == 2;
            if dismissed_now {
                player.sent_off = true;
                player.velocity = Vec3::ZERO;
            }
            dismissed_now
        };
        match fouler.side {
            Side::Home => {
                self.stats.home_yellow_cards = self.stats.home_yellow_cards.saturating_add(1);
                if dismissed_now {
                    self.stats.home_red_cards = self.stats.home_red_cards.saturating_add(1);
                }
            }
            Side::Away => {
                self.stats.away_yellow_cards = self.stats.away_yellow_cards.saturating_add(1);
                if dismissed_now {
                    self.stats.away_red_cards = self.stats.away_red_cards.saturating_add(1);
                }
            }
        }
        if dismissed_now {
            self.ensure_controlled_home_player_active();
        }
    }

    pub(super) fn advance_pending_advantage(&mut self, input: Input) {
        let Some(mut advantage) = self.pending_advantage else {
            return;
        };
        if self.goal_pause > 0 {
            self.pending_advantage = None;
            return;
        }
        if self
            .possession
            .is_some_and(|owner| owner.side != advantage.victim.side)
        {
            self.pending_advantage = None;
            self.award_advantage_direct_free_kick(advantage, input);
            return;
        }

        advantage.ticks_remaining = advantage.ticks_remaining.saturating_sub(1);
        if advantage.ticks_remaining == 0 {
            self.pending_advantage = None;
            if !self
                .possession
                .is_some_and(|owner| owner.side == advantage.victim.side)
            {
                self.award_advantage_direct_free_kick(advantage, input);
            }
        } else {
            self.pending_advantage = Some(advantage);
        }
    }

    pub(super) fn recall_advantage_for_boundary(&mut self, input: Input) -> bool {
        let Some(advantage) = self.pending_advantage.take() else {
            return false;
        };
        self.award_advantage_direct_free_kick(advantage, input);
        true
    }

    fn award_advantage_direct_free_kick(&mut self, advantage: PendingAdvantage, input: Input) {
        self.last_touch = Some(advantage.victim);
        let field_x = self.settings.field_length * 0.5;
        let field_y = self.settings.field_width * 0.5;
        let restart_position = Vec3::new(
            advantage.position.x.clamp(-field_x + 0.5, field_x - 0.5),
            advantage.position.y.clamp(-field_y + 0.5, field_y - 0.5),
            self.ball.radius,
        );
        self.start_dead_ball_restart(
            RestartKind::DirectFreeKick,
            advantage.victim.side,
            restart_position,
            input,
        );
    }
}

fn point_is_on_goal_corridor(position: Vec3, start: Vec3, end: Vec3, half_width: f32) -> bool {
    let segment_x = end.x - start.x;
    let segment_y = end.y - start.y;
    let segment_length_squared = segment_x * segment_x + segment_y * segment_y;
    if segment_length_squared <= f32::EPSILON {
        return false;
    }

    let relative_x = position.x - start.x;
    let relative_y = position.y - start.y;
    let projection = (relative_x * segment_x + relative_y * segment_y) / segment_length_squared;
    if !(0.0..1.0).contains(&projection) {
        return false;
    }

    let closest_x = start.x + projection * segment_x;
    let closest_y = start.y + projection * segment_y;
    let delta_x = position.x - closest_x;
    let delta_y = position.y - closest_y;
    delta_x * delta_x + delta_y * delta_y <= half_width * half_width
}
