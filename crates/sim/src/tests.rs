use super::{
    referees::{PENALTY_AREA_DEPTH, PENALTY_AREA_HALF_WIDTH},
    *,
};

fn quick() -> Settings {
    Settings {
        half_seconds: 20.0,
        max_steps: 100_000,
        ..Settings::default()
    }
}

fn live_match(seed: u64, settings: Settings) -> Result<Match, SimError> {
    let mut game = super::Match::new(seed, settings).expect("valid settings");
    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default())
            .expect("complete opening kickoff");
    }
    assert!(game.restart.is_none());
    game.possession = None;
    game.last_touch = None;
    game.restart_taker = None;
    game.restart_taker_since_step = None;
    game.kickoff_taker = None;
    game.pending_pass = None;
    game.ball.position = Vec3::new(0.0, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
    Ok(game)
}

fn assert_penalty_setup_players_legal(game: &Match, awarded_to: Side) {
    let attack_sign = game.attacking_sign(awarded_to);
    let mark = Vec3::new(game.ball.position.x, game.ball.position.y, 0.0);
    let defending_goalkeeper = Possession {
        side: awarded_to.opponent(),
        player_id: 0,
    };
    let kicker = game
        .possession
        .filter(|owner| owner.side == awarded_to)
        .or_else(|| {
            let team = if awarded_to == Side::Home {
                &game.home
            } else {
                &game.away
            };
            team.iter()
                .filter(|player| !player.sent_off)
                .min_by(|first, second| {
                    let first_offset =
                        Vec3::new(first.position.x - mark.x, first.position.y - mark.y, 0.0);
                    let second_offset =
                        Vec3::new(second.position.x - mark.x, second.position.y - mark.y, 0.0);
                    first_offset
                        .length_squared()
                        .total_cmp(&second_offset.length_squared())
                        .then_with(|| first.id.cmp(&second.id))
                })
                .map(|player| Possession {
                    side: awarded_to,
                    player_id: player.id,
                })
        });
    let field_half_length = game.settings.field_length * 0.5;
    let field_half_width = game.settings.field_width * 0.5;

    for player in game.home.iter().chain(game.away.iter()) {
        let identity = Possession {
            side: player.side,
            player_id: player.id,
        };
        if player.sent_off || identity == defending_goalkeeper || Some(identity) == kicker {
            continue;
        }

        assert!(
            player.position.x.abs() <= field_half_length - 0.5 + 1.0e-3,
            "active player {} {:?} left the pitch length margin: {:?}",
            player.id,
            player.side,
            player.position
        );
        assert!(
            player.position.y.abs() <= field_half_width - 0.5 + 1.0e-3,
            "active player {} {:?} left the pitch width margin: {:?}",
            player.id,
            player.side,
            player.position
        );
        assert!(
            player.position.x * attack_sign <= mark.x * attack_sign + 1.0e-3,
            "active player {} {:?} stood in front of the penalty mark: {:?}",
            player.id,
            player.side,
            player.position
        );
        let offset = Vec3::new(player.position.x - mark.x, player.position.y - mark.y, 0.0);
        assert!(
            offset.length() >= 9.15 - 1.0e-3,
            "active player {} {:?} is too close to the penalty mark: {:?}",
            player.id,
            player.side,
            player.position
        );
        let distance_from_goal_line = field_half_length - player.position.x * attack_sign;
        let inside_penalty_area = (0.0..=PENALTY_AREA_DEPTH).contains(&distance_from_goal_line)
            && player.position.y.abs() <= PENALTY_AREA_HALF_WIDTH;
        assert!(
            !inside_penalty_area,
            "active player {} {:?} remained in the penalty area: {:?}",
            player.id, player.side, player.position
        );
    }
}

fn stage_missed_slide_foul(game: &mut Match, foul_x: f32) {
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.restart = None;
    game.pending_restart = None;
    game.pending_advantage = None;
    game.goal_pause = 0;
    game.controlled_player = 9;
    game.switch_latched = false;
    game.tackle_latched = false;
    game.slide_tackle_latched = false;
    game.home[9].position = Vec3::new(foul_x + 1.73, 0.0, 0.0);
    game.home[9].velocity = Vec3::ZERO;
    game.away[9].position = Vec3::new(foul_x + 0.58, 0.0, 0.0);
    game.away[9].velocity = Vec3::ZERO;
    game.possession = Some(carrier);
    game.last_touch = Some(carrier);
    game.pending_pass = None;
    game.ball.position = Vec3::new(foul_x, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
}

fn give_home_control(game: &mut Match) {
    let index = game
        .controlled_player
        .min(game.home.len().saturating_sub(1));
    let player_id = game.home[index].id;
    let position = game.home[index].position;
    game.possession = Some(Possession {
        side: Side::Home,
        player_id,
    });
    game.ball.position = position + Vec3::X * 0.58 + Vec3::Z * game.ball.radius;
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
}

fn stage_pass_for_offside(
    game: &mut Match,
    side: Side,
    receiver_progress: f32,
    second_last_progress: f32,
) -> Possession {
    let attack_sign = game.attacking_sign(side);
    let (attackers, defenders) = if side == Side::Home {
        (&mut game.home, &mut game.away)
    } else {
        (&mut game.away, &mut game.home)
    };
    for player in attackers.iter_mut() {
        player.position = Vec3::new(-20.0 * attack_sign, player.id as f32 * 2.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    for player in defenders.iter_mut() {
        let progress = match player.id {
            0 => second_last_progress + 5.0,
            1 => second_last_progress,
            _ => second_last_progress - 3.0,
        };
        player.position = Vec3::new(progress * attack_sign, player.id as f32 * 2.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    let passer = Possession { side, player_id: 9 };
    let receiver = Possession { side, player_id: 6 };
    let attackers = if side == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    attackers[passer.player_id].position = Vec3::new(-5.0 * attack_sign, 0.0, 0.0);
    attackers[receiver.player_id].position = Vec3::new(receiver_progress * attack_sign, 0.0, 0.0);
    game.ball.position = Vec3::new(0.0, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.possession = Some(passer);
    game.apply_kick(
        side,
        passer.player_id,
        gameplay::KickAction::Pass,
        Input::default(),
    );
    receiver
}

fn set_ball_for_receiver(game: &mut Match, receiver: Possession) {
    let players = if receiver.side == Side::Home {
        &game.home
    } else {
        &game.away
    };
    let position = players[receiver.player_id].position;
    game.ball.position = position + Vec3::new(0.4, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
}

fn kick_contact_steps(game: &Match) -> usize {
    let marker = game
        .kick_controller
        .clip
        .events
        .iter()
        .find(|event| event.name == "ball_contact")
        .expect("authored ball-contact event");
    (f64::from(marker.time) / f64::from(game.settings.fixed_dt)).ceil() as usize
}

fn kick_playback_steps(game: &Match) -> usize {
    (f64::from(game.kick_controller.clip.duration) / f64::from(game.settings.fixed_dt)).ceil()
        as usize
}

#[test]
fn opening_kickoff_lines_up_both_teams_and_pauses_until_home_takes_possession() {
    let mut game = super::Match::new(1240, quick()).expect("valid settings");
    let kickoff = game.restart.expect("opening kickoff countdown");
    assert_eq!(kickoff.kind, RestartKind::KickOff);
    assert_eq!(kickoff.awarded_to, Side::Home);
    assert_eq!(kickoff.position, Vec3::new(0.0, 0.0, game.ball.radius));
    assert_eq!(game.ball.position, kickoff.position);
    assert_eq!(game.home[9].position, Vec3::ZERO);

    for player in game.home.iter().chain(game.away.iter()) {
        if player.side == Side::Home && player.id == 9 {
            continue;
        }
        let distance_from_center = Vec3::new(player.position.x, player.position.y, 0.0).length();
        assert!(distance_from_center >= 9.15);
        assert!(player.position.x * game.attacking_sign(player.side) <= -9.15);
    }

    for _ in 0..RESTART_PAUSE_TICKS - 1 {
        game.step(Input::default()).expect("count down kickoff");
        assert_eq!(game.half_time, 0.0);
    }
    assert_eq!(game.restart.expect("last kickoff tick").ticks_remaining, 1);
    game.step(Input::default())
        .expect("release kickoff to Home");
    assert!(game.restart.is_none());
    let owner = game.possession.expect("Home receives kickoff");
    assert_eq!(owner.side, Side::Home);
    assert_eq!(owner.player_id, 9);
    assert_eq!(game.last_touch, Some(owner));
}

#[test]
fn opening_kickoff_pass_uses_the_authored_ball_contact_event() {
    let mut game = super::Match::new(1241, quick()).expect("valid settings");
    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default()).expect("complete kickoff setup");
    }
    let contact_steps = kick_contact_steps(&game);
    let pass = Input {
        pass: true,
        ..Input::default()
    };
    for _ in 0..contact_steps - 1 {
        game.step(pass).expect("prepare kickoff pass");
        assert_eq!(game.stats.home_passes, 0);
        assert!(game.pending_pass.is_none());
    }
    game.step(pass).expect("kickoff pass contact");
    assert!(game.ball.velocity.length() > 1.0);
    assert!(game
        .pending_pass
        .is_some_and(|origin| origin.side == Side::Home && origin.player_id == 9));
}

#[test]
fn away_ai_shot_waits_for_ball_contact_and_keeps_its_kick_animation() {
    let mut game = live_match(1242, quick()).expect("valid settings");
    let owner = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.away[9].position = Vec3::new(-40.0, 0.0, 0.0);
    game.possession = Some(owner);
    game.ball.position = Vec3::new(-40.58, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
    let contact_steps = kick_contact_steps(&game);

    for tick in 0..contact_steps - 1 {
        game.step(Input::default()).expect("prepare AI shot");
        assert_eq!(game.stats.away_shots, 0);
        if tick == 0 {
            assert_eq!(
                game.active_kick_animation()
                    .expect("Away kick animation starts")
                    .side,
                Side::Away
            );
        }
    }
    game.step(Input::default()).expect("AI shot contact event");
    assert_eq!(game.stats.away_shots, 1);
    assert!(
        game.ball.velocity.x < -1.0,
        "Away AI shot should travel toward its negative-X goal, got {:?}",
        game.ball.velocity
    );
    assert_eq!(game.possession, None);
    assert_eq!(
        game.active_kick_animation()
            .expect("Away clip continues after contact")
            .side,
        Side::Away
    );

    for _ in contact_steps..kick_playback_steps(&game) {
        game.step(Input::default()).expect("finish Away kick clip");
    }
    assert_eq!(game.active_kick_animation(), None);
}

#[test]
fn away_ai_shot_targets_the_open_goal_side() {
    let mut game = live_match(1247, quick()).expect("valid settings");
    let owner = Possession {
        side: Side::Away,
        player_id: 9,
    };
    for player in &mut game.home {
        player.position = Vec3::new(-35.0, if player.id % 2 == 0 { 30.0 } else { -30.0 }, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.home[0].position = Vec3::new(-51.5, -2.4, 0.0);
    game.away[9].position = Vec3::new(-40.0, 0.0, 0.0);
    game.possession = Some(owner);
    game.ball.position = Vec3::new(-40.58, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    game.apply_kick(
        Side::Away,
        owner.player_id,
        gameplay::KickAction::Shot,
        Input::default(),
    );

    assert!(game.ball.velocity.x < -1.0);
    assert!(game.ball.velocity.y > 1.0);
}

#[test]
fn human_home_shot_keeps_center_target_when_keeper_shifts() {
    let mut game = live_match(1248, quick()).expect("valid settings");
    let owner = Possession {
        side: Side::Home,
        player_id: 9,
    };
    for player in &mut game.away {
        player.position = Vec3::new(35.0, if player.id % 2 == 0 { 30.0 } else { -30.0 }, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.away[0].position = Vec3::new(51.5, -2.4, 0.0);
    game.home[9].position = Vec3::new(40.0, 0.0, 0.0);
    game.possession = Some(owner);
    game.ball.position = Vec3::new(40.58, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    game.apply_kick(
        Side::Home,
        owner.player_id,
        gameplay::KickAction::Shot,
        Input::default(),
    );

    assert!(game.ball.velocity.x > 1.0);
    assert!(game.ball.velocity.y.abs() < 2.0);
}

#[test]
fn away_ai_pass_waits_for_ball_contact_and_records_its_origin() {
    let mut game = live_match(1243, quick()).expect("valid settings");
    let owner = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.away[9].position = Vec3::ZERO;
    game.home[9].position = Vec3::new(4.0, 0.0, 0.0);
    game.possession = Some(owner);
    game.ball.position = Vec3::new(-0.58, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
    let contact_steps = kick_contact_steps(&game);

    for _ in 0..contact_steps - 1 {
        game.step(Input::default()).expect("prepare AI pass");
        assert_eq!(game.stats.away_passes, 0);
        assert!(game.pending_pass.is_none());
    }
    game.step(Input::default()).expect("AI pass contact event");
    assert!(game.ball.velocity.length() > 1.0);
    assert_eq!(game.stats.away_passes, 0);
    assert!(game
        .pending_pass
        .is_some_and(|origin| origin.side == Side::Away && origin.player_id == 9));
}

#[test]
fn away_ai_pass_prefers_a_clear_lane_over_the_nearest_blocked_receiver() {
    let mut game = live_match(1244, quick()).expect("valid settings");
    let owner = Possession {
        side: Side::Away,
        player_id: 9,
    };
    for player in &mut game.away {
        player.position = Vec3::new(-10.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.away[9].position = Vec3::new(-15.0, 0.0, 0.0);
    game.away[8].position = Vec3::new(-22.0, 0.0, 0.0);
    game.away[7].position = Vec3::new(-20.0, 10.0, 0.0);
    for player in &mut game.home {
        player.position = Vec3::new(-30.0, if player.id % 2 == 0 { 33.0 } else { -33.0 }, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.home[0].position = Vec3::new(-20.0, 0.0, 0.0);
    game.ball.position = Vec3::new(-15.0, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.possession = Some(owner);

    game.apply_kick(
        Side::Away,
        owner.player_id,
        gameplay::KickAction::Pass,
        Input::default(),
    );

    assert!(game.ball.velocity.x < -1.0);
    assert!(game.ball.velocity.y > 1.0);
    assert!(game
        .pending_pass
        .is_some_and(|origin| origin.side == Side::Away && origin.player_id == 9));
}

#[test]
fn away_ai_pass_avoids_an_open_but_offside_receiver() {
    let mut game = live_match(1245, quick()).expect("valid settings");
    let owner = Possession {
        side: Side::Away,
        player_id: 9,
    };
    for player in &mut game.away {
        player.sent_off = !matches!(player.id, 7..=9);
        player.position = Vec3::new(-8.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.away[9].position = Vec3::new(-15.0, 0.0, 0.0);
    game.away[8].position = Vec3::new(-18.0, 10.0, 0.0);
    game.away[7].position = Vec3::new(-35.0, -20.0, 0.0);
    for player in &mut game.home {
        player.position = Vec3::new(-30.0, if player.id % 2 == 0 { 33.0 } else { -33.0 }, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.home[0].position = Vec3::new(-18.0, 8.0, 0.0);
    game.home[1].position = Vec3::new(-15.0, 1.0, 0.0);
    game.ball.position = Vec3::new(-15.0, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.possession = Some(owner);

    game.apply_kick(
        Side::Away,
        owner.player_id,
        gameplay::KickAction::Pass,
        Input::default(),
    );

    assert_ne!(game.offside_candidates[Side::Away.index()] & (1 << 7), 0);
    assert!(game.ball.velocity.x < -1.0);
    assert!(game.ball.velocity.y > 1.0);
}

#[test]
fn away_ai_dribbles_without_pressure_and_passes_when_closed_down() {
    let owner = Possession {
        side: Side::Away,
        player_id: 9,
    };
    let mut unpressured = live_match(1249, quick()).expect("valid settings");
    for player in &mut unpressured.home {
        player.position = Vec3::new(20.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    unpressured.away[9].position = Vec3::new(-10.0, 0.0, 0.0);
    unpressured.possession = Some(owner);
    unpressured.ball.position = Vec3::new(-10.58, 0.0, unpressured.ball.radius);
    unpressured.ball.velocity = Vec3::ZERO;
    let starting_x = unpressured.away[9].position.x;

    unpressured
        .step(Input::default())
        .expect("unpressured carrier dribbles");

    assert_eq!(unpressured.possession, Some(owner));
    assert!(unpressured.pending_pass.is_none());
    assert_eq!(unpressured.active_kick_animation(), None);
    assert!(unpressured.away[9].position.x < starting_x);
    assert_eq!(
        unpressured.ai_kick_action(Side::Away, 0),
        Some(gameplay::KickAction::Pass),
        "the AI goalkeeper should distribute rather than dribble"
    );

    let mut pressure_edge = live_match(1250, quick()).expect("valid settings");
    for player in &mut pressure_edge.home {
        player.position = Vec3::new(20.0, 30.0, 0.0);
    }
    pressure_edge.away[9].position = Vec3::new(-10.0, 0.0, 0.0);
    pressure_edge.home[1].position = Vec3::new(-4.5, 0.0, 0.0);
    assert_eq!(
        pressure_edge.ai_kick_action(Side::Away, 9),
        Some(gameplay::KickAction::Pass),
        "pressure exactly at 5.5 m triggers a pass"
    );
    pressure_edge.home[1].position.x = -4.499;
    assert_eq!(
        pressure_edge.ai_kick_action(Side::Away, 9),
        None,
        "pressure just beyond 5.5 m leaves the carrier free to dribble"
    );

    let mut pressured = live_match(1251, quick()).expect("valid settings");
    for player in &mut pressured.home {
        player.position = Vec3::new(20.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    pressured.home[1].position = Vec3::new(-12.0, 0.0, 0.0);
    pressured.away[9].position = Vec3::new(-10.0, 0.0, 0.0);
    pressured.possession = Some(owner);
    pressured.ball.position = Vec3::new(-10.58, 0.0, pressured.ball.radius);
    pressured.ball.velocity = Vec3::ZERO;
    let contact_steps = kick_contact_steps(&pressured);

    for _ in 0..contact_steps {
        pressured
            .step(Input::default())
            .expect("pressured carrier starts a pass");
    }

    assert!(pressured.ball.velocity.length() > 1.0);
    assert!(pressured
        .pending_pass
        .is_some_and(|origin| origin.side == Side::Away && origin.player_id == owner.player_id));
}

#[test]
fn away_ai_clears_only_inside_own_penalty_area_under_immediate_pressure() {
    let mut game = live_match(1252, quick()).expect("valid settings");
    for player in &mut game.home {
        player.position = Vec3::new(20.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.away[9].position = Vec3::new(44.0, 0.0, 0.0);
    game.away[9].stamina = 0.30;
    game.home[1].position = Vec3::new(47.0, 0.0, 0.0);
    assert_eq!(
        game.ai_kick_action(Side::Away, 9),
        Some(gameplay::KickAction::Clear),
        "pressure exactly at 3 m triggers an emergency clearance"
    );

    game.home[1].position.x = 47.001;
    assert_eq!(
        game.ai_kick_action(Side::Away, 9),
        Some(gameplay::KickAction::Pass),
        "pressure just beyond 3 m uses the ordinary pressured pass"
    );

    game.away[9].position.x = 36.0;
    game.home[1].position.x = 39.0;
    assert_eq!(
        game.ai_kick_action(Side::Away, 9),
        Some(gameplay::KickAction::Clear),
        "the own penalty-area depth boundary is included"
    );

    game.away[9].position.x = 35.999;
    game.home[1].position.x = 38.999;
    assert_eq!(
        game.ai_kick_action(Side::Away, 9),
        Some(gameplay::KickAction::Pass),
        "outside the own penalty-area depth the player passes"
    );

    game.away[9].position = Vec3::new(44.0, 20.151, 0.0);
    game.home[1].position = Vec3::new(46.0, 20.151, 0.0);
    assert_eq!(
        game.ai_kick_action(Side::Away, 9),
        Some(gameplay::KickAction::Pass),
        "outside the penalty-area width the player passes"
    );

    game.away[0].position = Vec3::new(44.0, 0.0, 0.0);
    game.home[1].position = Vec3::new(46.0, 0.0, 0.0);
    assert_eq!(
        game.ai_kick_action(Side::Away, 0),
        Some(gameplay::KickAction::Pass),
        "the goalkeeper continues to distribute instead of clearing"
    );
}

fn stage_unpressured_ai_carrier(
    game: &mut Match,
    side: Side,
    has_onside_receiver: bool,
) -> Possession {
    let attack_sign = game.attacking_sign(side);
    let owner = Possession { side, player_id: 9 };
    let opponents = if side == Side::Home {
        &mut game.away
    } else {
        &mut game.home
    };
    for player in opponents {
        player.position = Vec3::new(attack_sign * 30.0, (player.id as f32 - 5.0) * 3.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    let teammates = if side == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    for player in teammates {
        player.position = if player.id == owner.player_id {
            Vec3::ZERO
        } else if has_onside_receiver && player.id == 8 {
            Vec3::new(attack_sign * 8.0, 12.0, 0.0)
        } else if has_onside_receiver {
            Vec3::new(-attack_sign * 10.0, (player.id as f32 - 5.0) * 3.0, 0.0)
        } else {
            Vec3::new(attack_sign * 35.0, (player.id as f32 - 5.0) * 3.0, 0.0)
        };
        player.velocity = Vec3::ZERO;
    }
    game.possession = Some(owner);
    game.last_touch = Some(owner);
    game.ball.position = Vec3::new(0.0, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
    owner
}

fn set_ai_carrier_stamina(game: &mut Match, owner: Possession, stamina: f32) {
    let team = if owner.side == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    team.iter_mut()
        .find(|player| player.id == owner.player_id)
        .expect("AI carrier exists")
        .stamina = stamina;
}

#[test]
fn low_stamina_ai_carrier_passes_at_threshold_only_with_onside_receiver() {
    for side in [Side::Home, Side::Away] {
        let mut game = live_match(1380 + side.index() as u64, quick()).expect("valid settings");
        let owner = stage_unpressured_ai_carrier(&mut game, side, true);

        set_ai_carrier_stamina(&mut game, owner, 0.3001);
        assert_eq!(game.ai_kick_action(side, owner.player_id), None);
        set_ai_carrier_stamina(&mut game, owner, 0.30);
        assert_eq!(
            game.ai_kick_action(side, owner.player_id),
            Some(gameplay::KickAction::Pass),
            "the inclusive low-stamina threshold requests a pass for {side:?}"
        );
        set_ai_carrier_stamina(&mut game, owner, 0.0);
        assert_eq!(
            game.ai_kick_action(side, owner.player_id),
            Some(gameplay::KickAction::Pass)
        );
    }
}

#[test]
fn low_stamina_ai_carrier_keeps_carry_when_all_receivers_are_offside() {
    for side in [Side::Home, Side::Away] {
        let mut game = live_match(1382 + side.index() as u64, quick()).expect("valid settings");
        let owner = stage_unpressured_ai_carrier(&mut game, side, false);
        set_ai_carrier_stamina(&mut game, owner, 0.30);

        assert_eq!(game.ai_kick_action(side, owner.player_id), None);
    }
}

#[test]
fn low_stamina_ai_pass_waits_for_authored_ball_contact_for_both_sides() {
    for side in [Side::Home, Side::Away] {
        let mut game = live_match(1384 + side.index() as u64, quick()).expect("valid settings");
        let owner = stage_unpressured_ai_carrier(&mut game, side, true);
        game.controlled_player = game
            .home
            .iter()
            .position(|player| player.id == 0)
            .expect("Home goalkeeper exists");
        set_ai_carrier_stamina(&mut game, owner, 0.20);
        let contact_steps = kick_contact_steps(&game);
        let mut twin = game.clone();

        for _ in 0..contact_steps - 1 {
            game.step(Input::default())
                .expect("advance AI pass before contact");
            twin.step(Input::default())
                .expect("advance deterministic twin before contact");
            assert_eq!(game.possession, Some(owner));
            assert!(game.pending_pass.is_none());
            assert_eq!(game.state_hash(), twin.state_hash());
        }
        game.step(Input::default())
            .expect("apply AI pass at contact");
        twin.step(Input::default())
            .expect("apply deterministic AI pass at contact");

        assert_eq!(game.state_hash(), twin.state_hash());
        assert_eq!(game.possession, None);
        assert!(game
            .pending_pass
            .is_some_and(|pass| { pass.side == side && pass.player_id == owner.player_id }));
        assert!(game.ball.velocity.length() > 1.0);
    }
}

#[test]
fn low_stamina_ai_rule_preserves_shot_priority_and_human_control() {
    for side in [Side::Home, Side::Away] {
        let mut game = live_match(1386 + side.index() as u64, quick()).expect("valid settings");
        let owner = stage_unpressured_ai_carrier(&mut game, side, true);
        let attack_sign = game.attacking_sign(side);
        let shot_x = attack_sign * (game.settings.field_length * 0.5 - 10.0);
        game.ball.position = Vec3::new(shot_x, 0.0, game.ball.radius);
        let team = if side == Side::Home {
            &mut game.home
        } else {
            &mut game.away
        };
        team.iter_mut()
            .find(|player| player.id == owner.player_id)
            .expect("AI carrier exists")
            .position
            .x = shot_x;
        set_ai_carrier_stamina(&mut game, owner, 0.10);
        assert_eq!(
            game.ai_kick_action(side, owner.player_id),
            Some(gameplay::KickAction::Shot)
        );
    }

    let mut human = live_match(1388, quick()).expect("valid settings");
    let owner = stage_unpressured_ai_carrier(&mut human, Side::Home, true);
    human.controlled_player = human
        .home
        .iter()
        .position(|player| player.id == owner.player_id)
        .expect("controlled Home player exists");
    set_ai_carrier_stamina(&mut human, owner, 0.10);

    human
        .step(Input::default())
        .expect("idle human-controlled carrier");

    assert_eq!(human.possession, Some(owner));
    assert!(human.active_kick_animation().is_none());
    assert!(human.pending_pass.is_none());
}

#[test]
fn away_ai_clear_plays_at_ball_contact_and_sends_ball_upfield() {
    let owner = Possession {
        side: Side::Away,
        player_id: 9,
    };
    let mut game = live_match(1253, quick()).expect("valid settings");
    for player in &mut game.home {
        player.position = Vec3::new(20.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.home[1].position = Vec3::new(46.5, 0.0, 0.0);
    game.away[9].position = Vec3::new(44.0, 0.0, 0.0);
    game.possession = Some(owner);
    game.last_touch = Some(owner);
    game.pending_pass = None;
    game.ball.position = Vec3::new(43.42, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;

    let mut twin = game.clone();
    let contact_steps = kick_contact_steps(&game);
    assert!(contact_steps > 0);
    for _ in 0..contact_steps - 1 {
        game.step(Input::default())
            .expect("advance before clear contact");
        twin.step(Input::default())
            .expect("advance deterministic clear twin");
        assert_eq!(game.possession, Some(owner));
        assert_eq!(game.state_hash(), twin.state_hash());
    }
    game.step(Input::default()).expect("apply clear at contact");
    twin.step(Input::default())
        .expect("apply deterministic clear at contact");

    assert_eq!(game.state_hash(), twin.state_hash());
    assert_eq!(game.possession, None);
    assert_eq!(game.last_touch, Some(owner));
    assert!(game.pending_pass.is_none());
    assert!(
        game.ball.velocity.x < -20.0,
        "clear travels toward Away's attack"
    );
    assert!(
        game.ball.velocity.z > 3.0,
        "clear lifts the ball from the ground"
    );
    assert_eq!(game.stats.away_shots, 0);
    assert_eq!(game.stats.away_passes, 0);
}

#[test]
fn human_home_pass_keeps_the_nearest_receiver_target() {
    let mut game = live_match(1246, quick()).expect("valid settings");
    let owner = Possession {
        side: Side::Home,
        player_id: 9,
    };
    for player in &mut game.home {
        player.position = Vec3::new(20.0, 25.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.home[9].position = Vec3::ZERO;
    game.home[8].position = Vec3::new(3.0, 0.0, 0.0);
    game.home[7].position = Vec3::new(0.0, 7.0, 0.0);
    game.possession = Some(owner);
    game.ball.position = Vec3::new(0.58, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    game.apply_kick(
        Side::Home,
        owner.player_id,
        gameplay::KickAction::Pass,
        Input::default(),
    );

    assert!(game.ball.velocity.x > 1.0);
    assert!(game.ball.velocity.y.abs() < 0.1);
}

fn advance_to_second_half(game: &mut Match) {
    let steps = (game.settings.half_seconds / game.settings.fixed_dt).ceil() as usize + 2;
    for _ in 0..steps {
        if game.phase == MatchPhase::SecondHalf {
            break;
        }
        game.step(Input::default()).expect("advance match phase");
    }
    assert_eq!(game.phase, MatchPhase::SecondHalf);
    while game.restart.is_some() {
        game.step(Input::default())
            .expect("complete second-half kickoff");
    }
}

#[test]
fn equal_seed_and_inputs_are_bitwise_deterministic() {
    let mut a = live_match(1234, quick()).expect("valid settings");
    let mut b = live_match(1234, quick()).expect("valid settings");
    for i in 0..1500 {
        let input = Input {
            movement: Vec3::new(
                if i % 23 < 12 { 1.0 } else { -0.2 },
                if i % 41 < 20 { 0.3 } else { -0.3 },
                0.0,
            ),
            sprint: i % 7 == 0,
            pass: i % 59 == 0,
            shoot: i % 97 == 0,
            clear: false,
            offside_toggle: false,
            restart_release: i % 239 == 0,
            switch_player: i % 211 == 0,
            tackle: false,
            slide_tackle: false,
        };
        a.step(input).expect("step");
        b.step(input).expect("step");
        assert_eq!(a.state_hash(), b.state_hash());
    }
}

#[test]
fn ball_energy_and_player_positions_remain_bounded() {
    let mut game = live_match(7, quick()).expect("valid settings");
    game.ball.velocity = Vec3::new(34.0, 20.0, 16.0);
    for i in 0..6000 {
        game.step(Input {
            movement: Vec3::new((i as f32 * 0.03).sin(), (i as f32 * 0.02).cos(), 0.0),
            sprint: true,
            ..Input::default()
        })
        .expect("step");
        assert!(game.ball.velocity.length() <= 35.001);
        assert!(game.ball.position.z >= game.ball.radius);
        for p in game.home.iter().chain(game.away.iter()) {
            assert!(p.position.x.abs() <= game.settings.field_length * 0.5 - 0.5 + 1.0e-4);
            assert!(p.position.y.abs() <= game.settings.field_width * 0.5 - 0.5 + 1.0e-4);
        }
    }
}

#[test]
fn post_collision_rebounds_ball_without_increasing_speed() {
    let mut game = live_match(99, quick()).expect("valid settings");
    let field_x = game.settings.field_length * 0.5;
    let post_y = game.settings.goal_width * 0.5;
    game.ball.position = Vec3::new(field_x - 0.25, post_y - 0.08, 1.0);
    game.ball.velocity = Vec3::new(35.0, 0.0, 0.0);
    let speed_before = game.ball.velocity.length();

    game.step(Input::default()).expect("step into post");

    assert!(game.ball.velocity.is_finite());
    assert!(game.ball.position.is_finite());
    assert!(
        game.ball.velocity.x < 0.0,
        "post hit should reverse forward travel"
    );
    assert!(
        game.ball.spin.length() > 0.01,
        "off-center impact transfers spin"
    );
    assert!(game.ball.velocity.length() <= speed_before + 1.0e-4);
}

#[test]
fn crossbar_collision_rebounds_ball_without_increasing_speed() {
    let mut game = live_match(100, quick()).expect("valid settings");
    let field_x = game.settings.field_length * 0.5;
    game.ball.position = Vec3::new(field_x - 0.25, 0.0, game.settings.goal_height - 0.05);
    game.ball.velocity = Vec3::new(35.0, 0.0, 0.0);
    let speed_before = game.ball.velocity.length();

    game.step(Input::default()).expect("step into crossbar");

    assert!(game.ball.velocity.is_finite());
    assert!(game.ball.position.is_finite());
    assert!(
        game.ball.velocity.x < 0.0,
        "crossbar hit should send ball back"
    );
    assert!(game.ball.velocity.length() <= speed_before + 1.0e-4);
}

#[test]
fn fast_goal_plane_crossing_scores_once_then_resets_after_goal_pause() {
    let mut game = live_match(99, quick()).expect("valid settings");
    let field_x = game.settings.field_length * 0.5;
    game.ball.position = Vec3::new(field_x - 0.1, 0.0, 1.0);
    game.ball.velocity = Vec3::new(35.0, 0.0, 0.0);

    game.step(Input::default())
        .expect("high-speed goal-plane crossing");

    assert_eq!(game.stats.home_goals, 1);
    assert_eq!(game.stats.goals, 1);
    assert!(game.ball.position.x > field_x);
    for _ in 0..60 {
        game.step(Input::default()).expect("step during goal pause");
    }
    assert_eq!(game.stats.goals, 1);
    assert_eq!(game.ball.position, Vec3::new(0.0, 0.0, game.ball.radius));
}

#[test]
fn direct_throw_in_cannot_score_and_uses_goal_kick_or_corner_in_both_directions() {
    let cases = [
        (Side::Home, 1.0, RestartKind::GoalKick, Side::Away),
        (Side::Home, -1.0, RestartKind::Corner, Side::Away),
        (Side::Away, -1.0, RestartKind::GoalKick, Side::Home),
        (Side::Away, 1.0, RestartKind::Corner, Side::Home),
    ];
    for (index, (throwing_side, goal_direction, expected_kind, expected_team)) in
        cases.into_iter().enumerate()
    {
        let (mut game, taker) = released_throw_in_by_side(1200 + index as u64, throwing_side);
        let field_x = game.settings.field_length * 0.5;
        for player in game.home.iter_mut().chain(game.away.iter_mut()) {
            player.position = Vec3::new(0.0, 25.0, 0.0);
            player.velocity = Vec3::ZERO;
        }
        game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
        game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);
        assert_eq!(game.throw_in_handling_restriction, Some(taker));

        game.step(Input::default())
            .expect("direct throw-in crossing the goal plane");

        assert_eq!(game.stats.goals, 0);
        let restart = game
            .restart
            .expect("goal-line restart follows an invalid score");
        assert_eq!(restart.kind, expected_kind);
        assert_eq!(restart.awarded_to, expected_team);
        assert_eq!(game.throw_in_handling_restriction, None);
        match expected_kind {
            RestartKind::GoalKick => assert_eq!(game.stats.goal_kicks, 1),
            RestartKind::Corner => assert_eq!(game.stats.corners, 1),
            _ => panic!("direct throw-in goal must become a goal kick or corner"),
        }
    }
}

#[test]
fn throw_in_can_score_after_another_player_records_a_live_touch() {
    for (index, throwing_side) in [Side::Home, Side::Away].into_iter().enumerate() {
        let (mut game, taker) = released_throw_in_by_side(1210 + index as u64, throwing_side);
        let intermediate = Possession {
            side: throwing_side,
            player_id: if taker.player_id == 8 { 7 } else { 8 },
        };
        assert!(!game.record_live_ball_touch(intermediate, Input::default()));
        assert_eq!(game.throw_in_handling_restriction, None);
        assert_eq!(game.last_touch, Some(intermediate));

        for player in game.home.iter_mut().chain(game.away.iter_mut()) {
            player.position = Vec3::new(0.0, 25.0, 0.0);
            player.velocity = Vec3::ZERO;
        }
        let goal_direction = game.attacking_sign(throwing_side);
        let field_x = game.settings.field_length * 0.5;
        game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
        game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

        game.step(Input::default())
            .expect("score after a recorded intervening player touch");

        assert_eq!(game.stats.goals, 1);
        assert_eq!(
            game.stats.home_goals,
            if throwing_side == Side::Home { 1 } else { 0 }
        );
        assert_eq!(
            game.stats.away_goals,
            if throwing_side == Side::Away { 1 } else { 0 }
        );
        assert_eq!(game.goal_pause, 60);
        assert_eq!(game.pending_kickoff, Some(throwing_side.opponent()));
        assert!(game.restart.is_none());
    }
}

#[test]
fn indirect_free_kick_cannot_score_directly_and_uses_goal_kick_or_corner() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            for (goal_index, into_opponent_goal) in [true, false].into_iter().enumerate() {
                let seed = 1220 + (side_index * 4 + end_index * 2 + goal_index) as u64;
                let (mut game, taker) =
                    released_indirect_free_kick_by_side(seed, side, switched_ends);
                let goal_direction = if into_opponent_goal {
                    game.attacking_sign(side)
                } else {
                    -game.attacking_sign(side)
                };
                let expected_restart = if into_opponent_goal {
                    RestartKind::GoalKick
                } else {
                    RestartKind::Corner
                };
                let field_x = game.settings.field_length * 0.5;
                for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                    player.position = Vec3::new(0.0, 25.0, 0.0);
                    player.velocity = Vec3::ZERO;
                }
                game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
                game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);
                assert_eq!(game.indirect_free_kick_goal_restriction, Some(taker));
                let mut without_restriction = game.clone();
                without_restriction.indirect_free_kick_goal_restriction = None;
                assert_ne!(game.state_hash(), without_restriction.state_hash());
                let mut twin = game.clone();

                game.step(Input::default())
                    .expect("direct indirect-free-kick goal-line crossing");
                twin.step(Input::default())
                    .expect("repeat direct indirect-free-kick goal-line crossing");

                assert_eq!(game.state_hash(), twin.state_hash());
                assert_eq!(game.stats.goals, 0);
                let restart = game
                    .restart
                    .expect("invalid direct goal becomes a goal-line restart");
                assert_eq!(restart.kind, expected_restart);
                assert_eq!(restart.awarded_to, side.opponent());
                assert_eq!(game.indirect_free_kick_goal_restriction, None);
                match expected_restart {
                    RestartKind::GoalKick => assert_eq!(game.stats.goal_kicks, 1),
                    RestartKind::Corner => assert_eq!(game.stats.corners, 1),
                    _ => panic!("direct indirect-free-kick goal needs a goal kick or corner"),
                }
            }
        }
    }
}

#[test]
fn indirect_free_kick_can_score_after_another_player_records_a_live_touch() {
    for (side_index, restart_side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (touch_side_index, touch_side) in [restart_side, restart_side.opponent()]
            .into_iter()
            .enumerate()
        {
            let seed = 1230 + (side_index * 2 + touch_side_index) as u64;
            let (mut game, taker) =
                released_indirect_free_kick_by_side(seed, restart_side, touch_side_index == 1);
            let team = if touch_side == Side::Home {
                &game.home
            } else {
                &game.away
            };
            let player_id = team
                .iter()
                .find(|player| {
                    !player.sent_off && (touch_side != restart_side || player.id != taker.player_id)
                })
                .expect("an eligible intermediate toucher")
                .id;
            let intermediate = Possession {
                side: touch_side,
                player_id,
            };
            assert!(!game.record_live_ball_touch(intermediate, Input::default()));
            assert_eq!(game.indirect_free_kick_goal_restriction, None);
            assert_eq!(game.last_touch, Some(intermediate));

            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            let goal_direction = game.attacking_sign(intermediate.side);
            let field_x = game.settings.field_length * 0.5;
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

            game.step(Input::default())
                .expect("goal after an intervening player touch");

            assert_eq!(game.stats.goals, 1);
            assert_eq!(
                game.stats.home_goals,
                if intermediate.side == Side::Home {
                    1
                } else {
                    0
                }
            );
            assert_eq!(
                game.stats.away_goals,
                if intermediate.side == Side::Away {
                    1
                } else {
                    0
                }
            );
            assert_eq!(game.goal_pause, 60);
            assert_eq!(game.pending_kickoff, Some(intermediate.side.opponent()));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn direct_free_kick_into_takers_own_goal_awards_corner() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1240 + (side_index * 2 + end_index) as u64;
            let (mut game, taker) = released_direct_free_kick_by_side(seed, side, switched_ends);
            let goal_direction = -game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);
            assert_eq!(game.direct_free_kick_own_goal_restriction, Some(taker));
            let mut without_restriction = game.clone();
            without_restriction.direct_free_kick_own_goal_restriction = None;
            assert_ne!(game.state_hash(), without_restriction.state_hash());
            let mut twin = game.clone();

            game.step(Input::default())
                .expect("direct free kick crossing into taker's own goal");
            twin.step(Input::default())
                .expect("repeat direct free kick own-goal crossing");

            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.stats.goals, 0);
            let restart = game.restart.expect("own-goal entry awards a corner");
            assert_eq!(restart.kind, RestartKind::Corner);
            assert_eq!(restart.awarded_to, side.opponent());
            assert_eq!(game.direct_free_kick_own_goal_restriction, None);
            assert_eq!(game.stats.corners, 1);
        }
    }
}

#[test]
fn direct_free_kick_can_score_directly_in_the_opponents_goal() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1250 + (side_index * 2 + end_index) as u64;
            let (mut game, _) = released_direct_free_kick_by_side(seed, side, switched_ends);
            let goal_direction = game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

            game.step(Input::default())
                .expect("direct free kick crossing into opponents' goal");

            assert_eq!(game.stats.goals, 1);
            assert_eq!(
                game.stats.home_goals,
                if side == Side::Home { 1 } else { 0 }
            );
            assert_eq!(
                game.stats.away_goals,
                if side == Side::Away { 1 } else { 0 }
            );
            assert_eq!(game.goal_pause, 60);
            assert_eq!(game.pending_kickoff, Some(side.opponent()));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn direct_free_kick_own_goal_is_allowed_after_another_player_touches() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (touch_side_index, touch_side) in [side, side.opponent()].into_iter().enumerate() {
            let seed = 1260 + (side_index * 2 + touch_side_index) as u64;
            let (mut game, taker) = released_direct_free_kick_by_side(seed, side, false);
            let team = if touch_side == Side::Home {
                &game.home
            } else {
                &game.away
            };
            let player_id = team
                .iter()
                .find(|player| {
                    !player.sent_off && (touch_side != side || player.id != taker.player_id)
                })
                .expect("eligible intermediate toucher")
                .id;
            let intermediate = Possession {
                side: touch_side,
                player_id,
            };
            assert!(!game.record_live_ball_touch(intermediate, Input::default()));
            assert_eq!(game.direct_free_kick_own_goal_restriction, None);
            assert_eq!(game.last_touch, Some(intermediate));

            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            let goal_direction = -game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

            game.step(Input::default())
                .expect("own goal after another player records a live touch");

            assert_eq!(game.stats.goals, 1);
            assert_eq!(
                game.stats.home_goals,
                if side == Side::Away { 1 } else { 0 }
            );
            assert_eq!(
                game.stats.away_goals,
                if side == Side::Home { 1 } else { 0 }
            );
            assert_eq!(game.goal_pause, 60);
            assert_eq!(game.pending_kickoff, Some(side));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn direct_goal_kick_into_takers_own_goal_awards_opponents_corner() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1310 + (side_index * 2 + end_index) as u64;
            let (mut game, taker) = released_goal_kick_by_side(seed, side, switched_ends);
            let goal_direction = -game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);
            assert_eq!(game.goal_kick_own_goal_restriction, Some(taker));
            let mut without_restriction = game.clone();
            without_restriction.goal_kick_own_goal_restriction = None;
            assert_ne!(game.state_hash(), without_restriction.state_hash());
            let mut twin = game.clone();

            game.step(Input::default())
                .expect("direct goal kick crossing into taker's own goal");
            twin.step(Input::default())
                .expect("repeat direct goal-kick own-goal crossing");

            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.stats.goals, 0);
            let restart = game.restart.expect("own-goal entry awards a corner");
            assert_eq!(restart.kind, RestartKind::Corner);
            assert_eq!(restart.awarded_to, side.opponent());
            assert_eq!(game.goal_kick_own_goal_restriction, None);
            assert_eq!(game.stats.corners, 1);
        }
    }
}

#[test]
fn direct_goal_kick_into_opponents_goal_counts() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1320 + (side_index * 2 + end_index) as u64;
            let (mut game, _) = released_goal_kick_by_side(seed, side, switched_ends);
            let goal_direction = game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

            game.step(Input::default())
                .expect("direct goal kick crossing into opponents' goal");

            assert_eq!(game.stats.goals, 1);
            assert_eq!(
                game.stats.home_goals,
                if side == Side::Home { 1 } else { 0 }
            );
            assert_eq!(
                game.stats.away_goals,
                if side == Side::Away { 1 } else { 0 }
            );
            assert_eq!(game.goal_pause, 60);
            assert_eq!(game.pending_kickoff, Some(side.opponent()));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn goal_kick_own_goal_is_allowed_after_another_player_touches() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (touch_side_index, touch_side) in [side, side.opponent()].into_iter().enumerate() {
            let seed = 1330 + (side_index * 2 + touch_side_index) as u64;
            let (mut game, taker) = released_goal_kick_by_side(seed, side, false);
            let team = if touch_side == Side::Home {
                &game.home
            } else {
                &game.away
            };
            let player_id = team
                .iter()
                .find(|player| {
                    !player.sent_off && (touch_side != side || player.id != taker.player_id)
                })
                .expect("eligible intermediate toucher")
                .id;
            let intermediate = Possession {
                side: touch_side,
                player_id,
            };
            assert!(!game.record_live_ball_touch(intermediate, Input::default()));
            assert_eq!(game.goal_kick_own_goal_restriction, None);
            assert_eq!(game.last_touch, Some(intermediate));

            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            let goal_direction = -game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

            game.step(Input::default())
                .expect("own goal after an intervening goal-kick touch");

            assert_eq!(game.stats.goals, 1);
            assert_eq!(
                game.stats.home_goals,
                if side == Side::Away { 1 } else { 0 }
            );
            assert_eq!(
                game.stats.away_goals,
                if side == Side::Home { 1 } else { 0 }
            );
            assert_eq!(game.goal_pause, 60);
            assert_eq!(game.pending_kickoff, Some(side));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn goal_kick_stages_active_opponents_outside_penalty_area_for_both_sides_and_ends() {
    for (side_index, awarded_to) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1410 + (side_index * 2 + end_index) as u64;
            let mut game = live_match(seed, quick()).expect("valid settings");
            game.switched_ends = switched_ends;
            let goal_direction = -game.attacking_sign(awarded_to);
            let goal_line_x = goal_direction * game.settings.field_length * 0.5;
            let inside_x = goal_line_x - goal_direction * (PENALTY_AREA_DEPTH * 0.5);
            let staging_x = goal_line_x - goal_direction * (PENALTY_AREA_DEPTH + 0.5);
            let opponent_side = awarded_to.opponent();
            let opponents = if opponent_side == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            for player in opponents
                .iter_mut()
                .filter(|player| (1..=10).contains(&player.id))
            {
                player.position = Vec3::new(inside_x, (player.id as f32 - 5.0) * 1.5, 0.0);
                player.velocity = Vec3::ZERO;
            }
            let sent_off_position = Vec3::new(inside_x, 0.0, 0.0);
            let sent_off = opponents
                .iter_mut()
                .find(|player| player.id == 3)
                .expect("opponent outfield player exists");
            sent_off.sent_off = true;
            sent_off.position = sent_off_position;

            let defender_position = Vec3::new(inside_x, 10.0, 0.0);
            let defending_team = if awarded_to == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            defending_team
                .iter_mut()
                .find(|player| player.id == 1)
                .expect("defending outfield player exists")
                .position = defender_position;

            let restart_position =
                Vec3::new(goal_line_x - goal_direction * 5.5, 0.0, game.ball.radius);
            game.start_dead_ball_restart(
                RestartKind::GoalKick,
                awarded_to,
                restart_position,
                Input::default(),
            );

            let opponents = if opponent_side == Side::Home {
                &game.home
            } else {
                &game.away
            };
            for player in opponents.iter().filter(|player| !player.sent_off) {
                let depth = (goal_line_x - player.position.x) * goal_direction;
                assert!(
                    !(0.0..=PENALTY_AREA_DEPTH).contains(&depth)
                        || player.position.y.abs() > PENALTY_AREA_HALF_WIDTH,
                    "active opponent {} remained inside the penalty area",
                    player.id
                );
            }
            assert_eq!(
                opponents
                    .iter()
                    .find(|player| player.id == 1)
                    .expect("opponent outfield player exists")
                    .position
                    .x,
                staging_x
            );
            assert_eq!(
                opponents
                    .iter()
                    .find(|player| player.id == 3)
                    .expect("sent-off opponent exists")
                    .position,
                sent_off_position
            );
            let defending_team = if awarded_to == Side::Home {
                &game.home
            } else {
                &game.away
            };
            assert_eq!(
                defending_team
                    .iter()
                    .find(|player| player.id == 1)
                    .expect("defending outfield player exists")
                    .position,
                defender_position
            );
        }
    }
}

#[test]
fn goal_kick_preplay_opponent_contact_retakes_for_both_sides_and_ends() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1418 + (side_index * 2 + end_index) as u64;
            let (mut game, _, restart_position) =
                pending_goal_kick_by_side(seed, side, switched_ends);
            let opponent_side = side.opponent();
            let opponents = if opponent_side == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            let intruder = opponents
                .iter_mut()
                .find(|player| player.id == 1)
                .expect("opponent outfielder exists");
            intruder.position = Vec3::new(restart_position.x, restart_position.y, 0.0);
            intruder.velocity = Vec3::ZERO;
            let mut twin = game.clone();

            game.step(Input::default())
                .expect("retake goal kick after pre-play opponent contact");
            twin.step(Input::default())
                .expect("repeat pre-play goal-kick contact deterministically");

            assert_eq!(game.state_hash(), twin.state_hash());
            let retake = game
                .restart
                .expect("opponent contact retakes the goal kick");
            assert_eq!(retake.kind, RestartKind::GoalKick);
            assert_eq!(retake.awarded_to, side);
            assert_eq!(retake.position, restart_position);
            assert_eq!(retake.ticks_remaining, RESTART_PAUSE_TICKS);
            assert_eq!(game.pending_restart, None);
            assert_eq!(game.possession, None);
            assert_eq!(game.ball.position, restart_position);
            assert_eq!(game.stats.goal_kicks, 2);

            let mut repeat_twin = game.clone();
            game.step(Input::default())
                .expect("advance the single retake countdown");
            repeat_twin
                .step(Input::default())
                .expect("advance deterministic retake countdown");
            assert_eq!(game.state_hash(), repeat_twin.state_hash());
            assert_eq!(game.stats.goal_kicks, 2, "retake must not repeat");
            assert_eq!(
                game.restart
                    .expect("retake countdown remains active")
                    .ticks_remaining,
                RESTART_PAUSE_TICKS - 1
            );
        }
    }
}

#[test]
fn goal_kick_preplay_allows_teammate_or_keeper_contact_and_distant_opponent() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (contact_index, contact_player_id) in [0, 1].into_iter().enumerate() {
            let seed = 1422 + (side_index * 2 + contact_index) as u64;
            let (mut game, taker, restart_position) = pending_goal_kick_by_side(seed, side, false);
            let own_team = if side == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            let teammate = own_team
                .iter_mut()
                .find(|player| player.id == contact_player_id && player.id != taker.player_id)
                .expect("non-taker teammate or goalkeeper exists");
            teammate.position = Vec3::new(restart_position.x, restart_position.y, 0.0);
            teammate.velocity = Vec3::ZERO;

            let goal_direction = -game.attacking_sign(side);
            let goal_line_x = goal_direction * game.settings.field_length * 0.5;
            let opponents = if side == Side::Home {
                &mut game.away
            } else {
                &mut game.home
            };
            let inside_but_distant = opponents
                .iter_mut()
                .find(|player| player.id == 1)
                .expect("opponent outfielder exists");
            inside_but_distant.position = Vec3::new(goal_line_x - goal_direction * 12.0, 0.0, 0.0);
            inside_but_distant.velocity = Vec3::ZERO;
            let mut twin = game.clone();

            game.step(Input::default())
                .expect("teammate contact or distant opponent does not retake");
            twin.step(Input::default())
                .expect("repeat permitted pre-play case deterministically");

            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.stats.goal_kicks, 1);
            assert_eq!(game.restart, None);
            if side == Side::Home {
                assert_eq!(
                    game.pending_restart.expect("Home waits for release").kind,
                    RestartKind::GoalKick
                );
            } else {
                assert_eq!(game.pending_restart, None);
                assert_eq!(game.restart_taker, Some(taker));
                assert_eq!(game.goal_kick_own_goal_restriction, Some(taker));
            }
        }
    }
}

#[test]
fn goal_kick_opponent_contact_after_release_is_a_live_touch_not_a_retake() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1426 + (side_index * 2 + end_index) as u64;
            let (mut game, taker, _) = pending_goal_kick_by_side(seed, side, switched_ends);
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                if !(player.side == taker.side && player.id == taker.player_id) {
                    player.position = Vec3::new(0.0, 30.0, 0.0);
                    player.velocity = Vec3::ZERO;
                }
            }

            let release_input = if side == Side::Home {
                Input {
                    restart_release: true,
                    ..Input::default()
                }
            } else {
                Input::default()
            };
            game.step(release_input)
                .expect("release the goal kick into play");
            assert_eq!(game.pending_restart, None);
            assert_eq!(game.restart, None);
            assert_eq!(game.stats.goal_kicks, 1);

            let opponent_side = side.opponent();
            let opponents = if opponent_side == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            let receiver = opponents
                .iter_mut()
                .find(|player| player.id == 1)
                .expect("opponent outfielder exists");
            receiver.position = Vec3::new(game.ball.position.x, game.ball.position.y, 0.0);
            receiver.velocity = Vec3::ZERO;
            let expected_touch = Possession {
                side: opponent_side,
                player_id: receiver.id,
            };
            let mut twin = game.clone();

            game.step(Input::default())
                .expect("record a live opponent touch after the kick");
            twin.step(Input::default())
                .expect("repeat the post-release touch deterministically");

            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.last_touch, Some(expected_touch));
            assert_eq!(game.goal_kick_own_goal_restriction, None);
            assert_eq!(game.stats.goal_kicks, 1);
            assert_eq!(game.restart, None);
            assert_eq!(game.pending_restart, None);
        }
    }
}

#[test]
fn corner_stages_active_opponents_outside_arc_at_all_corners_and_end_states() {
    let minimum_distance = super::restarts::CORNER_OPPONENT_MIN_FLAGPOST_DISTANCE;
    for (side_index, awarded_to) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            for (x_index, x_sign) in [-1.0_f32, 1.0].into_iter().enumerate() {
                for (y_index, y_sign) in [-1.0_f32, 1.0].into_iter().enumerate() {
                    let seed =
                        1430 + (side_index * 8 + end_index * 4 + x_index * 2 + y_index) as u64;
                    let mut game = live_match(seed, quick()).expect("valid settings");
                    game.switched_ends = switched_ends;
                    let field_x = game.settings.field_length * 0.5;
                    let field_y = game.settings.field_width * 0.5;
                    let corner = Vec3::new(x_sign * field_x, y_sign * field_y, 0.0);
                    let restart_position = Vec3::new(corner.x, corner.y, game.ball.radius);
                    let opponent_side = awarded_to.opponent();
                    let inward = Vec3::new(-x_sign, -y_sign, 0.0).normalize();
                    let opponents = if opponent_side == Side::Home {
                        &mut game.home
                    } else {
                        &mut game.away
                    };
                    for player in opponents.iter_mut().filter(|player| player.id != 10) {
                        let initial_distance = if player.id == 2 {
                            0.0
                        } else if player.id == 1 {
                            minimum_distance - 0.01
                        } else {
                            1.0 + player.id as f32 * 0.1
                        };
                        player.position = corner + inward * initial_distance;
                        player.velocity = Vec3::splat(1.0);
                    }
                    let sent_off_position = corner + inward;
                    let sent_off = opponents
                        .iter_mut()
                        .find(|player| player.id == 3)
                        .expect("opponent outfield player exists");
                    sent_off.sent_off = true;
                    sent_off.position = sent_off_position;
                    let far_position = Vec3::ZERO;
                    let far_opponent = opponents
                        .iter_mut()
                        .find(|player| player.id == 10)
                        .expect("far opponent exists");
                    far_opponent.position = far_position;
                    far_opponent.velocity = Vec3::new(0.5, 0.25, 0.0);
                    let far_velocity = far_opponent.velocity;

                    let awarded_team_before = if awarded_to == Side::Home {
                        &game.home
                    } else {
                        &game.away
                    }
                    .iter()
                    .map(|player| (player.id, player.position, player.velocity))
                    .collect::<Vec<_>>();

                    game.start_dead_ball_restart(
                        RestartKind::Corner,
                        awarded_to,
                        restart_position,
                        Input::default(),
                    );

                    let opponents = if opponent_side == Side::Home {
                        &game.home
                    } else {
                        &game.away
                    };
                    for player in opponents.iter().filter(|player| !player.sent_off) {
                        let offset = Vec3::new(
                            player.position.x - corner.x,
                            player.position.y - corner.y,
                            0.0,
                        );
                        assert!(
                            offset.length() + 1.0e-4 >= minimum_distance,
                            "active opponent {} remained within the corner-arc clearance",
                            player.id
                        );
                    }
                    let staged_near_limit = opponents
                        .iter()
                        .find(|player| player.id == 1)
                        .expect("opponent outfield player exists")
                        .position
                        .distance(corner);
                    assert!((staged_near_limit - minimum_distance).abs() < 1.0e-4);
                    assert_eq!(
                        opponents
                            .iter()
                            .find(|player| player.id == 3)
                            .expect("sent-off opponent exists")
                            .position,
                        sent_off_position
                    );
                    let far_opponent = opponents
                        .iter()
                        .find(|player| player.id == 10)
                        .expect("far opponent exists");
                    assert_eq!(far_opponent.position, far_position);
                    assert_eq!(far_opponent.velocity, far_velocity);
                    let awarded_team_after = if awarded_to == Side::Home {
                        &game.home
                    } else {
                        &game.away
                    }
                    .iter()
                    .map(|player| (player.id, player.position, player.velocity))
                    .collect::<Vec<_>>();
                    assert_eq!(awarded_team_after, awarded_team_before);
                }
            }
        }
    }
}

#[test]
fn corner_restages_opponents_after_movement_throughout_countdown() {
    let minimum_distance = super::restarts::CORNER_OPPONENT_MIN_FLAGPOST_DISTANCE;
    for (side_index, awarded_to) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1450 + (side_index * 2 + end_index) as u64;
            let mut game = live_match(seed, quick()).expect("valid settings");
            game.switched_ends = switched_ends;
            let field_x = game.settings.field_length * 0.5;
            let field_y = game.settings.field_width * 0.5;
            let x_sign = if switched_ends { -1.0 } else { 1.0 };
            let y_sign = if awarded_to == Side::Home { 1.0 } else { -1.0 };
            let corner = Vec3::new(x_sign * field_x, y_sign * field_y, 0.0);
            let restart_position = Vec3::new(corner.x, corner.y, game.ball.radius);
            game.start_dead_ball_restart(
                RestartKind::Corner,
                awarded_to,
                restart_position,
                Input::default(),
            );
            let opponent_side = awarded_to.opponent();
            let inward = Vec3::new(-x_sign, -y_sign, 0.0).normalize();
            let sent_off_position = corner + inward;
            let opponents = if opponent_side == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            let entrant = opponents
                .iter_mut()
                .find(|player| player.id == 1)
                .expect("opponent outfield player exists");
            entrant.position = corner + inward * 1.0;
            entrant.velocity = Vec3::ZERO;
            let sent_off = opponents
                .iter_mut()
                .find(|player| player.id == 3)
                .expect("opponent outfield player exists");
            sent_off.sent_off = true;
            sent_off.position = sent_off_position;
            let mut twin = game.clone();

            for _ in 0..60 {
                game.step(Input::default())
                    .expect("advance corner countdown");
                twin.step(Input::default())
                    .expect("repeat corner countdown");

                let opponents = if opponent_side == Side::Home {
                    &game.home
                } else {
                    &game.away
                };
                for player in opponents.iter().filter(|player| !player.sent_off) {
                    let offset = Vec3::new(
                        player.position.x - corner.x,
                        player.position.y - corner.y,
                        0.0,
                    );
                    assert!(
                        offset.length() + 1.0e-4 >= minimum_distance,
                        "active opponent {} re-entered corner clearance during countdown",
                        player.id
                    );
                }
                assert_eq!(
                    opponents
                        .iter()
                        .find(|player| player.id == 3)
                        .expect("sent-off opponent exists")
                        .position,
                    sent_off_position
                );
                assert_eq!(game.state_hash(), twin.state_hash());
            }
            assert!(game.restart.is_none());
            assert_eq!(
                game.pending_restart
                    .expect("corner is awaiting release")
                    .kind,
                RestartKind::Corner
            );
        }
    }
}

#[test]
fn goal_kick_restages_opponents_outside_penalty_area_during_countdown() {
    for (side_index, awarded_to) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1420 + (side_index * 2 + end_index) as u64;
            let mut game = live_match(seed, quick()).expect("valid settings");
            game.switched_ends = switched_ends;
            let goal_direction = -game.attacking_sign(awarded_to);
            let goal_line_x = goal_direction * game.settings.field_length * 0.5;
            let inside_x = goal_line_x - goal_direction * (PENALTY_AREA_DEPTH * 0.5);
            let restart_position =
                Vec3::new(goal_line_x - goal_direction * 5.5, 0.0, game.ball.radius);
            game.start_dead_ball_restart(
                RestartKind::GoalKick,
                awarded_to,
                restart_position,
                Input::default(),
            );
            let opponent_side = awarded_to.opponent();
            let opponents = if opponent_side == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            let entrant = opponents
                .iter_mut()
                .find(|player| player.id == 1)
                .expect("opponent outfield player exists");
            entrant.position = Vec3::new(inside_x, 0.0, 0.0);
            entrant.velocity = Vec3::ZERO;
            let mut twin = game.clone();

            game.step(Input::default())
                .expect("advance goal-kick countdown");
            twin.step(Input::default())
                .expect("repeat goal-kick countdown");

            let opponents = if opponent_side == Side::Home {
                &game.home
            } else {
                &game.away
            };
            for player in opponents.iter().filter(|player| !player.sent_off) {
                let depth = (goal_line_x - player.position.x) * goal_direction;
                assert!(
                    !(0.0..=PENALTY_AREA_DEPTH).contains(&depth)
                        || player.position.y.abs() > PENALTY_AREA_HALF_WIDTH,
                    "active opponent {} re-entered the penalty area during countdown",
                    player.id
                );
            }
            assert_eq!(game.state_hash(), twin.state_hash());
        }
    }
}

#[test]
fn direct_kickoff_into_takers_own_goal_awards_opponents_corner() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1350 + (side_index * 2 + end_index) as u64;
            let (mut game, taker) = released_kickoff_by_side(seed, side, switched_ends);
            let goal_direction = -game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);
            assert_eq!(game.kickoff_own_goal_restriction, Some(taker));
            let mut without_restriction = game.clone();
            without_restriction.kickoff_own_goal_restriction = None;
            assert_ne!(game.state_hash(), without_restriction.state_hash());
            let mut twin = game.clone();

            game.step(Input::default())
                .expect("direct kickoff crossing into taker's own goal");
            twin.step(Input::default())
                .expect("repeat direct kickoff own-goal crossing");

            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.stats.goals, 0);
            let restart = game.restart.expect("own-goal entry awards a corner");
            assert_eq!(restart.kind, RestartKind::Corner);
            assert_eq!(restart.awarded_to, side.opponent());
            assert_eq!(game.kickoff_own_goal_restriction, None);
            assert_eq!(game.stats.corners, 1);
        }
    }
}

#[test]
fn direct_kickoff_into_opponents_goal_counts() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1360 + (side_index * 2 + end_index) as u64;
            let (mut game, _) = released_kickoff_by_side(seed, side, switched_ends);
            let goal_direction = game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

            game.step(Input::default())
                .expect("direct kickoff crossing into opponents' goal");

            assert_eq!(game.stats.goals, 1);
            assert_eq!(
                game.stats.home_goals,
                if side == Side::Home { 1 } else { 0 }
            );
            assert_eq!(
                game.stats.away_goals,
                if side == Side::Away { 1 } else { 0 }
            );
            assert_eq!(game.goal_pause, 60);
            assert_eq!(game.pending_kickoff, Some(side.opponent()));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn kickoff_own_goal_is_allowed_after_another_player_touches() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (touch_side_index, touch_side) in [side, side.opponent()].into_iter().enumerate() {
            let seed = 1370 + (side_index * 2 + touch_side_index) as u64;
            let (mut game, taker) = released_kickoff_by_side(seed, side, false);
            let team = if touch_side == Side::Home {
                &game.home
            } else {
                &game.away
            };
            let player_id = team
                .iter()
                .find(|player| {
                    !player.sent_off && (touch_side != side || player.id != taker.player_id)
                })
                .expect("eligible intermediate toucher")
                .id;
            let intermediate = Possession {
                side: touch_side,
                player_id,
            };
            assert!(!game.record_live_ball_touch(intermediate, Input::default()));
            assert_eq!(game.kickoff_own_goal_restriction, None);
            assert_eq!(game.last_touch, Some(intermediate));

            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            let goal_direction = -game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

            game.step(Input::default())
                .expect("own goal after an intervening kickoff touch");

            assert_eq!(game.stats.goals, 1);
            assert_eq!(
                game.stats.home_goals,
                if side == Side::Away { 1 } else { 0 }
            );
            assert_eq!(
                game.stats.away_goals,
                if side == Side::Home { 1 } else { 0 }
            );
            assert_eq!(game.goal_pause, 60);
            assert_eq!(game.pending_kickoff, Some(side));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn direct_corner_into_takers_own_goal_awards_opponents_corner() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1270 + (side_index * 2 + end_index) as u64;
            let (mut game, taker) = released_corner_by_side(seed, side, switched_ends);
            let goal_direction = -game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);
            assert_eq!(game.corner_own_goal_restriction, Some(taker));
            let mut without_restriction = game.clone();
            without_restriction.corner_own_goal_restriction = None;
            assert_ne!(game.state_hash(), without_restriction.state_hash());
            let mut twin = game.clone();

            game.step(Input::default())
                .expect("direct corner crossing into taker's own goal");
            twin.step(Input::default())
                .expect("repeat direct corner own-goal crossing");

            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.stats.goals, 0);
            let restart = game.restart.expect("own-goal entry awards a corner");
            assert_eq!(restart.kind, RestartKind::Corner);
            assert_eq!(restart.awarded_to, side.opponent());
            assert_eq!(game.corner_own_goal_restriction, None);
            assert_eq!(game.stats.corners, 1);
        }
    }
}

#[test]
fn direct_corner_into_opponents_goal_counts() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let seed = 1280 + (side_index * 2 + end_index) as u64;
            let (mut game, _) = released_corner_by_side(seed, side, switched_ends);
            let goal_direction = game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

            game.step(Input::default())
                .expect("direct corner crossing into opponents' goal");

            assert_eq!(game.stats.goals, 1);
            assert_eq!(
                game.stats.home_goals,
                if side == Side::Home { 1 } else { 0 }
            );
            assert_eq!(
                game.stats.away_goals,
                if side == Side::Away { 1 } else { 0 }
            );
            assert_eq!(game.goal_pause, 60);
            assert_eq!(game.pending_kickoff, Some(side.opponent()));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn corner_own_goal_is_allowed_after_another_player_touches() {
    for (side_index, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (touch_side_index, touch_side) in [side, side.opponent()].into_iter().enumerate() {
            let seed = 1290 + (side_index * 2 + touch_side_index) as u64;
            let (mut game, taker) = released_corner_by_side(seed, side, false);
            let team = if touch_side == Side::Home {
                &game.home
            } else {
                &game.away
            };
            let player_id = team
                .iter()
                .find(|player| {
                    !player.sent_off && (touch_side != side || player.id != taker.player_id)
                })
                .expect("eligible intermediate toucher")
                .id;
            let intermediate = Possession {
                side: touch_side,
                player_id,
            };
            assert!(!game.record_live_ball_touch(intermediate, Input::default()));
            assert_eq!(game.corner_own_goal_restriction, None);
            assert_eq!(game.last_touch, Some(intermediate));

            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 25.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            let goal_direction = -game.attacking_sign(side);
            let field_x = game.settings.field_length * 0.5;
            game.ball.position = Vec3::new(goal_direction * (field_x - 0.1), 1.2, 1.0);
            game.ball.velocity = Vec3::new(goal_direction * 35.0, 0.0, 0.0);

            game.step(Input::default())
                .expect("own goal after an intervening corner touch");

            assert_eq!(game.stats.goals, 1);
            assert_eq!(
                game.stats.home_goals,
                if side == Side::Away { 1 } else { 0 }
            );
            assert_eq!(
                game.stats.away_goals,
                if side == Side::Home { 1 } else { 0 }
            );
            assert_eq!(game.goal_pause, 60);
            assert_eq!(game.pending_kickoff, Some(side));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn fast_goal_and_rear_net_crossing_absorbs_symmetrically_and_scores_once() {
    let mut outcomes = Vec::new();
    for (seed, direction, net_index) in [(114, 1.0_f32, 0), (115, -1.0_f32, 1)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let field_x = game.settings.field_length * 0.5;
        let rear_plane = field_x + 2.2;
        game.ball.position = Vec3::new(direction * (field_x - 0.1), 0.4, 1.0);
        game.ball.velocity = Vec3::new(direction * 300.0, 0.0, 0.0);

        game.step(Input::default())
            .expect("sweep through goal and into rear net");

        assert_eq!(game.stats.goals, 1);
        let (expected_home_goals, expected_away_goals) =
            if direction > 0.0 { (1, 0) } else { (0, 1) };
        assert_eq!(game.stats.home_goals, expected_home_goals);
        assert_eq!(game.stats.away_goals, expected_away_goals);
        assert!((game.ball.position.x - direction * (rear_plane - game.ball.radius)).abs() < 1e-4);
        assert!(
            game.ball.velocity.x * direction < 0.0,
            "net should return the ball"
        );
        assert!(
            game.ball.velocity.length() < 35.0,
            "net should absorb most speed"
        );
        assert!(game.ball.position.is_finite() && game.ball.velocity.is_finite());
        assert!(game.nets[net_index].energy() > 0.0);
        assert_eq!(game.nets[1 - net_index].energy(), 0.0);

        game.step(Input::default())
            .expect("net displacement follows its impact impulse");
        let peak = game.nets[net_index]
            .displacements()
            .iter()
            .flatten()
            .fold(0.0_f32, |maximum, value| maximum.max(value.abs()));
        assert!(peak > 0.0);
        let energy_after_displacement = game.nets[net_index].energy();
        for _ in 0..59 {
            game.step(Input::default())
                .expect("finish goal pause and damp the net");
        }
        assert_eq!(game.stats.goals, 1, "a single shot scores only once");
        assert_eq!(game.ball.position, Vec3::new(0.0, 0.0, game.ball.radius));
        assert!(game.nets[net_index].energy() < energy_after_displacement);
        assert!(game.nets[net_index]
            .displacements()
            .iter()
            .flatten()
            .all(|value| value.is_finite()));
        outcomes.push((game.ball.position.x, game.nets[net_index].energy()));
    }
    assert_eq!(outcomes[0].0, outcomes[1].0);
    assert!((outcomes[0].1 - outcomes[1].1).abs() < 1.0e-6);
}

#[test]
fn airborne_drag_and_spin_curve_the_ball() {
    let mut game = live_match(103, quick()).expect("valid settings");
    game.ball.position = Vec3::new(0.0, 0.0, 10.0);
    game.ball.velocity = Vec3::new(20.0, 0.0, 0.0);
    game.ball.spin = Vec3::Z * 30.0;

    game.step(Input::default()).expect("airborne step");

    assert!(
        game.ball.velocity.x < 20.0,
        "quadratic drag reduces forward speed"
    );
    assert!(
        game.ball.velocity.y > 0.0,
        "Magnus force curves the shot sideways"
    );
    assert!(game.ball.spin.length() < 30.0, "air spin decays smoothly");
}

#[test]
fn shot_waits_for_the_authored_contact_event_and_leaves_ball_and_stats_unchanged_before_it() {
    let mut game = live_match(104, quick()).expect("valid settings");
    give_home_control(&mut game);
    let contact_steps = kick_contact_steps(&game);
    let input = Input {
        shoot: true,
        ..Input::default()
    };
    let mut attached_position = None;

    for _ in 0..contact_steps - 1 {
        game.step(input).expect("advance before shot contact");
        let current = game.ball.position;
        if let Some(expected) = attached_position {
            assert_eq!(
                current, expected,
                "ball must remain attached before contact"
            );
        } else {
            attached_position = Some(current);
        }
        assert_eq!(game.stats.home_shots, 0);
        assert_eq!(game.stats.home_passes, 0);
        assert!(game.pending_pass.is_none());
    }

    let ball_before_contact = game.ball.position;
    game.step(input).expect("cross authored contact event");

    assert_eq!(game.stats.home_shots, 1);
    assert_eq!(game.stats.home_passes, 0);
    assert!(game.possession.is_none());
    assert!(game.pending_pass.is_none());
    assert_ne!(game.ball.position, ball_before_contact);
    assert!(game.ball.velocity.length() > 1.0);
}

#[test]
fn shot_contact_uses_current_lateral_input_for_spin() {
    let mut game = live_match(105, quick()).expect("valid settings");
    give_home_control(&mut game);
    let input = Input {
        movement: Vec3::new(0.0, 2.0, 0.0),
        shoot: true,
        ..Input::default()
    };
    for _ in 0..kick_contact_steps(&game) {
        game.step(input).expect("advance shot through contact");
    }
    assert_eq!(game.stats.home_shots, 1);
    assert!(game.ball.spin.z > 20.0);
}

#[test]
fn controlled_player_receives_and_dribbles_the_ball() {
    let mut game = live_match(105, quick()).expect("valid settings");
    let owner = game.controlled_player;
    let player_position = game.home[owner].position;
    game.ball.position = player_position + Vec3::new(0.65, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    game.step(Input::default()).expect("receive slow ball");
    assert_eq!(
        game.possession,
        Some(Possession {
            side: Side::Home,
            player_id: owner
        })
    );
    let before_dribble = game.ball.position;
    let player_before_dribble = game.home[owner].position;

    game.step(Input {
        movement: Vec3::X,
        ..Input::default()
    })
    .expect("dribble forward");

    assert!(game.ball.position.x > before_dribble.x);
    assert!(game.home[owner].position.x > player_before_dribble.x);
    assert!(game.ball.position.distance(game.home[owner].position) < 0.8);
}

#[test]
fn pass_contact_starts_a_pending_pass_but_only_reception_increments_pass_stats() {
    let mut game = live_match(106, quick()).expect("valid settings");
    give_home_control(&mut game);
    let passer = game.controlled_player;
    let receiver = 6;
    let contact_steps = kick_contact_steps(&game);
    let input = Input {
        pass: true,
        ..Input::default()
    };
    let attached_position = game.ball.position;
    let attached_velocity = game.ball.velocity;

    for _ in 0..contact_steps - 1 {
        game.step(input).expect("advance before pass contact");
        assert_eq!(game.ball.position, attached_position);
        assert_eq!(game.ball.velocity, attached_velocity);
        assert_eq!(game.stats.home_passes, 0);
        assert!(game.pending_pass.is_none());
    }
    let ball_position_before_contact = game.ball.position;
    game.step(input).expect("cross pass contact event");

    assert_ne!(game.ball.position, ball_position_before_contact);
    assert!(game.ball.velocity.length() > 1.0);
    assert_eq!(game.stats.home_passes, 0);
    assert!(game.possession.is_none());
    assert!(game
        .pending_pass
        .is_some_and(|pass| { pass.side == Side::Home && pass.player_id == game.home[passer].id }));

    game.home[receiver].position = game.home[passer].position + Vec3::X * 2.0;
    game.ball.position = game.home[receiver].position + Vec3::X * 0.6 + Vec3::Z * game.ball.radius;
    game.ball.velocity = Vec3::ZERO;
    game.resolve_player_ball_collisions(Input::default());

    assert_eq!(game.stats.home_passes, 1);
    assert_eq!(
        game.possession,
        Some(Possession {
            side: Side::Home,
            player_id: receiver,
        })
    );
    assert!(game.pending_pass.is_none());
}

#[test]
fn offside_candidate_is_snapshotted_at_pass_and_called_only_on_reception() {
    let mut game = live_match(1060, quick()).expect("valid settings");
    let receiver = stage_pass_for_offside(&mut game, Side::Home, 12.0, 10.0);
    let candidate_bit = 1u16 << receiver.player_id;
    assert_ne!(
        game.offside_candidates[Side::Home.index()] & candidate_bit,
        0
    );
    assert!(game.restart.is_none());
    assert_eq!(game.stats.home_offsides, 0);
    assert_eq!(game.stats.indirect_free_kicks, 0);
    let twin = game.clone();
    assert_eq!(game.state_hash(), twin.state_hash());
    let mut no_candidates = game.clone();
    no_candidates.offside_candidates = [0; 2];
    assert_ne!(game.state_hash(), no_candidates.state_hash());

    set_ball_for_receiver(&mut game, receiver);
    let offside_position = game.home[receiver.player_id]
        .position
        .with_z(game.ball.radius);
    game.resolve_player_ball_collisions(Input::default());

    let restart = game.restart.expect("offside indirect free-kick countdown");
    assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
    assert_eq!(restart.awarded_to, Side::Away);
    assert_eq!(restart.position, offside_position);
    let staged_receiver = game.home[receiver.player_id].position - restart.position;
    let clearance =
        (staged_receiver.x * staged_receiver.x + staged_receiver.y * staged_receiver.y).sqrt();
    assert!(clearance >= 9.15 - 1.0e-3);
    assert_eq!(game.stats.home_offsides, 1);
    assert_eq!(game.stats.away_offsides, 0);
    assert_eq!(game.stats.indirect_free_kicks, 1);
    assert_eq!(game.offside_candidates, [0; 2]);
    assert!(game.pending_pass.is_none());
}

#[test]
fn offside_toggle_is_edge_latched_clears_candidates_and_hashes_state() {
    let mut game = live_match(1064, quick()).expect("valid settings");
    let receiver = stage_pass_for_offside(&mut game, Side::Home, 12.0, 10.0);
    assert_ne!(game.offside_candidates[Side::Home.index()], 0);

    let mut latched = game.clone();
    latched.offside_toggle_latched = true;
    assert_ne!(game.state_hash(), latched.state_hash());

    let toggle = Input {
        offside_toggle: true,
        ..Input::default()
    };
    for _ in 0..2 {
        game.step(toggle).expect("toggle offside once");
    }
    assert!(!game.settings.offside_enabled);
    assert_eq!(game.offside_candidates, [0; 2]);

    set_ball_for_receiver(&mut game, receiver);
    game.resolve_player_ball_collisions(Input::default());
    assert!(game.restart.is_none());
    assert_eq!(game.possession, Some(receiver));
    assert_eq!(game.stats.home_offsides, 0);

    game.step(Input::default()).expect("release toggle key");
    game.step(toggle).expect("toggle offside back on");
    assert!(game.settings.offside_enabled);
    let receiver = stage_pass_for_offside(&mut game, Side::Home, 12.0, 10.0);
    assert_ne!(game.offside_candidates[Side::Home.index()], 0);
    assert_eq!(receiver.side, Side::Home);
}

#[test]
fn own_half_level_and_onside_receivers_are_not_flagged() {
    for (seed, progress) in [(1061, 9.0), (1062, 10.0), (1063, -1.0)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let receiver = stage_pass_for_offside(&mut game, Side::Home, progress, 10.0);
        assert_eq!(game.offside_candidates[Side::Home.index()], 0);
        set_ball_for_receiver(&mut game, receiver);
        game.resolve_player_ball_collisions(Input::default());
        assert!(game.restart.is_none());
        assert_eq!(game.possession, Some(receiver));
        assert_eq!(game.stats.home_passes, 1);
        assert_eq!(game.stats.home_offsides, 0);
    }
}

#[test]
fn opponent_control_cancels_offside_candidates_without_a_whistle() {
    let mut game = live_match(1064, quick()).expect("valid settings");
    let _receiver = stage_pass_for_offside(&mut game, Side::Home, 12.0, 10.0);
    let interceptor = Possession {
        side: Side::Away,
        player_id: 2,
    };
    let position = game.away[interceptor.player_id].position;
    game.ball.position = position + Vec3::new(0.4, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    game.resolve_player_ball_collisions(Input::default());

    assert_eq!(game.possession, Some(interceptor));
    assert_eq!(game.offside_candidates, [0; 2]);
    assert!(game.restart.is_none());
    assert_eq!(game.stats.home_offsides, 0);
    assert_eq!(game.stats.home_passes, 0);
}

#[test]
fn non_controlling_opponent_deflection_preserves_offside_candidate_for_rebound() {
    for (seed, attacking_side, switched_ends) in [
        (1070, Side::Home, false),
        (1071, Side::Away, false),
        (1072, Side::Home, true),
        (1073, Side::Away, true),
    ] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        game.switched_ends = switched_ends;
        let receiver = stage_pass_for_offside(&mut game, attacking_side, 12.0, 10.0);
        let pass_candidates = game.offside_candidates;
        assert_ne!(pass_candidates[attacking_side.index()], 0);

        let deflector = Possession {
            side: attacking_side.opponent(),
            player_id: 2,
        };
        let deflector_position = if deflector.side == Side::Home {
            game.home[deflector.player_id].position
        } else {
            game.away[deflector.player_id].position
        };
        game.ball.position = deflector_position + Vec3::new(0.4, 0.0, game.ball.radius);
        game.ball.velocity = Vec3::X * (-game.attacking_sign(attacking_side) * 20.0);
        let mut twin = game.clone();

        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        assert_eq!(game.state_hash(), twin.state_hash());
        assert_eq!(game.possession, None);
        assert!(game.restart.is_none());
        assert_eq!(game.last_touch, Some(deflector));
        assert_eq!(game.offside_candidates, pass_candidates);
        assert_eq!(game.stats.home_offsides, 0);
        assert_eq!(game.stats.away_offsides, 0);

        set_ball_for_receiver(&mut game, receiver);
        set_ball_for_receiver(&mut twin, receiver);
        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        assert_eq!(game.state_hash(), twin.state_hash());
        let restart = game
            .restart
            .expect("the rebounding offside player is penalized");
        assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
        assert_eq!(restart.awarded_to, attacking_side.opponent());
        assert_eq!(game.offside_candidates, [0; 2]);
        match attacking_side {
            Side::Home => {
                assert_eq!(game.stats.home_offsides, 1);
                assert_eq!(game.stats.away_offsides, 0);
            }
            Side::Away => {
                assert_eq!(game.stats.away_offsides, 1);
                assert_eq!(game.stats.home_offsides, 0);
            }
        }
    }
}

#[test]
fn offside_uses_switched_attacking_direction_and_can_be_disabled() {
    for (seed, side, switched_ends) in [
        (1065, Side::Home, false),
        (1066, Side::Away, false),
        (1067, Side::Home, true),
        (1068, Side::Away, true),
    ] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        game.switched_ends = switched_ends;
        let receiver = stage_pass_for_offside(&mut game, side, 12.0, 10.0);
        assert_ne!(
            game.offside_candidates[side.index()] & (1u16 << receiver.player_id),
            0
        );
        set_ball_for_receiver(&mut game, receiver);
        game.resolve_player_ball_collisions(Input::default());
        match side {
            Side::Home => assert_eq!(game.stats.home_offsides, 1),
            Side::Away => assert_eq!(game.stats.away_offsides, 1),
        }
        assert_eq!(game.restart.unwrap().awarded_to, side.opponent());
    }

    let mut settings = quick();
    settings.offside_enabled = false;
    let mut disabled = live_match(1069, settings).expect("valid settings");
    let receiver = stage_pass_for_offside(&mut disabled, Side::Home, 12.0, 10.0);
    assert_eq!(disabled.offside_candidates[Side::Home.index()], 0);
    set_ball_for_receiver(&mut disabled, receiver);
    disabled.resolve_player_ball_collisions(Input::default());
    assert!(disabled.restart.is_none());
    assert_eq!(disabled.possession, Some(receiver));
}

#[test]
fn offside_restart_pauses_clock_and_releases_deterministically() {
    let mut game = live_match(
        1067,
        Settings {
            half_seconds: 20.0,
            ..quick()
        },
    )
    .expect("valid settings");
    game.half_time = 10.0;
    let receiver = stage_pass_for_offside(&mut game, Side::Home, 12.0, 10.0);
    let mut twin = game.clone();
    set_ball_for_receiver(&mut game, receiver);
    set_ball_for_receiver(&mut twin, receiver);
    game.resolve_player_ball_collisions(Input::default());
    twin.resolve_player_ball_collisions(Input::default());
    assert_eq!(game.state_hash(), twin.state_hash());
    let paused_clock = game.half_time;

    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default())
            .expect("count down indirect free kick");
        twin.step(Input::default())
            .expect("count down deterministic twin");
        assert_eq!(game.state_hash(), twin.state_hash());
        assert_eq!(game.half_time, paused_clock);
        assert_eq!(game.stats.home_offsides, 1);
    }
    assert!(game.restart.is_none());
    assert!(game.restart_release_pending());
    assert_eq!(game.possession.map(|owner| owner.side), Some(Side::Away));
    assert_eq!(game.stats.indirect_free_kicks, 1);

    game.step(Input::default())
        .expect("Away releases free kick");
    twin.step(Input::default())
        .expect("Away releases deterministic twin free kick");
    assert_eq!(game.state_hash(), twin.state_hash());
    assert!(!game.restart_release_pending());
    assert_eq!(game.possession, None);
    assert!(game.ball.velocity.x * game.attacking_sign(Side::Away) > 0.0);
    assert_eq!(game.half_time, paused_clock);
}

#[test]
fn offside_candidate_touch_precedes_goal_scoring_on_the_boundary_tick() {
    let mut game = live_match(1068, quick()).expect("valid settings");
    let field_x = game.settings.field_length * 0.5;
    let _receiver = stage_pass_for_offside(&mut game, Side::Home, field_x - 0.5, 10.0);
    game.ball.position = Vec3::new(field_x + 0.04, 0.0, 0.5);
    game.ball.velocity = Vec3::new(10.0, 0.0, 0.0);

    game.step(Input::default())
        .expect("offside candidate contacts the ball at the goal-line crossing");

    assert_eq!(game.stats.goals, 0);
    assert_eq!(game.stats.home_goals, 0);
    assert_eq!(game.stats.home_offsides, 1);
    assert_eq!(game.restart.unwrap().kind, RestartKind::IndirectFreeKick);
}

#[test]
fn held_action_fires_once_and_release_rearms_the_next_kick() {
    let mut game = live_match(107, quick()).expect("valid settings");
    let away_x = if game.home[game.controlled_player].position.x <= 0.0 {
        40.0
    } else {
        -40.0
    };
    for (index, player) in game.away.iter_mut().enumerate() {
        player.position = Vec3::new(away_x, index as f32 * 2.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    let contact_steps = kick_contact_steps(&game);
    let playback_steps = kick_playback_steps(&game);
    let hold_steps = contact_steps + playback_steps + 10;
    let input = Input {
        shoot: true,
        ..Input::default()
    };

    for _ in 0..hold_steps {
        give_home_control(&mut game);
        game.step(input).expect("hold shot input");
    }
    assert_eq!(game.stats.home_shots, 1);

    give_home_control(&mut game);
    game.step(Input::default()).expect("release shot input");
    for _ in 0..contact_steps {
        give_home_control(&mut game);
        game.step(input).expect("press a second shot");
    }
    assert_eq!(game.stats.home_shots, 2);
}

#[test]
fn pressing_shoot_while_pass_remains_held_starts_a_new_action_after_pass_followthrough() {
    let mut game = live_match(113, quick()).expect("valid settings");
    let playback_steps = kick_playback_steps(&game);
    let contact_steps = kick_contact_steps(&game);
    let pass = Input {
        pass: true,
        ..Input::default()
    };
    for _ in 0..playback_steps + 5 {
        give_home_control(&mut game);
        game.step(pass).expect("complete held pass action");
    }
    assert_eq!(game.stats.home_shots, 0);

    let pass_and_shoot = Input {
        pass: true,
        shoot: true,
        ..Input::default()
    };
    for _ in 0..contact_steps {
        give_home_control(&mut game);
        game.step(pass_and_shoot)
            .expect("start shot while pass key remains held");
    }
    assert_eq!(game.stats.home_shots, 1);
}

#[test]
fn unavailable_control_does_not_start_or_defer_a_held_kick() {
    let mut game = live_match(108, quick()).expect("valid settings");
    let away_x = if game.home[game.controlled_player].position.x <= 0.0 {
        40.0
    } else {
        -40.0
    };
    for (index, player) in game.away.iter_mut().enumerate() {
        player.position = Vec3::new(away_x, index as f32 * 2.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    let contact_steps = kick_contact_steps(&game);
    let input = Input {
        shoot: true,
        ..Input::default()
    };
    game.ball.position = game.home[game.controlled_player].position + Vec3::new(5.0, 0.0, 0.11);

    for _ in 0..contact_steps + 5 {
        game.step(input).expect("hold without ball control");
    }
    assert_eq!(game.stats.home_shots, 0);

    for _ in 0..kick_playback_steps(&game) + 5 {
        give_home_control(&mut game);
        game.step(input)
            .expect("continue holding after gaining control");
    }
    assert_eq!(game.stats.home_shots, 0);

    give_home_control(&mut game);
    game.step(Input::default())
        .expect("release unavailable request");
    for _ in 0..contact_steps {
        give_home_control(&mut game);
        game.step(input).expect("start a fresh valid shot");
    }
    assert_eq!(game.stats.home_shots, 1);
}

#[test]
fn losing_control_before_contact_cancels_the_action() {
    let mut game = live_match(109, quick()).expect("valid settings");
    give_home_control(&mut game);
    let contact_steps = kick_contact_steps(&game);
    let input = Input {
        shoot: true,
        ..Input::default()
    };
    for _ in 0..(contact_steps / 2) {
        game.step(input).expect("begin shot action");
    }

    game.possession = Some(Possession {
        side: Side::Away,
        player_id: 0,
    });
    game.ball.position = game.away[0].position - Vec3::X * 0.58 + Vec3::Z * game.ball.radius;
    for _ in 0..contact_steps {
        game.step(input).expect("continue after losing control");
    }

    assert_eq!(game.stats.home_shots, 0);
    assert_eq!(game.possession.map(|owner| owner.side), Some(Side::Away));
}

#[test]
fn simultaneous_pass_and_shot_input_uses_shot_precedence() {
    let mut game = live_match(110, quick()).expect("valid settings");
    give_home_control(&mut game);
    let input = Input {
        pass: true,
        shoot: true,
        ..Input::default()
    };
    for _ in 0..kick_contact_steps(&game) {
        game.step(input).expect("advance simultaneous request");
    }

    assert_eq!(game.stats.home_shots, 1);
    assert_eq!(game.stats.home_passes, 0);
    assert!(game.pending_pass.is_none());
}

#[test]
fn kick_event_playback_is_included_in_deterministic_match_hashes() {
    let mut idle = live_match(111, quick()).expect("valid settings");
    let mut active = live_match(111, quick()).expect("valid settings");
    give_home_control(&mut idle);
    give_home_control(&mut active);
    idle.step(Input::default()).expect("idle step");
    active
        .step(Input {
            shoot: true,
            ..Input::default()
        })
        .expect("start playback");
    assert_ne!(idle.state_hash(), active.state_hash());

    let mut a = live_match(111, quick()).expect("valid settings");
    let mut b = live_match(111, quick()).expect("valid settings");
    give_home_control(&mut a);
    give_home_control(&mut b);
    let contact_steps = kick_contact_steps(&a);
    for step in 0..(contact_steps + 10) {
        let input = Input {
            pass: step < 8,
            shoot: step < contact_steps + 10,
            ..Input::default()
        };
        a.step(input).expect("advance match a");
        b.step(input).expect("advance match b");
        assert_eq!(a.state_hash(), b.state_hash());
    }
}

#[test]
fn controlled_player_switch_cancels_an_in_progress_kick() {
    let mut game = live_match(112, quick()).expect("valid settings");
    give_home_control(&mut game);
    let original = game.controlled_player;
    let input = Input {
        shoot: true,
        ..Input::default()
    };
    for _ in 0..8 {
        game.step(input).expect("begin kick");
    }
    game.step(Input {
        switch_player: true,
        ..input
    })
    .expect("switch away from kicking player");
    assert_ne!(game.controlled_player, original);
    game.possession = None;
    for _ in 0..(kick_contact_steps(&game) + kick_playback_steps(&game)) {
        game.step(input).expect("held input after player switch");
    }
    assert_eq!(game.stats.home_shots, 0);
}

#[test]
fn active_kick_animation_exposes_player_and_elapsed_time_until_clip_completion() {
    let mut game = live_match(113, quick()).expect("valid settings");
    give_home_control(&mut game);
    let player_id = game.controlled().expect("controlled player").id;
    let input = Input {
        shoot: true,
        ..Input::default()
    };

    assert_eq!(game.active_kick_animation(), None);
    game.step(input).expect("start kick playback");
    let active = game.active_kick_animation().expect("active kick playback");
    assert_eq!(active.side, Side::Home);
    assert_eq!(active.player_id, player_id);
    assert!((active.elapsed_seconds - game.settings.fixed_dt).abs() < 1.0e-7);

    for _ in 1..kick_playback_steps(&game) {
        game.step(input).expect("advance kick playback");
    }
    assert_eq!(game.stats.home_shots, 1);
    assert_eq!(game.active_kick_animation(), None);
}

#[test]
fn valid_goal_triggers_a_damped_net_ripple() {
    let mut game = live_match(107, quick()).expect("valid settings");
    let field_x = game.settings.field_length * 0.5;
    game.ball.position = Vec3::new(field_x - 0.1, 0.0, 1.0);
    game.ball.velocity = Vec3::new(16.0, 0.0, 0.0);

    for _ in 0..20 {
        game.step(Input::default())
            .expect("advance goal shot into rear net");
    }

    assert_eq!(game.stats.home_goals, 1);
    assert!(game.nets[0].energy() > 0.0);
    let peak = game.nets[0]
        .displacements()
        .iter()
        .flatten()
        .fold(0.0_f32, |maximum, value| maximum.max(value.abs()));
    assert!(peak > 0.0);
    let energy_after_displacement = game.nets[0].energy();
    for _ in 0..240 {
        game.nets[0].step(game.settings.fixed_dt);
    }
    assert!(game.nets[0].energy() < energy_after_displacement);
}

#[test]
fn goal_pause_awards_kickoff_to_the_conceding_side_in_both_half_directions() {
    for (switched_ends, phase, scoring_side, kickoff_side) in [
        (false, MatchPhase::FirstHalf, Side::Home, Side::Away),
        (true, MatchPhase::SecondHalf, Side::Away, Side::Home),
    ] {
        let mut game = live_match(148, quick()).expect("valid settings");
        game.switched_ends = switched_ends;
        game.phase = phase;
        let field_x = game.settings.field_length * 0.5;
        game.ball.position = Vec3::new(field_x - 0.1, 0.0, 1.0);
        game.ball.velocity = Vec3::new(35.0, 0.0, 0.0);
        game.step(Input::default())
            .expect("score in positive-X goal");

        match scoring_side {
            Side::Home => assert_eq!(game.stats.home_goals, 1),
            Side::Away => assert_eq!(game.stats.away_goals, 1),
        }
        assert_eq!(game.pending_kickoff, Some(kickoff_side));
        let expected_goal_pause = 60.0 * game.settings.fixed_dt;
        assert!((game.stoppage_seconds - expected_goal_pause).abs() < 1.0e-6);
        let paused_clock = game.half_time;
        let mut twin = game.clone();

        for _ in 0..60 {
            game.step(Input::default()).expect("advance goal pause");
            twin.step(Input::default())
                .expect("advance deterministic goal pause");
            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.half_time, paused_clock);
        }

        let kickoff = game.restart.expect("goal pause starts a kickoff");
        assert_eq!(kickoff.kind, RestartKind::KickOff);
        assert_eq!(kickoff.awarded_to, kickoff_side);
        assert_eq!(kickoff.ticks_remaining, RESTART_PAUSE_TICKS);
        assert_eq!(game.ball.position, Vec3::new(0.0, 0.0, game.ball.radius));
        assert_eq!(game.pending_kickoff, None);
        let expected_stoppage =
            expected_goal_pause + RESTART_PAUSE_TICKS as f32 * game.settings.fixed_dt;
        assert!((game.stoppage_seconds - expected_stoppage).abs() < 1.0e-6);

        for _ in 0..RESTART_PAUSE_TICKS {
            game.step(Input::default())
                .expect("complete post-goal kickoff countdown");
            twin.step(Input::default())
                .expect("complete deterministic post-goal kickoff countdown");
            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.half_time, paused_clock);
        }

        assert!(game.restart.is_none());
        let owner = game.possession.expect("conceding side receives kickoff");
        assert_eq!(owner.side, kickoff_side);
        assert_eq!(owner.player_id, 9);
        assert_eq!(game.phase, phase);
        assert_eq!(game.pending_kickoff, None);
    }
}

#[test]
fn outside_frame_or_above_bar_does_not_score() {
    let mut outside = live_match(101, quick()).expect("valid settings");
    let field_x = outside.settings.field_length * 0.5;
    outside.ball.position = Vec3::new(field_x - 0.1, outside.settings.goal_width * 0.5 + 0.2, 1.0);
    outside.ball.velocity = Vec3::new(35.0, 0.0, 0.0);
    outside.step(Input::default()).expect("outside-frame shot");
    assert_eq!(outside.stats.goals, 0);
    assert_eq!(outside.nets[0].energy(), 0.0);

    let mut above = live_match(102, quick()).expect("valid settings");
    let field_x = above.settings.field_length * 0.5;
    above.ball.position = Vec3::new(field_x - 0.1, 0.0, above.settings.goal_height + 0.3);
    above.ball.velocity = Vec3::new(35.0, 0.0, 0.0);
    above.step(Input::default()).expect("above-bar shot");
    assert_eq!(above.stats.goals, 0);
    assert_eq!(above.nets[0].energy(), 0.0);
}

#[test]
fn formation_presets_have_expected_lines_and_mirrored_in_bounds_anchors() {
    let cases = [
        (Formation::FourFourTwo, &[4, 4, 2][..]),
        (Formation::FourThreeThree, &[4, 3, 3][..]),
        (Formation::ThreeFiveTwo, &[3, 5, 2][..]),
        (Formation::FourTwoThreeOne, &[4, 2, 3, 1][..]),
    ];

    for (case_index, (formation, line_sizes)) in cases.into_iter().enumerate() {
        let game = Match::new(
            2_300 + case_index as u64,
            Settings {
                home_formation: formation,
                away_formation: formation,
                ..quick()
            },
        )
        .expect("valid formation settings");
        assert_eq!(game.home.len(), PLAYERS_PER_TEAM);
        assert_eq!(game.away.len(), PLAYERS_PER_TEAM);

        let mut next_id = 1;
        let mut previous_line_max = game.home[0].home_position.x;
        for line_size in line_sizes {
            let line = &game.home[next_id..next_id + line_size];
            let line_min = line
                .iter()
                .map(|player| player.home_position.x)
                .min_by(f32::total_cmp)
                .expect("non-empty formation line");
            let line_max = line
                .iter()
                .map(|player| player.home_position.x)
                .max_by(f32::total_cmp)
                .expect("non-empty formation line");
            assert!(
                line_min > previous_line_max,
                "{formation:?} forward line must be ahead of the previous line"
            );
            previous_line_max = line_max;
            next_id += line_size;
        }
        assert_eq!(next_id, PLAYERS_PER_TEAM);

        for (home, away) in game.home.iter().zip(&game.away) {
            assert!(home.home_position.is_finite());
            assert!(away.home_position.is_finite());
            assert!(home.home_position.x.abs() <= game.settings.field_length * 0.5);
            assert!(home.home_position.y.abs() <= game.settings.field_width * 0.5);
            assert_eq!(home.id, away.id);
            assert_eq!(home.home_position.x, -away.home_position.x);
            assert_eq!(home.home_position.y, away.home_position.y);
        }

        for team in [&game.home, &game.away] {
            for (index, player) in team.iter().enumerate() {
                for other in &team[index + 1..] {
                    let separation = Vec3::new(
                        player.home_position.x - other.home_position.x,
                        player.home_position.y - other.home_position.y,
                        0.0,
                    )
                    .length();
                    assert!(separation > 0.1, "formation anchors must be distinct");
                }
            }
        }
    }
}

#[test]
fn default_433_preserves_existing_anchors_and_hash_tracks_anchor_changes() {
    let expected = [
        (-0.88, 0.0),
        (-0.62, -0.76),
        (-0.68, -0.26),
        (-0.68, 0.26),
        (-0.62, 0.76),
        (-0.23, -0.56),
        (-0.28, 0.0),
        (-0.23, 0.56),
        (0.25, -0.55),
        (0.34, 0.0),
        (0.25, 0.55),
    ];
    let game = Match::new(2_310, quick()).expect("valid default settings");
    assert_eq!(game.settings.home_formation, Formation::FourThreeThree);
    assert_eq!(game.settings.away_formation, Formation::FourThreeThree);
    for (player, (expected_x, expected_y)) in game.home.iter().zip(expected) {
        let normalized_x = player.home_position.x / (game.settings.field_length * 0.5);
        let normalized_y = player.home_position.y / (game.settings.field_width * 0.5);
        assert!((normalized_x - expected_x).abs() < 1.0e-6);
        assert!((normalized_y - expected_y).abs() < 1.0e-6);
    }

    let different_home = Match::new(
        2_310,
        Settings {
            home_formation: Formation::FourFourTwo,
            ..quick()
        },
    )
    .expect("valid Home formation");
    let different_away = Match::new(
        2_310,
        Settings {
            away_formation: Formation::ThreeFiveTwo,
            ..quick()
        },
    )
    .expect("valid Away formation");
    assert_ne!(game.state_hash(), different_home.state_hash());
    assert_ne!(game.state_hash(), different_away.state_hash());

    let mut changed_anchor = game.clone();
    changed_anchor.home[1].home_position.x += 0.25;
    assert_ne!(game.state_hash(), changed_anchor.state_hash());
}

#[test]
fn formation_names_parse_and_selected_anchors_survive_halftime_end_switch() {
    for (index, home_formation) in Formation::ALL.into_iter().enumerate() {
        assert_eq!(home_formation.as_str().parse(), Ok(home_formation));
        let away_formation = Formation::ALL[(index + 1) % Formation::ALL.len()];
        let settings = Settings {
            half_seconds: 0.05,
            home_formation,
            away_formation,
            ..quick()
        };
        let mut game = Match::new(2_320 + index as u64, settings)
            .expect("valid independent formation settings");
        while game.phase == MatchPhase::FirstHalf {
            game.step(Input::default()).expect("reach half-time");
        }
        assert_eq!(game.phase, MatchPhase::HalfTime);
        let home_anchors: Vec<_> = game
            .home
            .iter()
            .map(|player| player.home_position)
            .collect();
        let away_anchors: Vec<_> = game
            .away
            .iter()
            .map(|player| player.home_position)
            .collect();

        game.step(Input::default())
            .expect("start the second half with switched ends");

        assert_eq!(game.phase, MatchPhase::SecondHalf);
        assert_eq!(game.settings.home_formation, home_formation);
        assert_eq!(game.settings.away_formation, away_formation);
        for (player, original) in game.home.iter().zip(home_anchors) {
            assert_eq!(player.home_position.x, -original.x);
            assert_eq!(player.home_position.y, original.y);
        }
        for (player, original) in game.away.iter().zip(away_anchors) {
            assert_eq!(player.home_position.x, -original.x);
            assert_eq!(player.home_position.y, original.y);
        }
    }
    assert!("5-3-2".parse::<Formation>().is_err());
}

#[test]
fn teams_clock_and_control_contract() {
    let mut game = live_match(
        5,
        Settings {
            half_seconds: 0.05,
            ..quick()
        },
    )
    .expect("valid settings");
    assert_eq!(game.home.len(), 11);
    assert_eq!(game.away.len(), 11);
    assert!(game.controlled().is_some_and(|p| p.human_controlled));
    game.step(Input {
        switch_player: true,
        ..Input::default()
    })
    .expect("step");
    assert_eq!(game.controlled_player, 10);
    for _ in 0..(RESTART_PAUSE_TICKS + 20) {
        game.step(Input {
            switch_player: false,
            ..Input::default()
        })
        .expect("step");
    }
    assert_eq!(game.phase, MatchPhase::Finished);
}

#[test]
fn halftime_switches_ends_and_starts_second_half_with_away_possession() {
    let settings = Settings {
        half_seconds: 0.05,
        ..quick()
    };
    let mut game = live_match(145, settings).expect("valid settings");
    let mut twin = game.clone();
    while game.phase == MatchPhase::FirstHalf {
        game.step(Input::default()).expect("reach halftime");
        twin.step(Input::default()).expect("reach twin halftime");
    }
    assert_eq!(game.phase, MatchPhase::HalfTime);
    assert_eq!(game.state_hash(), twin.state_hash());
    let home_formation_x: Vec<_> = game
        .home
        .iter()
        .map(|player| player.home_position.x)
        .collect();
    let away_formation_x: Vec<_> = game
        .away
        .iter()
        .map(|player| player.home_position.x)
        .collect();

    game.step(Input::default())
        .expect("start second half with switched ends");
    twin.step(Input::default())
        .expect("start deterministic twin second half");

    assert_eq!(game.phase, MatchPhase::SecondHalf);
    assert_eq!(game.state_hash(), twin.state_hash());
    let kickoff = game.restart.expect("Away kickoff setup");
    assert_eq!(kickoff.kind, RestartKind::KickOff);
    assert_eq!(kickoff.awarded_to, Side::Away);
    assert_eq!(kickoff.ticks_remaining, RESTART_PAUSE_TICKS - 1);
    assert_eq!(game.away[9].position, Vec3::ZERO);
    assert_eq!(game.possession, None);
    assert_eq!(game.last_touch, None);
    for player in game.home.iter().chain(game.away.iter()) {
        if player.side == Side::Away && player.id == 9 {
            continue;
        }
        let distance_from_center = Vec3::new(player.position.x, player.position.y, 0.0).length();
        assert!(distance_from_center >= 9.15);
        assert!(player.position.x * game.attacking_sign(player.side) <= -9.15);
    }
    while game.restart.is_some() {
        game.step(Input::default())
            .expect("count down Away kickoff");
        twin.step(Input::default())
            .expect("count down deterministic Away kickoff");
        assert_eq!(game.state_hash(), twin.state_hash());
        assert_eq!(game.half_time, 0.0);
    }
    let owner = game.possession.expect("Away receives second-half kickoff");
    assert_eq!(owner.side, Side::Away);
    assert_eq!(owner.player_id, 9);
    assert_eq!(game.last_touch, Some(owner));
    for (player, original_x) in game.home.iter().zip(home_formation_x) {
        assert_eq!(player.home_position.x, -original_x);
    }
    for (player, original_x) in game.away.iter().zip(away_formation_x) {
        assert_eq!(player.home_position.x, -original_x);
    }
}

#[test]
fn goal_and_restart_awards_follow_switched_attacking_ends() {
    let mut game = live_match(
        146,
        Settings {
            half_seconds: 0.05,
            ..quick()
        },
    )
    .expect("valid settings");
    advance_to_second_half(&mut game);
    game.possession = None;
    game.last_touch = None;
    let field_x = game.settings.field_length * 0.5;
    game.ball.position = Vec3::new(field_x - 0.1, 0.0, 1.0);
    game.ball.velocity = Vec3::new(35.0, 0.0, 0.0);
    game.step(Input::default())
        .expect("score at the switched positive-X goal");
    assert_eq!(game.stats.home_goals, 0);
    assert_eq!(game.stats.away_goals, 1);

    let mut restart = live_match(147, quick()).expect("valid settings");
    restart.switched_ends = true;
    restart.last_touch = Some(Possession {
        side: Side::Away,
        player_id: 4,
    });
    restart.start_restart(
        physics::BoundaryExit::GoalLine {
            positive_x: true,
            crossing: Vec3::new(field_x, 4.0, restart.ball.radius),
        },
        Input::default(),
    );
    let restart = restart.restart.expect("switched-end goal kick");
    assert_eq!(restart.kind, RestartKind::GoalKick);
    assert_eq!(restart.awarded_to, Side::Home);
}

#[test]
fn fixed_dt_is_enforced_and_rng_is_reproducible() {
    let mut game = live_match(1, quick()).expect("valid settings");
    assert_eq!(
        game.step_dt(Input::default(), 0.02),
        Err(SimError::InvalidTimestep)
    );
    let mut a = Pcg32::new(10, 4);
    let mut b = Pcg32::new(10, 4);
    for _ in 0..100 {
        assert_eq!(a.next_u32(), b.next_u32());
    }
}

#[test]
fn sprint_drains_stamina_and_standing_recovers_it() {
    let mut game = live_match(120, quick()).expect("valid settings");
    let controlled = game.controlled_player;
    assert!(game
        .home
        .iter()
        .chain(game.away.iter())
        .all(|player| player.stamina == 1.0));
    game.home[controlled].stamina = 0.6;
    game.step(Input {
        movement: Vec3::X,
        sprint: true,
        ..Input::default()
    })
    .expect("sprint step");
    let after_sprint = game.home[controlled].stamina;
    assert!(after_sprint < 0.6);

    for _ in 0..120 {
        game.step(Input::default()).expect("recovery step");
    }
    assert!(game.home[controlled].stamina > after_sprint);
    assert!(game.home[controlled].stamina <= 1.0);
}

#[test]
fn nonsprint_movement_drains_stamina() {
    let mut game = live_match(123, quick()).expect("valid settings");
    let controlled = game.controlled_player;
    game.home[controlled].stamina = 0.6;
    game.step(Input {
        movement: Vec3::X,
        ..Input::default()
    })
    .expect("nonsprint movement step");
    assert!(game.home[controlled].stamina < 0.6);
}

#[test]
fn pace_rating_changes_controlled_player_speed() {
    let mut slow = live_match(121, quick()).expect("valid settings");
    let mut fast = slow.clone();
    let controlled = slow.controlled_player;
    slow.home[controlled].pace = 0;
    fast.home[controlled].pace = 100;
    assert!(fast.home[controlled].top_speed() > slow.home[controlled].top_speed());

    let input = Input {
        movement: Vec3::X,
        sprint: true,
        ..Input::default()
    };
    slow.step(input).expect("slow step");
    fast.step(input).expect("fast step");
    assert!(fast.home[controlled].velocity.x > slow.home[controlled].velocity.x);
}

#[test]
fn ai_primary_chaser_selects_nearest_active_outfielder_with_stable_tie_break() {
    let mut game = live_match(137, quick()).expect("valid settings");
    let ball = Vec3::new(4.0, -2.0, game.ball.radius);
    for player in &mut game.away {
        player.position = Vec3::new(40.0, 25.0, 0.0);
    }
    game.away[0].position = ball;
    game.away[1].position = ball + Vec3::X * 3.0;
    game.away[2].position = ball - Vec3::X * 3.0;

    let chaser = gameplay::ai_primary_chaser(&game.away, ball, false, None)
        .expect("nearby active outfielder");
    assert_eq!(chaser, game.away[1].id);
    let attack_sign = game.attacking_sign(Side::Away);
    let intercept = gameplay::ai_target(
        &game.away[1],
        ball,
        game.settings.field_length,
        attack_sign,
        true,
    );
    let ball_ground = Vec3::new(ball.x, ball.y, 0.0);
    let expected_intercept = ball_ground
        + (Vec3::new(game.settings.field_length * 0.5 * attack_sign, 0.0, 0.0) - ball_ground)
            .normalize_or_zero()
            * 1.2;
    assert!((intercept - expected_intercept).length() < 1.0e-5);
    let support = gameplay::ai_target(
        &game.away[2],
        ball,
        game.settings.field_length,
        attack_sign,
        false,
    );
    assert_ne!(support, intercept);

    game.away[1].sent_off = true;
    assert_eq!(
        gameplay::ai_primary_chaser(&game.away, ball, false, None),
        Some(game.away[2].id)
    );
    game.away[2].position = ball + Vec3::X * 19.0;
    assert_eq!(
        gameplay::ai_primary_chaser(&game.away, ball, false, None),
        None
    );
}

#[test]
fn ai_primary_chaser_respects_team_possession_and_human_control() {
    let mut game = live_match(138, quick()).expect("valid settings");
    let ball = Vec3::new(0.0, 0.0, game.ball.radius);
    for player in &mut game.home {
        player.position = Vec3::new(-40.0, 30.0, 0.0);
    }
    game.home[0].position = ball;
    game.home[1].position = ball + Vec3::X;
    game.home[2].position = ball + Vec3::Y * 2.0;

    assert_eq!(
        gameplay::ai_primary_chaser(&game.home, ball, false, Some(game.home[1].id)),
        Some(game.home[2].id)
    );
    assert_eq!(
        gameplay::ai_primary_chaser(&game.home, ball, true, Some(game.home[1].id)),
        None
    );
}

fn prepare_shadow_players(
    defending: &mut [Player],
    attacking: &mut [Player],
    ball: Vec3,
    attack_sign: f32,
) {
    let ball_ground = Vec3::new(ball.x, ball.y, 0.0);
    for player in defending.iter_mut() {
        player.home_position.x = -attack_sign * 30.0;
        player.position = Vec3::new(attack_sign * 35.0, 20.0, 0.0);
        player.sent_off = false;
    }
    for player in attacking.iter_mut() {
        player.position = Vec3::new(attack_sign * 35.0, -20.0, 0.0);
        player.sent_off = false;
    }
    defending[1].position = ball_ground;
    defending[2].position = Vec3::new(-attack_sign * 8.5, 4.0, 0.0);
    attacking[7].position = Vec3::new(attack_sign * 2.0, -4.0, 0.0);
    attacking[8].position = Vec3::new(-attack_sign * 3.0, 4.0, 0.0);
    attacking[10].position = ball_ground;
}

fn shadow_assignment_fixture(
    game: &Match,
    attack_sign: f32,
    ball: Vec3,
) -> (Vec<Player>, Vec<Player>) {
    let mut defending = game.home.clone();
    let mut attacking = game.away.clone();
    prepare_shadow_players(&mut defending, &mut attacking, ball, attack_sign);
    (defending, attacking)
}

#[test]
fn ai_defensive_shadow_tracks_advanced_threat_and_mirrors_goal_side_for_both_sides() {
    let game = live_match(151, quick()).expect("valid settings");
    let ball = Vec3::new(0.0, 0.0, game.ball.radius);
    for attack_sign in [1.0, -1.0] {
        let (mut defending, mut attacking) = shadow_assignment_fixture(&game, attack_sign, ball);
        let threat = attacking[8].position;
        attacking[0].position = threat;
        defending[0].position = Vec3::new(-attack_sign * 4.5, 4.0, 0.0);

        let assignment = gameplay::ai_defensive_shadow_assignment(
            &defending,
            &attacking,
            ball,
            attacking[10].id,
            [Some(defending[1].id), None],
            attack_sign,
            game.settings.field_length,
        );

        assert_eq!(
            assignment,
            Some((defending[2].id, Vec3::new(-attack_sign * 4.5, 4.0, 0.0),)),
            "attack_sign={attack_sign}"
        );
    }
}

#[test]
fn ai_defensive_shadow_uses_stable_ties_and_excludes_chaser_human_keeper_and_dismissed_players() {
    let game = live_match(152, quick()).expect("valid settings");
    let ball = Vec3::new(0.0, 0.0, game.ball.radius);
    let (mut defending, mut attacking) = shadow_assignment_fixture(&game, 1.0, ball);
    attacking[7].position = Vec3::new(-5.0, 2.0, 0.0);
    attacking[8].position = Vec3::new(-5.0, -2.0, 0.0);
    defending[0].position = Vec3::new(-6.5, 2.0, 0.0);
    for player in &mut defending[1..5] {
        player.position = Vec3::new(-6.5, 2.0, 0.0);
    }

    let stable_tie = gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        ball,
        attacking[10].id,
        [None, None],
        1.0,
        game.settings.field_length,
    );
    assert_eq!(
        stable_tie,
        Some((defending[1].id, Vec3::new(-6.5, 2.0, 0.0)))
    );

    defending[2].human_controlled = true;
    defending[3].sent_off = true;
    let exclusions = gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        ball,
        attacking[10].id,
        [Some(defending[1].id), Some(defending[2].id)],
        1.0,
        game.settings.field_length,
    );
    assert_eq!(
        exclusions,
        Some((defending[4].id, Vec3::new(-6.5, 2.0, 0.0)))
    );

    defending[4].sent_off = true;
    assert!(gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        ball,
        attacking[10].id,
        [Some(defending[1].id), Some(defending[2].id)],
        1.0,
        game.settings.field_length,
    )
    .is_none());

    defending[4].sent_off = false;
    attacking[7].sent_off = true;
    attacking[8].sent_off = true;
    assert!(gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        ball,
        attacking[10].id,
        [Some(defending[1].id), Some(defending[2].id)],
        1.0,
        game.settings.field_length,
    )
    .is_none());
}

#[test]
fn ai_defensive_shadow_enforces_ranges_role_depth_and_field_clamp() {
    let game = live_match(153, quick()).expect("valid settings");
    let ball = Vec3::new(0.0, 0.0, game.ball.radius);
    let (mut defending, mut attacking) = shadow_assignment_fixture(&game, 1.0, ball);
    attacking[7].position = Vec3::new(35.0, -20.0, 0.0);
    attacking[8].position = Vec3::new(-18.0, 0.0, 0.0);
    defending[1].position = Vec3::new(-19.5, 0.0, 0.0);
    assert!(gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        ball,
        attacking[10].id,
        [None, None],
        1.0,
        game.settings.field_length,
    )
    .is_some());

    attacking[8].position.x = -18.01;
    assert!(gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        ball,
        attacking[10].id,
        [None, None],
        1.0,
        game.settings.field_length,
    )
    .is_none());

    attacking[8].position = Vec3::new(-5.0, 0.0, 0.0);
    defending[1].position = Vec3::new(19.0, 0.0, 0.0);
    defending[2].position = Vec3::new(35.0, 20.0, 0.0);
    assert!(gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        ball,
        attacking[10].id,
        [None, None],
        1.0,
        game.settings.field_length,
    )
    .is_some());
    defending[1].position.x = 19.01;
    assert!(gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        ball,
        attacking[10].id,
        [None, None],
        1.0,
        game.settings.field_length,
    )
    .is_none());

    let back_line_limit = -0.31 * game.settings.field_length * 0.5;
    for player in &mut defending {
        player.home_position.x = back_line_limit + 0.01;
    }
    defending[1].position = Vec3::new(-6.5, 0.0, 0.0);
    assert!(gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        ball,
        attacking[10].id,
        [None, None],
        1.0,
        game.settings.field_length,
    )
    .is_none());

    for player in &mut defending {
        player.home_position.x = -30.0;
    }
    let half_length = game.settings.field_length * 0.5;
    let edge = -half_length + 0.5;
    let edge_ball = Vec3::new(edge, 0.0, game.ball.radius);
    attacking[10].position = Vec3::new(edge, 0.0, 0.0);
    attacking[8].position = Vec3::new(edge, 0.0, 0.0);
    defending[1].position = Vec3::new(edge, 0.0, 0.0);
    let (_, target) = gameplay::ai_defensive_shadow_assignment(
        &defending,
        &attacking,
        edge_ball,
        attacking[10].id,
        [None, None],
        1.0,
        game.settings.field_length,
    )
    .expect("eligible marker and edge threat");
    assert_eq!(target.x, edge);
}

#[test]
fn update_players_moves_one_shadow_marker_in_open_play_but_not_during_goal_pause() {
    for defending_side in [Side::Home, Side::Away] {
        let mut game = live_match(154, quick()).expect("valid settings");
        let attack_sign = game.attacking_sign(defending_side);
        let ball = game.ball.position;
        if defending_side == Side::Home {
            prepare_shadow_players(&mut game.home, &mut game.away, ball, attack_sign);
        } else {
            prepare_shadow_players(&mut game.away, &mut game.home, ball, attack_sign);
        }
        game.possession = Some(Possession {
            side: defending_side.opponent(),
            player_id: 10,
        });
        let mut paused = game.clone();
        paused.goal_pause = 1;

        game.update_players(Input::default());
        paused.update_players(Input::default());

        let open_play_marker_velocity = if defending_side == Side::Home {
            game.home[2].velocity.x
        } else {
            game.away[2].velocity.x
        };
        let paused_marker_velocity = if defending_side == Side::Home {
            paused.home[2].velocity.x
        } else {
            paused.away[2].velocity.x
        };
        assert!(open_play_marker_velocity * attack_sign > 0.0);
        assert!(paused_marker_velocity * attack_sign < 0.0);
    }
}

#[test]
fn ai_off_ball_runner_selects_most_advanced_active_forward() {
    let mut game = live_match(139, quick()).expect("valid settings");
    for attack_sign in [1.0, -1.0] {
        let team = &mut game.away;
        for player in team.iter_mut() {
            player.home_position.x = 0.0;
        }
        team[8].home_position.x = attack_sign * 6.0;
        team[9].home_position.x = attack_sign * 8.0;
        team[10].home_position.x = attack_sign * 7.0;
        assert_eq!(
            gameplay::ai_off_ball_runner(team, team[3].id, attack_sign),
            Some(team[9].id)
        );
        team[9].sent_off = true;
        assert_eq!(
            gameplay::ai_off_ball_runner(team, team[3].id, attack_sign),
            Some(team[10].id)
        );
        assert_eq!(
            gameplay::ai_off_ball_runner(team, team[10].id, attack_sign),
            Some(team[8].id)
        );
        team[9].sent_off = false;
    }
}

#[test]
fn ai_off_ball_secondary_runner_picks_widest_active_complement() {
    let mut game = live_match(143, quick()).expect("valid settings");
    let team = &mut game.away;
    team[8].home_position.y = 3.0;
    team[9].home_position.y = 0.0;
    team[10].home_position.y = -4.0;

    for attack_sign in [1.0, -1.0] {
        assert_eq!(
            gameplay::ai_off_ball_secondary_runner(team, team[3].id, team[9].id, attack_sign),
            Some(team[10].id)
        );
        assert_eq!(
            gameplay::ai_off_ball_secondary_runner(team, team[10].id, team[9].id, attack_sign),
            Some(team[8].id),
            "the ball carrier cannot be selected as the secondary runner"
        );
        team[10].sent_off = true;
        assert_eq!(
            gameplay::ai_off_ball_secondary_runner(team, team[3].id, team[9].id, attack_sign),
            Some(team[8].id)
        );
        team[8].home_position.y = 1.5;
        assert!(
            gameplay::ai_off_ball_secondary_runner(team, team[3].id, team[9].id, attack_sign)
                .is_none()
        );
        team[8].home_position.y = 3.0;
        team[10].sent_off = false;
        team[9].sent_off = true;
        assert!(
            gameplay::ai_off_ball_secondary_runner(team, team[3].id, team[9].id, attack_sign)
                .is_none()
        );
        team[9].sent_off = false;
    }
}

#[test]
fn ai_off_ball_run_target_is_forward_but_stays_onside_and_within_field() {
    let game = live_match(140, quick()).expect("valid settings");
    for attack_sign in [1.0, -1.0] {
        let mut runner = game.home[9].clone();
        runner.position = Vec3::new(attack_sign * 10.0, 2.0, 0.0);
        runner.home_position.y = 4.0;
        let ball = Vec3::new(attack_sign * 22.0, -2.0, game.ball.radius);
        let target = gameplay::ai_off_ball_run_target(
            &runner,
            ball,
            game.settings.field_length,
            game.settings.field_width,
            attack_sign,
            24.0,
        )
        .expect("attacking-third support run");
        assert!(target.x * attack_sign > ball.x * attack_sign);
        assert!(target.x * attack_sign <= 24.0 - 0.5 + 1.0e-5);
        assert!(target.y.abs() <= game.settings.field_width * 0.5 - 0.5);

        let near_goal = Vec3::new(attack_sign * 46.0, 0.0, game.ball.radius);
        let boundary_target = gameplay::ai_off_ball_run_target(
            &runner,
            near_goal,
            game.settings.field_length,
            game.settings.field_width,
            attack_sign,
            60.0,
        )
        .expect("near-goal run stays within pitch");
        assert!(boundary_target.x.abs() <= game.settings.field_length * 0.5 - 0.5 + 1.0e-5);

        let defensive_half = Vec3::new(-attack_sign * 1.0, 0.0, game.ball.radius);
        assert!(gameplay::ai_off_ball_run_target(
            &runner,
            defensive_half,
            game.settings.field_length,
            game.settings.field_width,
            attack_sign,
            24.0,
        )
        .is_none());
    }
}

#[test]
fn ai_moves_two_support_forwards_ahead_of_ball_without_crossing_offside_line() {
    for (seed, side) in [(141, Side::Away), (142, Side::Home)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let attack_sign = game.attacking_sign(side);
        let ball = Vec3::new(attack_sign * 12.0, 0.0, game.ball.radius);
        game.ball.position = ball;
        game.possession = Some(Possession { side, player_id: 7 });
        game.controlled_player = 7;

        let (attackers, defenders) = if side == Side::Home {
            (&mut game.home, &mut game.away)
        } else {
            (&mut game.away, &mut game.home)
        };
        for player in attackers.iter_mut() {
            player.position = Vec3::new(attack_sign * 5.0, 0.0, 0.0);
            player.home_position.x = 0.0;
        }
        attackers[7].position = Vec3::new(ball.x, 0.0, 0.0);
        attackers[8].home_position.x = attack_sign * 6.0;
        attackers[9].home_position.x = attack_sign * 8.0;
        attackers[10].home_position.x = attack_sign * 7.0;
        attackers[8].home_position.y = -6.0;
        attackers[9].home_position.y = 0.0;
        attackers[10].home_position.y = 6.0;
        attackers[9].position = Vec3::new(attack_sign * 8.0, 0.0, 0.0);

        for player in defenders.iter_mut() {
            player.position = Vec3::new(attack_sign * 5.0, 0.0, 0.0);
        }
        defenders[0].position.x = attack_sign * 40.0;
        defenders[1].position.x = attack_sign * 30.0;
        defenders[2].position.x = attack_sign * 24.0;

        game.update_players(Input::default());

        let runner = if side == Side::Home {
            &game.home[9]
        } else {
            &game.away[9]
        };
        assert!(runner.velocity.x * attack_sign > 0.0);
        assert!(runner.position.x * attack_sign > 8.0);
        assert!(runner.position.x * attack_sign <= 30.0);

        let secondary = if side == Side::Home {
            &game.home[10]
        } else {
            &game.away[10]
        };
        assert!(secondary.velocity.x * attack_sign > 0.0);
        assert!(secondary.position.x * attack_sign > 5.0);
        assert!(secondary.position.x * attack_sign <= 30.0);
    }
}

#[test]
fn goalkeeper_targets_defending_goal_and_predicts_shot_crossing_for_both_sides() {
    let game = live_match(123, quick()).expect("valid settings");
    let home = gameplay::goalkeeper_target(
        &game.home[0],
        Vec3::new(-40.0, -0.5, game.ball.radius),
        Vec3::new(-20.0, 6.0, 0.0),
        game.settings.field_length,
        game.settings.goal_width,
        true,
    );
    let away = gameplay::goalkeeper_target(
        &game.away[0],
        Vec3::new(40.0, 0.5, game.ball.radius),
        Vec3::new(20.0, -6.0, 0.0),
        game.settings.field_length,
        game.settings.goal_width,
        true,
    );

    assert!((home.x + 51.5).abs() < 1.0e-5);
    assert!((home.y - 2.95).abs() < 1.0e-5);
    assert!((away.x - 51.5).abs() < 1.0e-5);
    assert!((away.y + 2.95).abs() < 1.0e-5);
    assert_eq!(home.z, 0.0);
    assert_eq!(away.z, 0.0);
}

#[test]
fn goalkeeper_target_stays_inside_posts_and_match_step_is_deterministic() {
    let mut game = live_match(124, quick()).expect("valid settings");
    let keeper = game.home[0].id;
    let keeper_start = Vec3::new(-45.0, 0.0, 0.0);
    game.home[0].position = keeper_start;
    game.home[0].velocity = Vec3::ZERO;
    game.ball.position = Vec3::new(-48.0, 100.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    let target = gameplay::goalkeeper_target(
        &game.home[0],
        game.ball.position,
        game.ball.velocity,
        game.settings.field_length,
        game.settings.goal_width,
        true,
    );
    let lateral_limit = (game.settings.goal_width * 0.5 - 0.5).max(0.0);
    assert!(target.y.abs() <= lateral_limit);

    let mut twin = game.clone();
    game.step(Input::default()).expect("step goalkeeper AI");
    twin.step(Input::default())
        .expect("step deterministic twin");

    assert_eq!(game.state_hash(), twin.state_hash());
    assert!(game.home[0].position.x < keeper_start.x);
    assert!(game.home[0].position.x >= -game.settings.field_length * 0.5 + 0.5);
    assert_eq!(game.home[0].id, keeper);
}

#[test]
fn goalkeeper_rushes_to_slow_loose_ball_inside_the_penalty_area() {
    for (seed, side) in [(133, Side::Home), (134, Side::Away)] {
        let game = live_match(seed, quick()).expect("valid settings");
        let goal_direction = -game.attacking_sign(side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let ball = Vec3::new(goal_line_x - goal_direction * 8.0, 4.0, game.ball.radius);
        let keeper = if side == Side::Home {
            &game.home[0]
        } else {
            &game.away[0]
        };

        let target = gameplay::goalkeeper_target(
            keeper,
            ball,
            Vec3::ZERO,
            game.settings.field_length,
            game.settings.goal_width,
            true,
        );
        assert_eq!(target, Vec3::new(ball.x, ball.y, 0.0));

        let fast_shot_target = gameplay::goalkeeper_target(
            keeper,
            ball,
            Vec3::X * goal_direction * 12.0,
            game.settings.field_length,
            game.settings.goal_width,
            true,
        );
        assert!((fast_shot_target.x - (goal_line_x - goal_direction)).abs() < 1.0e-5);

        let high_ball_target = gameplay::goalkeeper_target(
            keeper,
            Vec3::new(ball.x, ball.y, 1.0),
            Vec3::ZERO,
            game.settings.field_length,
            game.settings.goal_width,
            true,
        );
        assert!((high_ball_target.x - (goal_line_x - goal_direction)).abs() < 1.0e-5);

        let outside_box_target = gameplay::goalkeeper_target(
            keeper,
            Vec3::new(
                goal_line_x - goal_direction * 20.0,
                ball.y,
                game.ball.radius,
            ),
            Vec3::ZERO,
            game.settings.field_length,
            game.settings.goal_width,
            true,
        );
        assert!((outside_box_target.x - (goal_line_x - goal_direction)).abs() < 1.0e-5);
    }
}

#[test]
fn goalkeeper_rushes_only_for_free_ball_during_live_play() {
    for (seed, side) in [(135, Side::Home), (136, Side::Away)] {
        let mut free_ball = live_match(seed, quick()).expect("valid settings");
        let goal_direction = -free_ball.attacking_sign(side);
        let goal_line_x = goal_direction * free_ball.settings.field_length * 0.5;
        let keeper_start = Vec3::new(goal_line_x - goal_direction, 0.0, 0.0);
        let ball = Vec3::new(
            goal_line_x - goal_direction * 8.0,
            0.0,
            free_ball.ball.radius,
        );
        {
            let team = if side == Side::Home {
                &mut free_ball.home
            } else {
                &mut free_ball.away
            };
            team[0].position = keeper_start;
            team[0].velocity = Vec3::ZERO;
        }
        free_ball.controlled_player = 9;
        free_ball.ball.position = ball;
        free_ball.ball.velocity = Vec3::ZERO;
        free_ball.possession = None;
        free_ball.update_players(Input::default());
        let free_position = if side == Side::Home {
            free_ball.home[0].position
        } else {
            free_ball.away[0].position
        };
        assert!(free_position.distance(ball) < keeper_start.distance(ball));

        let mut opponent_control = live_match(seed + 10, quick()).expect("valid settings");
        {
            let team = if side == Side::Home {
                &mut opponent_control.home
            } else {
                &mut opponent_control.away
            };
            team[0].position = keeper_start;
            team[0].velocity = Vec3::ZERO;
        }
        opponent_control.controlled_player = 9;
        opponent_control.ball.position = ball;
        opponent_control.ball.velocity = Vec3::ZERO;
        opponent_control.possession = Some(Possession {
            side: side.opponent(),
            player_id: 9,
        });
        opponent_control.update_players(Input::default());
        let controlled_keeper_position = if side == Side::Home {
            opponent_control.home[0].position
        } else {
            opponent_control.away[0].position
        };
        assert_eq!(controlled_keeper_position, keeper_start);

        let mut dead_ball = live_match(seed + 20, quick()).expect("valid settings");
        {
            let team = if side == Side::Home {
                &mut dead_ball.home
            } else {
                &mut dead_ball.away
            };
            team[0].position = keeper_start;
            team[0].velocity = Vec3::ZERO;
        }
        dead_ball.controlled_player = 9;
        dead_ball.start_dead_ball_restart(
            RestartKind::GoalKick,
            side,
            Vec3::new(
                goal_line_x - goal_direction * 5.5,
                0.0,
                dead_ball.ball.radius,
            ),
            Input::default(),
        );
        dead_ball.update_players(Input::default());
        let dead_keeper_position = if side == Side::Home {
            dead_ball.home[0].position
        } else {
            dead_ball.away[0].position
        };
        assert_eq!(dead_keeper_position, keeper_start);
    }
}

#[test]
fn goalkeeper_claims_slow_ground_ball_inside_own_penalty_area_for_both_sides() {
    for (seed, side) in [(149, Side::Home), (150, Side::Away)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let goal_direction = -game.attacking_sign(side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let ball_position = Vec3::new(goal_line_x - goal_direction * 8.0, 0.0, game.ball.radius);
        for player in game.home.iter_mut().chain(game.away.iter_mut()) {
            player.position = Vec3::new(0.0, 30.0, 0.0);
            player.velocity = Vec3::ZERO;
        }
        let keeper_team = if side == Side::Home {
            &mut game.home
        } else {
            &mut game.away
        };
        keeper_team[0].position = Vec3::new(ball_position.x + 1.0, ball_position.y, 0.0);
        game.ball.position = ball_position;
        game.ball.velocity = Vec3::ZERO;
        game.possession = None;
        game.pending_pass = None;
        game.last_touch = None;
        let mut twin = game.clone();

        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        let expected = Possession { side, player_id: 0 };
        assert_eq!(game.possession, Some(expected));
        assert_eq!(game.last_touch, Some(expected));
        assert_eq!(game.state_hash(), twin.state_hash());
    }
}

#[test]
fn goalkeeper_handling_uninterrupted_teammate_pass_awards_indirect_free_kick() {
    for (seed, side, ball_height, passer_id) in [
        (158, Side::Home, 0.11, 6),
        (159, Side::Away, 0.11, 6),
        (160, Side::Home, 1.8, 6),
        (161, Side::Away, 1.8, 6),
        (162, Side::Home, 1.8, 0),
    ] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let goal_direction = -game.attacking_sign(side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let ball_position = Vec3::new(goal_line_x - goal_direction * 8.0, 0.0, ball_height);
        for player in game.home.iter_mut().chain(game.away.iter_mut()) {
            player.position = Vec3::new(0.0, 30.0, 0.0);
            player.velocity = Vec3::ZERO;
        }
        let keeper_team = if side == Side::Home {
            &mut game.home
        } else {
            &mut game.away
        };
        keeper_team[0].position = Vec3::new(ball_position.x + goal_direction, 0.0, 0.0);
        let keeper = Possession { side, player_id: 0 };
        let passer = Possession {
            side,
            player_id: passer_id,
        };
        game.ball.position = ball_position;
        game.ball.velocity = Vec3::ZERO;
        game.last_touch = Some(passer);
        game.pending_pass = Some(PassOrigin {
            side,
            player_id: passer_id,
        });
        let mut twin = game.clone();

        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        let restart = game
            .restart
            .expect("illegal goalkeeper handling stops play");
        assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
        assert_eq!(restart.awarded_to, side.opponent());
        assert_eq!(restart.position.x, ball_position.x);
        assert_eq!(restart.position.y, ball_position.y);
        assert_eq!(game.possession, None);
        assert_eq!(game.last_touch, Some(keeper));
        assert!(game.pending_pass.is_none());
        assert_eq!(game.stats.indirect_free_kicks, 1);
        assert_eq!(game.stats.home_offsides + game.stats.away_offsides, 0);
        assert_eq!(game.state_hash(), twin.state_hash());
    }

    let mut opponent_pass = live_match(163, quick()).expect("valid settings");
    let side = Side::Home;
    let goal_direction = -opponent_pass.attacking_sign(side);
    let goal_line_x = goal_direction * opponent_pass.settings.field_length * 0.5;
    let ball_position = Vec3::new(goal_line_x - goal_direction * 8.0, 0.0, 1.8);
    for player in opponent_pass
        .home
        .iter_mut()
        .chain(opponent_pass.away.iter_mut())
    {
        player.position = Vec3::new(0.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    opponent_pass.home[0].position = Vec3::new(ball_position.x + goal_direction, 0.0, 0.0);
    opponent_pass.ball.position = ball_position;
    opponent_pass.ball.velocity = Vec3::ZERO;
    opponent_pass.pending_pass = Some(PassOrigin {
        side: Side::Away,
        player_id: 6,
    });

    opponent_pass.resolve_player_ball_collisions(Input::default());

    assert_eq!(
        opponent_pass.possession,
        Some(Possession { side, player_id: 0 })
    );
    assert_eq!(opponent_pass.restart, None);
    assert_eq!(opponent_pass.stats.indirect_free_kicks, 0);
}

#[test]
fn goalkeeper_foot_control_of_uninterrupted_teammate_pass_is_legal() {
    for (seed, side) in [(166, Side::Home), (167, Side::Away)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let goal_direction = -game.attacking_sign(side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let ball_position = Vec3::new(goal_line_x - goal_direction * 8.0, 0.0, 0.11);
        for player in game.home.iter_mut().chain(game.away.iter_mut()) {
            player.position = Vec3::new(0.0, 30.0, 0.0);
            player.velocity = Vec3::ZERO;
        }
        let keeper_team = if side == Side::Home {
            &mut game.home
        } else {
            &mut game.away
        };
        keeper_team[0].position = Vec3::new(ball_position.x + 0.5, 0.0, 0.0);
        let keeper = Possession { side, player_id: 0 };
        let passer = Possession { side, player_id: 6 };
        game.ball.position = ball_position;
        game.ball.velocity = Vec3::ZERO;
        game.last_touch = Some(passer);
        game.pending_pass = Some(PassOrigin {
            side,
            player_id: passer.player_id,
        });
        let mut twin = game.clone();

        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        assert_eq!(game.possession, Some(keeper));
        assert_eq!(game.restart, None);
        assert_eq!(game.stats.indirect_free_kicks, 0);
        assert_eq!(game.goalkeeper_hand_control_ticks, None);
        assert!(game.pending_pass.is_none());
        assert_eq!(game.stats.home_passes + game.stats.away_passes, 1);
        assert_eq!(game.state_hash(), twin.state_hash());
    }
}

#[test]
fn goalkeeper_can_claim_a_teammate_pass_after_an_intervening_player_touch() {
    for (seed, deflector_side) in [(164, Side::Home), (165, Side::Away)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let keeper_side = Side::Home;
        let goal_direction = -game.attacking_sign(keeper_side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let ball_position = Vec3::new(goal_line_x - goal_direction * 8.0, 0.0, 1.8);
        for player in game.home.iter_mut().chain(game.away.iter_mut()) {
            player.position = Vec3::new(0.0, 30.0, 0.0);
            player.velocity = Vec3::ZERO;
        }
        game.home[0].position = Vec3::new(ball_position.x + goal_direction, 0.0, 0.0);
        game.ball.position = ball_position;
        game.ball.velocity = Vec3::ZERO;
        let passer = Possession {
            side: keeper_side,
            player_id: 6,
        };
        game.last_touch = Some(passer);
        game.pending_pass = Some(PassOrigin {
            side: keeper_side,
            player_id: passer.player_id,
        });
        let deflector = Possession {
            side: deflector_side,
            player_id: 7,
        };
        assert!(!game.record_live_ball_touch(deflector, Input::default()));
        assert_eq!(game.last_touch, Some(deflector));
        assert!(game.pending_pass.is_some());

        game.resolve_player_ball_collisions(Input::default());

        assert_eq!(
            game.possession,
            Some(Possession {
                side: keeper_side,
                player_id: 0,
            })
        );
        assert_eq!(game.restart, None);
        assert_eq!(game.stats.indirect_free_kicks, 0);
    }
}

#[test]
fn goalkeeper_cannot_claim_a_teammates_direct_throw_in_before_another_touch() {
    for (seed, side, height) in [
        (170, Side::Home, 0.11),
        (171, Side::Home, 1.8),
        (172, Side::Away, 0.11),
        (173, Side::Away, 1.8),
    ] {
        let (mut game, taker) = released_throw_in_by_side(seed, side);
        assert_eq!(game.throw_in_handling_restriction, Some(taker));
        stage_goalkeeper_claim(&mut game, side, height);
        let mut twin = game.clone();

        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        let restart = game.restart.expect("illegal throw-in handling is whistled");
        assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
        assert_eq!(restart.awarded_to, side.opponent());
        assert_eq!(game.possession, None);
        assert_eq!(game.stats.indirect_free_kicks, 1);
        assert_eq!(game.throw_in_handling_restriction, None);
        assert_eq!(game.state_hash(), twin.state_hash());
    }
}

#[test]
fn goalkeeper_foot_control_of_teammates_direct_throw_in_is_legal() {
    for (seed, side) in [(180, Side::Home), (181, Side::Away)] {
        let (mut game, taker) = released_throw_in_by_side(seed, side);
        stage_goalkeeper_claim(&mut game, side, 0.11);
        let keeper_team = if side == Side::Home {
            &mut game.home
        } else {
            &mut game.away
        };
        keeper_team[0].position = Vec3::new(game.ball.position.x + 0.5, 0.0, 0.0);
        assert_eq!(game.throw_in_handling_restriction, Some(taker));
        let mut twin = game.clone();

        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        assert_eq!(game.possession, Some(Possession { side, player_id: 0 }));
        assert_eq!(game.restart, None);
        assert_eq!(game.stats.indirect_free_kicks, 0);
        assert_eq!(game.throw_in_handling_restriction, None);
        assert_eq!(game.goalkeeper_hand_control_ticks, None);
        assert_eq!(game.state_hash(), twin.state_hash());
    }
}

#[test]
fn goalkeeper_throw_in_restriction_clears_after_other_touches_and_ignores_opponent_throws() {
    for (seed, keeper_side, deflector_side) in [
        (174, Side::Home, Side::Home),
        (175, Side::Home, Side::Away),
        (176, Side::Away, Side::Away),
        (177, Side::Away, Side::Home),
    ] {
        let (mut game, _) = released_throw_in_by_side(seed, keeper_side);
        stage_goalkeeper_claim(&mut game, keeper_side, 1.8);
        let deflector = Possession {
            side: deflector_side,
            player_id: 7,
        };
        assert!(!game.record_live_ball_touch(deflector, Input::default()));
        assert_eq!(game.throw_in_handling_restriction, None);

        game.resolve_player_ball_collisions(Input::default());

        assert_eq!(
            game.possession,
            Some(Possession {
                side: keeper_side,
                player_id: 0,
            })
        );
        assert_eq!(game.restart, None);
        assert_eq!(game.stats.indirect_free_kicks, 0);
    }

    for (seed, keeper_side) in [(178, Side::Home), (179, Side::Away)] {
        let (mut game, _) = released_throw_in_by_side(seed, keeper_side.opponent());
        stage_goalkeeper_claim(&mut game, keeper_side, 0.11);

        game.resolve_player_ball_collisions(Input::default());

        assert_eq!(
            game.possession,
            Some(Possession {
                side: keeper_side,
                player_id: 0,
            })
        );
        assert_eq!(game.restart, None);
        assert_eq!(game.stats.indirect_free_kicks, 0);
        assert_eq!(game.throw_in_handling_restriction, None);
    }
}

fn goalkeeper_hand_control_allowed_ticks(fixed_dt: f32) -> u64 {
    let exact_limit = 8.0_f64 / f64::from(fixed_dt);
    let nearest_integer = exact_limit.round();
    (if (exact_limit - nearest_integer).abs() <= exact_limit.abs() * 1.0e-6 {
        nearest_integer
    } else {
        exact_limit.floor()
    }) as u64
}

#[test]
fn goalkeeper_hand_control_countdown_shows_only_the_final_five_seconds() {
    let mut game = live_match(194, quick()).expect("valid settings");
    assert_eq!(game.goalkeeper_hand_control_countdown_seconds(), None);

    let ticks_per_second = (1.0 / f64::from(game.settings.fixed_dt)).round() as u64;
    for (elapsed_seconds, expected) in [
        (0, None),
        (2, None),
        (3, Some(5)),
        (4, Some(4)),
        (5, Some(3)),
        (6, Some(2)),
        (7, Some(1)),
        (8, None),
    ] {
        game.goalkeeper_hand_control_ticks = Some(ticks_per_second * elapsed_seconds);
        assert_eq!(
            game.goalkeeper_hand_control_countdown_seconds(),
            expected,
            "elapsed={elapsed_seconds}s"
        );
    }

    game.goalkeeper_hand_control_ticks =
        Some((2.99 / f64::from(game.settings.fixed_dt)).round() as u64);
    assert_eq!(game.goalkeeper_hand_control_countdown_seconds(), None);
    game.goalkeeper_hand_control_ticks =
        Some((3.01 / f64::from(game.settings.fixed_dt)).round() as u64);
    assert_eq!(game.goalkeeper_hand_control_countdown_seconds(), Some(5));
}

#[test]
fn goalkeeper_hand_control_clock_starts_only_on_explicit_low_and_high_catches() {
    for (seed, height) in [(182, 0.11), (183, 1.8)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let side = Side::Home;
        stage_goalkeeper_claim(&mut game, side, height);

        game.resolve_player_ball_collisions(Input::default());

        let keeper = Possession { side, player_id: 0 };
        assert_eq!(game.possession, Some(keeper));
        assert_eq!(game.goalkeeper_hand_control_ticks, Some(0));
    }

    let mut foot_control = live_match(184, quick()).expect("valid settings");
    for player in foot_control
        .home
        .iter_mut()
        .chain(foot_control.away.iter_mut())
    {
        player.position = Vec3::new(30.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    foot_control.home[0].position = Vec3::ZERO;
    foot_control.ball.position = Vec3::new(0.5, 0.0, foot_control.ball.radius);
    foot_control.ball.velocity = Vec3::ZERO;

    foot_control.resolve_player_ball_collisions(Input::default());

    assert_eq!(
        foot_control.possession,
        Some(Possession {
            side: Side::Home,
            player_id: 0,
        })
    );
    assert_eq!(foot_control.goalkeeper_hand_control_ticks, None);
}

#[test]
fn goalkeeper_hand_control_expires_after_eight_seconds_at_the_nearest_corner() {
    for (seed, switched_ends, y_sign) in [
        (185, false, 1.0),
        (186, false, -1.0),
        (189, true, 1.0),
        (190, true, -1.0),
    ] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        game.switched_ends = switched_ends;
        game.controlled_player = 0;
        let side = Side::Home;
        let owner = Possession { side, player_id: 0 };
        let goal_direction = -game.attacking_sign(side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let keeper_position = Vec3::new(goal_line_x - goal_direction * 4.0, y_sign * 8.0, 0.0);
        let keeper_team = if side == Side::Home {
            &mut game.home
        } else {
            &mut game.away
        };
        keeper_team[0].position = keeper_position;
        game.ball.position =
            keeper_position + Vec3::new(game.attacking_sign(side) * 0.58, 0.0, game.ball.radius);
        game.possession = Some(owner);

        let allowed_ticks = goalkeeper_hand_control_allowed_ticks(game.settings.fixed_dt);
        game.goalkeeper_hand_control_ticks = Some(allowed_ticks.saturating_sub(1));
        assert!(!game.advance_goalkeeper_hand_control(Input::default()));
        assert_eq!(game.goalkeeper_hand_control_ticks, Some(allowed_ticks));
        assert_eq!(
            game.restart, None,
            "exactly eight seconds is not an offence"
        );
        assert_eq!(game.stats.corners, 0);

        let mut twin = game.clone();
        let mut different_timer = game.clone();
        different_timer.goalkeeper_hand_control_ticks = Some(allowed_ticks.saturating_sub(1));
        assert_ne!(game.state_hash(), different_timer.state_hash());
        assert_eq!(game.state_hash(), twin.state_hash());

        assert!(game.advance_goalkeeper_hand_control(Input::default()));
        assert!(twin.advance_goalkeeper_hand_control(Input::default()));
        assert_eq!(game.state_hash(), twin.state_hash());
        let restart = game
            .restart
            .expect("excessive hand control awards a corner");
        assert_eq!(restart.kind, RestartKind::Corner);
        assert_eq!(restart.awarded_to, side.opponent());
        assert_eq!(
            restart.position,
            Vec3::new(
                goal_line_x,
                y_sign * game.settings.field_width * 0.5,
                game.ball.radius,
            )
        );
        assert_eq!(game.stats.corners, 1);
        assert_eq!(game.possession, None);
        assert_eq!(game.goalkeeper_hand_control_ticks, None);
    }
}

#[test]
fn goalkeeper_hand_control_timeout_runs_in_the_fixed_step_loop() {
    let mut game = live_match(193, quick()).expect("valid settings");
    let side = Side::Away;
    let owner = Possession { side, player_id: 0 };
    let goal_direction = -game.attacking_sign(side);
    let goal_line_x = goal_direction * game.settings.field_length * 0.5;
    let keeper_position = Vec3::new(goal_line_x - goal_direction * 4.0, -8.0, 0.0);
    game.away[0].position = keeper_position;
    game.ball.position =
        keeper_position + Vec3::new(game.attacking_sign(side) * 0.58, 0.0, game.ball.radius);
    game.possession = Some(owner);
    game.goalkeeper_hand_control_ticks = Some(goalkeeper_hand_control_allowed_ticks(
        game.settings.fixed_dt,
    ));

    game.step(Input::default())
        .expect("advance timed goalkeeper control");

    let restart = game.restart.expect("step applies the goalkeeper offence");
    assert_eq!(restart.kind, RestartKind::Corner);
    assert_eq!(restart.awarded_to, Side::Home);
    assert_eq!(restart.position.x, goal_line_x);
    assert_eq!(restart.position.y, -game.settings.field_width * 0.5);
    assert_eq!(game.goalkeeper_hand_control_ticks, None);
}

#[test]
fn goalkeeper_hand_control_clock_clears_on_release_and_dead_ball_restart() {
    let mut game = live_match(194, quick()).expect("valid settings");
    let owner = Possession {
        side: Side::Home,
        player_id: 0,
    };
    game.home[0].position = Vec3::new(-48.0, 0.0, 0.0);
    game.ball.position = Vec3::new(-47.4, 0.0, game.ball.radius);
    game.possession = Some(owner);
    game.goalkeeper_hand_control_ticks = Some(42);

    game.apply_kick(
        Side::Home,
        0,
        super::gameplay::KickAction::Pass,
        Input::default(),
    );

    assert_eq!(game.possession, None);
    assert_eq!(game.goalkeeper_hand_control_ticks, None);

    game.possession = Some(owner);
    game.goalkeeper_hand_control_ticks = Some(12);
    game.start_dead_ball_restart(
        RestartKind::IndirectFreeKick,
        Side::Away,
        Vec3::new(0.0, 0.0, game.ball.radius),
        Input::default(),
    );
    assert_eq!(game.goalkeeper_hand_control_ticks, None);
}

#[test]
fn goalkeeper_catches_reachable_high_ball_inside_own_area_for_both_sides() {
    for (seed, side) in [(154, Side::Home), (155, Side::Away)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let goal_direction = -game.attacking_sign(side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let ball_position = Vec3::new(goal_line_x - goal_direction * 8.0, 0.0, 1.8);
        for player in game.home.iter_mut().chain(game.away.iter_mut()) {
            player.position = Vec3::new(0.0, 30.0, 0.0);
            player.velocity = Vec3::ZERO;
        }
        let keeper_team = if side == Side::Home {
            &mut game.home
        } else {
            &mut game.away
        };
        keeper_team[0].position = Vec3::new(ball_position.x + goal_direction, ball_position.y, 0.0);
        game.ball.position = ball_position;
        game.ball.velocity = Vec3::new(0.0, 0.0, -1.0);
        game.possession = None;
        game.pending_pass = None;
        game.last_touch = None;
        let mut twin = game.clone();

        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        let expected = Possession { side, player_id: 0 };
        assert_eq!(game.possession, Some(expected));
        assert_eq!(game.last_touch, Some(expected));
        assert!((game.ball.position.z - 1.6).abs() < 1.0e-6);
        assert_eq!(game.state_hash(), twin.state_hash());
    }
}

#[test]
fn goalkeeper_high_ball_claim_outside_own_area_awards_direct_free_kick() {
    let scenarios: [(&str, f32, f32, f32, f32, bool, bool); 6] = [
        ("above reach", 8.0, 2.11, 0.0, 1.0, false, false),
        ("too fast", 8.0, 1.8, 8.01, 1.0, false, false),
        ("too far", 8.0, 1.8, 0.0, 1.26, false, false),
        ("outside area", 16.6, 1.8, 0.0, 1.0, false, false),
        ("dismissed keeper", 8.0, 1.8, 0.0, 1.0, true, false),
        ("restart", 8.0, 1.8, 0.0, 1.0, false, true),
    ];
    for (seed, side) in [(156, Side::Home), (157, Side::Away)] {
        for (case_index, (case, depth, height, speed, distance, sent_off, restart)) in
            scenarios.into_iter().enumerate()
        {
            let mut game = live_match(seed + case_index as u64, quick()).expect("valid settings");
            let goal_direction = -game.attacking_sign(side);
            let goal_line_x = goal_direction * game.settings.field_length * 0.5;
            let ball_position = Vec3::new(goal_line_x - goal_direction * depth, 0.0, height);
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 30.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            let keeper_team = if side == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            keeper_team[0].position = Vec3::new(
                ball_position.x + goal_direction * distance,
                ball_position.y,
                0.0,
            );
            keeper_team[0].sent_off = sent_off;
            if restart {
                game.start_dead_ball_restart(
                    RestartKind::GoalKick,
                    side,
                    ball_position,
                    Input::default(),
                );
            }
            game.ball.position = ball_position;
            game.ball.velocity = Vec3::Z * speed;
            game.possession = None;

            game.resolve_player_ball_collisions(Input::default());

            assert_eq!(game.possession, None, "unexpected high-ball catch: {case}");
            if case == "outside area" && !restart {
                let restart = game
                    .restart
                    .expect("an outside-area high-ball claim is penalised");
                assert_eq!(restart.kind, RestartKind::DirectFreeKick);
                assert_eq!(restart.awarded_to, side.opponent());
                assert_eq!(game.stats.direct_free_kicks, 1);
            } else if restart {
                assert!(game.restart.is_some(), "restart was cleared: {case}");
            } else {
                assert_eq!(game.restart, None, "unexpected restart: {case}");
            }
        }
    }
}

#[test]
fn goalkeeper_low_ball_claim_outside_own_area_awards_direct_free_kick() {
    let scenarios: [(&str, f32, f32, f32, f32, bool, bool); 6] = [
        ("outside area", 16.6, 0.11, 0.0, 1.0, false, false),
        ("fast", 8.0, 0.11, 4.01, 1.0, false, false),
        ("above keeper reach", 8.0, 2.11, 0.0, 1.0, false, false),
        ("out of reach", 8.0, 0.11, 0.0, 1.26, false, false),
        ("dismissed keeper", 8.0, 0.11, 0.0, 1.0, true, false),
        ("restart", 8.0, 0.11, 0.0, 1.0, false, true),
    ];
    for (seed, side) in [(151, Side::Home), (152, Side::Away)] {
        for (case_index, (case, depth, height, speed, distance, sent_off, restart)) in
            scenarios.into_iter().enumerate()
        {
            let mut game = live_match(seed + case_index as u64, quick()).expect("valid settings");
            let goal_direction = -game.attacking_sign(side);
            let goal_line_x = goal_direction * game.settings.field_length * 0.5;
            let ball_position = Vec3::new(goal_line_x - goal_direction * depth, 0.0, height);
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(0.0, 30.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            let keeper_team = if side == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            keeper_team[0].position =
                Vec3::new(ball_position.x + goal_direction * distance, 0.0, 0.0);
            keeper_team[0].sent_off = sent_off;
            if restart {
                game.start_dead_ball_restart(
                    RestartKind::GoalKick,
                    side,
                    ball_position,
                    Input::default(),
                );
            }
            game.ball.position = ball_position;
            game.ball.velocity = Vec3::X * speed;
            game.possession = None;

            game.resolve_player_ball_collisions(Input::default());

            assert_eq!(game.possession, None, "unexpected keeper claim: {case}");
            if case == "outside area" && !restart {
                let restart = game
                    .restart
                    .expect("an outside-area low-ball claim is penalised");
                assert_eq!(restart.kind, RestartKind::DirectFreeKick);
                assert_eq!(restart.awarded_to, side.opponent());
                assert_eq!(game.stats.direct_free_kicks, 1);
            } else if restart {
                assert!(game.restart.is_some(), "restart was cleared: {case}");
            } else {
                assert_eq!(game.restart, None, "unexpected restart: {case}");
            }
        }
    }
}

#[test]
fn goalkeeper_handling_outside_own_area_covers_both_sides_and_switched_ends() {
    for (seed, side, switched_ends, depth, lateral, height) in [
        (220, Side::Home, false, PENALTY_AREA_DEPTH + 0.01, 0.0, 0.11),
        (
            221,
            Side::Away,
            false,
            8.0,
            PENALTY_AREA_HALF_WIDTH + 0.01,
            1.8,
        ),
        (222, Side::Home, true, PENALTY_AREA_DEPTH + 0.01, 0.0, 1.8),
        (
            223,
            Side::Away,
            true,
            8.0,
            -(PENALTY_AREA_HALF_WIDTH + 0.01),
            0.11,
        ),
    ] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        game.switched_ends = switched_ends;
        let goal_direction = -game.attacking_sign(side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let contact = Vec3::new(goal_line_x - goal_direction * depth, lateral, height);
        for player in game.home.iter_mut().chain(game.away.iter_mut()) {
            player.position = Vec3::new(0.0, 30.0, 0.0);
            player.velocity = Vec3::ZERO;
        }
        let keeper_team = if side == Side::Home {
            &mut game.home
        } else {
            &mut game.away
        };
        keeper_team[0].position = Vec3::new(contact.x + goal_direction, contact.y, 0.0);
        game.ball.position = contact;
        game.ball.velocity = Vec3::ZERO;
        game.possession = None;
        game.last_touch = None;
        let mut twin = game.clone();

        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        let restart = game
            .restart
            .expect("modeled outside-area keeper hand contact stops play");
        assert_eq!(restart.kind, RestartKind::DirectFreeKick);
        assert_eq!(restart.awarded_to, side.opponent());
        assert_eq!(
            restart.position,
            Vec3::new(contact.x, contact.y, game.ball.radius)
        );
        assert_eq!(game.stats.direct_free_kicks, 1);
        assert_eq!(game.possession, None);
        assert_eq!(game.last_touch, Some(Possession { side, player_id: 0 }));
        assert_eq!(game.goalkeeper_hand_control_ticks, None);
        assert_eq!(game.state_hash(), twin.state_hash());
    }
}

#[test]
fn goalkeeper_hand_control_crossing_outside_own_area_awards_direct_free_kick() {
    for (seed, side, switched_ends) in [
        (224, Side::Home, false),
        (225, Side::Away, false),
        (226, Side::Home, true),
        (227, Side::Away, true),
    ] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        game.switched_ends = switched_ends;
        let goal_direction = -game.attacking_sign(side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let contact = Vec3::new(
            goal_line_x - goal_direction * (PENALTY_AREA_DEPTH + 0.01),
            0.0,
            game.ball.radius,
        );
        let keeper_team = if side == Side::Home {
            &mut game.home
        } else {
            &mut game.away
        };
        keeper_team[0].position = contact;
        game.ball.position = contact;
        game.possession = Some(Possession { side, player_id: 0 });
        game.goalkeeper_hand_control_ticks = Some(30);

        assert!(game.advance_goalkeeper_hand_control(Input::default()));

        let restart = game
            .restart
            .expect("hand-control crossing outside the area is penalised");
        assert_eq!(restart.kind, RestartKind::DirectFreeKick);
        assert_eq!(restart.awarded_to, side.opponent());
        assert_eq!(restart.position, contact);
        assert_eq!(game.stats.direct_free_kicks, 1);
        assert_eq!(game.goalkeeper_hand_control_ticks, None);
    }
}

#[test]
fn goalkeeper_hand_control_starts_when_ball_contact_is_inside_even_if_keeper_body_is_outside() {
    let mut game = live_match(228, quick()).expect("valid settings");
    let side = Side::Home;
    let goal_direction = -game.attacking_sign(side);
    let goal_line_x = goal_direction * game.settings.field_length * 0.5;
    let ball_position = Vec3::new(goal_line_x - goal_direction * 16.0, 0.0, 1.8);
    for player in game.home.iter_mut().chain(game.away.iter_mut()) {
        player.position = Vec3::new(0.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.home[0].position = Vec3::new(
        goal_line_x - goal_direction * (PENALTY_AREA_DEPTH + 0.5),
        0.0,
        0.0,
    );
    game.ball.position = ball_position;
    game.ball.velocity = Vec3::ZERO;

    game.resolve_player_ball_collisions(Input::default());

    assert_eq!(game.possession, Some(Possession { side, player_id: 0 }));
    assert_eq!(game.goalkeeper_hand_control_ticks, Some(0));
    assert_eq!(game.restart, None);
}

#[test]
fn goalkeeper_claim_uses_the_existing_restart_double_touch_rule() {
    let mut game = live_match(153, quick()).expect("valid settings");
    let side = Side::Home;
    let goal_direction = -game.attacking_sign(side);
    let goal_line_x = goal_direction * game.settings.field_length * 0.5;
    let ball_position = Vec3::new(goal_line_x - goal_direction * 8.0, 0.0, game.ball.radius);
    for player in game.home.iter_mut().chain(game.away.iter_mut()) {
        player.position = Vec3::new(0.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.home[0].position = Vec3::new(ball_position.x + 1.0, 0.0, 0.0);
    game.ball.position = ball_position;
    game.ball.velocity = Vec3::ZERO;
    let keeper = Possession { side, player_id: 0 };
    game.restart_taker = Some(keeper);
    game.restart_taker_since_step = Some(game.steps.saturating_sub(1));

    game.resolve_player_ball_collisions(Input::default());

    assert_eq!(game.possession, None);
    assert_eq!(
        game.restart.map(|state| state.kind),
        Some(RestartKind::IndirectFreeKick)
    );
    assert_eq!(game.stats.indirect_free_kicks, 1);
}

#[test]
fn goalkeeper_body_blocks_fast_goalward_shots_and_hashes_saves_for_both_ends() {
    for (seed, keeper_side) in [(130, Side::Home), (131, Side::Away)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let goal_direction = -game.attacking_sign(keeper_side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let keeper_position = Vec3::new(goal_line_x - goal_direction, 0.0, 0.0);
        let keeper = match keeper_side {
            Side::Home => &mut game.home[0],
            Side::Away => &mut game.away[0],
        };
        keeper.position = keeper_position;
        keeper.velocity = Vec3::ZERO;
        game.ball.position = keeper_position - Vec3::X * goal_direction * 0.5 + Vec3::Z;
        game.ball.velocity = Vec3::X * goal_direction * 24.0;
        game.ball.spin = Vec3::ZERO;
        game.possession = None;
        game.pending_pass = None;
        game.last_touch = None;
        let mut twin = game.clone();

        game.step(Input::default()).expect("keeper blocks the shot");
        twin.step(Input::default())
            .expect("deterministic twin blocks the shot");

        assert_eq!(game.stats.goals, 0);
        assert!(game.ball.velocity.dot(Vec3::X * goal_direction) < 0.0);
        assert_eq!(
            game.last_touch,
            Some(Possession {
                side: keeper_side,
                player_id: 0
            })
        );
        assert_eq!(game.state_hash(), twin.state_hash());
        match keeper_side {
            Side::Home => {
                assert_eq!(game.stats.home_saves, 1);
                assert_eq!(game.stats.away_saves, 0);
                let mut without_save = game.clone();
                without_save.stats.home_saves = 0;
                assert_ne!(game.state_hash(), without_save.state_hash());
            }
            Side::Away => {
                assert_eq!(game.stats.away_saves, 1);
                assert_eq!(game.stats.home_saves, 0);
                let mut without_save = game.clone();
                without_save.stats.away_saves = 0;
                assert_ne!(game.state_hash(), without_save.state_hash());
            }
        }
    }
}

#[test]
fn goalkeeper_lateral_reach_blocks_near_side_shots_for_both_ends() {
    for (seed, keeper_side) in [(134, Side::Home), (135, Side::Away)] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let goal_direction = -game.attacking_sign(keeper_side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let keeper_position = Vec3::new(goal_line_x - goal_direction, 0.0, 0.0);
        match keeper_side {
            Side::Home => {
                game.home[0].position = keeper_position;
                game.home[0].velocity = Vec3::ZERO;
            }
            Side::Away => {
                game.away[0].position = keeper_position;
                game.away[0].velocity = Vec3::ZERO;
            }
        }
        game.ball.position =
            keeper_position - Vec3::X * goal_direction * 0.35 + Vec3::Y * 0.85 + Vec3::Z * 1.20;
        game.ball.velocity = Vec3::X * goal_direction * 24.0;
        game.ball.spin = Vec3::ZERO;
        game.possession = None;
        game.pending_pass = None;
        game.last_touch = None;
        let previous_position = game.ball.position;

        let _boundary_exit =
            game.update_ball(game.settings.fixed_dt, previous_position, Input::default());

        assert_eq!(
            game.last_touch,
            Some(Possession {
                side: keeper_side,
                player_id: 0
            })
        );
        assert!(game.ball.velocity.dot(Vec3::X * goal_direction) < 0.0);
        match keeper_side {
            Side::Home => assert_eq!(game.stats.home_saves, 1),
            Side::Away => assert_eq!(game.stats.away_saves, 1),
        }
    }
}

#[test]
fn goalkeeper_lateral_reach_does_not_block_shots_beyond_its_envelope() {
    for (seed, keeper_side, lateral_offset, ball_height) in [
        (136, Side::Home, 1.05, 1.20),
        (137, Side::Away, 1.05, 1.20),
        (138, Side::Home, 0.85, 1.60),
        (139, Side::Away, 0.85, 1.60),
    ] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let goal_direction = -game.attacking_sign(keeper_side);
        let goal_line_x = goal_direction * game.settings.field_length * 0.5;
        let keeper_position = Vec3::new(goal_line_x - goal_direction, 0.0, 0.0);
        match keeper_side {
            Side::Home => {
                game.home[0].position = keeper_position;
                game.home[0].velocity = Vec3::ZERO;
            }
            Side::Away => {
                game.away[0].position = keeper_position;
                game.away[0].velocity = Vec3::ZERO;
            }
        }
        game.ball.position = keeper_position - Vec3::X * goal_direction * 0.35
            + Vec3::Y * lateral_offset
            + Vec3::Z * ball_height;
        game.ball.velocity = Vec3::X * goal_direction * 24.0;
        game.ball.spin = Vec3::ZERO;
        game.possession = None;
        game.pending_pass = None;
        game.last_touch = None;
        let previous_position = game.ball.position;

        let _boundary_exit =
            game.update_ball(game.settings.fixed_dt, previous_position, Input::default());

        assert_eq!(game.last_touch, None);
        match keeper_side {
            Side::Home => assert_eq!(game.stats.home_saves, 0),
            Side::Away => assert_eq!(game.stats.away_saves, 0),
        }
    }
}

#[test]
fn goalkeeper_does_not_block_a_shot_outside_body_reach() {
    let mut game = live_match(132, quick()).expect("valid settings");
    let field_half_length = game.settings.field_length * 0.5;
    game.away[0].position = Vec3::new(field_half_length - 1.0, 0.0, 0.0);
    game.away[0].velocity = Vec3::ZERO;
    game.ball.position = Vec3::new(field_half_length - 1.5, 3.4, 1.0);
    game.ball.velocity = Vec3::new(24.0, 0.0, 0.0);

    for _ in 0..12 {
        game.step(Input::default())
            .expect("advance shot toward goal");
        if game.stats.goals > 0 {
            break;
        }
    }

    assert_eq!(game.stats.home_goals, 1);
    assert_eq!(game.stats.away_saves, 0);
}

fn goalkeeper_dive_case(
    seed: u64,
    keeper_side: Side,
    lateral_offset: f32,
    ball_height: f32,
    reaction_ticks: u16,
) -> Match {
    let mut game = live_match(seed, quick()).expect("valid settings");
    let goal_direction = -game.attacking_sign(keeper_side);
    let goal_line_x = goal_direction * game.settings.field_length * 0.5;
    let keeper_position = Vec3::new(goal_line_x - goal_direction, 0.0, 0.0);
    let keeper = match keeper_side {
        Side::Home => &mut game.home[0],
        Side::Away => &mut game.away[0],
    };
    keeper.position = keeper_position;
    keeper.velocity = Vec3::ZERO;
    game.ball.position = keeper_position - Vec3::X * goal_direction * 0.1
        + Vec3::Y * lateral_offset
        + Vec3::Z * ball_height;
    game.ball.velocity = Vec3::X * goal_direction * 24.0;
    game.ball.spin = Vec3::ZERO;
    game.possession = None;
    game.pending_pass = None;
    game.last_touch = None;
    game.goalkeeper_dive_reaction_ticks = [None; 2];
    game.goalkeeper_dive_reaction_ticks[keeper_side.index()] = Some(reaction_ticks);
    game
}

#[test]
fn shot_arms_and_hashes_the_opposing_goalkeeper_dive_response() {
    let mut game = live_match(140, quick()).expect("valid settings");
    let owner = Possession {
        side: Side::Home,
        player_id: 9,
    };
    let shooter_position = Vec3::new(game.settings.field_length * 0.5 - 18.0, 0.0, 0.0);
    game.home[9].position = shooter_position;
    game.ball.position = shooter_position + Vec3::X * 0.58 + Vec3::Z * game.ball.radius;
    game.possession = Some(owner);

    game.apply_kick(
        Side::Home,
        owner.player_id,
        gameplay::KickAction::Shot,
        Input::default(),
    );

    let expected_ticks = (0.18 / game.settings.fixed_dt).ceil() as u16;
    assert_eq!(
        game.goalkeeper_dive_reaction_ticks[Side::Away.index()],
        Some(expected_ticks)
    );
    assert_eq!(
        game.goalkeeper_dive_reaction_ticks[Side::Home.index()],
        None
    );
    let mut without_reaction = game.clone();
    without_reaction.goalkeeper_dive_reaction_ticks = [None; 2];
    assert_ne!(game.state_hash(), without_reaction.state_hash());
    assert_eq!(game.state_hash(), game.clone().state_hash());
}

#[test]
fn goalkeeper_dive_saves_respect_reaction_and_reach_boundaries_for_both_ends() {
    for (seed, keeper_side, lateral_offset, ball_height) in [
        (141, Side::Home, 1.25, 1.20),
        (142, Side::Away, -1.25, 2.25),
    ] {
        let mut game = goalkeeper_dive_case(seed, keeper_side, lateral_offset, ball_height, 0);
        let mut twin = game.clone();
        let previous = game.ball.position;

        game.update_ball(game.settings.fixed_dt, previous, Input::default());
        twin.update_ball(twin.settings.fixed_dt, previous, Input::default());

        assert_eq!(game.state_hash(), twin.state_hash());
        assert_eq!(
            game.last_touch,
            Some(Possession {
                side: keeper_side,
                player_id: 0
            })
        );
        match keeper_side {
            Side::Home => assert_eq!(game.stats.home_saves, 1),
            Side::Away => assert_eq!(game.stats.away_saves, 1),
        }
        let saved_position = game.ball.position;
        game.update_ball(game.settings.fixed_dt, saved_position, Input::default());
        assert_eq!(game.stats.home_saves + game.stats.away_saves, 1);
    }

    for (seed, keeper_side, lateral_offset, ball_height, reaction_ticks) in [
        (143, Side::Home, 1.26, 1.20, 0),
        (144, Side::Away, 1.10, 2.26, 0),
        (145, Side::Home, 1.10, 1.20, 2),
    ] {
        let mut game = goalkeeper_dive_case(
            seed,
            keeper_side,
            lateral_offset,
            ball_height,
            reaction_ticks,
        );
        let previous = game.ball.position;

        game.update_ball(game.settings.fixed_dt, previous, Input::default());

        assert_eq!(game.last_touch, None);
        assert_eq!(game.stats.home_saves + game.stats.away_saves, 0);
    }
}

#[test]
fn outfield_ai_sprints_on_a_nearby_chase_only_when_stamina_is_available() {
    let mut fresh = live_match(125, quick()).expect("valid settings");
    let mut tired = fresh.clone();
    for game in [&mut fresh, &mut tired] {
        game.ball.position = Vec3::new(0.0, 0.0, game.ball.radius);
        game.ball.velocity = Vec3::ZERO;
        game.away[1].position = Vec3::new(-4.0, 0.0, 0.0);
        game.away[1].velocity = Vec3::ZERO;
    }
    fresh.away[1].stamina = 1.0;
    tired.away[1].stamina = 0.25;

    fresh.step(Input::default()).expect("fresh AI sprint step");
    tired
        .step(Input::default())
        .expect("fatigued AI movement step");

    assert!(fresh.away[1].velocity.length() > tired.away[1].velocity.length());
    let fresh_drain = 1.0 - fresh.away[1].stamina;
    let tired_drain = 0.25 - tired.away[1].stamina;
    assert!(fresh_drain > tired_drain);
}

#[test]
fn stamina_is_bounded_finite_and_included_in_state_hash() {
    let mut game = live_match(122, quick()).expect("valid settings");
    let initial_hash = game.state_hash();
    game.home[0].stamina = 0.5;
    assert_ne!(game.state_hash(), initial_hash);
    game.home[0].stamina = -10.0;
    game.step(Input::default()).expect("bounded recovery");
    for player in game.home.iter().chain(game.away.iter()) {
        assert!(player.stamina.is_finite());
        assert!((0.0..=1.0).contains(&player.stamina));
        assert!(player.top_speed().is_finite());
        assert!((6.5..=9.5).contains(&player.top_speed()));
    }
}

#[test]
fn full_ball_must_clear_the_touchline_before_restart() {
    let mut game = live_match(130, quick()).expect("valid settings");
    let field_y = game.settings.field_width * 0.5;
    game.ball.position = Vec3::new(0.0, field_y - 0.05, game.ball.radius);
    game.ball.velocity = Vec3::new(0.0, 10.0, 0.0);

    game.step(Input::default())
        .expect("ball is still partially over the line");

    assert!(game.ball.position.y > field_y);
    assert!(game.ball.velocity.y > 0.0);
    assert!(game.restart.is_none());

    game.step(Input::default())
        .expect("whole ball crosses the touchline");
    assert_eq!(
        game.restart.map(|restart| restart.kind),
        Some(RestartKind::ThrowIn)
    );
}

#[test]
fn high_speed_touchline_exit_awards_one_throw_in_and_pauses_match_clock() {
    let settings = Settings {
        half_seconds: 0.05,
        ..quick()
    };
    let mut game = live_match(131, settings).expect("valid settings");
    let field_y = game.settings.field_width * 0.5;
    game.half_time = 0.04;
    game.ball.position = Vec3::new(0.0, field_y - 0.1, game.ball.radius);
    game.ball.velocity = Vec3::new(1.0, 35.0, 0.0);
    game.last_touch = Some(Possession {
        side: Side::Home,
        player_id: game.controlled_player,
    });
    let mut twin = game.clone();

    game.step(Input::default())
        .expect("high-speed touchline crossing");
    twin.step(Input::default())
        .expect("same deterministic crossing");
    assert_eq!(game.state_hash(), twin.state_hash());
    let restart = game.restart.expect("throw-in countdown");
    assert_eq!(restart.kind, RestartKind::ThrowIn);
    assert_eq!(restart.awarded_to, Side::Away);
    assert_eq!(restart.position.y, field_y);
    assert_eq!(restart.ticks_remaining, RESTART_PAUSE_TICKS);
    assert_eq!(game.stats.throw_ins, 1);
    assert_eq!(game.phase, MatchPhase::FirstHalf);
    let paused_clock = game.half_time;

    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default()).expect("count down restart");
        twin.step(Input::default())
            .expect("count down twin restart");
        assert_eq!(game.state_hash(), twin.state_hash());
        assert_eq!(game.stats.throw_ins, 1);
    }
    assert!(game.restart.is_none());
    assert_eq!(game.half_time, paused_clock);
    assert_eq!(game.phase, MatchPhase::FirstHalf);
    let awarded_player = game.possession.expect("awarded side receives possession");
    assert_eq!(awarded_player.side, Side::Away);
    assert_eq!(game.last_touch, Some(awarded_player));

    assert!(game.restart_release_pending());
    game.step(Input::default())
        .expect("AI releases the awarded throw-in");
    twin.step(Input::default())
        .expect("AI releases the twin throw-in");
    assert_eq!(game.state_hash(), twin.state_hash());
    assert!(!game.restart_release_pending());
    assert!(game.possession.is_none());
    assert_eq!(game.last_touch, Some(awarded_player));
    assert!(game.ball.velocity.y < 0.0);
    assert_eq!(game.half_time, paused_clock);
    assert_eq!(game.phase, MatchPhase::FirstHalf);

    game.step(Input::default())
        .expect("resume clock after restart release");
    twin.step(Input::default())
        .expect("resume twin clock after release");
    assert_eq!(game.state_hash(), twin.state_hash());
    assert_eq!(game.phase, MatchPhase::HalfTime);
    assert_eq!(game.stats.throw_ins, 1);
}

#[test]
fn awarded_home_restart_positions_and_selects_nearest_taker() {
    let mut game = live_match(133, quick()).expect("valid settings");
    let field_y = game.settings.field_width * 0.5;
    for player in &mut game.home {
        player.position = Vec3::new(-25.0, -15.0, 0.0);
    }
    let taker_id = game.home[4].id;
    game.home[4].position = Vec3::new(0.0, field_y - 0.25, 0.0);
    game.controlled_player = 9;
    game.ball.position = Vec3::new(0.0, field_y - 0.1, game.ball.radius);
    game.ball.velocity = Vec3::new(1.0, 35.0, 0.0);
    game.last_touch = Some(Possession {
        side: Side::Away,
        player_id: game.away[9].id,
    });

    game.step(Input::default())
        .expect("cross touchline to award Home restart");
    let restart = game.restart.expect("Home throw-in countdown");
    assert_eq!(restart.kind, RestartKind::ThrowIn);
    assert_eq!(restart.awarded_to, Side::Home);
    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default())
            .expect("count down Home restart");
    }

    let owner = game
        .possession
        .expect("Home restart taker receives possession");
    assert_eq!(
        owner,
        Possession {
            side: Side::Home,
            player_id: taker_id
        }
    );
    assert_eq!(game.controlled_player, 4);
    assert_eq!(game.controlled().map(|player| player.id), Some(taker_id));
    assert!(game.restart_release_pending());
    assert!((game.home[4].position.x - (restart.position.x - 0.58)).abs() < 0.001);
    let restart_y = restart.position.y;
    assert!((game.home[4].position.y - restart_y).abs() < 0.001);

    game.step(Input::default())
        .expect("attach the ball to the staged restart taker");
    assert!((game.ball.position.x - restart.position.x).abs() < 0.001);
    assert!((game.ball.position.y - restart_y).abs() < 0.001);
}

#[test]
fn restart_release_requires_a_fresh_input_edge_after_the_countdown() {
    let mut game = live_match(135, quick()).expect("valid settings");
    let field_y = game.settings.field_width * 0.5;
    let position = Vec3::new(4.0, field_y, game.ball.radius);
    game.ball.position = position;
    game.ball.velocity = Vec3::ZERO;
    game.restart = Some(RestartState {
        kind: RestartKind::ThrowIn,
        awarded_to: Side::Home,
        position,
        ticks_remaining: 2,
    });
    let held = Input {
        restart_release: true,
        ..Input::default()
    };

    game.step(held).expect("first countdown tick");
    assert_eq!(game.restart.map(|state| state.ticks_remaining), Some(1));
    game.step(held).expect("countdown finishes");
    assert!(game.restart.is_none());
    assert!(game.restart_release_pending());
    assert!(game.ball.velocity.length_squared() <= f32::EPSILON);

    game.step(held)
        .expect("held key must not buffer into release");
    assert!(game.restart_release_pending());
    assert!(game.ball.velocity.length_squared() <= f32::EPSILON);
    game.step(Input::default()).expect("release the key");
    assert!(game.restart_release_pending());
    game.step(held).expect("fresh press releases the throw-in");

    assert!(!game.restart_release_pending());
    assert!(game.possession.is_none());
    assert!(game.ball.velocity.length() > 0.0);
}

#[test]
fn delayed_home_throw_in_changes_sides_after_five_seconds() {
    let mut game = live_match(136, quick()).expect("valid settings");
    let field_y = game.settings.field_width * 0.5;
    let position = Vec3::new(4.0, field_y, game.ball.radius);
    game.start_dead_ball_restart(RestartKind::ThrowIn, Side::Home, position, Input::default());
    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default())
            .expect("complete Home throw-in setup");
    }
    let delay_ticks = (5.0 / game.settings.fixed_dt).ceil() as u16;
    let pending = game.pending_restart.expect("ready Home throw-in");
    assert_eq!(pending.ticks_remaining, delay_ticks);
    let mut twin = game.clone();
    let mut different_deadline = game.clone();
    different_deadline
        .pending_restart
        .as_mut()
        .expect("pending throw-in")
        .ticks_remaining -= 1;
    assert_ne!(game.state_hash(), different_deadline.state_hash());
    let paused_clock = game.half_time;

    for _ in 0..delay_ticks - 1 {
        game.step(Input::default())
            .expect("wait within the throw-in delay window");
        twin.step(Input::default())
            .expect("repeat deterministic throw-in delay");
        assert_eq!(game.state_hash(), twin.state_hash());
        assert!(game.restart_release_pending());
        assert_eq!(game.stats.throw_ins, 1);
        assert_eq!(game.half_time, paused_clock);
    }
    assert_eq!(
        game.pending_restart
            .expect("one tick remains before the deadline")
            .ticks_remaining,
        1
    );

    game.step(Input::default())
        .expect("expire the five-second throw-in delay");
    twin.step(Input::default())
        .expect("repeat deterministic throw-in turnover");
    assert_eq!(game.state_hash(), twin.state_hash());
    assert!(game.pending_restart.is_none());
    let retake = game.restart.expect("opponents receive a new throw-in");
    assert_eq!(retake.kind, RestartKind::ThrowIn);
    assert_eq!(retake.awarded_to, Side::Away);
    assert_eq!(retake.position, position);
    assert_eq!(retake.ticks_remaining, RESTART_PAUSE_TICKS);
    assert_eq!(game.stats.throw_ins, 2);
    assert_eq!(game.possession, None);
    assert_eq!(game.half_time, paused_clock);
}

#[test]
fn home_throw_in_release_on_deadline_step_precedes_timeout() {
    let mut game = live_match(137, quick()).expect("valid settings");
    let field_y = game.settings.field_width * 0.5;
    let position = Vec3::new(4.0, field_y, game.ball.radius);
    let taker = Possession {
        side: Side::Home,
        player_id: game.home[game.controlled_player].id,
    };
    game.home[taker.player_id].position = Vec3::new(position.x - 0.58, position.y, 0.0);
    game.pending_restart = Some(RestartState {
        kind: RestartKind::ThrowIn,
        awarded_to: Side::Home,
        position,
        ticks_remaining: 1,
    });
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.restart_release_latched = false;

    game.step(Input {
        restart_release: true,
        ..Input::default()
    })
    .expect("release at the last countdown step");

    assert!(game.pending_restart.is_none());
    assert!(game.restart.is_none());
    assert_eq!(game.restart_taker, Some(taker));
    assert_eq!(game.throw_in_handling_restriction, Some(taker));
    assert!(game.ball.velocity.length() > 0.0);
    assert_eq!(game.stats.throw_ins, 0);
}

#[test]
fn throw_in_foot_fault_awards_opponent_a_throw_in_from_the_same_spot() {
    let cases = [
        (Side::Home, 1.0_f32),
        (Side::Away, 1.0_f32),
        (Side::Home, -1.0_f32),
        (Side::Away, -1.0_f32),
    ];
    for (index, (side, line_sign)) in cases.into_iter().enumerate() {
        let mut game = live_match(140 + index as u64, quick()).expect("valid settings");
        let field_y = game.settings.field_width * 0.5;
        let player_id = if side == Side::Home {
            game.home[game.controlled_player].id
        } else {
            6
        };
        let taker = Possession { side, player_id };
        let position = Vec3::new(-3.0, line_sign * field_y, game.ball.radius);
        let taker_y = position.y - line_sign * 0.5;
        game.home
            .iter_mut()
            .chain(game.away.iter_mut())
            .find(|player| player.side == side && player.id == player_id)
            .expect("active thrower")
            .position = Vec3::new(position.x, taker_y, 0.0);
        game.pending_restart = Some(RestartState {
            kind: RestartKind::ThrowIn,
            awarded_to: side,
            position,
            ticks_remaining: 0,
        });
        game.possession = Some(taker);
        game.last_touch = Some(taker);
        game.restart_release_latched = false;
        let mut twin = game.clone();
        let release = Input {
            restart_release: true,
            ..Input::default()
        };

        game.step(release).expect("adjudicate foot-fault throw-in");
        twin.step(release)
            .expect("adjudicate deterministic twin throw-in");

        assert_eq!(game.state_hash(), twin.state_hash());
        let restart = game.restart.expect("opponent receives the throw-in");
        assert_eq!(restart.kind, RestartKind::ThrowIn);
        assert_eq!(restart.awarded_to, side.opponent());
        assert_eq!(restart.position, position);
        assert_eq!(restart.ticks_remaining, RESTART_PAUSE_TICKS);
        assert!(game.pending_restart.is_none());
        assert_eq!(game.possession, None);
        assert_eq!(game.throw_in_handling_restriction, None);
        assert_eq!(game.ball.position, position);
        assert_eq!(game.ball.velocity, Vec3::ZERO);
    }
}

#[test]
fn throw_in_foot_anchor_within_touchline_contact_tolerance_is_legal() {
    let cases = [
        (Side::Home, 1.0_f32),
        (Side::Away, 1.0_f32),
        (Side::Home, -1.0_f32),
        (Side::Away, -1.0_f32),
    ];
    for (index, (side, line_sign)) in cases.into_iter().enumerate() {
        let mut game = live_match(150 + index as u64, quick()).expect("valid settings");
        let field_y = game.settings.field_width * 0.5;
        let player_id = if side == Side::Home {
            game.home[game.controlled_player].id
        } else {
            6
        };
        let taker = Possession { side, player_id };
        let position = Vec3::new(3.0, line_sign * field_y, game.ball.radius);
        let taker_y = position.y - line_sign * 0.08;
        game.home
            .iter_mut()
            .chain(game.away.iter_mut())
            .find(|player| player.side == side && player.id == player_id)
            .expect("active thrower")
            .position = Vec3::new(position.x, taker_y, 0.0);
        game.pending_restart = Some(RestartState {
            kind: RestartKind::ThrowIn,
            awarded_to: side,
            position,
            ticks_remaining: 0,
        });
        game.possession = Some(taker);
        game.last_touch = Some(taker);
        game.restart_release_latched = false;

        game.step(Input {
            restart_release: true,
            ..Input::default()
        })
        .expect("release legal throw-in");

        assert!(game.restart.is_none());
        assert!(!game.restart_release_pending());
        assert_eq!(game.restart_taker, Some(taker));
        assert_eq!(game.throw_in_handling_restriction, Some(taker));
        assert_eq!(game.last_touch, Some(taker));
        assert!(game.ball.velocity.length() > 0.0);
    }
}

#[test]
fn throw_in_stages_active_opponents_at_least_two_meters_from_the_restart_spot() {
    let minimum_distance = 2.0_f32;
    for (side_index, awarded_to) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (line_index, line_sign) in [-1.0_f32, 1.0].into_iter().enumerate() {
            let mut game = live_match(160 + (side_index * 2 + line_index) as u64, quick())
                .expect("valid settings");
            let field_x = game.settings.field_length * 0.5;
            let field_y = game.settings.field_width * 0.5;
            let restart = Vec3::new(field_x - 0.5, line_sign * field_y, game.ball.radius);
            let ground_point = Vec3::new(restart.x, restart.y, 0.0);
            let opponent_side = awarded_to.opponent();
            let opponents = if opponent_side == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            for player in opponents.iter_mut().filter(|player| player.id != 10) {
                let initial_distance = if player.id == 1 {
                    minimum_distance - 0.01
                } else if player.id == 2 {
                    0.0
                } else {
                    0.4 + player.id as f32 * 0.15
                };
                player.position = ground_point - Vec3::X * initial_distance;
                player.velocity = Vec3::splat(1.0);
            }
            let sent_off_position = ground_point - Vec3::X;
            let sent_off = opponents
                .iter_mut()
                .find(|player| player.id == 3)
                .expect("opponent outfielder exists");
            sent_off.sent_off = true;
            sent_off.position = sent_off_position;
            let far_position = Vec3::ZERO;
            let far_opponent = opponents
                .iter_mut()
                .find(|player| player.id == 10)
                .expect("far opponent exists");
            far_opponent.position = far_position;
            far_opponent.velocity = Vec3::new(0.5, 0.25, 0.0);
            let far_velocity = far_opponent.velocity;
            let awarded_team_before = if awarded_to == Side::Home {
                &game.home
            } else {
                &game.away
            }
            .iter()
            .map(|player| (player.id, player.position, player.velocity))
            .collect::<Vec<_>>();
            let mut twin = game.clone();

            game.start_dead_ball_restart(
                RestartKind::ThrowIn,
                awarded_to,
                restart,
                Input::default(),
            );
            twin.start_dead_ball_restart(
                RestartKind::ThrowIn,
                awarded_to,
                restart,
                Input::default(),
            );

            assert_eq!(game.state_hash(), twin.state_hash());
            let opponents = if opponent_side == Side::Home {
                &game.home
            } else {
                &game.away
            };
            for player in opponents.iter().filter(|player| !player.sent_off) {
                let offset = Vec3::new(
                    player.position.x - ground_point.x,
                    player.position.y - ground_point.y,
                    0.0,
                );
                assert!(
                    offset.length() + 1.0e-4 >= minimum_distance,
                    "active opponent {} remained within the throw-in clearance",
                    player.id
                );
                assert!(player.position.x.abs() <= field_x - 0.5 + 1.0e-4);
                assert!(player.position.y.abs() <= field_y - 0.5 + 1.0e-4);
            }
            assert_eq!(
                opponents
                    .iter()
                    .find(|player| player.id == 3)
                    .expect("sent-off opponent exists")
                    .position,
                sent_off_position
            );
            let far_opponent = opponents
                .iter()
                .find(|player| player.id == 10)
                .expect("far opponent exists");
            assert_eq!(far_opponent.position, far_position);
            assert_eq!(far_opponent.velocity, far_velocity);
            let awarded_team_after = if awarded_to == Side::Home {
                &game.home
            } else {
                &game.away
            }
            .iter()
            .map(|player| (player.id, player.position, player.velocity))
            .collect::<Vec<_>>();
            assert_eq!(awarded_team_after, awarded_team_before);
        }
    }
}

#[test]
fn throw_in_restages_opponents_after_movement_throughout_countdown() {
    for (side_index, awarded_to) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (line_index, line_sign) in [-1.0_f32, 1.0].into_iter().enumerate() {
            let mut game = live_match(170 + (side_index * 2 + line_index) as u64, quick())
                .expect("valid settings");
            let field_y = game.settings.field_width * 0.5;
            let restart = Vec3::new(0.0, line_sign * field_y, game.ball.radius);
            game.start_dead_ball_restart(
                RestartKind::ThrowIn,
                awarded_to,
                restart,
                Input::default(),
            );
            let opponent_side = awarded_to.opponent();
            let mut twin = game.clone();

            for _ in 0..RESTART_PAUSE_TICKS {
                for match_state in [&mut game, &mut twin] {
                    let opponents = if opponent_side == Side::Home {
                        &mut match_state.home
                    } else {
                        &mut match_state.away
                    };
                    let player = opponents
                        .iter_mut()
                        .find(|player| player.id == 1)
                        .expect("active opponent exists");
                    player.position = Vec3::new(restart.x + 0.5, restart.y, 0.0);
                    player.velocity = Vec3::ZERO;
                }
                game.step(Input::default())
                    .expect("advance throw-in countdown");
                twin.step(Input::default())
                    .expect("repeat throw-in countdown");

                let opponents = if opponent_side == Side::Home {
                    &game.home
                } else {
                    &game.away
                };
                let player = opponents
                    .iter()
                    .find(|player| player.id == 1)
                    .expect("active opponent exists");
                let offset = Vec3::new(
                    player.position.x - restart.x,
                    player.position.y - restart.y,
                    0.0,
                );
                assert!(
                    offset.length() + 1.0e-4 >= 2.0,
                    "opponent re-entered the throw-in clearance during countdown"
                );
                assert_eq!(game.state_hash(), twin.state_hash());
            }
        }
    }
}

#[test]
fn set_piece_release_profiles_point_into_play_and_are_deterministic() {
    let field_x = 52.5;
    let field_y = 34.0;
    let radius = 0.11;
    let cases = [
        (
            RestartKind::ThrowIn,
            false,
            Vec3::new(12.0, field_y, radius),
            1.0,
            -1.0,
        ),
        (
            RestartKind::ThrowIn,
            false,
            Vec3::new(-12.0, -field_y, radius),
            1.0,
            1.0,
        ),
        (
            RestartKind::Corner,
            false,
            Vec3::new(field_x, field_y, radius),
            -1.0,
            -1.0,
        ),
        (
            RestartKind::Corner,
            true,
            Vec3::new(-field_x, -field_y, radius),
            1.0,
            1.0,
        ),
        (
            RestartKind::GoalKick,
            false,
            Vec3::new(-field_x + 5.5, 0.0, radius),
            1.0,
            0.0,
        ),
        (
            RestartKind::GoalKick,
            true,
            Vec3::new(field_x - 5.5, 0.0, radius),
            -1.0,
            0.0,
        ),
    ];

    for (index, (kind, switched_ends, position, expected_x, expected_y)) in
        cases.into_iter().enumerate()
    {
        let mut game = live_match(136 + index as u64, quick()).expect("valid settings");
        game.switched_ends = switched_ends;
        game.restart = None;
        game.pending_restart = Some(RestartState {
            kind,
            awarded_to: Side::Home,
            position,
            ticks_remaining: 0,
        });
        let owner = Possession {
            side: Side::Home,
            player_id: game.home[game.controlled_player].id,
        };
        game.possession = Some(owner);
        game.last_touch = Some(owner);
        if kind == RestartKind::ThrowIn {
            game.home[owner.player_id].position = Vec3::new(position.x, position.y, 0.0);
        }
        game.ball.position = position;
        game.ball.velocity = Vec3::ZERO;
        game.ball.spin = Vec3::ZERO;
        game.restart_release_latched = false;
        let mut twin = game.clone();
        let release = Input {
            restart_release: true,
            ..Input::default()
        };

        game.step(release).expect("release set piece");
        twin.step(release)
            .expect("release deterministic twin set piece");
        assert_eq!(game.state_hash(), twin.state_hash());
        assert!(!game.restart_release_pending());
        assert!(game.possession.is_none());
        assert_eq!(game.last_touch, Some(owner));
        assert!(game.ball.velocity.is_finite());
        assert!(game.ball.velocity.length() > 0.0);
        assert!(game.ball.velocity.length() < 35.0);
        assert!(game.ball.velocity.x * expected_x > 0.0);
        if expected_y != 0.0 {
            assert!(game.ball.velocity.y * expected_y > 0.0);
        }
        if kind == RestartKind::ThrowIn {
            assert!(game.ball.position.z > 2.0);
            assert!((game.ball.position.y - position.y).abs() < 1.0e-5);
        }

        game.step(Input::default()).expect("advance released ball");
        twin.step(Input::default())
            .expect("advance released twin ball");
        assert_eq!(game.state_hash(), twin.state_hash());
        assert!(game.restart.is_none());
    }
}

#[test]
fn away_ai_releases_its_awarded_goal_kick_deterministically() {
    let mut game = live_match(143, quick()).expect("valid settings");
    let field_x = game.settings.field_length * 0.5;
    let position = Vec3::new(field_x - 5.5, 0.0, game.ball.radius);
    game.ball.position = position;
    game.ball.velocity = Vec3::ZERO;
    game.restart = Some(RestartState {
        kind: RestartKind::GoalKick,
        awarded_to: Side::Away,
        position,
        ticks_remaining: 1,
    });
    let mut twin = game.clone();

    game.step(Input::default())
        .expect("finish AI restart countdown");
    twin.step(Input::default())
        .expect("finish twin restart countdown");
    assert_eq!(game.state_hash(), twin.state_hash());
    assert!(game.restart_release_pending());
    let owner = game.possession.expect("AI receives restart possession");
    assert_eq!(owner.side, Side::Away);

    game.step(Input::default()).expect("AI releases goal kick");
    twin.step(Input::default())
        .expect("AI releases twin goal kick");
    assert_eq!(game.state_hash(), twin.state_hash());
    assert!(!game.restart_release_pending());
    assert!(game.possession.is_none());
    assert_eq!(game.last_touch, Some(owner));
    assert!(game.ball.velocity.x < 0.0);
}

#[test]
fn away_goal_kick_targets_open_forward_receiver_without_user_aim_input() {
    let mut game = live_match(144, quick()).expect("valid settings");
    let position = Vec3::new(47.0, 0.0, game.ball.radius);
    let owner = Possession {
        side: Side::Away,
        player_id: 0,
    };
    game.away[0].position = position;
    for player in game.away.iter_mut().skip(1) {
        player.position = Vec3::new(46.0, 0.0, 0.0);
    }
    game.away[1].position = Vec3::new(25.0, 10.0, 0.0);
    game.away[2].position = Vec3::new(20.0, -12.0, 0.0);
    for player in &mut game.home {
        player.position = Vec3::new(0.0, 30.0, 0.0);
    }
    game.home[0].position = Vec3::new(26.0, 10.0, 0.0);
    let restart = RestartState {
        kind: RestartKind::GoalKick,
        awarded_to: Side::Away,
        position,
        ticks_remaining: 0,
    };
    game.pending_restart = Some(restart);
    game.possession = Some(owner);
    game.ball.position = position;
    let mut twin = game.clone();

    game.step(Input::default())
        .expect("AI distributes its goal kick");
    twin.step(Input {
        movement: Vec3::Y,
        ..Input::default()
    })
    .expect("AI twin distributes regardless of user aim input");

    assert_eq!(game.state_hash(), twin.state_hash());
    assert!(game.ball.velocity.x < 0.0);
    assert!(game.ball.velocity.y < 0.0);
    assert_eq!(game.last_touch, Some(owner));
    assert!(game.possession.is_none());
}

#[test]
fn away_ai_corner_targets_open_penalty_area_receiver_without_user_aim_input() {
    let mut game = live_match(155, quick()).expect("valid settings");
    let attack_sign = game.attacking_sign(Side::Away);
    let field_x = game.settings.field_length * 0.5;
    let field_y = game.settings.field_width * 0.5;
    let position = Vec3::new(
        attack_sign * (field_x - 0.5),
        field_y - 0.5,
        game.ball.radius,
    );
    let owner = Possession {
        side: Side::Away,
        player_id: 0,
    };
    let blocked_receiver = Vec3::new(attack_sign * (field_x - 10.5), 16.0, 0.0);
    let open_receiver = Vec3::new(attack_sign * (field_x - 10.5), 0.0, 0.0);
    for player in &mut game.away {
        player.position = Vec3::new(0.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    for player in &mut game.home {
        player.position = Vec3::new(0.0, -30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.away[0].position = position;
    game.away[1].position = blocked_receiver;
    game.away[2].position = open_receiver;
    game.home[0].position = blocked_receiver + Vec3::new(0.5, 0.5, 0.0);
    game.ball.position = position;
    game.ball.velocity = Vec3::ZERO;
    game.possession = Some(owner);
    game.pending_restart = Some(RestartState {
        kind: RestartKind::Corner,
        awarded_to: Side::Away,
        position,
        ticks_remaining: 0,
    });
    let mut twin = game.clone();

    game.step(Input::default()).expect("AI delivers the corner");
    twin.step(Input {
        movement: Vec3::Y,
        ..Input::default()
    })
    .expect("AI ignores unrelated Home aim input");

    assert_eq!(game.state_hash(), twin.state_hash());
    assert!(game.ball.velocity.x * attack_sign < 0.0);
    assert!(game.ball.velocity.y < -15.0);
    assert!(game.ball.velocity.z > 0.0);
    assert_eq!(game.last_touch, Some(owner));
    assert!(game.possession.is_none());
}

#[test]
fn away_ai_corner_falls_back_inward_when_no_receiver_is_eligible() {
    let mut game = live_match(156, quick()).expect("valid settings");
    let attack_sign = game.attacking_sign(Side::Away);
    let field_x = game.settings.field_length * 0.5;
    let field_y = game.settings.field_width * 0.5;
    let position = Vec3::new(
        attack_sign * (field_x - 0.5),
        field_y - 0.5,
        game.ball.radius,
    );
    let owner = Possession {
        side: Side::Away,
        player_id: 0,
    };
    for player in &mut game.away {
        player.position = Vec3::ZERO;
        player.velocity = Vec3::ZERO;
    }
    game.away[0].position = position;
    game.ball.position = position;
    game.ball.velocity = Vec3::ZERO;
    game.possession = Some(owner);
    game.pending_restart = Some(RestartState {
        kind: RestartKind::Corner,
        awarded_to: Side::Away,
        position,
        ticks_remaining: 0,
    });

    game.step(Input::default())
        .expect("AI takes the corner with the central fallback");

    assert!(game.ball.velocity.x * attack_sign < 0.0);
    assert!(game.ball.velocity.y < 0.0);
    assert!(game.ball.velocity.z > 0.0);
    assert_eq!(game.last_touch, Some(owner));
    assert!(game.possession.is_none());
}

#[test]
fn away_ai_throw_in_targets_the_open_receiver_without_home_aim_input() {
    let mut game = live_match(157, quick()).expect("valid settings");
    let attack_sign = game.attacking_sign(Side::Away);
    let field_y = game.settings.field_width * 0.5;
    let position = Vec3::new(0.0, field_y, game.ball.radius);
    let owner = Possession {
        side: Side::Away,
        player_id: 0,
    };
    let blocked_receiver = Vec3::new(attack_sign * 12.0, field_y - 6.0, 0.0);
    let open_receiver = Vec3::new(attack_sign * 5.0, field_y - 8.0, 0.0);
    for player in &mut game.away {
        player.position = Vec3::ZERO;
        player.velocity = Vec3::ZERO;
    }
    for player in &mut game.home {
        player.position = Vec3::new(0.0, -field_y + 2.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.away[0].position = Vec3::new(position.x - attack_sign * 0.58, position.y, 0.0);
    game.away[1].position = blocked_receiver;
    game.away[2].position = open_receiver;
    game.home[0].position = blocked_receiver + Vec3::new(0.5, 0.0, 0.0);
    game.ball.position = position;
    game.ball.velocity = Vec3::ZERO;
    game.possession = Some(owner);
    game.pending_restart = Some(RestartState {
        kind: RestartKind::ThrowIn,
        awarded_to: Side::Away,
        position,
        ticks_remaining: 0,
    });
    let mut twin = game.clone();

    game.step(Input::default())
        .expect("AI delivers the throw-in toward the open receiver");
    twin.step(Input {
        movement: Vec3::Y,
        ..Input::default()
    })
    .expect("AI ignores unrelated Home aim input");

    let expected_direction = Vec3::new(
        open_receiver.x - position.x,
        open_receiver.y - position.y,
        0.0,
    )
    .normalize();
    let actual_direction = Vec3::new(game.ball.velocity.x, game.ball.velocity.y, 0.0).normalize();
    assert_eq!(game.state_hash(), twin.state_hash());
    assert!((actual_direction - expected_direction).length() < 0.001);
    assert!(game.ball.velocity.x * attack_sign > 0.0);
    assert!(game.ball.velocity.y < 0.0);
    assert!(
        (Vec3::new(game.ball.velocity.x, game.ball.velocity.y, 0.0).length() - 9.0).abs() < 0.001
    );
    assert!((game.ball.velocity.z - 5.5).abs() < 0.001);
    assert_eq!(game.last_touch, Some(owner));
    assert!(game.possession.is_none());
}

#[test]
fn away_ai_throw_in_uses_inward_fallback_when_no_receiver_is_eligible() {
    let mut game = live_match(158, quick()).expect("valid settings");
    let attack_sign = game.attacking_sign(Side::Away);
    let field_y = game.settings.field_width * 0.5;
    let position = Vec3::new(0.0, field_y, game.ball.radius);
    let owner = Possession {
        side: Side::Away,
        player_id: 0,
    };
    for player in &mut game.away {
        player.position = Vec3::ZERO;
        player.velocity = Vec3::ZERO;
    }
    game.away[0].position = Vec3::new(position.x - attack_sign * 0.58, position.y, 0.0);
    game.ball.position = position;
    game.ball.velocity = Vec3::ZERO;
    game.possession = Some(owner);
    game.pending_restart = Some(RestartState {
        kind: RestartKind::ThrowIn,
        awarded_to: Side::Away,
        position,
        ticks_remaining: 0,
    });

    game.step(Input::default())
        .expect("AI uses a deterministic inward fallback");

    let expected_direction = Vec3::new(attack_sign * 0.45, -1.0, 0.0).normalize();
    let actual_direction = Vec3::new(game.ball.velocity.x, game.ball.velocity.y, 0.0).normalize();
    assert!((actual_direction - expected_direction).length() < 0.001);
    assert!(game.ball.velocity.y < 0.0);
    assert_eq!(game.last_touch, Some(owner));
    assert!(game.possession.is_none());
}

#[test]
fn no_goal_goal_line_exits_are_classified_by_last_touch_in_both_directions() {
    let cases = [
        (true, Side::Home, RestartKind::GoalKick, Side::Away),
        (true, Side::Away, RestartKind::Corner, Side::Home),
        (false, Side::Away, RestartKind::GoalKick, Side::Home),
        (false, Side::Home, RestartKind::Corner, Side::Away),
    ];
    for (positive_x, last_touch_side, expected_kind, expected_team) in cases {
        let mut game = live_match(132, quick()).expect("valid settings");
        let field_x = game.settings.field_length * 0.5;
        let direction = if positive_x { 1.0 } else { -1.0 };
        let outside_post_y = game.settings.goal_width * 0.5 + 0.5;
        game.ball.position = Vec3::new(direction * (field_x - 0.1), outside_post_y, 1.0);
        game.ball.velocity = Vec3::new(direction * 300.0, 0.0, 0.0);
        game.last_touch = Some(Possession {
            side: last_touch_side,
            player_id: 4,
        });

        game.step(Input::default())
            .expect("swept no-goal goal-line crossing");

        assert_eq!(game.stats.goals, 0);
        let restart = game.restart.expect("classified goal-line restart");
        assert_eq!(restart.kind, expected_kind);
        assert_eq!(restart.awarded_to, expected_team);
        assert_eq!(restart.position.z, game.ball.radius);
        match expected_kind {
            RestartKind::GoalKick => {
                assert!((restart.position.x.abs() - (field_x - 5.5)).abs() < 1.0e-5);
                assert_eq!(restart.position.y, 0.0);
                assert_eq!(game.stats.goal_kicks, 1);
                assert_eq!(game.stats.corners, 0);
            }
            RestartKind::Corner => {
                assert!((restart.position.x.abs() - field_x).abs() < 1.0e-5);
                assert_eq!(restart.position.y, game.settings.field_width * 0.5);
                assert_eq!(game.stats.corners, 1);
                assert_eq!(game.stats.goal_kicks, 0);
            }
            RestartKind::KickOff => panic!("goal-line exit cannot become a kick-off"),
            RestartKind::ThrowIn => panic!("goal-line exit cannot become a throw-in"),
            RestartKind::IndirectFreeKick => {
                panic!("goal-line exit cannot become an indirect free kick")
            }
            RestartKind::DirectFreeKick => {
                panic!("goal-line exit cannot become a direct free kick")
            }
            RestartKind::Penalty => panic!("goal-line exit cannot become a penalty"),
        }
    }
}

#[test]
fn last_touch_restart_award_and_countdown_are_included_in_state_hash() {
    let base = live_match(133, quick()).expect("valid settings");
    let base_hash = base.state_hash();

    let mut touched = base.clone();
    touched.last_touch = Some(Possession {
        side: Side::Home,
        player_id: 9,
    });
    assert_ne!(touched.state_hash(), base_hash);

    let mut restarted = base.clone();
    restarted.restart = Some(RestartState {
        kind: RestartKind::Corner,
        awarded_to: Side::Away,
        position: Vec3::new(52.5, 34.0, restarted.ball.radius),
        ticks_remaining: 30,
    });
    let countdown_hash = restarted.state_hash();
    restarted
        .restart
        .as_mut()
        .expect("restart state")
        .ticks_remaining -= 1;
    assert_ne!(restarted.state_hash(), countdown_hash);

    let mut waiting_release = base.clone();
    waiting_release.restart = None;
    waiting_release.pending_restart = Some(RestartState {
        kind: RestartKind::ThrowIn,
        awarded_to: Side::Home,
        position: Vec3::new(0.0, 34.0, waiting_release.ball.radius),
        ticks_remaining: 0,
    });
    let waiting_hash = waiting_release.state_hash();
    assert_ne!(waiting_hash, base_hash);
    waiting_release.restart_release_latched = true;
    assert_ne!(waiting_release.state_hash(), waiting_hash);
}

#[test]
fn physical_player_deflection_updates_last_touch() {
    let mut game = live_match(134, quick()).expect("valid settings");
    let player_id = game.home[0].id;
    let player_position = game.home[0].position;
    game.last_touch = Some(Possession {
        side: Side::Away,
        player_id: 4,
    });
    game.ball.position = player_position + Vec3::new(0.45, 0.0, 0.1);
    game.ball.velocity = Vec3::new(-20.0, 0.0, 0.0);

    game.resolve_player_ball_collisions(Input::default());

    assert_eq!(
        game.last_touch,
        Some(Possession {
            side: Side::Home,
            player_id,
        })
    );
    assert!(game.ball.velocity.x > 0.0);
}

fn stage_away_ai_tackle(
    game: &mut Match,
    carrier_position: Vec3,
    ball_position: Vec3,
) -> Possession {
    let carrier = Possession {
        side: Side::Home,
        player_id: 9,
    };
    game.restart = None;
    game.pending_restart = None;
    game.pending_advantage = None;
    game.goal_pause = 0;
    game.possession = Some(carrier);
    game.last_touch = Some(carrier);
    game.home[carrier.player_id].position = carrier_position;
    game.home[carrier.player_id].velocity = Vec3::ZERO;
    for (index, player) in game.away.iter_mut().enumerate() {
        player.position = Vec3::new(-40.0, index as f32 * 2.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    game.ball.position = ball_position;
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
    carrier
}

fn stage_missed_standing_foul_by(game: &mut Match, fouler_side: Side, fouler_id: usize) {
    let ball_radius = game.ball.radius;
    if fouler_side == Side::Away {
        stage_away_ai_tackle(game, Vec3::ZERO, Vec3::new(0.55, 0.0, ball_radius));
        game.away[fouler_id].position = Vec3::new(-0.9, 0.0, 0.0);
        return;
    }

    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.restart = None;
    game.pending_restart = None;
    game.pending_advantage = None;
    game.goal_pause = 0;
    game.controlled_player = fouler_id;
    game.possession = Some(carrier);
    game.last_touch = Some(carrier);
    game.away[9].position = Vec3::ZERO;
    game.away[9].velocity = Vec3::ZERO;
    game.home[fouler_id].position = Vec3::new(-0.9, 0.0, 0.0);
    game.home[fouler_id].velocity = Vec3::ZERO;
    game.ball.position = Vec3::new(0.55, 0.0, ball_radius);
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
}

fn resolve_missed_standing_foul_by(game: &mut Match, fouler_side: Side) -> bool {
    match fouler_side {
        Side::Home => game.resolve_tackle(true, false, Input::default()),
        Side::Away => game.resolve_away_ai_tackle(Input::default()),
    }
}

#[test]
fn away_ai_standing_tackle_wins_cleanly_and_breaks_distance_ties_by_id() {
    let mut game = live_match(2120, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    let carrier = stage_away_ai_tackle(&mut game, Vec3::ZERO, Vec3::new(-0.58, 0.0, ball_radius));
    let tackler = Possession {
        side: Side::Away,
        player_id: 4,
    };
    game.away[0].position = Vec3::new(0.1, 0.0, 0.0);
    game.away[4].position = Vec3::new(-0.7, 0.0, 0.0);
    game.away[6].position = Vec3::new(0.7, 0.0, 0.0);
    let mut twin = game.clone();

    assert!(game.resolve_away_ai_tackle(Input::default()));
    assert!(twin.resolve_away_ai_tackle(Input::default()));

    assert_eq!(game.possession, Some(tackler));
    assert_eq!(game.last_touch, Some(tackler));
    assert_eq!(game.stats.away_fouls, 0);
    assert!(game.restart.is_none());
    assert_eq!(game.state_hash(), twin.state_hash());
    assert_eq!(carrier.side, Side::Home);
}

#[test]
fn away_ai_sliding_tackle_wins_cleanly_and_breaks_distance_ties_by_id() {
    let mut game = live_match(2125, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    stage_away_ai_tackle(&mut game, Vec3::ZERO, Vec3::new(-0.65, 0.0, ball_radius));
    let tackler = Possession {
        side: Side::Away,
        player_id: 4,
    };
    game.away[4].position = Vec3::new(-1.35, 0.0, 0.0);
    game.away[6].position = Vec3::new(1.35, 0.0, 0.0);
    let mut twin = game.clone();

    assert!(game.resolve_away_ai_tackle(Input::default()));
    assert!(twin.resolve_away_ai_tackle(Input::default()));

    assert_eq!(game.possession, Some(tackler));
    assert_eq!(game.last_touch, Some(tackler));
    assert_eq!(game.stats.away_fouls, 0);
    assert_eq!(game.stats.away_yellow_cards, 0);
    assert!(game.restart.is_none());
    assert_eq!(game.state_hash(), twin.state_hash());
}

#[test]
fn away_ai_tackle_thresholds_separate_standing_and_sliding_ranges() {
    for (seed, defender_x, ball_x, expected_foul) in [
        (2130, 1.2_f32, 0.05_f32, false),
        (2131, 1.2001_f32, 0.05_f32, true),
        (2132, 1.6_f32, 0.75_f32, false),
    ] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        let ball_radius = game.ball.radius;
        stage_away_ai_tackle(&mut game, Vec3::ZERO, Vec3::new(ball_x, 0.0, ball_radius));
        game.away[4].position = Vec3::new(defender_x, 0.0, 0.0);
        let tackler = Possession {
            side: Side::Away,
            player_id: 4,
        };

        assert!(
            game.resolve_away_ai_tackle(Input::default()),
            "no tackle at carrier distance {defender_x} m"
        );
        assert_eq!(
            game.stats.away_fouls > 0,
            expected_foul,
            "wrong tackle type at carrier distance {defender_x} m"
        );
        if expected_foul {
            assert_eq!(game.stats.away_yellow_cards, 1);
            assert_eq!(
                game.restart.expect("missed slide restart").kind,
                RestartKind::DirectFreeKick
            );
        } else {
            assert_eq!(game.possession, Some(tackler));
            assert!(game.restart.is_none());
        }
    }
}

#[test]
fn away_ai_missed_slide_tackle_books_and_awards_a_direct_free_kick() {
    let mut game = live_match(2126, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    let carrier = stage_away_ai_tackle(&mut game, Vec3::ZERO, Vec3::new(0.55, 0.0, ball_radius));
    game.away[4].position = Vec3::new(-1.35, 0.0, 0.0);

    assert!(game.resolve_away_ai_tackle(Input::default()));

    let restart = game.restart.expect("direct-free-kick restart");
    assert_eq!(restart.kind, RestartKind::DirectFreeKick);
    assert_eq!(restart.awarded_to, Side::Home);
    assert_eq!(game.last_touch, Some(carrier));
    assert_eq!(game.stats.away_fouls, 1);
    assert_eq!(game.stats.away_yellow_cards, 1);
    assert_eq!(game.stats.away_red_cards, 0);
    assert_eq!(game.away[4].yellow_cards, 1);
    assert!(!game.away[4].sent_off);
}

#[test]
fn away_ai_missed_slide_tackle_inside_area_books_and_awards_a_penalty() {
    let mut game = live_match(2127, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    let carrier = stage_away_ai_tackle(
        &mut game,
        Vec3::new(40.0, 0.0, 0.0),
        Vec3::new(40.1, 0.0, ball_radius),
    );
    game.away[4].position = Vec3::new(41.35, 0.0, 0.0);

    assert!(game.resolve_away_ai_tackle(Input::default()));

    let restart = game.restart.expect("penalty restart");
    assert_eq!(restart.kind, RestartKind::Penalty);
    assert_eq!(restart.awarded_to, Side::Home);
    assert_eq!(restart.position, Vec3::new(41.5, 0.0, ball_radius));
    assert_eq!(game.last_touch, Some(carrier));
    assert_eq!(game.stats.away_fouls, 1);
    assert_eq!(game.stats.away_yellow_cards, 1);
    assert_eq!(game.stats.penalties, 1);
    assert_eq!(game.stats.direct_free_kicks, 0);
}

#[test]
fn away_ai_dogso_missed_slide_is_a_direct_red_and_stops_automatic_advantage() {
    let mut game = live_match(2134, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    stage_away_ai_tackle(
        &mut game,
        Vec3::new(31.0, 0.0, 0.0),
        Vec3::new(31.58, 0.0, ball_radius),
    );
    game.home[9].velocity = Vec3::new(2.0, 0.0, 0.0);
    game.away[4].position = Vec3::new(29.65, 0.0, 0.0);
    let mut twin = game.clone();

    assert!(game.resolve_away_ai_tackle(Input::default()));
    assert!(twin.resolve_away_ai_tackle(Input::default()));

    let restart = game.restart.expect("DOGSO direct-free-kick restart");
    assert_eq!(restart.kind, RestartKind::DirectFreeKick);
    assert_eq!(restart.awarded_to, Side::Home);
    assert!(game.pending_advantage.is_none());
    assert_eq!(game.stats.away_fouls, 1);
    assert_eq!(game.stats.away_yellow_cards, 0);
    assert_eq!(game.stats.away_red_cards, 1);
    assert!(game.away[4].sent_off);
    assert_eq!(game.away[4].velocity, Vec3::ZERO);
    assert_eq!(game.state_hash(), twin.state_hash());
}

#[test]
fn home_dogso_missed_slide_is_a_direct_red_and_selects_an_active_player() {
    let mut game = live_match(2135, quick()).expect("valid settings");
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.restart = None;
    game.pending_restart = None;
    game.pending_advantage = None;
    game.goal_pause = 0;
    game.controlled_player = 9;
    game.possession = Some(carrier);
    game.last_touch = Some(carrier);
    game.away[9].position = Vec3::new(-31.0, 0.0, 0.0);
    game.away[9].velocity = Vec3::new(-2.0, 0.0, 0.0);
    game.home[9].position = Vec3::new(-29.65, 0.0, 0.0);
    for defender in game
        .home
        .iter_mut()
        .filter(|player| player.id != 0 && player.id != 9)
    {
        defender.position = Vec3::new(0.0, 30.0, 0.0);
    }
    game.ball.position = Vec3::new(-31.58, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
    let mut twin = game.clone();

    assert!(game.resolve_tackle(false, true, Input::default()));
    assert!(twin.resolve_tackle(false, true, Input::default()));

    let restart = game.restart.expect("DOGSO direct-free-kick restart");
    assert_eq!(restart.kind, RestartKind::DirectFreeKick);
    assert_eq!(restart.awarded_to, Side::Away);
    assert_eq!(game.stats.home_fouls, 1);
    assert_eq!(game.stats.home_yellow_cards, 0);
    assert_eq!(game.stats.home_red_cards, 1);
    assert!(game.home[9].sent_off);
    assert_eq!(game.controlled().map(|player| player.id), Some(10));
    assert_eq!(game.state_hash(), twin.state_hash());
}

#[test]
fn dogso_heuristic_rejects_stationary_carrier_covering_defender_and_distance_over_22m() {
    let ball_radius = 0.11;
    for (seed, carrier_x, carrier_speed, covering_defender) in [
        (2136, 31.0_f32, 0.0_f32, None),
        (2137, 31.0, 2.0, Some(Vec3::new(40.0, 0.0, 0.0))),
        (2138, 29.0, 2.0, None),
    ] {
        let mut game = live_match(seed, quick()).expect("valid settings");
        stage_away_ai_tackle(
            &mut game,
            Vec3::new(carrier_x, 0.0, 0.0),
            Vec3::new(carrier_x + 0.58, 0.0, ball_radius),
        );
        game.home[9].velocity = Vec3::new(carrier_speed, 0.0, 0.0);
        game.away[4].position = Vec3::new(carrier_x - 1.35, 0.0, 0.0);
        if let Some(position) = covering_defender {
            game.away[6].position = position;
        }

        assert!(game.resolve_away_ai_tackle(Input::default()));

        assert_eq!(game.stats.away_red_cards, 0, "scenario seed {seed}");
        assert!(!game.away[4].sent_off, "scenario seed {seed}");
        assert_eq!(game.stats.away_yellow_cards, 1, "scenario seed {seed}");
        assert!(game.pending_advantage.is_some(), "scenario seed {seed}");
        assert!(game.restart.is_none(), "scenario seed {seed}");
    }
}

#[test]
fn dogso_attempt_inside_penalty_area_cautions_standing_tackler_not_sends_off() {
    let mut game = live_match(2139, quick()).expect("valid settings");
    stage_missed_slide_foul(&mut game, -40.0);
    game.away[9].velocity = Vec3::new(-2.0, 0.0, 0.0);
    for defender in game
        .home
        .iter_mut()
        .filter(|player| player.id != 0 && player.id != 9)
    {
        defender.position = Vec3::new(0.0, 30.0, 0.0);
    }

    assert!(game.resolve_tackle(true, false, Input::default()));

    let restart = game.restart.expect("penalty restart");
    assert_eq!(restart.kind, RestartKind::Penalty);
    assert_eq!(restart.awarded_to, Side::Away);
    assert_eq!(game.home[9].yellow_cards, 1);
    assert!(!game.home[9].sent_off);
    assert_eq!(game.stats.home_yellow_cards, 1);
    assert_eq!(game.stats.home_red_cards, 0);
}

#[test]
fn away_ai_slide_foul_is_not_repeated_during_pending_advantage() {
    let mut game = live_match(2128, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    let carrier = stage_away_ai_tackle(
        &mut game,
        Vec3::new(20.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, ball_radius),
    );
    game.away[4].position = Vec3::new(21.35, 0.0, 0.0);

    assert!(game.resolve_away_ai_tackle(Input::default()));
    let advantage = game.pending_advantage.expect("attacking advantage window");
    assert_eq!(advantage.victim, carrier);
    assert_eq!(game.stats.away_fouls, 1);
    assert_eq!(game.stats.away_yellow_cards, 1);
    assert!(!game.resolve_away_ai_tackle(Input::default()));
    assert_eq!(game.pending_advantage, Some(advantage));
    assert_eq!(game.stats.away_fouls, 1);
    assert_eq!(game.stats.away_yellow_cards, 1);
    assert!(game.restart.is_none());
}

#[test]
fn away_ai_second_slide_caution_sends_player_off() {
    let mut game = live_match(2129, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    stage_away_ai_tackle(&mut game, Vec3::ZERO, Vec3::new(0.55, 0.0, ball_radius));
    game.away[4].position = Vec3::new(-1.35, 0.0, 0.0);
    game.away[4].yellow_cards = 1;

    assert!(game.resolve_away_ai_tackle(Input::default()));

    assert_eq!(game.stats.away_fouls, 1);
    assert_eq!(game.stats.away_yellow_cards, 1);
    assert_eq!(game.stats.away_red_cards, 1);
    assert_eq!(game.away[4].yellow_cards, 2);
    assert!(game.away[4].sent_off);
    assert_eq!(game.away[4].velocity, Vec3::ZERO);
    assert_eq!(
        game.restart.expect("direct-free-kick restart").kind,
        RestartKind::DirectFreeKick
    );
}

#[test]
fn persistent_foul_caution_is_per_player_and_works_for_both_sides() {
    for (seed, fouler_side, fouler_id, other_id) in
        [(2130, Side::Home, 9, 8), (2131, Side::Away, 4, 5)]
    {
        let mut game = live_match(seed, quick()).expect("valid settings");
        for (index, (player_id, expected_count, expected_yellows)) in [
            (fouler_id, 1, 0),
            (other_id, 1, 0),
            (fouler_id, 2, 0),
            (fouler_id, 0, 1),
        ]
        .into_iter()
        .enumerate()
        {
            stage_missed_standing_foul_by(&mut game, fouler_side, player_id);
            if index == 0 {
                let mut hash_variant = game.clone();
                let team = if fouler_side == Side::Home {
                    &mut hash_variant.home
                } else {
                    &mut hash_variant.away
                };
                team[player_id].fouls_since_last_caution = 1;
                assert_ne!(game.state_hash(), hash_variant.state_hash());
            }
            let mut twin = game.clone();

            assert!(resolve_missed_standing_foul_by(&mut game, fouler_side));
            assert!(resolve_missed_standing_foul_by(&mut twin, fouler_side));
            assert_eq!(game.state_hash(), twin.state_hash());
            let team = if fouler_side == Side::Home {
                &game.home
            } else {
                &game.away
            };
            assert_eq!(
                team[fouler_id].fouls_since_last_caution, expected_count,
                "unexpected count after foul {index} for {fouler_side:?}"
            );
            assert_eq!(
                team[player_id].yellow_cards, expected_yellows,
                "unexpected caution after foul {index} for {fouler_side:?}"
            );
            assert_eq!(
                team[other_id].fouls_since_last_caution,
                u8::from(index >= 1),
                "fouls from separate players must not combine"
            );
        }
    }
}

#[test]
fn persistent_foul_caution_can_be_a_second_yellow_after_a_prior_slide_caution() {
    let mut game = live_match(2132, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    stage_away_ai_tackle(&mut game, Vec3::ZERO, Vec3::new(0.55, 0.0, ball_radius));
    game.away[4].position = Vec3::new(-1.35, 0.0, 0.0);

    assert!(game.resolve_away_ai_tackle(Input::default()));
    assert_eq!(game.away[4].yellow_cards, 1);
    assert_eq!(game.away[4].fouls_since_last_caution, 0);

    for count in 1..=3 {
        stage_missed_standing_foul_by(&mut game, Side::Away, 4);
        assert!(game.resolve_away_ai_tackle(Input::default()));
        if count < 3 {
            assert_eq!(game.away[4].yellow_cards, 1);
            assert!(!game.away[4].sent_off);
            assert_eq!(game.away[4].fouls_since_last_caution, count);
        } else {
            assert_eq!(game.away[4].yellow_cards, 2);
            assert!(game.away[4].sent_off);
            assert_eq!(game.away[4].fouls_since_last_caution, 0);
            assert_eq!(game.stats.away_yellow_cards, 2);
            assert_eq!(game.stats.away_red_cards, 1);
        }
    }
}

#[test]
fn away_ai_missed_standing_tackle_awards_home_a_direct_free_kick() {
    let mut game = live_match(2121, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    let carrier = stage_away_ai_tackle(&mut game, Vec3::ZERO, Vec3::new(0.55, 0.0, ball_radius));
    game.away[4].position = Vec3::new(-0.9, 0.0, 0.0);

    assert!(game.resolve_away_ai_tackle(Input::default()));

    let restart = game.restart.expect("direct-free-kick restart");
    assert_eq!(restart.kind, RestartKind::DirectFreeKick);
    assert_eq!(restart.awarded_to, Side::Home);
    assert!(game.possession.is_none());
    assert_eq!(game.last_touch, Some(carrier));
    assert_eq!(game.stats.away_fouls, 1);
    assert_eq!(game.stats.direct_free_kicks, 1);
    assert_eq!(game.stats.penalties, 0);
    assert!(game.pending_advantage.is_none());
}

#[test]
fn away_ai_advantage_prevents_repeated_fouls_during_the_live_window() {
    let mut game = live_match(2122, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    let carrier = stage_away_ai_tackle(
        &mut game,
        Vec3::new(20.0, 0.0, 0.0),
        Vec3::new(19.5, 0.0, ball_radius),
    );
    game.away[4].position = Vec3::new(20.9, 0.0, 0.0);

    assert!(game.resolve_away_ai_tackle(Input::default()));
    let advantage = game.pending_advantage.expect("attacking advantage window");
    assert_eq!(advantage.victim, carrier);
    assert_eq!(game.stats.away_fouls, 1);
    assert!(!game.resolve_away_ai_tackle(Input::default()));
    assert_eq!(game.pending_advantage, Some(advantage));
    assert_eq!(game.stats.away_fouls, 1);
    assert!(game.restart.is_none());
}

#[test]
fn away_ai_tackle_excludes_goalkeeper_sent_off_player_and_out_of_reach_defender() {
    let mut game = live_match(2123, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    let carrier = stage_away_ai_tackle(&mut game, Vec3::ZERO, Vec3::new(0.58, 0.0, ball_radius));
    game.away[0].position = Vec3::new(0.25, 0.0, 0.0);
    assert!(!game.resolve_away_ai_tackle(Input::default()));

    game.away[5].position = Vec3::new(0.6, 0.0, 0.0);
    game.away[5].sent_off = true;
    assert!(!game.resolve_away_ai_tackle(Input::default()));

    game.away[5].sent_off = false;
    game.away[5].position = Vec3::new(1.61, 0.0, 0.0);
    assert!(!game.resolve_away_ai_tackle(Input::default()));
    assert_eq!(game.possession, Some(carrier));
    assert_eq!(game.stats.away_fouls, 0);
}

#[test]
fn live_step_runs_away_ai_tackle_after_player_movement() {
    let mut game = live_match(2124, quick()).expect("valid settings");
    let ball_radius = game.ball.radius;
    stage_away_ai_tackle(&mut game, Vec3::ZERO, Vec3::new(0.58, 0.0, ball_radius));
    game.away[4].position = Vec3::new(0.7, 0.0, 0.0);

    game.step(Input::default())
        .expect("advance live play and run the Away AI tackle");

    assert_eq!(game.possession.map(|owner| owner.side), Some(Side::Away));
    assert_ne!(game.possession.map(|owner| owner.player_id), Some(0));
    assert_eq!(game.stats.away_fouls, 0);
}

#[test]
fn standing_tackle_wins_the_ball_when_both_carrier_and_ball_are_reachable() {
    let mut game = live_match(2100, quick()).expect("valid settings");
    let tackler = Possession {
        side: Side::Home,
        player_id: 9,
    };
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.controlled_player = tackler.player_id;
    game.home[tackler.player_id].position = Vec3::ZERO;
    game.home[tackler.player_id].velocity = Vec3::ZERO;
    game.away[carrier.player_id].position = Vec3::new(0.7, 0.0, 0.0);
    game.away[carrier.player_id].velocity = Vec3::ZERO;
    game.possession = Some(carrier);
    game.ball.position = Vec3::new(0.12, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    game.step(Input {
        tackle: true,
        ..Input::default()
    })
    .expect("perform a standing tackle");

    assert_eq!(game.possession, Some(tackler));
    assert_eq!(game.last_touch, Some(tackler));
    assert_eq!(game.stats.home_fouls, 0);
    assert_eq!(game.stats.direct_free_kicks, 0);
    assert_eq!(game.stats.home_yellow_cards, 0);
    assert_eq!(game.home[tackler.player_id].yellow_cards, 0);
    assert!(game.restart.is_none());
}

#[test]
fn clean_slide_tackle_does_not_book_or_record_a_foul() {
    let mut game = live_match(2112, quick()).expect("valid settings");
    let tackler = Possession {
        side: Side::Home,
        player_id: 9,
    };
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.controlled_player = tackler.player_id;
    game.home[tackler.player_id].position = Vec3::ZERO;
    game.away[carrier.player_id].position = Vec3::new(0.7, 0.0, 0.0);
    game.possession = Some(carrier);
    game.ball.position = Vec3::new(0.12, 0.0, game.ball.radius);

    assert!(game.resolve_tackle(false, true, Input::default()));

    assert_eq!(game.possession, Some(tackler));
    assert_eq!(game.stats.home_fouls, 0);
    assert_eq!(game.stats.home_yellow_cards, 0);
    assert_eq!(game.home[tackler.player_id].yellow_cards, 0);
}

#[test]
fn missed_standing_tackle_outside_penalty_area_awards_a_direct_free_kick() {
    let mut game = live_match(2104, quick()).expect("valid settings");
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.controlled_player = 9;
    game.home[9].position = Vec3::ZERO;
    game.home[9].velocity = Vec3::ZERO;
    game.away[9].position = Vec3::new(0.9, 0.0, 0.0);
    game.away[9].velocity = Vec3::ZERO;
    game.possession = Some(carrier);
    game.ball.position = Vec3::new(1.55, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    let mut twin = game.clone();
    let tackle = Input {
        tackle: true,
        ..Input::default()
    };

    game.step(tackle)
        .expect("call a close missed standing tackle outside the area");
    twin.step(tackle)
        .expect("repeat the missed standing tackle deterministically");

    let restart = game.restart.expect("direct-free-kick countdown");
    assert_eq!(restart.kind, RestartKind::DirectFreeKick);
    assert_eq!(restart.awarded_to, Side::Away);
    assert_eq!(game.stats.home_fouls, 1);
    assert_eq!(game.stats.direct_free_kicks, 1);
    assert_eq!(game.stats.penalties, 0);
    assert_eq!(game.stats.home_yellow_cards, 0);
    assert_eq!(game.home[9].yellow_cards, 0);
    assert_eq!(game.state_hash(), twin.state_hash());
}

fn missed_tackle_with_advantage(seed: u64) -> Match {
    let mut game = live_match(seed, quick()).expect("valid settings");
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.controlled_player = 9;
    game.home[9].position = Vec3::new(-19.0, 0.0, 0.0);
    game.home[9].velocity = Vec3::ZERO;
    game.away[9].position = Vec3::new(-20.0, 0.0, 0.0);
    game.away[9].velocity = Vec3::ZERO;
    game.possession = Some(carrier);
    game.ball.position = Vec3::new(-20.58, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    assert!(game.resolve_tackle(true, false, Input::default()));
    game
}

#[test]
fn missed_tackle_in_attacking_half_starts_advantage_without_a_restart() {
    let game = missed_tackle_with_advantage(2106);
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };

    let advantage = game.pending_advantage.expect("advantage window");
    assert_eq!(advantage.victim, carrier);
    assert_eq!(advantage.position, Vec3::new(-20.58, 0.0, game.ball.radius));
    assert_eq!(advantage.ticks_remaining, 120);
    assert_eq!(game.possession, Some(carrier));
    assert!(game.restart.is_none());
    assert_eq!(game.stats.home_fouls, 1);
    assert_eq!(game.stats.direct_free_kicks, 0);
}

#[test]
fn fixed_step_advances_advantage_while_match_clock_runs() {
    let mut game = missed_tackle_with_advantage(2111);
    let mut twin = game.clone();
    game.pending_advantage
        .as_mut()
        .expect("advantage window")
        .ticks_remaining = 2;
    twin.pending_advantage
        .as_mut()
        .expect("twin advantage window")
        .ticks_remaining = 2;
    let time_before = game.half_time;

    game.step(Input::default())
        .expect("advance the live advantage");
    twin.step(Input::default())
        .expect("advance the twin advantage");

    assert_eq!(game.state_hash(), twin.state_hash());
    assert_eq!(
        game.pending_advantage
            .expect("one advantage tick remains")
            .ticks_remaining,
        1
    );
    assert!(game.half_time > time_before);
    assert!(game.restart.is_none());
}

#[test]
fn advantage_expires_as_play_on_when_fouled_side_keeps_possession() {
    let mut game = missed_tackle_with_advantage(2107);
    let mut twin = game.clone();
    let ticks = game
        .pending_advantage
        .expect("advantage window")
        .ticks_remaining;

    for _ in 1..ticks {
        game.advance_pending_advantage(Input::default());
        twin.advance_pending_advantage(Input::default());
        assert_eq!(game.state_hash(), twin.state_hash());
    }
    assert_eq!(
        game.pending_advantage
            .expect("one advantage tick remains")
            .ticks_remaining,
        1
    );

    game.advance_pending_advantage(Input::default());
    twin.advance_pending_advantage(Input::default());

    assert_eq!(game.state_hash(), twin.state_hash());
    assert!(game.pending_advantage.is_none());
    assert!(game.restart.is_none());
    assert_eq!(game.stats.direct_free_kicks, 0);
    assert_eq!(game.possession.map(|owner| owner.side), Some(Side::Away));
}

#[test]
fn lost_advantage_awards_direct_free_kick_at_original_foul_spot() {
    let mut game = missed_tackle_with_advantage(2108);
    let mut twin = game.clone();
    game.possession = Some(Possession {
        side: Side::Home,
        player_id: 9,
    });
    twin.possession = game.possession;

    game.advance_pending_advantage(Input::default());
    twin.advance_pending_advantage(Input::default());

    let restart = game.restart.expect("recalled direct free kick");
    assert_eq!(restart.kind, RestartKind::DirectFreeKick);
    assert_eq!(restart.awarded_to, Side::Away);
    assert_eq!(restart.position, Vec3::new(-20.58, 0.0, game.ball.radius));
    assert_eq!(game.stats.home_fouls, 1);
    assert_eq!(game.stats.direct_free_kicks, 1);
    assert!(game.pending_advantage.is_none());
    assert_eq!(game.possession, None);
    assert_eq!(game.state_hash(), twin.state_hash());
}

#[test]
fn advantage_rolls_back_on_boundary_before_play_on_materializes() {
    let mut game = missed_tackle_with_advantage(2109);

    assert!(game.recall_advantage_for_boundary(Input::default()));

    let restart = game.restart.expect("foul restart after failed advantage");
    assert_eq!(restart.kind, RestartKind::DirectFreeKick);
    assert_eq!(restart.awarded_to, Side::Away);
    assert_eq!(restart.position, Vec3::new(-20.58, 0.0, game.ball.radius));
    assert_eq!(game.stats.direct_free_kicks, 1);
}

#[test]
fn pending_advantage_participates_in_deterministic_state_hash() {
    let game = missed_tackle_with_advantage(2110);
    let mut changed = game.clone();
    changed
        .pending_advantage
        .as_mut()
        .expect("advantage window")
        .ticks_remaining -= 1;

    assert_ne!(game.state_hash(), changed.state_hash());
}

#[test]
fn missed_standing_tackle_inside_penalty_area_awards_a_penalty() {
    let mut game = live_match(2105, quick()).expect("valid settings");
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.controlled_player = 9;
    game.home[9].position = Vec3::new(-38.0, 0.0, 0.0);
    game.home[9].velocity = Vec3::ZERO;
    game.away[9].position = Vec3::new(-39.0, 0.0, 0.0);
    game.away[9].velocity = Vec3::ZERO;
    game.possession = Some(carrier);
    game.ball.position = Vec3::new(-39.55, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    game.step(Input {
        tackle: true,
        ..Input::default()
    })
    .expect("call a close missed standing tackle inside the area");

    let restart = game.restart.expect("penalty countdown");
    assert_eq!(restart.kind, RestartKind::Penalty);
    assert_eq!(restart.awarded_to, Side::Away);
    assert_eq!(restart.position, Vec3::new(-41.5, 0.0, game.ball.radius));
    assert_eq!(game.stats.home_fouls, 1);
    assert_eq!(game.stats.penalties, 1);
    assert_eq!(game.stats.direct_free_kicks, 0);
}

#[test]
fn late_slide_tackle_awards_a_direct_free_kick_and_stages_a_three_player_wall() {
    let mut game = live_match(2101, quick()).expect("valid settings");
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.controlled_player = 9;
    game.home[9].position = Vec3::ZERO;
    game.home[9].velocity = Vec3::ZERO;
    game.away[9].position = Vec3::new(-1.15, 0.0, 0.0);
    game.away[9].velocity = Vec3::ZERO;
    game.possession = Some(carrier);
    game.ball.position = Vec3::new(-1.73, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.half_time = 4.0;
    let mut twin = game.clone();
    let slide = Input {
        slide_tackle: true,
        ..Input::default()
    };

    game.step(slide).expect("call a late slide-tackle foul");
    twin.step(slide)
        .expect("replay the same foul deterministically");

    let restart = game.restart.expect("direct free-kick countdown");
    assert_eq!(restart.kind, RestartKind::DirectFreeKick);
    assert_eq!(restart.awarded_to, Side::Away);
    assert_eq!(restart.position, Vec3::new(-1.73, 0.0, game.ball.radius));
    assert_eq!(game.stats.home_fouls, 1);
    assert_eq!(game.stats.away_fouls, 0);
    assert_eq!(game.home[9].yellow_cards, 1);
    assert_eq!(game.stats.home_yellow_cards, 1);
    assert_eq!(game.stats.away_yellow_cards, 0);
    assert_eq!(game.stats.direct_free_kicks, 1);
    assert_eq!(game.possession, None);
    assert_eq!(game.state_hash(), twin.state_hash());

    for player_id in 1..=3 {
        let wall_player = &game.home[player_id];
        let delta = wall_player.position - restart.position;
        let distance = (delta.x * delta.x + delta.y * delta.y).sqrt();
        assert!((distance - 9.15).abs() < 1.0e-4);
        assert!(wall_player.position.x < restart.position.x);
    }

    let clock_during_restart = game.half_time;
    let wall_positions: Vec<_> = game.home[1..=3]
        .iter()
        .map(|player| player.position)
        .collect();
    for _ in 0..8 {
        game.step(Input::default())
            .expect("hold the wall during countdown");
    }
    assert_eq!(game.half_time, clock_during_restart);
    assert_eq!(
        game.home[1..=3]
            .iter()
            .map(|player| player.position)
            .collect::<Vec<_>>(),
        wall_positions
    );
}

#[test]
fn second_missed_slide_caution_sends_off_for_direct_advantage_and_penalty_outcomes() {
    let mut first_caution = live_match(2201, quick()).expect("valid settings");
    let slide = Input {
        slide_tackle: true,
        ..Input::default()
    };
    stage_missed_slide_foul(&mut first_caution, -1.73);
    first_caution
        .step(slide)
        .expect("record the first slide-tackle caution");
    assert_eq!(first_caution.home[9].yellow_cards, 1);
    assert!(!first_caution.home[9].sent_off);
    assert_eq!(first_caution.stats.home_yellow_cards, 1);
    assert_eq!(first_caution.stats.home_red_cards, 0);

    for (foul_x, expected_restart) in [
        (-1.73, Some(RestartKind::DirectFreeKick)),
        (-15.0, None),
        (-40.0, Some(RestartKind::Penalty)),
    ] {
        let mut game = first_caution.clone();
        stage_missed_slide_foul(&mut game, foul_x);
        let mut replay = game.clone();
        game.step(slide)
            .expect("record the second slide-tackle caution");
        replay
            .step(slide)
            .expect("repeat second caution deterministically");

        assert!(game.home[9].sent_off);
        assert_eq!(game.home[9].yellow_cards, 2);
        assert_eq!(game.home[9].velocity, Vec3::ZERO);
        assert_eq!(game.stats.home_fouls, 2);
        assert_eq!(game.stats.home_yellow_cards, 2);
        assert_eq!(game.stats.home_red_cards, 1);
        assert_eq!(game.stats.away_yellow_cards, 0);
        assert_eq!(game.stats.away_red_cards, 0);
        assert_eq!(game.controlled().map(|player| player.id), Some(10));
        match expected_restart {
            Some(kind) => assert_eq!(game.restart.map(|restart| restart.kind), Some(kind)),
            None => {
                assert!(game.restart.is_none());
                assert!(game.pending_advantage.is_some());
            }
        }
        assert_eq!(game.state_hash(), replay.state_hash());

        let mut changed = game.clone();
        changed.home[9].sent_off = false;
        assert_ne!(game.state_hash(), changed.state_hash());
        let mut changed = game.clone();
        changed.stats.home_red_cards = 0;
        assert_ne!(game.state_hash(), changed.state_hash());
    }
}

#[test]
fn sent_off_player_cannot_tackle_move_receive_or_take_a_restart() {
    let mut game = live_match(2202, quick()).expect("valid settings");
    let slide = Input {
        slide_tackle: true,
        ..Input::default()
    };
    stage_missed_slide_foul(&mut game, -1.73);
    game.step(slide).expect("record the first caution");
    stage_missed_slide_foul(&mut game, -1.73);
    game.step(slide).expect("dismiss the repeat offender");
    assert!(game.home[9].sent_off);

    stage_missed_slide_foul(&mut game, -1.73);
    let fouls_before = game.stats.home_fouls;
    let yellows_before = game.stats.home_yellow_cards;
    let reds_before = game.stats.home_red_cards;
    game.step(slide)
        .expect("dismissed player cannot commit another tackle foul");
    assert_eq!(game.stats.home_fouls, fouls_before);
    assert_eq!(game.stats.home_yellow_cards, yellows_before);
    assert_eq!(game.stats.home_red_cards, reds_before);

    let dismissed_position = game.home[9].position;
    game.controlled_player = 9;
    game.switch_latched = false;
    game.step(Input {
        movement: Vec3::Y,
        switch_player: true,
        ..Input::default()
    })
    .expect("cycle selection past sent-off player");
    assert_eq!(game.controlled().map(|player| player.id), Some(10));
    assert_eq!(game.home[9].position, dismissed_position);
    assert_eq!(game.home[9].velocity, Vec3::ZERO);

    for player in game.home.iter_mut().chain(game.away.iter_mut()) {
        if !player.sent_off {
            player.position = Vec3::new(25.0, 30.0, 0.0);
            player.velocity = Vec3::ZERO;
        }
    }
    game.possession = None;
    game.pending_pass = None;
    game.ball.position = dismissed_position + Vec3::X * 0.2 + Vec3::Z * game.ball.radius;
    game.ball.velocity = Vec3::ZERO;
    let ball_before = game.ball.position;
    game.resolve_player_ball_collisions(Input::default());
    assert_eq!(game.possession, None);
    assert_eq!(game.ball.position, ball_before);

    game.possession = Some(Possession {
        side: Side::Home,
        player_id: 9,
    });
    game.sync_possession_ball();
    assert_eq!(game.possession, None);
    game.assign_restart_possession(Side::Home, ball_before, RestartKind::DirectFreeKick);
    assert_ne!(game.possession.expect("active restart taker").player_id, 9);
}

#[test]
fn direct_free_kick_releases_after_countdown_and_tackle_state_is_hashed() {
    let mut game = live_match(2102, quick()).expect("valid settings");
    let carrier = Possession {
        side: Side::Away,
        player_id: 9,
    };
    game.controlled_player = 9;
    game.home[9].position = Vec3::ZERO;
    game.home[9].velocity = Vec3::ZERO;
    game.away[9].position = Vec3::new(-1.15, 0.0, 0.0);
    game.away[9].velocity = Vec3::ZERO;
    game.possession = Some(carrier);
    game.ball.position = Vec3::new(-1.73, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    game.step(Input {
        slide_tackle: true,
        ..Input::default()
    })
    .expect("award direct free kick");
    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default())
            .expect("finish direct-free-kick countdown");
    }
    assert!(game.restart.is_none());
    assert!(game.pending_restart.is_some());
    game.step(Input::default())
        .expect("Away AI releases the direct free kick");
    assert!(game.pending_restart.is_none());
    assert!(game.ball.velocity.length() > 20.0);
    assert_eq!(game.stats.direct_free_kicks, 1);

    let mut changed = game.clone();
    changed.tackle_latched = true;
    assert_ne!(changed.state_hash(), game.state_hash());
    let mut changed = game.clone();
    changed.slide_tackle_latched = true;
    assert_ne!(changed.state_hash(), game.state_hash());
    let mut changed = game.clone();
    changed.stats.home_fouls += 1;
    assert_ne!(changed.state_hash(), game.state_hash());
    let mut changed = game.clone();
    changed.home[9].yellow_cards = 0;
    assert_ne!(changed.state_hash(), game.state_hash());
    let mut changed = game.clone();
    changed.stats.home_yellow_cards = 0;
    assert_ne!(changed.state_hash(), game.state_hash());
}

#[test]
fn slide_tackle_inside_penalty_area_awards_and_releases_a_penalty_in_both_directions() {
    for (switched_ends, direction) in [(false, -1.0), (true, 1.0)] {
        let mut game = live_match(2103, quick()).expect("valid settings");
        game.switched_ends = switched_ends;
        let carrier = Possession {
            side: Side::Away,
            player_id: 9,
        };
        game.controlled_player = 9;
        game.home[9].position = Vec3::new(direction * 38.0, 0.0, 0.0);
        game.home[9].velocity = Vec3::ZERO;
        game.away[9].position = Vec3::new(direction * 39.2, 0.0, 0.0);
        game.away[9].velocity = Vec3::ZERO;
        game.possession = Some(carrier);
        game.ball.position = Vec3::new(direction * 39.78, 0.0, game.ball.radius);
        game.ball.velocity = Vec3::ZERO;

        let slide = Input {
            slide_tackle: true,
            ..Input::default()
        };
        let mut twin = game.clone();
        game.step(slide).expect("call in-box slide-tackle foul");
        twin.step(slide)
            .expect("repeat the in-box slide-tackle foul");
        assert_eq!(game.state_hash(), twin.state_hash());

        let restart = game.restart.expect("penalty countdown");
        assert_eq!(restart.kind, RestartKind::Penalty);
        assert_eq!(restart.awarded_to, Side::Away);
        assert_eq!(
            restart.position,
            Vec3::new(direction * 41.5, 0.0, game.ball.radius)
        );
        assert_eq!(game.stats.home_fouls, 1);
        assert_eq!(game.stats.away_fouls, 0);
        assert_eq!(game.stats.penalties, 1);
        assert_eq!(game.stats.direct_free_kicks, 0);
        assert_eq!(game.possession, None);

        for _ in 0..RESTART_PAUSE_TICKS {
            game.step(Input::default())
                .expect("finish penalty countdown");
        }
        assert!(game.restart.is_none());
        assert!(game.pending_restart.is_some());
        game.step(Input::default())
            .expect("Away AI releases the penalty");
        assert!(game.pending_restart.is_none());
        assert_eq!(game.last_touch, Some(carrier));
        assert_eq!(game.ball.velocity.x.signum(), direction);
        assert!(game.ball.velocity.x.abs() > 26.0);

        let mut changed = game.clone();
        changed.stats.penalties += 1;
        assert_ne!(changed.state_hash(), game.state_hash());
    }
}

#[test]
fn away_ai_penalty_targets_the_side_opposite_the_goalkeeper_for_both_ends() {
    let keeper_cases = [(1.5, -1.0), (-1.5, 1.0), (0.0, 1.0)];
    let mut seed = 2310;
    for switched_ends in [false, true] {
        for (goalkeeper_y, expected_lateral_sign) in keeper_cases {
            let mut game = live_match(seed, quick()).expect("valid settings");
            seed += 1;
            game.switched_ends = switched_ends;
            let attack_sign = game.attacking_sign(Side::Away);
            let field_half_length = game.settings.field_length * 0.5;
            let penalty_spot = Vec3::new(
                attack_sign * (field_half_length - 11.0),
                0.0,
                game.ball.radius,
            );
            game.home[0].position = Vec3::new(-attack_sign * field_half_length, goalkeeper_y, 0.0);
            let taker = Possession {
                side: Side::Away,
                player_id: 9,
            };
            game.away[taker.player_id].position =
                Vec3::new(penalty_spot.x - attack_sign * 0.58, 0.0, 0.0);
            game.pending_restart = Some(RestartState {
                kind: RestartKind::Penalty,
                awarded_to: Side::Away,
                position: penalty_spot,
                ticks_remaining: 0,
            });
            game.possession = Some(taker);
            game.last_touch = Some(taker);
            game.ball.position = penalty_spot;
            game.restart_release_latched = false;
            let mut twin = game.clone();

            game.step(Input::default())
                .expect("Away AI releases the penalty");
            twin.step(Input {
                movement: Vec3::Y,
                ..Input::default()
            })
            .expect("Away AI ignores Home aim input");

            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.last_touch, Some(taker));
            assert!(game.possession.is_none());
            let expected_ticks = (0.18 / game.settings.fixed_dt).ceil() as u16;
            let defending_side = Side::Home;
            assert_eq!(
                game.goalkeeper_dive_reaction_ticks[defending_side.index()],
                Some(expected_ticks)
            );
            assert_eq!(
                game.goalkeeper_dive_reaction_ticks[Side::Away.index()],
                None
            );
            let mut without_response = game.clone();
            without_response.goalkeeper_dive_reaction_ticks = [None; 2];
            assert_ne!(game.state_hash(), without_response.state_hash());
            assert!(game.ball.velocity.x * attack_sign > 0.0);
            assert_eq!(game.ball.velocity.y.signum(), expected_lateral_sign);
            assert!((game.ball.velocity.z - 1.5).abs() < 1.0e-6);
            let horizontal_speed =
                Vec3::new(game.ball.velocity.x, game.ball.velocity.y, 0.0).length();
            assert!((horizontal_speed - 27.0).abs() < 1.0e-4);
        }
    }
}

#[test]
fn home_penalty_kick_keeps_manual_lateral_aim() {
    for (aim_sign, expected_lateral_sign) in [(-1.0, -1.0), (1.0, 1.0)] {
        let mut game = live_match(2320, quick()).expect("valid settings");
        let attack_sign = game.attacking_sign(Side::Home);
        let field_half_length = game.settings.field_length * 0.5;
        let penalty_spot = Vec3::new(
            attack_sign * (field_half_length - 11.0),
            0.0,
            game.ball.radius,
        );
        let taker = Possession {
            side: Side::Home,
            player_id: game.home[game.controlled_player].id,
        };
        game.home[taker.player_id].position =
            Vec3::new(penalty_spot.x - attack_sign * 0.58, 0.0, 0.0);
        game.pending_restart = Some(RestartState {
            kind: RestartKind::Penalty,
            awarded_to: Side::Home,
            position: penalty_spot,
            ticks_remaining: 0,
        });
        game.possession = Some(taker);
        game.last_touch = Some(taker);
        game.ball.position = penalty_spot;
        game.restart_release_latched = false;

        game.step(Input {
            movement: Vec3::Y * aim_sign,
            restart_release: true,
            ..Input::default()
        })
        .expect("Home releases the manually aimed penalty");

        assert!(game.ball.velocity.x * attack_sign > 0.0);
        assert_eq!(game.ball.velocity.y.signum(), expected_lateral_sign);
        assert_eq!(game.last_touch, Some(taker));
        let expected_ticks = (0.18 / game.settings.fixed_dt).ceil() as u16;
        assert_eq!(
            game.goalkeeper_dive_reaction_ticks[Side::Away.index()],
            Some(expected_ticks)
        );
        assert_eq!(
            game.goalkeeper_dive_reaction_ticks[Side::Home.index()],
            None
        );
    }
}

fn prepare_pending_penalty(game: &mut Match, awarded_to: Side) -> Possession {
    let attack_sign = game.attacking_sign(awarded_to);
    let penalty_spot = Vec3::new(
        attack_sign * (game.settings.field_length * 0.5 - 11.0),
        0.0,
        game.ball.radius,
    );
    let taker = Possession {
        side: awarded_to,
        player_id: 9,
    };
    if awarded_to == Side::Home {
        game.controlled_player = taker.player_id;
    }
    let team = if awarded_to == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    team[taker.player_id].position = Vec3::new(penalty_spot.x - attack_sign * 0.58, 0.0, 0.0);
    game.pending_restart = Some(RestartState {
        kind: RestartKind::Penalty,
        awarded_to,
        position: penalty_spot,
        ticks_remaining: 0,
    });
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.ball.position = penalty_spot;
    game.ball.velocity = Vec3::ZERO;
    game.restart_release_latched = false;
    taker
}

#[test]
fn penalty_release_arms_only_the_defending_keeper_for_both_sides_and_ends() {
    let mut case_index = 0;
    for awarded_to in [Side::Home, Side::Away] {
        for switched_ends in [false, true] {
            let mut game = live_match(2400 + case_index, quick()).expect("valid settings");
            case_index += 1;
            game.switched_ends = switched_ends;
            let taker = prepare_pending_penalty(&mut game, awarded_to);
            let input = if awarded_to == Side::Home {
                Input {
                    restart_release: true,
                    ..Input::default()
                }
            } else {
                Input::default()
            };
            let mut twin = game.clone();

            game.step(input).expect("release penalty");
            twin.step(input).expect("repeat penalty release");

            let defending_side = awarded_to.opponent();
            let expected_ticks = (0.18 / game.settings.fixed_dt).ceil() as u16;
            assert_eq!(game.state_hash(), twin.state_hash());
            assert_eq!(game.pending_restart, None);
            assert_eq!(game.last_touch, Some(taker));
            assert_eq!(
                game.goalkeeper_dive_reaction_ticks[defending_side.index()],
                Some(expected_ticks)
            );
            assert_eq!(
                game.goalkeeper_dive_reaction_ticks[awarded_to.index()],
                None
            );
            let mut without_response = game.clone();
            without_response.goalkeeper_dive_reaction_ticks = [None; 2];
            assert_ne!(game.state_hash(), without_response.state_hash());
        }
    }
}

#[test]
fn penalty_goalkeeper_response_counts_down_then_saves_on_target_and_clears_off_target() {
    let mut game = live_match(2410, quick()).expect("valid settings");
    let awarded_to = Side::Home;
    let defending_side = awarded_to.opponent();
    let taker = prepare_pending_penalty(&mut game, awarded_to);
    game.step(Input {
        restart_release: true,
        ..Input::default()
    })
    .expect("release penalty");
    let expected_ticks = (0.18 / game.settings.fixed_dt).ceil() as u16;
    assert_eq!(
        game.goalkeeper_dive_reaction_ticks[defending_side.index()],
        Some(expected_ticks)
    );

    let mut off_target = game.clone();
    let goal_direction = -game.attacking_sign(defending_side);
    let goal_line_x = goal_direction * game.settings.field_length * 0.5;
    let keeper_position = Vec3::new(goal_line_x - goal_direction, 0.0, 0.0);
    game.away[0].position = keeper_position;
    game.away[0].velocity = Vec3::ZERO;
    game.ball.position = Vec3::new(keeper_position.x - goal_direction * 5.0, 0.0, 0.6);
    game.ball.velocity = Vec3::new(goal_direction * 9.0, 0.0, 4.2);
    game.ball.spin = Vec3::ZERO;

    for remaining in (0..expected_ticks).rev() {
        let previous_position = game.ball.position;
        game.update_ball(game.settings.fixed_dt, previous_position, Input::default());
        assert_eq!(
            game.goalkeeper_dive_reaction_ticks[defending_side.index()],
            Some(remaining)
        );
    }

    game.ball.position = keeper_position - Vec3::X * (goal_direction * 0.1) + Vec3::Z * 1.2;
    game.ball.velocity = Vec3::X * (goal_direction * 24.0);
    game.ball.spin = Vec3::ZERO;
    let previous_position = game.ball.position;
    game.update_ball(game.settings.fixed_dt, previous_position, Input::default());
    assert_eq!(
        game.last_touch,
        Some(Possession {
            side: defending_side,
            player_id: 0
        })
    );
    assert_eq!(game.stats.away_saves, 1);
    assert_eq!(game.stats.home_saves, 0);
    assert_eq!(game.goalkeeper_dive_reaction_ticks, [None; 2]);

    off_target.ball.position = Vec3::new(goal_line_x - goal_direction * 8.0, 0.0, 1.0);
    off_target.ball.velocity = Vec3::X * (-goal_direction * 24.0);
    let previous_position = off_target.ball.position;
    off_target.update_ball(
        off_target.settings.fixed_dt,
        previous_position,
        Input::default(),
    );
    assert_eq!(
        off_target.goalkeeper_dive_reaction_ticks[defending_side.index()],
        None
    );
    assert_eq!(off_target.last_touch, Some(taker));
}

#[test]
fn non_penalty_restart_releases_do_not_arm_goalkeeper_dive_response() {
    let kinds = [
        RestartKind::ThrowIn,
        RestartKind::Corner,
        RestartKind::GoalKick,
        RestartKind::IndirectFreeKick,
        RestartKind::DirectFreeKick,
    ];
    for (index, kind) in kinds.into_iter().enumerate() {
        let mut game = live_match(2420 + index as u64, quick()).expect("valid settings");
        let half_length = game.settings.field_length * 0.5;
        let half_width = game.settings.field_width * 0.5;
        let position = match kind {
            RestartKind::ThrowIn => Vec3::new(0.0, half_width, game.ball.radius),
            RestartKind::Corner => Vec3::new(half_length, half_width, game.ball.radius),
            RestartKind::GoalKick => Vec3::new(-half_length + 5.0, 0.0, game.ball.radius),
            RestartKind::IndirectFreeKick | RestartKind::DirectFreeKick => {
                Vec3::new(0.0, 0.0, game.ball.radius)
            }
            RestartKind::KickOff | RestartKind::Penalty => unreachable!(),
        };
        let taker = Possession {
            side: Side::Home,
            player_id: 9,
        };
        game.home[taker.player_id].position = position;
        for opponent in &mut game.away {
            opponent.sent_off = true;
        }
        game.pending_restart = Some(RestartState {
            kind,
            awarded_to: Side::Home,
            position,
            ticks_remaining: 0,
        });
        game.possession = Some(taker);
        game.last_touch = Some(taker);
        game.ball.position = position;
        game.restart_release_latched = false;

        game.step(Input {
            restart_release: true,
            ..Input::default()
        })
        .expect("release non-penalty restart");

        assert_eq!(game.pending_restart, None, "{kind:?} released");
        assert_eq!(
            game.goalkeeper_dive_reaction_ticks, [None; 2],
            "{kind:?} does not arm a keeper response"
        );
    }
}

#[test]
fn penalty_goalkeeper_stays_on_goal_line_through_setup_for_both_sides_and_ends() {
    for (side_index, awarded_to) in [Side::Home, Side::Away].into_iter().enumerate() {
        for (end_index, switched_ends) in [false, true].into_iter().enumerate() {
            let mut game = live_match(2110 + (side_index * 2 + end_index) as u64, quick())
                .expect("valid settings");
            game.switched_ends = switched_ends;
            let defending_side = awarded_to.opponent();
            let goalkeeper = if defending_side == Side::Home {
                &mut game.home[0]
            } else {
                &mut game.away[0]
            };
            goalkeeper.position = Vec3::new(0.0, 8.0, 0.0);
            goalkeeper.velocity = Vec3::new(2.0, 1.0, 0.0);

            let attack_sign = game.attacking_sign(awarded_to);
            let field_half_length = game.settings.field_length * 0.5;
            let penalty_spot = Vec3::new(
                attack_sign * (field_half_length - 11.0),
                0.0,
                game.ball.radius,
            );
            for player in game.home.iter_mut().chain(game.away.iter_mut()) {
                player.position = Vec3::new(penalty_spot.x + attack_sign * 2.0, 0.0, 0.0);
                player.velocity = Vec3::ZERO;
            }
            let awarded_team = if awarded_to == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            awarded_team[9].position = Vec3::new(penalty_spot.x - attack_sign * 0.58, 0.0, 0.0);
            game.start_dead_ball_restart(
                RestartKind::Penalty,
                awarded_to,
                penalty_spot,
                Input::default(),
            );
            assert_penalty_setup_players_legal(&game, awarded_to);

            let goal_line_x = -attack_sign * field_half_length;
            let lateral_limit = game.settings.goal_width * 0.5 - 0.5;
            let goalkeeper_position = if defending_side == Side::Home {
                game.home[0].position
            } else {
                game.away[0].position
            };
            assert_eq!(goalkeeper_position.x, goal_line_x);
            assert!(goalkeeper_position.y.abs() <= lateral_limit);

            let mut twin = game.clone();
            for _ in 0..RESTART_PAUSE_TICKS {
                game.step(Input::default()).expect("advance penalty setup");
                twin.step(Input::default()).expect("repeat penalty setup");
                assert_eq!(game.state_hash(), twin.state_hash());
                assert_penalty_setup_players_legal(&game, awarded_to);
                let goalkeeper_position = if defending_side == Side::Home {
                    game.home[0].position
                } else {
                    game.away[0].position
                };
                assert!((goalkeeper_position.x - goal_line_x).abs() < 1.0e-5);
                assert!(goalkeeper_position.y.abs() <= lateral_limit + 1.0e-5);
            }
            assert!(game.restart.is_none());
            assert!(game.pending_restart.is_some());
            assert_penalty_setup_players_legal(&game, awarded_to);
            let penalty_taker = game.possession.expect("assigned penalty taker");
            assert_eq!(penalty_taker.side, awarded_to);
            let taker_team = if awarded_to == Side::Home {
                &game.home
            } else {
                &game.away
            };
            let taker_position = taker_team
                .iter()
                .find(|player| player.id == penalty_taker.player_id)
                .expect("active assigned penalty taker")
                .position;
            assert_eq!(
                taker_position,
                Vec3::new(penalty_spot.x - attack_sign * 0.58, 0.0, 0.0),
                "the assigned kicker remains behind the penalty mark"
            );

            if awarded_to == Side::Home {
                for _ in 0..3 {
                    game.step(Input::default())
                        .expect("wait for Home penalty release");
                    twin.step(Input::default())
                        .expect("repeat waiting for Home penalty release");
                    assert_eq!(game.state_hash(), twin.state_hash());
                    assert_penalty_setup_players_legal(&game, awarded_to);
                    let goalkeeper_position = if defending_side == Side::Home {
                        game.home[0].position
                    } else {
                        game.away[0].position
                    };
                    assert!((goalkeeper_position.x - goal_line_x).abs() < 1.0e-5);
                }
            }
        }
    }
}

fn released_home_restart(seed: u64, kind: RestartKind) -> (Match, Possession) {
    let mut game = live_match(seed, quick()).expect("valid settings");
    let taker = Possession {
        side: Side::Home,
        player_id: game.home[game.controlled_player].id,
    };
    let position = if kind == RestartKind::ThrowIn {
        Vec3::new(0.0, game.settings.field_width * 0.5, game.ball.radius)
    } else {
        Vec3::new(0.0, 0.0, game.ball.radius)
    };
    if kind == RestartKind::ThrowIn {
        game.home[taker.player_id].position = Vec3::new(position.x, position.y, 0.0);
    }
    let restart = RestartState {
        kind,
        awarded_to: taker.side,
        position,
        ticks_remaining: 0,
    };
    game.pending_restart = Some(restart);
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.restart_release_latched = false;
    game.step(Input {
        restart_release: true,
        ..Input::default()
    })
    .expect("release throw-in");
    assert_eq!(game.restart_taker, Some(taker));
    game.steps = game.steps.saturating_add(1);
    (game, taker)
}

fn released_indirect_free_kick_by_side(
    seed: u64,
    side: Side,
    switched_ends: bool,
) -> (Match, Possession) {
    let mut game = live_match(seed, quick()).expect("valid settings");
    game.switched_ends = switched_ends;
    let player_id = if side == Side::Home {
        game.home[game.controlled_player].id
    } else {
        6
    };
    let taker = Possession { side, player_id };
    let position = Vec3::new(0.0, 0.0, game.ball.radius);
    let restart = RestartState {
        kind: RestartKind::IndirectFreeKick,
        awarded_to: side,
        position,
        ticks_remaining: 0,
    };
    game.pending_restart = Some(restart);
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.restart_release_latched = false;
    game.step(Input {
        restart_release: true,
        ..Input::default()
    })
    .expect("release indirect free kick");
    assert_eq!(game.restart_taker, Some(taker));
    assert_eq!(game.indirect_free_kick_goal_restriction, Some(taker));
    game.steps = game.steps.saturating_add(1);
    (game, taker)
}

fn released_direct_free_kick_by_side(
    seed: u64,
    side: Side,
    switched_ends: bool,
) -> (Match, Possession) {
    let mut game = live_match(seed, quick()).expect("valid settings");
    game.switched_ends = switched_ends;
    let player_id = if side == Side::Home {
        game.home[game.controlled_player].id
    } else {
        6
    };
    let taker = Possession { side, player_id };
    let position = Vec3::new(0.0, 0.0, game.ball.radius);
    let restart = RestartState {
        kind: RestartKind::DirectFreeKick,
        awarded_to: side,
        position,
        ticks_remaining: 0,
    };
    game.pending_restart = Some(restart);
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.restart_release_latched = false;
    game.step(Input {
        restart_release: true,
        ..Input::default()
    })
    .expect("release direct free kick");
    assert_eq!(game.restart_taker, Some(taker));
    assert_eq!(game.direct_free_kick_own_goal_restriction, Some(taker));
    game.steps = game.steps.saturating_add(1);
    (game, taker)
}

fn released_goal_kick_by_side(seed: u64, side: Side, switched_ends: bool) -> (Match, Possession) {
    let mut game = live_match(seed, quick()).expect("valid settings");
    game.switched_ends = switched_ends;
    let player_id = if side == Side::Home {
        game.home[game.controlled_player].id
    } else {
        6
    };
    let taker = Possession { side, player_id };
    let field_x = game.settings.field_length * 0.5;
    let position = Vec3::new(
        -game.attacking_sign(side) * (field_x - 5.5),
        0.0,
        game.ball.radius,
    );
    let restart = RestartState {
        kind: RestartKind::GoalKick,
        awarded_to: side,
        position,
        ticks_remaining: 0,
    };
    game.pending_restart = Some(restart);
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.restart_release_latched = false;
    game.step(Input {
        restart_release: true,
        ..Input::default()
    })
    .expect("release goal kick");
    assert_eq!(game.restart_taker, Some(taker));
    assert_eq!(game.goal_kick_own_goal_restriction, Some(taker));
    game.steps = game.steps.saturating_add(1);
    (game, taker)
}

fn pending_goal_kick_by_side(
    seed: u64,
    side: Side,
    switched_ends: bool,
) -> (Match, Possession, Vec3) {
    let mut game = live_match(seed, quick()).expect("valid settings");
    game.switched_ends = switched_ends;
    let goal_direction = -game.attacking_sign(side);
    let goal_line_x = goal_direction * game.settings.field_length * 0.5;
    let restart_position = Vec3::new(goal_line_x - goal_direction * 5.5, 0.0, game.ball.radius);
    game.start_dead_ball_restart(
        RestartKind::GoalKick,
        side,
        restart_position,
        Input::default(),
    );
    game.restart
        .as_mut()
        .expect("goal-kick setup starts")
        .ticks_remaining = 1;
    game.step(Input::default()).expect("finish goal-kick setup");
    assert_eq!(
        game.pending_restart.expect("goal kick awaits release").kind,
        RestartKind::GoalKick
    );

    let taker = Possession { side, player_id: 6 };
    let taker_position = Vec3::new(
        restart_position.x - game.attacking_sign(side) * 0.58,
        restart_position.y,
        0.0,
    );
    let team_index = if side == Side::Home {
        game.home
            .iter()
            .position(|player| player.id == taker.player_id)
    } else {
        game.away
            .iter()
            .position(|player| player.id == taker.player_id)
    }
    .expect("selected test taker exists");
    let team = if side == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    let taker_player = team
        .iter_mut()
        .find(|player| player.id == taker.player_id)
        .expect("selected test taker exists");
    taker_player.position = taker_position;
    taker_player.velocity = Vec3::ZERO;
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.ball.position = restart_position;
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
    if side == Side::Home {
        game.controlled_player = team_index;
    }
    (game, taker, restart_position)
}

fn released_kickoff_by_side(seed: u64, side: Side, switched_ends: bool) -> (Match, Possession) {
    let mut game = live_match(seed, quick()).expect("valid settings");
    game.switched_ends = switched_ends;
    game.start_kickoff(side, Input::default());
    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default())
            .expect("complete kickoff countdown");
    }
    let taker = game.kickoff_taker.expect("kickoff taker tracked");
    assert_eq!(taker.side, side);
    assert_eq!(game.possession, Some(taker));
    assert!(!game.record_live_ball_touch(taker, Input::default()));
    assert_eq!(game.kickoff_own_goal_restriction, Some(taker));
    game.possession = None;
    game.steps = game.steps.saturating_add(1);
    (game, taker)
}

fn released_corner_by_side(seed: u64, side: Side, switched_ends: bool) -> (Match, Possession) {
    let mut game = live_match(seed, quick()).expect("valid settings");
    game.switched_ends = switched_ends;
    let player_id = if side == Side::Home {
        game.home[game.controlled_player].id
    } else {
        6
    };
    let taker = Possession { side, player_id };
    let position = Vec3::new(
        game.attacking_sign(side) * game.settings.field_length * 0.5,
        game.settings.field_width * 0.5,
        game.ball.radius,
    );
    let restart = RestartState {
        kind: RestartKind::Corner,
        awarded_to: side,
        position,
        ticks_remaining: 0,
    };
    game.pending_restart = Some(restart);
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.restart_release_latched = false;
    game.step(Input {
        restart_release: true,
        ..Input::default()
    })
    .expect("release corner kick");
    assert_eq!(game.restart_taker, Some(taker));
    assert_eq!(game.corner_own_goal_restriction, Some(taker));
    game.steps = game.steps.saturating_add(1);
    (game, taker)
}

fn released_throw_in_by_side(seed: u64, side: Side) -> (Match, Possession) {
    let mut game = live_match(seed, quick()).expect("valid settings");
    let player_id = if side == Side::Home {
        game.home[game.controlled_player].id
    } else {
        6
    };
    let taker = Possession { side, player_id };
    let position = Vec3::new(0.0, game.settings.field_width * 0.5, game.ball.radius);
    let players = if side == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    if let Some(player) = players.iter_mut().find(|player| player.id == player_id) {
        player.position = Vec3::new(position.x, position.y, 0.0);
    }
    let restart = RestartState {
        kind: RestartKind::ThrowIn,
        awarded_to: side,
        position,
        ticks_remaining: 0,
    };
    game.pending_restart = Some(restart);
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.restart_release_latched = false;
    game.step(Input {
        restart_release: true,
        ..Input::default()
    })
    .expect("release throw-in for either side");
    assert_eq!(game.restart_taker, Some(taker));
    assert_eq!(game.throw_in_handling_restriction, Some(taker));
    game.steps = game.steps.saturating_add(1);
    (game, taker)
}

fn stage_goalkeeper_claim(game: &mut Match, side: Side, ball_height: f32) {
    let goal_direction = -game.attacking_sign(side);
    let goal_line_x = goal_direction * game.settings.field_length * 0.5;
    let ball_position = Vec3::new(goal_line_x - goal_direction * 8.0, 0.0, ball_height);
    for player in game.home.iter_mut().chain(game.away.iter_mut()) {
        player.position = Vec3::new(0.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    let keeper_team = if side == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    keeper_team[0].position = Vec3::new(ball_position.x + goal_direction, 0.0, 0.0);
    game.ball.position = ball_position;
    game.ball.velocity = Vec3::ZERO;
    game.possession = None;
    game.pending_pass = None;
}

fn isolate_restart_taker(game: &mut Match, taker: Possession) {
    for player in game.home.iter_mut().chain(game.away.iter_mut()) {
        if player.side == taker.side && player.id == taker.player_id {
            player.position = Vec3::ZERO;
        } else {
            player.position = Vec3::new(25.0 + player.id as f32, 25.0, 0.0);
        }
        player.velocity = Vec3::ZERO;
    }
}

#[test]
fn restart_taker_double_touch_on_control_awards_deterministic_indirect_free_kick() {
    let restart_kinds = [
        RestartKind::ThrowIn,
        RestartKind::Corner,
        RestartKind::GoalKick,
        RestartKind::IndirectFreeKick,
        RestartKind::DirectFreeKick,
        RestartKind::Penalty,
    ];
    for (index, kind) in restart_kinds.into_iter().enumerate() {
        let (mut game, taker) = released_home_restart(3100 + index as u64, kind);
        isolate_restart_taker(&mut game, taker);
        game.ball.position = Vec3::new(0.5, 0.0, game.ball.radius);
        game.ball.velocity = Vec3::ZERO;
        let mut twin = game.clone();

        game.resolve_player_ball_collisions(Input::default());
        twin.resolve_player_ball_collisions(Input::default());

        assert_eq!(game.state_hash(), twin.state_hash());
        let restart = game.restart.expect("double-touch indirect free kick");
        assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
        assert_eq!(restart.awarded_to, taker.side.opponent());
        assert_eq!(restart.position, Vec3::new(0.5, 0.0, game.ball.radius));
        assert_eq!(game.stats.indirect_free_kicks, 1);
        assert_eq!(game.possession, None);
        assert_eq!(game.restart_taker, None);
    }
}

#[test]
fn restart_taker_double_touch_on_physical_deflection_awards_indirect_free_kick() {
    for (index, kind) in [
        RestartKind::ThrowIn,
        RestartKind::Corner,
        RestartKind::GoalKick,
    ]
    .into_iter()
    .enumerate()
    {
        let (mut game, taker) = released_home_restart(3110 + index as u64, kind);
        isolate_restart_taker(&mut game, taker);
        game.ball.position = Vec3::new(0.2, 0.0, 0.2);
        game.ball.velocity = Vec3::new(20.0, 0.0, 0.0);

        game.resolve_player_ball_collisions(Input::default());

        let restart = game.restart.expect("deflection double-touch whistle");
        assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
        assert_eq!(restart.awarded_to, taker.side.opponent());
        assert_eq!(game.stats.indirect_free_kicks, 1);
    }
}

#[test]
fn restart_taker_can_play_again_after_another_player_touches_the_ball() {
    let (mut game, taker) = released_home_restart(3120, RestartKind::DirectFreeKick);
    isolate_restart_taker(&mut game, taker);
    let first_player = Possession {
        side: Side::Away,
        player_id: 2,
    };
    game.away[first_player.player_id].position = Vec3::new(1.0, 0.0, 0.0);
    game.ball.position = Vec3::new(1.4, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;

    game.resolve_player_ball_collisions(Input::default());

    assert_eq!(game.possession, Some(first_player));
    assert_eq!(game.restart_taker, None);
    assert!(game.restart.is_none());

    game.possession = None;
    game.away[first_player.player_id].position = Vec3::new(30.0, 30.0, 0.0);
    game.ball.position = Vec3::new(0.5, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.resolve_player_ball_collisions(Input::default());

    assert_eq!(game.possession, Some(taker));
    assert!(game.restart.is_none());
    assert_eq!(game.stats.indirect_free_kicks, 0);
}

#[test]
fn event_timed_kick_by_restart_taker_is_also_a_double_touch() {
    let (mut game, taker) = released_home_restart(3121, RestartKind::ThrowIn);
    isolate_restart_taker(&mut game, taker);
    game.controlled_player = taker.player_id;
    game.pending_pass = Some(PassOrigin {
        side: taker.side,
        player_id: taker.player_id,
    });
    game.ball.position = Vec3::new(0.8, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    let contact_steps = kick_contact_steps(&game);
    let mut twin = game.clone();

    for _ in 0..contact_steps {
        let input = Input {
            pass: true,
            ..Input::default()
        };
        game.step(input).expect("advance thrower kick to contact");
        twin.step(input)
            .expect("advance deterministic thrower kick to contact");
        if game.restart.is_some() {
            break;
        }
    }

    let restart = game.restart.expect("event-timed second-touch whistle");
    assert_eq!(game.state_hash(), twin.state_hash());
    assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
    assert_eq!(restart.awarded_to, taker.side.opponent());
    assert_eq!(game.stats.indirect_free_kicks, 1);
}

#[test]
fn kickoff_kicker_double_touch_is_whistled_and_hashed_deterministically() {
    let mut game = super::Match::new(3122, quick()).expect("valid settings");
    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default())
            .expect("complete kickoff countdown");
    }
    let taker = game.possession.expect("kickoff taker receives the ball");
    assert_eq!(game.kickoff_taker, Some(taker));
    let mut changed = game.clone();
    changed.kickoff_taker = None;
    assert_ne!(changed.state_hash(), game.state_hash());

    let contact_steps = kick_contact_steps(&game);
    let mut twin = game.clone();
    for _ in 0..contact_steps {
        let input = Input {
            pass: true,
            ..Input::default()
        };
        game.step(input)
            .expect("advance kickoff pass to ball contact");
        twin.step(input)
            .expect("advance deterministic kickoff pass to contact");
        assert_eq!(game.state_hash(), twin.state_hash());
    }
    assert_eq!(game.kickoff_taker, None);
    assert_eq!(game.restart_taker, Some(taker));
    assert_eq!(game.kickoff_own_goal_restriction, Some(taker));
    let mut changed = game.clone();
    changed.restart_taker = None;
    assert_ne!(changed.state_hash(), game.state_hash());

    isolate_restart_taker(&mut game, taker);
    game.steps = game.steps.saturating_add(1);
    game.ball.position = Vec3::new(0.5, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    let mut twin = game.clone();
    game.resolve_player_ball_collisions(Input::default());
    twin.resolve_player_ball_collisions(Input::default());
    assert_eq!(game.state_hash(), twin.state_hash());
    let restart = game
        .restart
        .expect("kickoff double-touch indirect free kick");
    assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
    assert_eq!(restart.awarded_to, taker.side.opponent());
    assert_eq!(game.stats.indirect_free_kicks, 1);
}

#[test]
fn non_kickoff_restarts_add_bounded_hashed_stoppage_time() {
    let mut game = live_match(
        3205,
        Settings {
            half_seconds: 10.0,
            ..quick()
        },
    )
    .expect("valid settings");
    assert_eq!(game.stoppage_seconds, 0.0);

    let restart_position = game.ball.position;
    game.start_dead_ball_restart(
        RestartKind::DirectFreeKick,
        Side::Away,
        restart_position,
        Input::default(),
    );
    let pause_seconds = RESTART_PAUSE_TICKS as f32 * game.settings.fixed_dt;
    assert!((game.stoppage_seconds - pause_seconds).abs() < 1.0e-6);

    let twin = game.clone();
    assert_eq!(game.state_hash(), twin.state_hash());
    let mut changed = game.clone();
    changed.stoppage_seconds = 0.0;
    assert_ne!(game.state_hash(), changed.state_hash());

    game.record_stoppage_pause(u16::MAX);
    let maximum = game.settings.half_seconds * MAX_STOPPAGE_FRACTION;
    assert!((game.stoppage_seconds - maximum).abs() < 1.0e-6);
}

#[test]
fn stoppage_time_extends_period_and_resets_at_halftime() {
    let half_seconds = 0.25;
    let mut game = live_match(
        3206,
        Settings {
            half_seconds,
            ..quick()
        },
    )
    .expect("valid settings");
    let restart_position = Vec3::new(0.0, 0.0, game.ball.radius);
    game.start_dead_ball_restart(
        RestartKind::DirectFreeKick,
        Side::Away,
        restart_position,
        Input::default(),
    );
    let allowance = game.stoppage_seconds;
    let mut twin = game.clone();

    for _ in 0..RESTART_PAUSE_TICKS {
        game.step(Input::default()).expect("count down restart");
        twin.step(Input::default())
            .expect("count down deterministic twin restart");
        assert_eq!(game.half_time, 0.0);
        assert_eq!(game.state_hash(), twin.state_hash());
    }
    assert!(game.restart.is_none());

    game.step(Input::default())
        .expect("Away releases the restart automatically");
    twin.step(Input::default())
        .expect("deterministic twin releases the restart");
    assert_eq!(game.half_time, 0.0);
    assert_eq!(game.state_hash(), twin.state_hash());

    while game.phase == MatchPhase::FirstHalf {
        game.step(Input::default())
            .expect("play through added time");
        twin.step(Input::default())
            .expect("play through deterministic added time");
        assert_eq!(game.state_hash(), twin.state_hash());
    }
    assert_eq!(game.phase, MatchPhase::HalfTime);
    assert!((game.half_time - (half_seconds + allowance)).abs() < 1.0e-6);

    game.step(Input::default())
        .expect("start second half with a fresh stoppage budget");
    twin.step(Input::default())
        .expect("start deterministic second half");
    assert_eq!(game.phase, MatchPhase::SecondHalf);
    assert_eq!(game.half_time, 0.0);
    assert_eq!(game.stoppage_seconds, 0.0);
    assert_eq!(game.state_hash(), twin.state_hash());
}

#[test]
fn restart_taker_and_kickoff_taker_restrictions_participate_in_state_hash() {
    let base = live_match(3104, quick()).expect("valid settings");
    let mut restricted = base.clone();
    restricted.restart_taker = Some(Possession {
        side: Side::Away,
        player_id: 8,
    });

    assert_ne!(restricted.state_hash(), base.state_hash());

    let mut kickoff = base.clone();
    kickoff.kickoff_taker = Some(Possession {
        side: Side::Home,
        player_id: 9,
    });
    assert_ne!(kickoff.state_hash(), base.state_hash());

    let mut throw_in = base.clone();
    throw_in.throw_in_handling_restriction = Some(Possession {
        side: Side::Away,
        player_id: 6,
    });
    assert_ne!(throw_in.state_hash(), base.state_hash());
    let mut different_taker = throw_in.clone();
    different_taker.throw_in_handling_restriction = Some(Possession {
        side: Side::Away,
        player_id: 7,
    });
    assert_ne!(different_taker.state_hash(), throw_in.state_hash());
}

#[test]
fn direct_free_kick_keeps_attackers_one_meter_from_wall_through_countdown() {
    for awarded_to in [Side::Home, Side::Away] {
        for switched_ends in [false, true] {
            let mut game = live_match(2303, quick()).expect("valid settings");
            game.switched_ends = switched_ends;
            let restart_position = Vec3::new(-6.0, 4.0, game.ball.radius);
            let nominal_wall_center = Vec3::new(
                restart_position.x + game.attacking_sign(awarded_to) * 9.15,
                restart_position.y,
                0.0,
            );
            let attackers = if awarded_to == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            for player in attackers.iter_mut() {
                player.position = nominal_wall_center;
                player.velocity = Vec3::ZERO;
            }
            let defenders = if awarded_to == Side::Home {
                &mut game.away
            } else {
                &mut game.home
            };
            for player in defenders.iter_mut() {
                player.position = restart_position;
                player.velocity = Vec3::ZERO;
            }

            let mut twin = game.clone();
            game.start_dead_ball_restart(
                RestartKind::DirectFreeKick,
                awarded_to,
                restart_position,
                Input::default(),
            );
            twin.start_dead_ball_restart(
                RestartKind::DirectFreeKick,
                awarded_to,
                restart_position,
                Input::default(),
            );
            assert_eq!(game.state_hash(), twin.state_hash());

            let wall = staged_direct_free_kick_wall(&game, awarded_to);
            let attackers = if awarded_to == Side::Home {
                &game.home
            } else {
                &game.away
            };
            for player in attackers.iter().filter(|player| !player.sent_off) {
                let distance = planar_distance_to_wall(player.position, wall);
                assert!(
                    distance >= 1.0 - 1.0e-3,
                    "initial wall distance {distance}, side {awarded_to:?}, switched {switched_ends}"
                );
            }
            assert!(attackers
                .iter()
                .any(|player| { player.position.distance_squared(nominal_wall_center) > 0.25 }));

            let violation = (wall[0] + wall[1]) * 0.5;
            let attacker = if awarded_to == Side::Home {
                game.home.iter_mut().find(|player| !player.sent_off)
            } else {
                game.away.iter_mut().find(|player| !player.sent_off)
            }
            .expect("active attacker");
            attacker.position = violation;
            attacker.velocity = Vec3::ZERO;
            twin = game.clone();
            game.step(Input::default())
                .expect("re-enforce attacker-to-wall distance during countdown");
            twin.step(Input::default())
                .expect("replay deterministic wall-clearance placement");
            assert_eq!(game.state_hash(), twin.state_hash());

            let wall = staged_direct_free_kick_wall(&game, awarded_to);
            let attackers = if awarded_to == Side::Home {
                &game.home
            } else {
                &game.away
            };
            for player in attackers.iter().filter(|player| !player.sent_off) {
                let distance = planar_distance_to_wall(player.position, wall);
                assert!(
                    distance >= 1.0 - 1.0e-3,
                    "countdown wall distance {distance}, side {awarded_to:?}, switched {switched_ends}"
                );
            }
        }
    }
}

#[test]
fn direct_free_kick_does_not_stage_attackers_away_without_three_active_wall_players() {
    let mut game = live_match(2304, quick()).expect("valid settings");
    let restart_position = Vec3::new(-6.0, 4.0, game.ball.radius);
    let nominal_wall_center = Vec3::new(restart_position.x + 9.15, restart_position.y, 0.0);
    for player in &mut game.home {
        player.position = nominal_wall_center;
        player.velocity = Vec3::ZERO;
    }
    for player in &mut game.away {
        player.position = restart_position;
        player.velocity = Vec3::ZERO;
        if player.id == 1 {
            player.sent_off = true;
        }
    }

    game.start_dead_ball_restart(
        RestartKind::DirectFreeKick,
        Side::Home,
        restart_position,
        Input::default(),
    );

    assert!(game
        .home
        .iter()
        .all(|player| { player.position.distance_squared(nominal_wall_center) <= 1.0e-6 }));
}

#[test]
fn free_kick_opponents_are_kept_at_least_9_15m_away_through_countdown() {
    for kind in [RestartKind::DirectFreeKick, RestartKind::IndirectFreeKick] {
        for awarded_to in [Side::Home, Side::Away] {
            for switched_ends in [false, true] {
                let mut game = live_match(2301, quick()).expect("valid settings");
                game.switched_ends = switched_ends;
                let restart_position = Vec3::new(-6.0, 4.0, game.ball.radius);
                let opponents_side = awarded_to.opponent();
                let awarded_positions: Vec<_> = if awarded_to == Side::Home {
                    game.home.iter().map(|player| player.position).collect()
                } else {
                    game.away.iter().map(|player| player.position).collect()
                };
                let opponents = if opponents_side == Side::Home {
                    &mut game.home
                } else {
                    &mut game.away
                };
                for player in opponents.iter_mut() {
                    player.position = restart_position;
                    player.velocity = Vec3::ZERO;
                }
                let mut twin = game.clone();
                game.start_dead_ball_restart(kind, awarded_to, restart_position, Input::default());
                twin.start_dead_ball_restart(kind, awarded_to, restart_position, Input::default());
                assert_eq!(game.state_hash(), twin.state_hash());
                let restart = game.restart.expect("free-kick countdown");
                let opponents = if opponents_side == Side::Home {
                    &game.home
                } else {
                    &game.away
                };
                for player in opponents.iter().filter(|player| !player.sent_off) {
                    let delta = player.position - restart.position;
                    let distance = (delta.x * delta.x + delta.y * delta.y).sqrt();
                    assert!(
                        distance >= 9.15 - 1.0e-3,
                        "distance {distance}, kind {kind:?}, side {awarded_to:?}"
                    );
                }
                let current_awarded_positions: Vec<_> = if awarded_to == Side::Home {
                    game.home.iter().map(|player| player.position).collect()
                } else {
                    game.away.iter().map(|player| player.position).collect()
                };
                assert_eq!(current_awarded_positions, awarded_positions);

                let opponent_ten = if opponents_side == Side::Home {
                    &mut game.home[10]
                } else {
                    &mut game.away[10]
                };
                opponent_ten.position = restart_position;
                opponent_ten.velocity = Vec3::ZERO;
                let twin_opponent_ten = if opponents_side == Side::Home {
                    &mut twin.home[10]
                } else {
                    &mut twin.away[10]
                };
                twin_opponent_ten.position = restart_position;
                twin_opponent_ten.velocity = Vec3::ZERO;
                game.step(Input::default())
                    .expect("re-enforce free-kick distance during countdown");
                twin.step(Input::default())
                    .expect("replay deterministic free-kick placement");
                assert_eq!(game.state_hash(), twin.state_hash());
                let opponents = if opponents_side == Side::Home {
                    &game.home
                } else {
                    &game.away
                };
                for player in opponents.iter().filter(|player| !player.sent_off) {
                    let delta = player.position - restart.position;
                    let distance = (delta.x * delta.x + delta.y * delta.y).sqrt();
                    assert!(
                        distance >= 9.15 - 1.0e-3,
                        "countdown distance {distance}, kind {kind:?}, side {awarded_to:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn free_kick_inside_opponents_penalty_area_stages_them_outside_it() {
    for awarded_to in [Side::Home, Side::Away] {
        for switched_ends in [false, true] {
            let mut game = live_match(2302, quick()).expect("valid settings");
            game.switched_ends = switched_ends;
            let attack_sign = game.attacking_sign(awarded_to);
            let field_x = game.settings.field_length * 0.5;
            let opponent_goal_line_x = attack_sign * field_x;
            let restart_position = Vec3::new(attack_sign * (field_x - 6.0), 0.0, game.ball.radius);
            let opponents = if awarded_to == Side::Home {
                &mut game.away
            } else {
                &mut game.home
            };
            for player in opponents.iter_mut() {
                player.position = restart_position;
                player.velocity = Vec3::ZERO;
            }
            game.start_dead_ball_restart(
                RestartKind::IndirectFreeKick,
                awarded_to,
                restart_position,
                Input::default(),
            );
            let opponents = if awarded_to == Side::Home {
                &game.away
            } else {
                &game.home
            };
            for player in opponents.iter().filter(|player| !player.sent_off) {
                let delta = player.position - restart_position;
                let distance = (delta.x * delta.x + delta.y * delta.y).sqrt();
                assert!(distance >= 9.15 - 1.0e-3, "distance {distance}");
                let depth = (opponent_goal_line_x - player.position.x) * attack_sign;
                let in_penalty_area = (0.0..=PENALTY_AREA_DEPTH).contains(&depth)
                    && player.position.y.abs() <= PENALTY_AREA_HALF_WIDTH;
                assert!(
                    !in_penalty_area,
                    "opponent remained inside the penalty area"
                );
            }
        }
    }
}

fn staged_direct_free_kick_wall(game: &Match, awarded_to: Side) -> [Vec3; 3] {
    let defenders = if awarded_to == Side::Home {
        &game.away
    } else {
        &game.home
    };
    std::array::from_fn(|index| {
        defenders
            .iter()
            .find(|player| player.id == index + 1)
            .expect("staged wall player")
            .position
    })
}

fn planar_distance_to_wall(point: Vec3, wall: [Vec3; 3]) -> f32 {
    planar_point_to_segment_distance(point, wall[0], wall[1])
        .min(planar_point_to_segment_distance(point, wall[1], wall[2]))
}

fn planar_point_to_segment_distance(point: Vec3, start: Vec3, end: Vec3) -> f32 {
    let segment = Vec3::new(end.x - start.x, end.y - start.y, 0.0);
    let segment_length_squared = segment.length_squared();
    let projection = if segment_length_squared > 1.0e-6 {
        let offset = Vec3::new(point.x - start.x, point.y - start.y, 0.0);
        (offset.dot(segment) / segment_length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let closest = start + segment * projection;
    let offset = Vec3::new(point.x - closest.x, point.y - closest.y, 0.0);
    offset.length()
}

#[test]
fn direct_free_kick_wall_encroachment_at_release_awards_opponent_indirect_free_kick() {
    for awarded_to in [Side::Home, Side::Away] {
        for switched_ends in [false, true] {
            let (mut game, _taker, wall, _) =
                pending_direct_free_kick_with_modeled_wall(2310, awarded_to, switched_ends);
            let offence = (wall[0] + wall[1]) * 0.5;
            let attackers = if awarded_to == Side::Home {
                &mut game.home
            } else {
                &mut game.away
            };
            let offender = attackers
                .iter_mut()
                .find(|player| player.id == 6)
                .expect("active attacker");
            offender.position = offence;
            offender.velocity = Vec3::ZERO;

            let mut twin = game.clone();
            let release = if awarded_to == Side::Home {
                Input {
                    restart_release: true,
                    ..Input::default()
                }
            } else {
                Input::default()
            };
            game.step(release).expect("release direct free kick");
            twin.step(release)
                .expect("repeat deterministic direct-free-kick release");

            let restart = game.restart.expect("restart for the wall offence");
            assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
            assert_eq!(restart.awarded_to, awarded_to.opponent());
            assert_eq!(
                restart.position,
                Vec3::new(offence.x, offence.y, game.ball.radius)
            );
            assert_eq!(game.ball.position, restart.position);
            assert_eq!(game.stats.indirect_free_kicks, 1);
            assert_eq!(game.state_hash(), twin.state_hash());
        }
    }
}

#[test]
fn direct_free_kick_wall_distance_uses_a_strict_one_meter_boundary() {
    for distance in [1.0, 0.999] {
        let (mut game, taker, wall, _) =
            pending_direct_free_kick_with_modeled_wall(2311, Side::Home, false);
        let segment = wall[1] - wall[0];
        let normal = Vec3::new(-segment.y, segment.x, 0.0).normalize();
        let midpoint = (wall[0] + wall[1]) * 0.5;
        let attacker_position = midpoint + normal * distance;
        assert!((planar_distance_to_wall(attacker_position, wall) - distance).abs() < 1.0e-4);
        game.home
            .iter_mut()
            .find(|player| player.id == 6)
            .expect("active attacker")
            .position = attacker_position;

        game.step(Input {
            restart_release: true,
            ..Input::default()
        })
        .expect("release at wall-distance boundary");
        if distance < 1.0 {
            assert_eq!(
                game.restart.expect("inside one meter").kind,
                RestartKind::IndirectFreeKick
            );
        } else {
            assert!(game.restart.is_none(), "exactly one meter is legal");
            assert_eq!(game.direct_free_kick_own_goal_restriction, Some(taker));
        }
    }
}

#[test]
fn direct_free_kick_wall_violation_position_is_clamped_to_the_pitch() {
    let restart_position = Vec3::new(43.35, 0.0, 0.0);
    let (mut game, _, wall, _) =
        pending_direct_free_kick_at_position(2313, Side::Home, false, restart_position);
    let offence = Vec3::new(game.settings.field_length * 0.5 + 0.4, wall[1].y, 0.0);
    assert!(planar_distance_to_wall(offence, wall) < 1.0);
    game.home
        .iter_mut()
        .find(|player| player.id == 6)
        .expect("active attacker")
        .position = offence;

    game.step(Input {
        restart_release: true,
        ..Input::default()
    })
    .expect("release direct free kick with boundary encroachment");
    let restart = game.restart.expect("indirect free kick");
    assert_eq!(restart.kind, RestartKind::IndirectFreeKick);
    assert_eq!(
        restart.position,
        Vec3::new(
            game.settings.field_length * 0.5,
            wall[1].y,
            game.ball.radius
        )
    );
}

#[test]
fn direct_free_kick_wall_check_ignores_incomplete_walls_and_indirect_kicks() {
    for kind in [RestartKind::DirectFreeKick, RestartKind::IndirectFreeKick] {
        let (mut game, taker, wall, _) =
            pending_direct_free_kick_with_modeled_wall(2312, Side::Home, false);
        game.home
            .iter_mut()
            .find(|player| player.id == 6)
            .expect("active attacker")
            .position = (wall[0] + wall[1]) * 0.5;
        if kind == RestartKind::DirectFreeKick {
            game.away
                .iter_mut()
                .find(|player| player.id == 3)
                .expect("third wall player")
                .sent_off = true;
        } else {
            game.pending_restart.as_mut().expect("pending restart").kind = kind;
        }

        game.step(Input {
            restart_release: true,
            ..Input::default()
        })
        .expect("release without a complete direct-free-kick wall offence");
        assert!(game.restart.is_none());
        assert!(game.ball.velocity.length_squared() > 0.0);
        assert_eq!(game.stats.indirect_free_kicks, 0);
        if kind == RestartKind::DirectFreeKick {
            assert_eq!(game.direct_free_kick_own_goal_restriction, Some(taker));
        } else {
            assert_eq!(game.indirect_free_kick_goal_restriction, Some(taker));
        }
    }
}

fn pending_direct_free_kick_with_modeled_wall(
    seed: u64,
    awarded_to: Side,
    switched_ends: bool,
) -> (Match, Possession, [Vec3; 3], Vec3) {
    let restart_position = Vec3::new(-6.0, 4.0, 0.0);
    pending_direct_free_kick_at_position(seed, awarded_to, switched_ends, restart_position)
}

fn stage_goalkeeper_distribution_catch(
    game: &mut Match,
    side: Side,
    switched_ends: bool,
    height: f32,
) -> Possession {
    game.switched_ends = switched_ends;
    for player in game.home.iter_mut().chain(game.away.iter_mut()) {
        player.position = Vec3::new(0.0, 30.0, 0.0);
        player.velocity = Vec3::ZERO;
    }
    let attack_sign = game.attacking_sign(side);
    let goal_line_x = -attack_sign * game.settings.field_length * 0.5;
    let keeper_position = Vec3::new(goal_line_x + attack_sign, 0.0, 0.0);
    let keeper_team = if side == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    keeper_team[0].position = keeper_position;
    game.ball.position = keeper_position + Vec3::new(attack_sign * 0.95, 0.0, height);
    game.ball.velocity = Vec3::ZERO;
    game.ball.spin = Vec3::ZERO;
    game.possession = None;
    game.last_touch = None;
    game.pending_pass = None;

    game.resolve_player_ball_collisions(Input::default());

    let owner = Possession { side, player_id: 0 };
    assert_eq!(game.possession, Some(owner));
    assert_eq!(game.goalkeeper_hand_control_ticks, Some(0));
    assert!((game.ball.position.z - 1.6).abs() < 1.0e-6);
    owner
}

fn stage_goalkeeper_distribution_pass_options(
    game: &mut Match,
    side: Side,
) -> (Possession, Possession) {
    let attack_sign = game.attacking_sign(side);
    let attackers = if side == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    for player in attackers.iter_mut() {
        player.sent_off = true;
        player.velocity = Vec3::ZERO;
    }
    attackers[0].sent_off = false;
    attackers[7].sent_off = false;
    attackers[8].sent_off = false;
    attackers[7].position = Vec3::new(20.0 * attack_sign, -8.0, 0.0);
    attackers[8].position = Vec3::new(40.0 * attack_sign, 8.0, 0.0);

    let defenders = if side == Side::Home {
        &mut game.away
    } else {
        &mut game.home
    };
    for player in defenders.iter_mut() {
        player.sent_off = true;
        player.velocity = Vec3::ZERO;
    }
    for defender in defenders.iter_mut().take(3) {
        defender.sent_off = false;
    }
    defenders[0].position = Vec3::new(attack_sign * 50.5, 0.0, 0.0);
    defenders[1].position = Vec3::new(attack_sign * 30.0, -10.0, 0.0);
    defenders[2].position = Vec3::new(attack_sign * 30.0, 10.0, 0.0);

    (
        Possession { side, player_id: 7 },
        Possession { side, player_id: 8 },
    )
}

#[test]
fn ai_goalkeeper_distribution_waits_half_a_second_after_low_and_high_catches() {
    let mut seed = 240;
    for side in [Side::Home, Side::Away] {
        for switched_ends in [false, true] {
            for height in [0.55, 1.8] {
                let mut game = live_match(seed, quick()).expect("valid settings");
                seed += 1;
                let owner =
                    stage_goalkeeper_distribution_catch(&mut game, side, switched_ends, height);
                let delay_ticks = (0.5_f64 / f64::from(game.settings.fixed_dt)).ceil() as u64;
                assert!(delay_ticks > 0);

                for expected_ticks in 1..delay_ticks {
                    assert!(!game.advance_goalkeeper_hand_control(Input::default()));
                    assert_eq!(game.goalkeeper_hand_control_ticks, Some(expected_ticks));
                    assert_eq!(game.possession, Some(owner));
                    assert!(game.pending_pass.is_none());
                    assert!((game.ball.position.z - 1.6).abs() < 1.0e-6);
                }

                let mut twin = game.clone();
                assert!(!game.advance_goalkeeper_hand_control(Input::default()));
                assert!(!twin.advance_goalkeeper_hand_control(Input::default()));
                assert_eq!(game.possession, None);
                assert_eq!(game.goalkeeper_hand_control_ticks, None);
                assert_eq!(game.last_touch, Some(owner));
                assert_eq!(
                    game.pending_pass.map(|pass| (pass.side, pass.player_id)),
                    Some((side, 0))
                );
                let horizontal_speed =
                    Vec3::new(game.ball.velocity.x, game.ball.velocity.y, 0.0).length();
                assert!((horizontal_speed - 16.0).abs() < 1.0e-4);
                assert!((game.ball.velocity.z - 4.5).abs() < 1.0e-4);
                assert_eq!(game.state_hash(), twin.state_hash());
            }
        }
    }
}

#[test]
fn ai_goalkeeper_distribution_uses_onside_ai_receiver_and_shared_pass_bookkeeping() {
    let mut seed = 248;
    for side in [Side::Home, Side::Away] {
        for switched_ends in [false, true] {
            let mut game = live_match(seed, quick()).expect("valid settings");
            seed += 1;
            let owner = stage_goalkeeper_distribution_catch(&mut game, side, switched_ends, 1.8);
            let (onside_receiver, offside_receiver) =
                stage_goalkeeper_distribution_pass_options(&mut game, side);
            let receiver_position = if side == Side::Home {
                game.home[onside_receiver.player_id].position
            } else {
                game.away[onside_receiver.player_id].position
            };
            let expected_direction = Vec3::new(
                receiver_position.x - game.ball.position.x,
                receiver_position.y - game.ball.position.y,
                0.0,
            )
            .normalize();
            let delay_ticks = (0.5_f64 / f64::from(game.settings.fixed_dt)).ceil() as u64;
            let mut twin = game.clone();

            for _ in 0..delay_ticks {
                assert!(!game.advance_goalkeeper_hand_control(Input::default()));
                assert!(!twin.advance_goalkeeper_hand_control(Input::default()));
                assert_eq!(game.state_hash(), twin.state_hash());
            }

            let actual_direction =
                Vec3::new(game.ball.velocity.x, game.ball.velocity.y, 0.0).normalize();
            assert!((actual_direction - expected_direction).length() < 1.0e-5);
            assert_eq!(game.last_touch, Some(owner));
            assert_eq!(
                game.pending_pass.map(|pass| (pass.side, pass.player_id)),
                Some((side, 0))
            );
            assert_ne!(
                game.offside_candidates[side.index()] & (1u16 << offside_receiver.player_id),
                0,
                "the farther forward receiver remains an offside candidate"
            );
            assert_eq!(
                game.offside_candidates[side.index()] & (1u16 << onside_receiver.player_id),
                0,
                "the selected receiver remains onside"
            );

            let ball_radius = game.ball.radius;
            let reception = receiver_position + Vec3::new(0.4, 0.0, ball_radius);
            game.ball.position = reception;
            game.ball.velocity = Vec3::ZERO;
            game.ball.spin = Vec3::ZERO;
            twin.ball.position = reception;
            twin.ball.velocity = Vec3::ZERO;
            twin.ball.spin = Vec3::ZERO;
            game.resolve_player_ball_collisions(Input::default());
            twin.resolve_player_ball_collisions(Input::default());

            assert_eq!(game.possession, Some(onside_receiver));
            assert!(game.pending_pass.is_none());
            assert_eq!(game.stats.home_passes, u32::from(side == Side::Home));
            assert_eq!(game.stats.away_passes, u32::from(side == Side::Away));
            assert_eq!(game.stats.home_offsides, 0);
            assert_eq!(game.stats.away_offsides, 0);
            assert_eq!(game.state_hash(), twin.state_hash());
        }
    }
}

#[test]
fn selected_home_goalkeeper_is_not_automatically_distributed_by_ai() {
    let mut game = live_match(252, quick()).expect("valid settings");
    game.controlled_player = 0;
    let owner = stage_goalkeeper_distribution_catch(&mut game, Side::Home, false, 1.8);
    let delay_ticks = (0.5_f64 / f64::from(game.settings.fixed_dt)).ceil() as u64;

    for expected_ticks in 1..=delay_ticks {
        assert!(!game.advance_goalkeeper_hand_control(Input::default()));
        assert_eq!(game.goalkeeper_hand_control_ticks, Some(expected_ticks));
        assert_eq!(game.possession, Some(owner));
        assert!(game.pending_pass.is_none());
        assert!((game.ball.position.z - 1.6).abs() < 1.0e-6);
    }
}

fn pending_direct_free_kick_at_position(
    seed: u64,
    awarded_to: Side,
    switched_ends: bool,
    restart_position: Vec3,
) -> (Match, Possession, [Vec3; 3], Vec3) {
    let mut game = live_match(seed, quick()).expect("valid settings");
    let restart_position = Vec3::new(restart_position.x, restart_position.y, game.ball.radius);
    game.switched_ends = switched_ends;
    let attack_sign = game.attacking_sign(awarded_to);
    let taker = Possession {
        side: awarded_to,
        player_id: 9,
    };
    let attackers = if awarded_to == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    for player in attackers.iter_mut() {
        player.position = Vec3::new(
            restart_position.x - attack_sign * 4.0,
            restart_position.y + 5.0,
            0.0,
        );
        player.velocity = Vec3::ZERO;
    }
    let taker_team = if taker.side == Side::Home {
        &mut game.home
    } else {
        &mut game.away
    };
    if let Some(player) = taker_team
        .iter_mut()
        .find(|player| player.id == taker.player_id)
    {
        player.position = Vec3::new(
            restart_position.x - attack_sign * 0.58,
            restart_position.y,
            0.0,
        );
    }
    let defenders = if awarded_to == Side::Home {
        &mut game.away
    } else {
        &mut game.home
    };
    for player in defenders.iter_mut() {
        player.position = Vec3::new(
            restart_position.x - attack_sign * 5.0,
            restart_position.y + 8.0,
            0.0,
        );
        player.velocity = Vec3::ZERO;
    }
    game.stage_direct_free_kick_wall(awarded_to, restart_position);
    let wall = staged_direct_free_kick_wall(&game, awarded_to);
    game.pending_restart = Some(RestartState {
        kind: RestartKind::DirectFreeKick,
        awarded_to,
        position: restart_position,
        ticks_remaining: 0,
    });
    game.possession = Some(taker);
    game.last_touch = Some(taker);
    game.restart_release_latched = false;
    (game, taker, wall, restart_position)
}
