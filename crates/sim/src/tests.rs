use super::*;

fn quick() -> Settings {
    Settings {
        half_seconds: 20.0,
        max_steps: 100_000,
        ..Settings::default()
    }
}

#[test]
fn equal_seed_and_inputs_are_bitwise_deterministic() {
    let mut a = Match::new(1234, quick()).expect("valid settings");
    let mut b = Match::new(1234, quick()).expect("valid settings");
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
            switch_player: i % 211 == 0,
        };
        a.step(input).expect("step");
        b.step(input).expect("step");
        assert_eq!(a.state_hash(), b.state_hash());
    }
}

#[test]
fn ball_energy_and_player_positions_remain_bounded() {
    let mut game = Match::new(7, quick()).expect("valid settings");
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
    let mut game = Match::new(99, quick()).expect("valid settings");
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
    let mut game = Match::new(100, quick()).expect("valid settings");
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
fn fast_goal_plane_crossing_scores_once_and_resets_ball() {
    let mut game = Match::new(99, quick()).expect("valid settings");
    let field_x = game.settings.field_length * 0.5;
    game.ball.position = Vec3::new(field_x - 0.1, 0.0, 1.0);
    game.ball.velocity = Vec3::new(35.0, 0.0, 0.0);

    game.step(Input::default())
        .expect("high-speed goal-plane crossing");

    assert_eq!(game.stats.home_goals, 1);
    assert_eq!(game.stats.goals, 1);
    assert_eq!(game.ball.position, Vec3::new(0.0, 0.0, game.ball.radius));
    for _ in 0..120 {
        game.step(Input::default()).expect("step during goal pause");
    }
    assert_eq!(game.stats.goals, 1);
}

#[test]
fn airborne_drag_and_spin_curve_the_ball() {
    let mut game = Match::new(103, quick()).expect("valid settings");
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
fn kick_uses_lateral_input_to_set_spin() {
    let mut game = Match::new(104, quick()).expect("valid settings");
    let player_position = game.home[game.controlled_player].position;
    game.ball.position = player_position + Vec3::new(0.5, 0.0, 0.11);
    game.possession = Some(Possession {
        side: Side::Home,
        player_id: game.home[game.controlled_player].id,
    });

    game.apply_kick(Input {
        movement: Vec3::new(0.0, 2.0, 0.0),
        shoot: true,
        ..Input::default()
    });

    assert_eq!(game.ball.spin, Vec3::Z * 22.0);
}

#[test]
fn controlled_player_receives_and_dribbles_the_ball() {
    let mut game = Match::new(105, quick()).expect("valid settings");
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
fn teammate_receiving_completes_a_pending_pass() {
    let mut game = Match::new(106, quick()).expect("valid settings");
    let passer = game.controlled_player;
    let receiver = 6;
    game.home[passer].position = Vec3::ZERO;
    game.home[receiver].position = Vec3::new(3.0, 0.0, 0.0);
    game.ball.position = Vec3::new(0.58, 0.0, game.ball.radius);
    game.possession = Some(Possession {
        side: Side::Home,
        player_id: passer,
    });

    game.apply_kick(Input {
        pass: true,
        ..Input::default()
    });
    assert!(game.possession.is_none());
    assert_eq!(game.stats.home_passes, 0);
    assert!(game.pending_pass.is_some());

    game.ball.position = game.home[receiver].position + Vec3::new(0.6, 0.0, game.ball.radius);
    game.ball.velocity = Vec3::ZERO;
    game.resolve_player_ball_collisions();

    assert_eq!(
        game.possession,
        Some(Possession {
            side: Side::Home,
            player_id: receiver
        })
    );
    assert_eq!(game.stats.home_passes, 1);
    assert!(game.pending_pass.is_none());
}

#[test]
fn valid_goal_triggers_a_damped_net_ripple() {
    let mut game = Match::new(107, quick()).expect("valid settings");
    let goal_plane = game.settings.field_length * 0.5 + game.ball.radius;
    game.ball.position = Vec3::new(goal_plane + 0.2, 0.0, 1.0);
    game.ball.velocity = Vec3::new(16.0, 0.0, 0.0);

    game.detect_goal(Vec3::new(goal_plane - 0.2, 0.0, 1.0));

    assert_eq!(game.stats.home_goals, 1);
    assert!(game.nets[0].energy() > 0.0);
    game.nets[0].step(game.settings.fixed_dt);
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
fn outside_frame_or_above_bar_does_not_score() {
    let mut outside = Match::new(101, quick()).expect("valid settings");
    let field_x = outside.settings.field_length * 0.5;
    outside.ball.position = Vec3::new(field_x - 0.1, outside.settings.goal_width * 0.5 + 0.2, 1.0);
    outside.ball.velocity = Vec3::new(35.0, 0.0, 0.0);
    outside.step(Input::default()).expect("outside-frame shot");
    assert_eq!(outside.stats.goals, 0);

    let mut above = Match::new(102, quick()).expect("valid settings");
    let field_x = above.settings.field_length * 0.5;
    above.ball.position = Vec3::new(field_x - 0.1, 0.0, above.settings.goal_height + 0.3);
    above.ball.velocity = Vec3::new(35.0, 0.0, 0.0);
    above.step(Input::default()).expect("above-bar shot");
    assert_eq!(above.stats.goals, 0);
}

#[test]
fn teams_clock_and_control_contract() {
    let mut game = Match::new(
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
    for _ in 0..20 {
        game.step(Input {
            switch_player: false,
            ..Input::default()
        })
        .expect("step");
    }
    assert_eq!(game.phase, MatchPhase::Finished);
}

#[test]
fn fixed_dt_is_enforced_and_rng_is_reproducible() {
    let mut game = Match::new(1, quick()).expect("valid settings");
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
