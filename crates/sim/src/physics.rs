//! Ball integration, goal-frame contact, and swept scoring logic.

use super::{Input, Match, Possession, Side};
use glam::Vec3;

const GOAL_FRAME_RADIUS: f32 = 0.06;
const FRAME_RESTITUTION: f32 = 0.72;
const AIR_DRAG_COEFFICIENT: f32 = 0.00045;
const MAGNUS_COEFFICIENT: f32 = 0.0003;
const AIR_SPIN_DECAY: f32 = 0.08;
const GOAL_NET_DEPTH: f32 = 2.2;
const NET_RESTITUTION: f32 = 0.10;
const GOALKEEPER_BODY_RADIUS: f32 = 0.42;
const GOALKEEPER_BODY_BOTTOM: f32 = 0.35;
const GOALKEEPER_BODY_TOP: f32 = 1.85;
const GOALKEEPER_LATERAL_REACH_HALF_WIDTH: f32 = 0.70;
const GOALKEEPER_LATERAL_REACH_HEIGHT: f32 = 1.20;
const GOALKEEPER_LATERAL_REACH_RADIUS: f32 = 0.14;
const GOALKEEPER_DIVE_MAX_LATERAL_REACH: f32 = 1.25;
const GOALKEEPER_DIVE_MIN_HEIGHT: f32 = 0.25;
const GOALKEEPER_DIVE_MAX_HEIGHT: f32 = 2.25;
const GOALKEEPER_DIVE_CONTACT_RADIUS: f32 = 0.14;
const GOALKEEPER_DIVE_PLANE_OFFSET: f32 = 0.12;
const MIN_GOALKEEPER_SAVE_SPEED: f32 = 8.0;
const GOALKEEPER_SAVE_RESTITUTION: f32 = 0.35;

#[derive(Clone, Copy, Debug)]
pub(super) enum BoundaryExit {
    Touchline { positive_y: bool, crossing: Vec3 },
    GoalLine { positive_x: bool, crossing: Vec3 },
}

impl Match {
    pub(super) fn update_ball(
        &mut self,
        dt: f32,
        previous_position: Vec3,
        input: Input,
    ) -> Option<BoundaryExit> {
        let field_x = self.settings.field_length * 0.5;
        let field_y = self.settings.field_width * 0.5;
        let goal_half_width = self.settings.goal_width * 0.5;
        let goal_height = self.settings.goal_height;
        let ball_radius = self.ball.radius;

        if self.ball.position.z > ball_radius + 1.0e-4 {
            let velocity = self.ball.velocity;
            let speed = velocity.length();
            let drag_acceleration = -velocity * (speed * AIR_DRAG_COEFFICIENT);
            let magnus_acceleration = self.ball.spin.cross(velocity) * MAGNUS_COEFFICIENT;
            let magnus_length = magnus_acceleration.length();
            let magnus_acceleration = if magnus_length > 4.0 {
                magnus_acceleration * (4.0 / magnus_length)
            } else {
                magnus_acceleration
            };
            self.ball.velocity += (drag_acceleration + magnus_acceleration) * dt;
            self.ball.spin *= (-AIR_SPIN_DECAY * dt).exp();
        }
        self.ball.velocity.z -= 9.81 * dt;
        self.ball.position += self.ball.velocity * dt;

        for (frame_start, frame_end) in goal_frame_segments(field_x, goal_half_width, goal_height) {
            if let Some((contact_position, normal)) = swept_sphere_capsule_contact(
                previous_position,
                self.ball.position,
                frame_start,
                frame_end,
                ball_radius + GOAL_FRAME_RADIUS,
            ) {
                self.ball.position = contact_position + normal * (ball_radius + GOAL_FRAME_RADIUS);
                apply_contact_impulse(
                    &mut self.ball.velocity,
                    &mut self.ball.spin,
                    normal,
                    ball_radius,
                    FRAME_RESTITUTION,
                );
            }
        }

        if self.ball.position.z <= ball_radius {
            self.ball.position.z = ball_radius;
            if self.ball.velocity.z < 0.0 {
                apply_contact_impulse(
                    &mut self.ball.velocity,
                    &mut self.ball.spin,
                    Vec3::Z,
                    ball_radius,
                    0.48,
                );
            }
            let horizontal = Vec3::new(self.ball.velocity.x, self.ball.velocity.y, 0.0)
                * (0.985_f32.powf(dt * 60.0));
            self.ball.velocity.x = horizontal.x;
            self.ball.velocity.y = horizontal.y;
            if self.ball.velocity.z.abs() < 0.8 {
                self.ball.velocity.z = 0.0;
            }
        }
        let max_speed = 35.0;
        if self.ball.velocity.length() > max_speed {
            self.ball.velocity = self.ball.velocity.normalize() * max_speed;
        }
        let max_spin = 80.0;
        if self.ball.spin.length() > max_spin {
            self.ball.spin = self.ball.spin.normalize() * max_spin;
        }
        self.ball.position.z = self.ball.position.z.clamp(ball_radius, goal_height + 15.0);
        if self.resolve_goalkeeper_save(previous_position, input) && self.restart.is_some() {
            return None;
        }
        self.resolve_goal_net_contact(previous_position);
        find_out_of_play_crossing(
            previous_position,
            self.ball.position,
            field_x,
            field_y,
            ball_radius,
        )
    }

    fn resolve_goalkeeper_save(&mut self, previous_position: Vec3, input: Input) -> bool {
        if self.goal_pause > 0 {
            self.goalkeeper_dive_reaction_ticks = [None; 2];
            return false;
        }

        for side in [Side::Home, Side::Away] {
            let goal_direction = -self.attacking_sign(side);
            if self.ball.velocity.x * goal_direction <= MIN_GOALKEEPER_SAVE_SPEED {
                self.goalkeeper_dive_reaction_ticks[side.index()] = None;
                continue;
            }
            let goal_line_x = goal_direction * self.settings.field_length * 0.5;
            let on_target = predicted_goal_intercept(
                self.ball.position,
                self.ball.velocity,
                goal_line_x,
                self.settings.goal_width * 0.5,
                self.settings.goal_height,
                self.ball.radius,
            )
            .is_some();
            let dive_ready = self.advance_goalkeeper_dive_response(side, on_target);
            let keeper_position = match side {
                Side::Home => &self.home,
                Side::Away => &self.away,
            }
            .iter()
            .find(|keeper| keeper.id == 0 && !keeper.sent_off)
            .map(|keeper| keeper.position);
            let Some(keeper_position) = keeper_position else {
                continue;
            };
            if (previous_position.x - keeper_position.x) * goal_direction > 0.0 {
                continue;
            }

            let capsule_start = keeper_position + Vec3::Z * GOALKEEPER_BODY_BOTTOM;
            let capsule_end = keeper_position + Vec3::Z * GOALKEEPER_BODY_TOP;
            let lateral_reach_start = keeper_position
                + Vec3::new(
                    0.0,
                    -GOALKEEPER_LATERAL_REACH_HALF_WIDTH,
                    GOALKEEPER_LATERAL_REACH_HEIGHT,
                );
            let lateral_reach_end = keeper_position
                + Vec3::new(
                    0.0,
                    GOALKEEPER_LATERAL_REACH_HALF_WIDTH,
                    GOALKEEPER_LATERAL_REACH_HEIGHT,
                );
            let mut selected_contact: Option<(Vec3, Vec3, f32, f32)> = None;
            for (contact_start, contact_end, combined_radius) in [
                (
                    capsule_start,
                    capsule_end,
                    self.ball.radius + GOALKEEPER_BODY_RADIUS,
                ),
                (
                    lateral_reach_start,
                    lateral_reach_end,
                    self.ball.radius + GOALKEEPER_LATERAL_REACH_RADIUS,
                ),
            ] {
                let (_, _, closest_ball, closest_keeper) = closest_segment_points(
                    previous_position,
                    self.ball.position,
                    contact_start,
                    contact_end,
                );
                let separation = closest_ball - closest_keeper;
                let distance_squared = separation.length_squared();
                if distance_squared >= combined_radius * combined_radius {
                    continue;
                }
                let penetration = combined_radius - distance_squared.sqrt();
                if selected_contact
                    .is_none_or(|(_, _, _, best_penetration)| penetration > best_penetration)
                {
                    selected_contact =
                        Some((closest_ball, closest_keeper, combined_radius, penetration));
                }
            }
            if dive_ready {
                if let Some(crossing) =
                    segment_plane_crossing(previous_position, self.ball.position, keeper_position.x)
                {
                    let lateral_offset = (crossing.y - keeper_position.y).abs();
                    if lateral_offset <= GOALKEEPER_DIVE_MAX_LATERAL_REACH + 1.0e-4
                        && (GOALKEEPER_DIVE_MIN_HEIGHT..=GOALKEEPER_DIVE_MAX_HEIGHT)
                            .contains(&crossing.z)
                    {
                        let combined_radius = self.ball.radius + GOALKEEPER_DIVE_CONTACT_RADIUS;
                        let closest_keeper =
                            crossing + Vec3::X * (goal_direction * GOALKEEPER_DIVE_PLANE_OFFSET);
                        let penetration = combined_radius - GOALKEEPER_DIVE_PLANE_OFFSET;
                        if selected_contact.is_none_or(|(_, _, _, best_penetration)| {
                            penetration > best_penetration
                        }) {
                            selected_contact =
                                Some((crossing, closest_keeper, combined_radius, penetration));
                        }
                    }
                }
            }
            let Some((closest_ball, closest_keeper, combined_radius, _)) = selected_contact else {
                continue;
            };
            let separation = closest_ball - closest_keeper;

            let goal_direction_vector = Vec3::X * goal_direction;
            let normal = if separation.length_squared() > 1.0e-10 {
                separation.normalize()
            } else {
                -goal_direction_vector
            };
            self.ball.position = closest_ball + normal * combined_radius;
            self.goalkeeper_dive_reaction_ticks = [None; 2];
            let owner = Possession { side, player_id: 0 };
            if self.record_live_ball_touch(owner, input) {
                return true;
            }

            self.pending_pass = None;
            apply_contact_impulse(
                &mut self.ball.velocity,
                &mut self.ball.spin,
                normal,
                self.ball.radius,
                GOALKEEPER_SAVE_RESTITUTION,
            );
            let remaining_goalward_speed = self.ball.velocity.dot(goal_direction_vector);
            if remaining_goalward_speed > 0.0 {
                self.ball.velocity -= goal_direction_vector * (1.35 * remaining_goalward_speed);
            }
            match side {
                Side::Home => {
                    self.stats.home_saves = self.stats.home_saves.saturating_add(1);
                }
                Side::Away => {
                    self.stats.away_saves = self.stats.away_saves.saturating_add(1);
                }
            }
            return true;
        }
        false
    }

    fn advance_goalkeeper_dive_response(&mut self, side: Side, on_target: bool) -> bool {
        let reaction_ticks = &mut self.goalkeeper_dive_reaction_ticks[side.index()];
        let Some(ticks_remaining) = *reaction_ticks else {
            return false;
        };
        if !on_target {
            *reaction_ticks = None;
            return false;
        }
        if ticks_remaining == 0 {
            return true;
        }
        let remaining = ticks_remaining - 1;
        *reaction_ticks = Some(remaining);
        remaining == 0
    }

    fn resolve_goal_net_contact(&mut self, previous_position: Vec3) {
        let field_half_length = self.settings.field_length * 0.5;
        let radius = self.ball.radius;
        let positive_contact_x = field_half_length + GOAL_NET_DEPTH - radius;
        let negative_contact_x = -field_half_length - GOAL_NET_DEPTH + radius;
        let (net_index, contact_x, normal) = if previous_position.x <= positive_contact_x
            && self.ball.position.x >= positive_contact_x
        {
            (0, positive_contact_x, -Vec3::X)
        } else if previous_position.x >= negative_contact_x
            && self.ball.position.x <= negative_contact_x
        {
            (1, negative_contact_x, Vec3::X)
        } else {
            return;
        };
        let path = self.ball.position - previous_position;
        if path.x.abs() <= f32::EPSILON {
            return;
        }
        let crossing_t = ((contact_x - previous_position.x) / path.x).clamp(0.0, 1.0);
        let mut contact = previous_position.lerp(self.ball.position, crossing_t);
        contact.x = contact_x;
        let half_width = self.settings.goal_width * 0.5;
        let goal_height = self.settings.goal_height;
        if contact.y.abs() > half_width - radius
            || contact.z < radius
            || contact.z > goal_height - radius
        {
            return;
        }
        let incoming_speed = -self.ball.velocity.dot(normal);
        if incoming_speed <= 0.0 {
            return;
        }

        self.ball.position = contact;
        let across = (contact.y / self.settings.goal_width + 0.5).clamp(0.0, 1.0);
        let height = (contact.z / goal_height).clamp(0.0, 1.0);
        self.nets[net_index].impact(across, height, incoming_speed);
        apply_contact_impulse(
            &mut self.ball.velocity,
            &mut self.ball.spin,
            normal,
            radius,
            NET_RESTITUTION,
        );
    }

    pub(super) fn detect_goal(&mut self, previous_position: Vec3) {
        // Throw-ins and indirect free kicks cannot score directly before another recorded touch.
        if self.throw_in_handling_restriction.is_some()
            || self.indirect_free_kick_goal_restriction.is_some()
        {
            return;
        }
        let field_x = self.settings.field_length * 0.5;
        let goal_height = self.settings.goal_height;
        let goal_plane = field_x + self.ball.radius;
        let (crossing_x, attacking_positive_x) =
            if previous_position.x <= goal_plane && self.ball.position.x >= goal_plane {
                (goal_plane, true)
            } else if previous_position.x >= -goal_plane && self.ball.position.x <= -goal_plane {
                (-goal_plane, false)
            } else {
                return;
            };

        let x_delta = self.ball.position.x - previous_position.x;
        if x_delta.abs() <= f32::EPSILON {
            return;
        }
        let t = ((crossing_x - previous_position.x) / x_delta).clamp(0.0, 1.0);
        let crossing = previous_position.lerp(self.ball.position, t);
        let clear_half_width =
            self.settings.goal_width * 0.5 - self.ball.radius - GOAL_FRAME_RADIUS;
        let clear_height = goal_height - self.ball.radius - GOAL_FRAME_RADIUS;
        if crossing.y.abs() > clear_half_width
            || crossing.z < self.ball.radius
            || crossing.z > clear_height
        {
            return;
        }

        let home_attacks_positive = self.attacking_sign(Side::Home) > 0.0;
        let scoring_side = if attacking_positive_x == home_attacks_positive {
            Side::Home
        } else {
            Side::Away
        };
        if self
            .direct_free_kick_own_goal_restriction
            .is_some_and(|taker| taker.side != scoring_side)
            || self
                .corner_own_goal_restriction
                .is_some_and(|taker| taker.side != scoring_side)
            || self
                .goal_kick_own_goal_restriction
                .is_some_and(|taker| taker.side != scoring_side)
            || self
                .kickoff_own_goal_restriction
                .is_some_and(|taker| taker.side != scoring_side)
        {
            return;
        }
        match scoring_side {
            Side::Home => self.stats.home_goals = self.stats.home_goals.saturating_add(1),
            Side::Away => self.stats.away_goals = self.stats.away_goals.saturating_add(1),
        }
        self.stats.goals = self.stats.goals.saturating_add(1);
        self.pending_kickoff = Some(scoring_side.opponent());
        self.possession = None;
        self.goalkeeper_hand_control_ticks = None;
        self.goalkeeper_dive_reaction_ticks = [None; 2];
        self.pending_pass = None;
        self.pending_advantage = None;
        self.offside_candidates = [0; 2];
        self.goal_pause = 60;
        self.record_stoppage_pause(self.goal_pause);
    }
}

fn predicted_goal_intercept(
    position: Vec3,
    velocity: Vec3,
    goal_line_x: f32,
    goal_half_width: f32,
    goal_height: f32,
    ball_radius: f32,
) -> Option<Vec3> {
    if velocity.x.abs() <= f32::EPSILON {
        return None;
    }
    let travel_time = (goal_line_x - position.x) / velocity.x;
    if !travel_time.is_finite() || travel_time <= 0.0 {
        return None;
    }
    let crossing = Vec3::new(
        goal_line_x,
        position.y + velocity.y * travel_time,
        position.z + velocity.z * travel_time - 4.905 * travel_time * travel_time,
    );
    if crossing.y.abs() > goal_half_width - ball_radius
        || crossing.z < ball_radius
        || crossing.z > goal_height - ball_radius
    {
        return None;
    }
    Some(crossing)
}

fn segment_plane_crossing(start: Vec3, end: Vec3, plane_x: f32) -> Option<Vec3> {
    let delta_x = end.x - start.x;
    if delta_x.abs() <= f32::EPSILON {
        return None;
    }
    let fraction = (plane_x - start.x) / delta_x;
    if !(0.0..=1.0).contains(&fraction) {
        return None;
    }
    Some(start + (end - start) * fraction)
}

fn find_out_of_play_crossing(
    start: Vec3,
    end: Vec3,
    field_half_length: f32,
    field_half_width: f32,
    ball_radius: f32,
) -> Option<BoundaryExit> {
    let goal_line_limit = field_half_length + ball_radius;
    let touchline_limit = field_half_width + ball_radius;
    let mut earliest: Option<(f32, u8, BoundaryExit)> = None;

    if let Some((time, positive_x)) = axis_exit_time(start.x, end.x, goal_line_limit) {
        let mut crossing = start.lerp(end, time);
        crossing.x = if positive_x {
            goal_line_limit
        } else {
            -goal_line_limit
        };
        consider_exit(
            &mut earliest,
            time,
            0,
            BoundaryExit::GoalLine {
                positive_x,
                crossing,
            },
        );
    }
    if let Some((time, positive_y)) = axis_exit_time(start.y, end.y, touchline_limit) {
        let mut crossing = start.lerp(end, time);
        crossing.y = if positive_y {
            touchline_limit
        } else {
            -touchline_limit
        };
        consider_exit(
            &mut earliest,
            time,
            1,
            BoundaryExit::Touchline {
                positive_y,
                crossing,
            },
        );
    }

    earliest.map(|(_, _, exit)| exit)
}

fn axis_exit_time(start: f32, end: f32, limit: f32) -> Option<(f32, bool)> {
    if start <= limit && end > limit {
        Some(((limit - start) / (end - start), true))
    } else if start >= -limit && end < -limit {
        Some(((-limit - start) / (end - start), false))
    } else {
        None
    }
}

fn consider_exit(
    earliest: &mut Option<(f32, u8, BoundaryExit)>,
    time: f32,
    priority: u8,
    exit: BoundaryExit,
) {
    let replaces_current = earliest.is_none_or(|(best_time, best_priority, _)| {
        time < best_time || (time == best_time && priority < best_priority)
    });
    if replaces_current {
        *earliest = Some((time, priority, exit));
    }
}

fn goal_frame_segments(
    field_half_length: f32,
    goal_half_width: f32,
    goal_height: f32,
) -> [(Vec3, Vec3); 6] {
    let positive_x = field_half_length;
    let negative_x = -field_half_length;
    let negative_y = -goal_half_width;
    let positive_y = goal_half_width;
    [
        (
            Vec3::new(positive_x, negative_y, 0.0),
            Vec3::new(positive_x, negative_y, goal_height),
        ),
        (
            Vec3::new(positive_x, positive_y, 0.0),
            Vec3::new(positive_x, positive_y, goal_height),
        ),
        (
            Vec3::new(positive_x, negative_y, goal_height),
            Vec3::new(positive_x, positive_y, goal_height),
        ),
        (
            Vec3::new(negative_x, negative_y, 0.0),
            Vec3::new(negative_x, negative_y, goal_height),
        ),
        (
            Vec3::new(negative_x, positive_y, 0.0),
            Vec3::new(negative_x, positive_y, goal_height),
        ),
        (
            Vec3::new(negative_x, negative_y, goal_height),
            Vec3::new(negative_x, positive_y, goal_height),
        ),
    ]
}

fn apply_contact_impulse(
    velocity: &mut Vec3,
    spin: &mut Vec3,
    normal: Vec3,
    radius: f32,
    restitution: f32,
) {
    let inward_speed = velocity.dot(normal);
    if inward_speed >= 0.0 {
        return;
    }
    let normal_delta = -(1.0 + restitution) * inward_speed;
    *velocity += normal * normal_delta;

    let contact_offset = -normal * radius;
    let contact_velocity = *velocity + spin.cross(contact_offset);
    let tangential_velocity = contact_velocity - normal * contact_velocity.dot(normal);
    let tangential_speed = tangential_velocity.length();
    let friction_limit = normal_delta * 0.25;
    let friction_delta = if tangential_speed > friction_limit && tangential_speed > 1.0e-6 {
        tangential_velocity * (friction_limit / tangential_speed)
    } else {
        tangential_velocity
    };
    *velocity -= friction_delta;
    let inertia_per_mass = 0.4 * radius * radius;
    *spin += contact_offset.cross(-friction_delta) / inertia_per_mass;
}

fn swept_sphere_capsule_contact(
    path_start: Vec3,
    path_end: Vec3,
    capsule_start: Vec3,
    capsule_end: Vec3,
    combined_radius: f32,
) -> Option<(Vec3, Vec3)> {
    let path_delta = path_end - path_start;
    let (path_t, capsule_t, closest_path, closest_capsule) =
        closest_segment_points(path_start, path_end, capsule_start, capsule_end);
    let separation = closest_path - closest_capsule;
    let distance_squared = separation.length_squared();
    if distance_squared >= combined_radius * combined_radius {
        return None;
    }

    let capsule_axis = (capsule_end - capsule_start).normalize_or_zero();
    let closest_to_end = capsule_t.min(1.0 - capsule_t);
    let path_perpendicular = if closest_to_end > 1.0e-5 {
        path_delta - capsule_axis * path_delta.dot(capsule_axis)
    } else {
        path_delta
    };
    let perpendicular_length = path_perpendicular.length();
    let contact_t = if perpendicular_length > 1.0e-6 {
        let approach = (combined_radius * combined_radius - distance_squared).sqrt();
        (path_t - approach / perpendicular_length).clamp(0.0, path_t)
    } else {
        path_t
    };
    let contact_position = path_start + path_delta * contact_t;
    let segment_delta = capsule_end - capsule_start;
    let segment_length_squared = segment_delta.length_squared();
    let contact_capsule_t = if segment_length_squared > 1.0e-8 {
        ((contact_position - capsule_start).dot(segment_delta) / segment_length_squared)
            .clamp(0.0, 1.0)
    } else {
        0.0
    };
    let contact_capsule = capsule_start + segment_delta * contact_capsule_t;
    let contact_separation = contact_position - contact_capsule;
    let normal = if contact_separation.length_squared() > 1.0e-10 {
        contact_separation.normalize()
    } else {
        -path_perpendicular.normalize_or_zero()
    };
    let normal = if normal.length_squared() > 0.5 {
        normal
    } else {
        Vec3::X
    };
    Some((contact_position, normal))
}

fn closest_segment_points(p0: Vec3, p1: Vec3, q0: Vec3, q1: Vec3) -> (f32, f32, Vec3, Vec3) {
    let first = p1 - p0;
    let second = q1 - q0;
    let offset = p0 - q0;
    let a = first.length_squared();
    let e = second.length_squared();
    let f = second.dot(offset);

    let (mut s, mut t);
    if a <= 1.0e-8 && e <= 1.0e-8 {
        s = 0.0;
        t = 0.0;
    } else if a <= 1.0e-8 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = first.dot(offset);
        if e <= 1.0e-8 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = first.dot(second);
            let denominator = a * e - b * b;
            s = if denominator.abs() > 1.0e-8 {
                ((b * f - c * e) / denominator).clamp(0.0, 1.0)
            } else {
                0.0
            };
            t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
        }
    }
    (s, t, p0 + first * s, q0 + second * t)
}
