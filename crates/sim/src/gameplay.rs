//! Player movement, animation-timed kick behavior, formation data, and simple team steering.

use super::referees::{PENALTY_AREA_DEPTH, PENALTY_AREA_HALF_WIDTH};
use super::{Input, Match, PassOrigin, Player, Side};
use anim::{
    short_kick_clip, AnimationError, Bone as AnimBone, Clip, EventCursor, Skeleton, Transform,
};
use glam::Vec3;

const GOALKEEPER_LINE_OFFSET: f32 = 1.0;
pub(super) const GOALKEEPER_POST_CLEARANCE: f32 = 0.5;
const GOALKEEPER_PREDICTION_SECONDS: f32 = 2.0;
const GOALKEEPER_RUSH_MAX_BALL_SPEED: f32 = 8.0;
const GOALKEEPER_RUSH_MAX_BALL_HEIGHT: f32 = 0.72;
const AI_CHASE_DISTANCE: f32 = 22.0;
const AI_SPRINT_DISTANCE: f32 = 2.0;
const AI_SPRINT_MIN_STAMINA: f32 = 0.25;
const AI_PRIMARY_CHASE_RANGE: f32 = 19.0;
const AI_DEFENSIVE_MARK_BACK_LINE_DEPTH: f32 = 0.31;
const AI_DEFENSIVE_MARK_THREAT_RANGE: f32 = 18.0;
const AI_DEFENSIVE_MARK_MAX_DISTANCE: f32 = 24.0;
const AI_DEFENSIVE_MARK_GOAL_SIDE_OFFSET: f32 = 1.5;
const AI_PASS_PRESSURE_DISTANCE: f32 = 5.5;
const AI_LOW_STAMINA_PASS_THRESHOLD: f32 = 0.30;
const AI_CLEAR_PRESSURE_DISTANCE: f32 = 3.0;
const AI_CLEAR_SPEED: f32 = 22.0;
const AI_CLEAR_LIFT: f32 = 4.0;
const GOALKEEPER_DIVE_REACTION_SECONDS: f32 = 0.18;
const AI_OFF_BALL_RUN_GOAL_RANGE: f32 = 32.0;
const AI_OFF_BALL_RUN_LEAD: f32 = 5.0;
const AI_OFF_BALL_RUN_CLEARANCE: f32 = 0.5;
const AI_OFF_BALL_SECONDARY_MIN_SEPARATION: f32 = 2.0;

/// Event-timed pass, shot, or emergency clearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KickAction {
    Pass,
    Shot,
    Clear,
}

#[derive(Clone, Debug)]
struct KickPlayback {
    action: KickAction,
    side: Side,
    player_id: usize,
    cursor: EventCursor,
    contacted: bool,
}

/// Event cursor and request latch for the authored procedural short-kick clip.
#[derive(Clone, Debug)]
pub(super) struct KickController {
    /// Kept visible within the simulation crate so tests can derive boundaries from the clip.
    pub(super) clip: Clip,
    playback: Option<KickPlayback>,
    pass_latched: bool,
    shoot_latched: bool,
    clear_latched: bool,
}

impl KickController {
    pub(super) fn new() -> Result<Self, AnimationError> {
        let bones = modelgen::PLAYER_SKELETON
            .iter()
            .map(|bone| {
                let parent_start = bone
                    .parent
                    .map_or(Vec3::ZERO, |parent| modelgen::PLAYER_SKELETON[parent].start);
                AnimBone {
                    name: bone.name.to_owned(),
                    parent: bone.parent,
                    bind: Transform {
                        translation: bone.start - parent_start,
                        ..Transform::default()
                    },
                    length: bone.start.distance(bone.end),
                }
            })
            .collect();
        let skeleton = Skeleton::new(bones)?;
        let clip = short_kick_clip(&skeleton)?;
        clip.validate()?;
        Ok(Self {
            clip,
            playback: None,
            pass_latched: false,
            shoot_latched: false,
            clear_latched: false,
        })
    }

    pub(super) fn advance(
        &mut self,
        input: Input,
        side: Side,
        player_id: usize,
        has_control: bool,
        dt: f32,
    ) -> Result<Option<KickAction>, AnimationError> {
        let shot_edge = input.shoot && !self.shoot_latched;
        let pass_edge = input.pass && !self.pass_latched;
        let clear_edge = input.clear && !self.clear_latched;
        self.shoot_latched = input.shoot;
        self.pass_latched = input.pass;
        self.clear_latched = input.clear;
        let rising_edge = if shot_edge {
            Some(KickAction::Shot)
        } else if clear_edge {
            Some(KickAction::Clear)
        } else if pass_edge {
            Some(KickAction::Pass)
        } else {
            None
        };

        if self.playback.is_none() && has_control {
            if let Some(action) = rising_edge {
                self.playback = Some(KickPlayback {
                    action,
                    side,
                    player_id,
                    cursor: EventCursor::default(),
                    contacted: false,
                });
            }
        }

        let Some(mut playback) = self.playback.take() else {
            return Ok(None);
        };
        if playback.side != side
            || playback.player_id != player_id
            || (!has_control && !playback.contacted)
        {
            return Ok(None);
        }
        let events = playback.cursor.advance(&self.clip, f64::from(dt))?;
        let contact = events.iter().any(|event| event == "ball_contact");
        playback.contacted |= contact;
        let action = contact.then_some(playback.action);
        if playback.cursor.elapsed() < f64::from(self.clip.duration) {
            self.playback = Some(playback);
        }
        Ok(action)
    }

    pub(super) fn cancel_for_dead_ball(&mut self, input: Input) {
        self.playback = None;
        self.pass_latched = input.pass;
        self.shoot_latched = input.shoot;
        self.clear_latched = input.clear;
    }

    pub(super) fn contacted_owner(&self) -> Option<(Side, usize)> {
        self.playback
            .as_ref()
            .filter(|playback| playback.contacted)
            .map(|playback| (playback.side, playback.player_id))
    }

    pub(super) fn active_animation(&self) -> Option<(Side, usize, f32)> {
        self.playback.as_ref().map(|playback| {
            (
                playback.side,
                playback.player_id,
                playback.cursor.elapsed() as f32,
            )
        })
    }

    pub(super) fn hash_values(&self) -> [u64; 9] {
        let mut values = [0; 9];
        values[0] = u64::from(self.pass_latched);
        values[1] = u64::from(self.shoot_latched);
        values[2] = u64::from(self.clear_latched);
        if let Some(playback) = &self.playback {
            values[3] = 1;
            values[4] = match playback.action {
                KickAction::Pass => 1,
                KickAction::Shot => 2,
                KickAction::Clear => 3,
            };
            values[5] = playback.player_id as u64;
            values[6] = playback.side.index() as u64;
            values[7] = playback.cursor.elapsed().to_bits();
            values[8] = u64::from(playback.contacted);
        }
        values
    }
}

impl Match {
    pub(super) fn update_players(&mut self, input: Input) {
        let width = self.settings.field_width;
        let length = self.settings.field_length;
        let goal_width = self.settings.goal_width;
        let ball_pos = self.ball.position;
        let ball_velocity = self.ball.velocity;
        let goalkeeper_rush_allowed = self.possession.is_none()
            && self.restart.is_none()
            && self.pending_restart.is_none()
            && self.goal_pause == 0;
        let controlled = self.controlled_player;
        let dt = self.settings.fixed_dt;
        let home_attack_sign = self.attacking_sign(Side::Home);
        let away_attack_sign = self.attacking_sign(Side::Away);
        let possession = self.possession;
        let home_offside_line = ai_offside_line_progress(&self.away, ball_pos.x, home_attack_sign);
        let away_offside_line = ai_offside_line_progress(&self.home, ball_pos.x, away_attack_sign);
        let home_off_ball_runner = possession
            .filter(|owner| owner.side == Side::Home && owner.player_id != 0)
            .and_then(|owner| ai_off_ball_runner(&self.home, owner.player_id, home_attack_sign));
        let away_off_ball_runner = possession
            .filter(|owner| owner.side == Side::Away && owner.player_id != 0)
            .and_then(|owner| ai_off_ball_runner(&self.away, owner.player_id, away_attack_sign));
        let home_off_ball_secondary_runner = possession
            .filter(|owner| owner.side == Side::Home && owner.player_id != 0)
            .and_then(|owner| {
                ai_off_ball_secondary_runner(
                    &self.home,
                    owner.player_id,
                    home_off_ball_runner?,
                    home_attack_sign,
                )
            });
        let away_off_ball_secondary_runner = possession
            .filter(|owner| owner.side == Side::Away && owner.player_id != 0)
            .and_then(|owner| {
                ai_off_ball_secondary_runner(
                    &self.away,
                    owner.player_id,
                    away_off_ball_runner?,
                    away_attack_sign,
                )
            });
        let home_primary_chaser = ai_primary_chaser(
            &self.home,
            ball_pos,
            possession.is_some_and(|owner| owner.side == Side::Home),
            Some(controlled),
        );
        let away_primary_chaser = ai_primary_chaser(
            &self.away,
            ball_pos,
            possession.is_some_and(|owner| owner.side == Side::Away),
            None,
        );
        let shadowing_allowed =
            self.restart.is_none() && self.pending_restart.is_none() && self.goal_pause == 0;
        let home_defensive_shadow = possession
            .filter(|owner| shadowing_allowed && owner.side == Side::Away && owner.player_id != 0)
            .and_then(|owner| {
                ai_defensive_shadow_assignment(
                    &self.home,
                    &self.away,
                    ball_pos,
                    owner.player_id,
                    [home_primary_chaser, Some(controlled)],
                    home_attack_sign,
                    length,
                )
            });
        let away_defensive_shadow = possession
            .filter(|owner| shadowing_allowed && owner.side == Side::Home && owner.player_id != 0)
            .and_then(|owner| {
                ai_defensive_shadow_assignment(
                    &self.away,
                    &self.home,
                    ball_pos,
                    owner.player_id,
                    [away_primary_chaser, None],
                    away_attack_sign,
                    length,
                )
            });
        for (team_side, team, attack_sign, primary_chaser, defensive_shadow) in [
            (
                Side::Home,
                &mut self.home,
                home_attack_sign,
                home_primary_chaser,
                home_defensive_shadow,
            ),
            (
                Side::Away,
                &mut self.away,
                away_attack_sign,
                away_primary_chaser,
                away_defensive_shadow,
            ),
        ] {
            let team_ball_carrier = possession
                .filter(|owner| owner.side == team_side)
                .map(|owner| owner.player_id);
            for player in team.iter_mut() {
                if player.sent_off {
                    player.velocity = Vec3::ZERO;
                    continue;
                }
                let desired = if team_side == Side::Home && player.id == controlled {
                    let mut move_dir = Vec3::new(input.movement.x, input.movement.y, 0.0);
                    if move_dir.length_squared() > 1.0 {
                        move_dir = move_dir.normalize();
                    }
                    let sprinting = input.sprint && move_dir.length_squared() > 0.0;
                    let speed = movement_speed(player, sprinting);
                    move_dir * speed * if sprinting { 1.0 } else { 0.68 }
                } else {
                    let target = if player.id == 0 {
                        goalkeeper_target_for_direction(
                            ball_pos,
                            ball_velocity,
                            length,
                            goal_width,
                            attack_sign,
                            goalkeeper_rush_allowed,
                        )
                    } else {
                        let pursues_ball = primary_chaser == Some(player.id)
                            || team_ball_carrier == Some(player.id);
                        let off_ball_runner = if team_side == Side::Home {
                            home_off_ball_runner
                        } else {
                            away_off_ball_runner
                        };
                        let secondary_runner = if team_side == Side::Home {
                            home_off_ball_secondary_runner
                        } else {
                            away_off_ball_secondary_runner
                        };
                        let offside_line = if team_side == Side::Home {
                            home_offside_line
                        } else {
                            away_offside_line
                        };
                        let support_target =
                            ai_target(player, ball_pos, length, attack_sign, pursues_ball);
                        let defensive_shadow_target = defensive_shadow
                            .filter(|(defender_id, _)| *defender_id == player.id)
                            .map(|(_, target)| target);
                        if let Some(target) = defensive_shadow_target {
                            target
                        } else if !pursues_ball
                            && (off_ball_runner == Some(player.id)
                                || secondary_runner == Some(player.id))
                        {
                            ai_off_ball_run_target(
                                player,
                                ball_pos,
                                length,
                                width,
                                attack_sign,
                                offside_line,
                            )
                            .unwrap_or(support_target)
                        } else {
                            support_target
                        }
                    };
                    let delta = target - player.position;
                    let sprinting = player.id != 0
                        && player.position.distance_squared(ball_pos)
                            <= AI_CHASE_DISTANCE * AI_CHASE_DISTANCE
                        && delta.length_squared() > AI_SPRINT_DISTANCE * AI_SPRINT_DISTANCE
                        && player.stamina > AI_SPRINT_MIN_STAMINA;
                    if delta.length() > 0.15 {
                        delta.normalize()
                            * movement_speed(player, sprinting)
                            * if sprinting { 1.0 } else { 0.68 }
                    } else {
                        Vec3::ZERO
                    }
                };
                update_stamina(player, desired.length(), dt);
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

    pub(super) fn can_control_ball_for_kick(&self) -> bool {
        let Some(player) = self.home.get(self.controlled_player) else {
            return false;
        };
        let owns_ball = self
            .possession
            .is_some_and(|owner| owner.side == Side::Home && owner.player_id == player.id);
        let close_control = self.possession.is_none()
            && player.position.distance(self.ball.position) <= 0.95
            && self.ball.position.z <= 0.75;
        owns_ball || close_control
    }

    pub(super) fn ai_kick_action(&self, side: Side, player_id: usize) -> Option<KickAction> {
        let goal_x = self.settings.field_length * 0.5 * self.attacking_sign(side);
        let goal_distance = (goal_x - self.ball.position.x) * self.attacking_sign(side);
        let opponents = if side == Side::Home {
            &self.away
        } else {
            &self.home
        };
        let teams = if side == Side::Home {
            &self.home
        } else {
            &self.away
        };
        let carrier = teams
            .iter()
            .find(|player| player.id == player_id && !player.sent_off)?;
        let low_stamina_pass = player_id != 0
            && carrier.stamina <= AI_LOW_STAMINA_PASS_THRESHOLD
            && self.ai_has_eligible_pass_receiver(side, player_id);
        let pressure_squared = AI_PASS_PRESSURE_DISTANCE * AI_PASS_PRESSURE_DISTANCE;
        let under_pressure = opponents.iter().any(|opponent| {
            !opponent.sent_off
                && opponent.position.distance_squared(carrier.position) <= pressure_squared
        });
        let clear_pressure_squared = AI_CLEAR_PRESSURE_DISTANCE * AI_CLEAR_PRESSURE_DISTANCE;
        let immediate_pressure = opponents.iter().any(|opponent| {
            !opponent.sent_off
                && opponent.position.distance_squared(carrier.position) <= clear_pressure_squared
        });
        let own_goal_distance =
            self.settings.field_length * 0.5 + self.attacking_sign(side) * carrier.position.x;
        let inside_own_penalty_area = (0.0..=PENALTY_AREA_DEPTH).contains(&own_goal_distance)
            && carrier.position.y.abs() <= PENALTY_AREA_HALF_WIDTH;

        if player_id != 0
            && (0.0..=22.0).contains(&goal_distance)
            && self.ball.position.y.abs() <= 16.0
        {
            Some(KickAction::Shot)
        } else if player_id != 0 && inside_own_penalty_area && immediate_pressure {
            Some(KickAction::Clear)
        } else if player_id == 0 || under_pressure || low_stamina_pass {
            Some(KickAction::Pass)
        } else {
            None
        }
    }

    fn ai_has_eligible_pass_receiver(&self, side: Side, player_id: usize) -> bool {
        let teammates = if side == Side::Home {
            &self.home
        } else {
            &self.away
        };
        let offside_candidates = self.pass_offside_candidates(side, player_id);
        let ball = Vec3::new(self.ball.position.x, self.ball.position.y, 0.0);
        teammates.iter().any(|candidate| {
            if candidate.sent_off
                || candidate.id == player_id
                || candidate.id >= u16::BITS as usize
                || offside_candidates & (1u16 << candidate.id) != 0
            {
                return false;
            }
            let flight_time = (candidate.position - self.ball.position).length() / 11.0;
            let predicted =
                candidate.position + candidate.velocity * flight_time.clamp(0.0, 0.8) * 0.5;
            let distance = Vec3::new(predicted.x - ball.x, predicted.y - ball.y, 0.0).length();
            distance.is_finite() && distance > 1.0e-4
        })
    }

    pub(super) fn arm_goalkeeper_dive_response(&mut self, defending_side: Side) {
        let reaction_ticks = (GOALKEEPER_DIVE_REACTION_SECONDS / self.settings.fixed_dt)
            .ceil()
            .clamp(1.0, u16::MAX as f32) as u16;
        self.goalkeeper_dive_reaction_ticks = [None; 2];
        self.goalkeeper_dive_reaction_ticks[defending_side.index()] = Some(reaction_ticks);
    }

    fn nearest_pass_direction(&self, side: Side, player_id: usize, from: Vec3) -> Vec3 {
        let teammates = if side == Side::Home {
            &self.home
        } else {
            &self.away
        };
        let target = teammates
            .iter()
            .filter(|candidate| !candidate.sent_off && candidate.id != player_id)
            .min_by(|a, b| {
                let distance_a = (a.position - from).length_squared();
                let distance_b = (b.position - from).length_squared();
                distance_a.total_cmp(&distance_b)
            })
            .map(|receiver| {
                let flight_time = (receiver.position - self.ball.position).length() / 11.0;
                receiver.position + receiver.velocity * flight_time.clamp(0.0, 0.8) * 0.5
            })
            .unwrap_or(from + Vec3::X * self.attacking_sign(side));
        let planar = Vec3::new(
            target.x - self.ball.position.x,
            target.y - self.ball.position.y,
            0.0,
        );
        if planar.length_squared() > 1.0e-6 {
            planar.normalize()
        } else {
            Vec3::X * self.attacking_sign(side)
        }
    }

    fn ai_pass_direction(&self, side: Side, player_id: usize) -> Vec3 {
        let teammates = if side == Side::Home {
            &self.home
        } else {
            &self.away
        };
        let opponents = if side == Side::Home {
            &self.away
        } else {
            &self.home
        };
        let attack_sign = self.attacking_sign(side);
        let ball = Vec3::new(self.ball.position.x, self.ball.position.y, 0.0);
        let offside_candidates = self.pass_offside_candidates(side, player_id);
        let selected_target = teammates
            .iter()
            .filter(|candidate| {
                !candidate.sent_off
                    && candidate.id != player_id
                    && candidate.id < u16::BITS as usize
                    && offside_candidates & (1u16 << candidate.id) == 0
            })
            .filter_map(|candidate| {
                let flight_time = (candidate.position - self.ball.position).length() / 11.0;
                let predicted =
                    candidate.position + candidate.velocity * flight_time.clamp(0.0, 0.8) * 0.5;
                let target = Vec3::new(predicted.x, predicted.y, 0.0);
                let lane = target - ball;
                let distance = lane.length();
                if !distance.is_finite() || distance <= 1.0e-4 {
                    return None;
                }
                let nearest_lane_defender = opponents
                    .iter()
                    .filter(|defender| !defender.sent_off)
                    .map(|defender| {
                        point_segment_distance(
                            Vec3::new(defender.position.x, defender.position.y, 0.0),
                            ball,
                            target,
                        )
                    })
                    .fold(20.0_f32, f32::min);
                let nearest_receiver_defender = opponents
                    .iter()
                    .filter(|defender| !defender.sent_off)
                    .map(|defender| {
                        Vec3::new(defender.position.x, defender.position.y, 0.0).distance(target)
                    })
                    .fold(20.0_f32, f32::min);
                let lane_fit = (nearest_lane_defender / 4.0).clamp(0.0, 1.0);
                let space_fit = (nearest_receiver_defender / 8.0).clamp(0.0, 1.0);
                let range_fit = (1.0 - (distance - 15.0).abs() / 20.0).clamp(0.0, 1.0);
                let forward_fit = (lane.x * attack_sign / distance).clamp(-1.0, 1.0);
                let score = lane_fit * 3.0 + space_fit * 2.0 + range_fit + forward_fit;
                Some((score, candidate.id, target))
            })
            .max_by(|(score_a, id_a, _), (score_b, id_b, _)| {
                score_a.total_cmp(score_b).then_with(|| id_b.cmp(id_a))
            })
            .map(|(_, _, target)| target)
            .unwrap_or(ball + Vec3::X * attack_sign);
        let direction = selected_target - ball;
        if direction.length_squared() > 1.0e-6 {
            direction.normalize()
        } else {
            Vec3::X * attack_sign
        }
    }

    fn ai_shot_target(&self, side: Side) -> Vec3 {
        const TARGET_FRACTIONS: [f32; 5] = [-0.72, -0.36, 0.0, 0.36, 0.72];

        let goal_x = self.settings.field_length * 0.5 * self.attacking_sign(side);
        let usable_half_width = (self.settings.goal_width * 0.5 - self.ball.radius - 0.06).max(0.0);
        let defenders = if side == Side::Home {
            &self.away
        } else {
            &self.home
        };
        let from = Vec3::new(self.ball.position.x, self.ball.position.y, 0.0);
        let target_y = TARGET_FRACTIONS
            .into_iter()
            .map(|fraction| {
                let y = usable_half_width * fraction;
                let target = Vec3::new(goal_x, y, 0.0);
                let clearance = defenders
                    .iter()
                    .filter(|defender| !defender.sent_off)
                    .map(|defender| {
                        point_segment_distance(
                            Vec3::new(defender.position.x, defender.position.y, 0.0),
                            from,
                            target,
                        )
                    })
                    .fold(20.0_f32, f32::min);
                let centrality = (1.0 - y.abs() / usable_half_width.max(1.0e-4)).clamp(0.0, 1.0);
                (clearance + centrality * 0.15, y)
            })
            .max_by(|(score_a, y_a), (score_b, y_b)| {
                score_a.total_cmp(score_b).then_with(|| y_b.total_cmp(y_a))
            })
            .map(|(_, y)| y)
            .unwrap_or(0.0);

        Vec3::new(goal_x, target_y, 0.9)
    }

    fn pass_offside_candidates(&self, side: Side, passer_id: usize) -> u16 {
        if !self.settings.offside_enabled {
            return 0;
        }
        let attack_sign = self.attacking_sign(side);
        let defenders = if side == Side::Home {
            &self.away
        } else {
            &self.home
        };
        let mut last_defender = f32::NEG_INFINITY;
        let mut second_last_defender = f32::NEG_INFINITY;
        for defender in defenders.iter().filter(|player| !player.sent_off) {
            let progress = defender.position.x * attack_sign;
            if progress > last_defender {
                second_last_defender = last_defender;
                last_defender = progress;
            } else if progress > second_last_defender {
                second_last_defender = progress;
            }
        }
        let offside_line = (self.ball.position.x * attack_sign).max(second_last_defender);
        let attackers = if side == Side::Home {
            &self.home
        } else {
            &self.away
        };
        let mut candidates = 0u16;
        for attacker in attackers.iter().filter(|player| !player.sent_off) {
            if attacker.id == passer_id || attacker.id >= u16::BITS as usize {
                continue;
            }
            let progress = attacker.position.x * attack_sign;
            if progress > 0.0 && progress > offside_line {
                candidates |= 1u16 << attacker.id;
            }
        }
        candidates
    }

    pub(super) fn apply_kick(
        &mut self,
        side: Side,
        player_id: usize,
        action: KickAction,
        input: Input,
    ) {
        let owner = super::Possession { side, player_id };
        let player_position = match side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        }
        .iter()
        .find(|player| player.id == player_id && !player.sent_off)
        .map(|player| player.position);
        let Some(player_position) = player_position else {
            return;
        };
        let human_close_control = side == Side::Home
            && self
                .controlled()
                .is_some_and(|player| player.id == player_id)
            && self.possession.is_none()
            && player_position.distance(self.ball.position) <= 0.95
            && self.ball.position.z <= 0.75;
        if self.possession != Some(owner) && !human_close_control {
            return;
        }
        if self.record_live_ball_touch(owner, input) {
            return;
        }
        self.goalkeeper_hand_control_ticks = None;
        self.goalkeeper_dive_reaction_ticks = [None; 2];
        if action == KickAction::Shot {
            self.arm_goalkeeper_dive_response(side.opponent());
            self.offside_candidates = [0; 2];
            let human_controlled = side == Side::Home
                && self
                    .controlled()
                    .is_some_and(|controlled| controlled.id == player_id);
            let goal = if human_controlled {
                Vec3::new(
                    self.settings.field_length * 0.5 * self.attacking_sign(side),
                    0.0,
                    0.9,
                )
            } else {
                self.ai_shot_target(side)
            };
            let aim = (goal - self.ball.position).normalize();
            let spread = (self.rng.unit_f32() - 0.5) * 0.10;
            let direction = Vec3::new(aim.x, aim.y + spread, aim.z.max(0.04)).normalize();
            self.ball.velocity = direction * 24.0;
            self.ball.spin = Vec3::Z * input.movement.y.clamp(-1.0, 1.0) * 22.0;
            self.possession = None;
            self.pending_pass = None;
            match side {
                Side::Home => {
                    self.stats.home_shots = self.stats.home_shots.saturating_add(1);
                }
                Side::Away => {
                    self.stats.away_shots = self.stats.away_shots.saturating_add(1);
                }
            }
        } else if action == KickAction::Clear {
            self.offside_candidates = [0; 2];
            self.ball.velocity =
                Vec3::X * (self.attacking_sign(side) * AI_CLEAR_SPEED) + Vec3::Z * AI_CLEAR_LIFT;
            self.ball.spin = Vec3::ZERO;
            self.possession = None;
            self.pending_pass = None;
        } else {
            let direction = if side == Side::Home
                && self
                    .controlled()
                    .is_some_and(|controlled| controlled.id == player_id)
            {
                self.nearest_pass_direction(side, player_id, player_position)
            } else {
                self.ai_pass_direction(side, player_id)
            };
            self.ball.velocity = direction * 11.0 + Vec3::Z * 0.45;
            self.ball.spin = Vec3::Z * input.movement.y.clamp(-1.0, 1.0) * 12.0;
            self.possession = None;
            self.pending_pass = Some(PassOrigin { side, player_id });
            self.offside_candidates = [0; 2];
            self.offside_candidates[side.index()] = self.pass_offside_candidates(side, player_id);
        }
    }
}

fn point_segment_distance(point: Vec3, start: Vec3, end: Vec3) -> f32 {
    let segment = end - start;
    let projection = (point - start).dot(segment) / segment.length_squared();
    point.distance(start + segment * projection.clamp(0.0, 1.0))
}

fn movement_speed(player: &Player, sprinting: bool) -> f32 {
    let stamina = player.stamina.clamp(0.0, 1.0);
    let fatigue_factor = 0.72 + 0.28 * stamina;
    player.top_speed() * fatigue_factor * if sprinting { 1.0 } else { 0.85 }
}

fn update_stamina(player: &mut Player, desired_speed: f32, dt: f32) {
    let effort = (desired_speed / player.top_speed()).clamp(0.0, 1.0);
    let rate = if effort > 0.05 {
        // Running drains gently; near-max sprinting costs substantially more.
        0.0025 + 0.010 * (effort * effort)
    } else {
        // Recovery is faster than even maximum sprint loss and occurs only while nearly still.
        -0.025
    };
    player.stamina = (player.stamina - rate * dt).clamp(0.0, 1.0);
}

pub(super) fn ai_primary_chaser(
    team: &[Player],
    ball: Vec3,
    team_has_possession: bool,
    human_controlled_player: Option<usize>,
) -> Option<usize> {
    if team_has_possession {
        return None;
    }
    let ball_ground = Vec3::new(ball.x, ball.y, 0.0);
    team.iter()
        .filter(|player| {
            player.id != 0 && !player.sent_off && Some(player.id) != human_controlled_player
        })
        .filter_map(|player| {
            let distance_squared = (player.position - ball_ground).length_squared();
            (distance_squared < AI_PRIMARY_CHASE_RANGE * AI_PRIMARY_CHASE_RANGE)
                .then_some((distance_squared, player.id))
        })
        .min_by(|(distance_a, id_a), (distance_b, id_b)| {
            distance_a
                .total_cmp(distance_b)
                .then_with(|| id_a.cmp(id_b))
        })
        .map(|(_, player_id)| player_id)
}

pub(super) fn ai_defensive_shadow_assignment(
    defending_team: &[Player],
    attacking_team: &[Player],
    ball: Vec3,
    carrier_id: usize,
    excluded_players: [Option<usize>; 2],
    attack_sign: f32,
    field_length: f32,
) -> Option<(usize, Vec3)> {
    let ball_ground = Vec3::new(ball.x, ball.y, 0.0);
    let threat_range_squared = AI_DEFENSIVE_MARK_THREAT_RANGE * AI_DEFENSIVE_MARK_THREAT_RANGE;
    let threat = attacking_team
        .iter()
        .filter(|player| player.id != 0 && player.id != carrier_id && !player.sent_off)
        .filter(|player| (player.position - ball_ground).length_squared() <= threat_range_squared)
        .max_by(|left, right| {
            (left.position.x * -attack_sign)
                .total_cmp(&(right.position.x * -attack_sign))
                .then_with(|| right.id.cmp(&left.id))
        })?;

    let half_length = field_length * 0.5;
    let back_line_limit = -AI_DEFENSIVE_MARK_BACK_LINE_DEPTH * half_length;
    let max_marker_distance_squared =
        AI_DEFENSIVE_MARK_MAX_DISTANCE * AI_DEFENSIVE_MARK_MAX_DISTANCE;
    let defender = defending_team
        .iter()
        .filter(|player| {
            player.id != 0
                && !player.sent_off
                && !player.human_controlled
                && !excluded_players.contains(&Some(player.id))
                && player.home_position.x * attack_sign <= back_line_limit
        })
        .filter_map(|player| {
            let distance_squared = (player.position - threat.position).length_squared();
            (distance_squared <= max_marker_distance_squared)
                .then_some((distance_squared, player.id))
        })
        .min_by(|(distance_a, id_a), (distance_b, id_b)| {
            distance_a
                .total_cmp(distance_b)
                .then_with(|| id_a.cmp(id_b))
        })?;

    let target_x = (threat.position.x - attack_sign * AI_DEFENSIVE_MARK_GOAL_SIDE_OFFSET)
        .clamp(-half_length + 0.5, half_length - 0.5);
    Some((defender.1, Vec3::new(target_x, threat.position.y, 0.0)))
}

pub(super) fn ai_target(
    player: &Player,
    ball: Vec3,
    length: f32,
    attack_sign: f32,
    pursues_ball: bool,
) -> Vec3 {
    if pursues_ball {
        let goal_x = length * 0.5 * attack_sign;
        let goal = Vec3::new(goal_x, 0.0, 0.0);
        let ball_ground = Vec3::new(ball.x, ball.y, 0.0);
        let intercept = ball_ground + (goal - ball_ground).normalize_or_zero() * 1.2;
        Vec3::new(intercept.x, intercept.y, 0.0)
    } else {
        let ball_shift = Vec3::new(ball.x * 0.16, ball.y * 0.14, 0.0);
        let mut target = player.home_position + ball_shift;
        target.x += attack_sign * 0.5;
        target
    }
}

pub(super) fn ai_off_ball_runner(
    team: &[Player],
    carrier_id: usize,
    attack_sign: f32,
) -> Option<usize> {
    team.iter()
        .filter(|player| player.id >= 8 && player.id != carrier_id && !player.sent_off)
        .max_by(|left, right| {
            (left.home_position.x * attack_sign)
                .total_cmp(&(right.home_position.x * attack_sign))
                .then_with(|| right.id.cmp(&left.id))
        })
        .map(|player| player.id)
}

pub(super) fn ai_off_ball_secondary_runner(
    team: &[Player],
    carrier_id: usize,
    primary_id: usize,
    attack_sign: f32,
) -> Option<usize> {
    if primary_id == carrier_id {
        return None;
    }
    let primary_y = team
        .iter()
        .find(|player| player.id == primary_id && player.id >= 8 && !player.sent_off)?
        .home_position
        .y;
    team.iter()
        .filter(|player| {
            player.id >= 8
                && player.id != carrier_id
                && player.id != primary_id
                && !player.sent_off
                && (player.home_position.y - primary_y).abs()
                    >= AI_OFF_BALL_SECONDARY_MIN_SEPARATION
        })
        .max_by(|left, right| {
            (left.home_position.y - primary_y)
                .abs()
                .total_cmp(&(right.home_position.y - primary_y).abs())
                .then_with(|| {
                    (left.home_position.x * attack_sign)
                        .total_cmp(&(right.home_position.x * attack_sign))
                })
                .then_with(|| right.id.cmp(&left.id))
        })
        .map(|player| player.id)
}

fn ai_offside_line_progress(defenders: &[Player], ball_x: f32, attack_sign: f32) -> f32 {
    let mut last_defender = f32::NEG_INFINITY;
    let mut second_last_defender = f32::NEG_INFINITY;
    for defender in defenders.iter().filter(|player| !player.sent_off) {
        let progress = defender.position.x * attack_sign;
        if progress > last_defender {
            second_last_defender = last_defender;
            last_defender = progress;
        } else if progress > second_last_defender {
            second_last_defender = progress;
        }
    }
    (ball_x * attack_sign).max(second_last_defender)
}

pub(super) fn ai_off_ball_run_target(
    player: &Player,
    ball: Vec3,
    field_length: f32,
    field_width: f32,
    attack_sign: f32,
    offside_line: f32,
) -> Option<Vec3> {
    let half_length = field_length * 0.5;
    let ball_progress = ball.x * attack_sign;
    let goal_distance = half_length - ball_progress;
    if ball_progress <= 0.0 || goal_distance > AI_OFF_BALL_RUN_GOAL_RANGE {
        return None;
    }

    let current_progress = player.position.x * attack_sign;
    let target_progress = (ball_progress + AI_OFF_BALL_RUN_LEAD)
        .min(offside_line - AI_OFF_BALL_RUN_CLEARANCE)
        .min(half_length - 0.5);
    if target_progress <= current_progress + 0.5 {
        return None;
    }

    let half_width = field_width * 0.5;
    let target_y =
        (player.home_position.y * 0.6 + ball.y * 0.4).clamp(-half_width + 0.5, half_width - 0.5);
    Some(Vec3::new(attack_sign * target_progress, target_y, 0.0))
}

#[cfg(test)]
pub(super) fn goalkeeper_target(
    player: &Player,
    ball_position: Vec3,
    ball_velocity: Vec3,
    field_length: f32,
    goal_width: f32,
    allow_rush: bool,
) -> Vec3 {
    goalkeeper_target_for_direction(
        ball_position,
        ball_velocity,
        field_length,
        goal_width,
        player.side.sign(),
        allow_rush,
    )
}

fn goalkeeper_target_for_direction(
    ball_position: Vec3,
    ball_velocity: Vec3,
    field_length: f32,
    goal_width: f32,
    attack_sign: f32,
    allow_rush: bool,
) -> Vec3 {
    let goal_direction = -attack_sign;
    let goal_line_x = goal_direction * field_length * 0.5;
    let target_x = goal_line_x - goal_direction * GOALKEEPER_LINE_OFFSET;
    let rush_depth = (goal_line_x - ball_position.x) * goal_direction;
    let slow_enough = ball_velocity.length_squared()
        <= GOALKEEPER_RUSH_MAX_BALL_SPEED * GOALKEEPER_RUSH_MAX_BALL_SPEED;
    let low_enough = (0.0..=GOALKEEPER_RUSH_MAX_BALL_HEIGHT).contains(&ball_position.z);
    let inside_penalty_area = (0.0..=PENALTY_AREA_DEPTH).contains(&rush_depth)
        && ball_position.y.abs() <= PENALTY_AREA_HALF_WIDTH;
    if allow_rush && slow_enough && low_enough && inside_penalty_area {
        return Vec3::new(ball_position.x, ball_position.y, 0.0);
    }

    let predicted_time = if ball_velocity.x * goal_direction > 0.0 {
        let time = (target_x - ball_position.x) / ball_velocity.x;
        (0.0..=GOALKEEPER_PREDICTION_SECONDS)
            .contains(&time)
            .then_some(time)
    } else {
        None
    };
    let predicted_y = predicted_time
        .map(|time| ball_position.y + ball_velocity.y * time)
        .unwrap_or(ball_position.y);
    let lateral_limit = (goal_width * 0.5 - GOALKEEPER_POST_CLEARANCE).max(0.0);
    Vec3::new(
        target_x,
        predicted_y.clamp(-lateral_limit, lateral_limit),
        0.0,
    )
}
