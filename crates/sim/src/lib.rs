#![forbid(unsafe_code)]
//! Deterministic, lightweight association-football simulation primitives.
//!
//! The simulation uses a fixed timestep, a custom PCG32 generator, planar player
//! movement, and a bounded three-dimensional ball model. It has no engine runtime.

use glam::Vec3;

/// Number of players in a team.
pub const PLAYERS_PER_TEAM: usize = 11;
/// Default number of seconds per regulation half.
pub const DEFAULT_HALF_SECONDS: f32 = 45.0 * 60.0;

/// Side designation for a team or player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// Team attacking toward positive X.
    Home,
    /// Team attacking toward negative X.
    Away,
}

impl Side {
    fn sign(self) -> f32 {
        if self == Self::Home {
            1.0
        } else {
            -1.0
        }
    }
    fn index(self) -> usize {
        if self == Self::Home {
            0
        } else {
            1
        }
    }
}

/// Match configuration; dimensions and times are in metres and seconds.
#[derive(Clone, Debug)]
pub struct Settings {
    /// Field length along X.
    pub field_length: f32,
    /// Field width along Y.
    pub field_width: f32,
    /// Goal width along Y.
    pub goal_width: f32,
    /// Crossbar height.
    pub goal_height: f32,
    /// Fixed simulation timestep.
    pub fixed_dt: f32,
    /// Regulation duration of each half in simulation seconds.
    pub half_seconds: f32,
    /// Maximum number of simulation steps to play.
    pub max_steps: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            field_length: 105.0,
            field_width: 68.0,
            goal_width: 7.32,
            goal_height: 2.44,
            fixed_dt: 1.0 / 120.0,
            half_seconds: DEFAULT_HALF_SECONDS,
            max_steps: 2_000_000,
        }
    }
}

/// A player in the match.
#[derive(Clone, Debug)]
pub struct Player {
    /// Stable player identifier, unique within a team.
    pub id: usize,
    /// Team side.
    pub side: Side,
    /// Current position on the pitch.
    pub position: Vec3,
    /// Current planar velocity.
    pub velocity: Vec3,
    /// Tactical formation position.
    pub home_position: Vec3,
    /// Player movement speed in metres per second.
    pub speed: f32,
    /// Whether this player is controlled by the user.
    pub human_controlled: bool,
}

/// Ball position, velocity, and physical properties.
#[derive(Clone, Debug)]
pub struct Ball {
    /// Ball center position.
    pub position: Vec3,
    /// Ball velocity in metres per second.
    pub velocity: Vec3,
    /// Ball radius in metres.
    pub radius: f32,
}

/// User input sampled for a single fixed simulation step.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    /// Desired planar movement direction; normalized internally if necessary.
    pub movement: Vec3,
    /// Request a forward pass if the controlled player can kick the ball.
    pub pass: bool,
    /// Request a shot if the controlled player can kick the ball.
    pub shoot: bool,
    /// Move faster while held.
    pub sprint: bool,
    /// Cycle controlled player to another teammate while held.
    pub switch_player: bool,
}

/// Current match phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchPhase {
    /// First half is underway.
    FirstHalf,
    /// Half-time break; the next step starts the second half.
    HalfTime,
    /// Second half is underway.
    SecondHalf,
    /// Regulation time is complete.
    Finished,
}

/// Cumulative match statistics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Statistics {
    /// Home goals.
    pub home_goals: u32,
    /// Away goals.
    pub away_goals: u32,
    /// Home shots, including on-target and off-target shots.
    pub home_shots: u32,
    /// Away shots, including on-target and off-target shots.
    pub away_shots: u32,
    /// Home completed passes.
    pub home_passes: u32,
    /// Away completed passes.
    pub away_passes: u32,
    /// Number of goals registered in the match.
    pub goals: u32,
}

/// Errors returned for invalid match configuration or stepping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimError {
    /// Settings contain non-finite or invalid physical values.
    InvalidSettings,
    /// The supplied timestep is not the configured fixed timestep.
    InvalidTimestep,
    /// No player is available to control.
    NoPlayers,
}

impl std::fmt::Display for SimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSettings => write!(f, "invalid simulation settings"),
            Self::InvalidTimestep => {
                write!(f, "step duration must equal configured fixed timestep")
            }
            Self::NoPlayers => write!(f, "no players are available"),
        }
    }
}
impl std::error::Error for SimError {}

/// Small reproducible PCG-XSH-RR 32-bit random generator.
#[derive(Clone, Debug)]
pub struct Pcg32 {
    state: u64,
    increment: u64,
}

impl Pcg32 {
    /// Creates a PCG32 generator from a seed and sequence selector.
    pub fn new(seed: u64, sequence: u64) -> Self {
        let mut rng = Self {
            state: 0,
            increment: (sequence << 1) | 1,
        };
        let _ = rng.next_u32();
        rng.state = rng.state.wrapping_add(seed);
        let _ = rng.next_u32();
        rng
    }

    /// Returns the next deterministic 32-bit random value.
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old
            .wrapping_mul(6364136223846793005)
            .wrapping_add(self.increment);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rotation = (old >> 59) as u32;
        xorshifted.rotate_right(rotation)
    }

    /// Returns a deterministic floating point value in the half-open range [0, 1).
    pub fn unit_f32(&mut self) -> f32 {
        (self.next_u32() as f64 / 4294967296.0) as f32
    }
}

/// Complete deterministic football match state and stepping interface.
#[derive(Clone, Debug)]
pub struct Match {
    /// Match settings used by the simulation.
    pub settings: Settings,
    /// Home team players, ordered by stable ID.
    pub home: Vec<Player>,
    /// Away team players, ordered by stable ID.
    pub away: Vec<Player>,
    /// Ball state.
    pub ball: Ball,
    /// Match statistics.
    pub stats: Statistics,
    /// Current match phase.
    pub phase: MatchPhase,
    /// Simulated time in the current half.
    pub half_time: f32,
    /// Total fixed steps completed.
    pub steps: u64,
    /// Controlled home-team player ID.
    pub controlled_player: usize,
    rng: Pcg32,
    switch_latched: bool,
    goal_pause: u16,
}

impl Match {
    /// Creates a new match with deterministic formation and initial state.
    pub fn new(seed: u64, settings: Settings) -> Result<Self, SimError> {
        let s = &settings;
        if !s.field_length.is_finite()
            || !s.field_width.is_finite()
            || !s.goal_width.is_finite()
            || !s.goal_height.is_finite()
            || !s.fixed_dt.is_finite()
            || !s.half_seconds.is_finite()
            || s.field_length < 20.0
            || s.field_width < 15.0
            || s.goal_width <= 0.0
            || s.goal_width >= s.field_width
            || s.goal_height <= 0.0
            || s.fixed_dt <= 0.0
            || s.half_seconds <= 0.0
            || s.max_steps == 0
        {
            return Err(SimError::InvalidSettings);
        }
        let mut home = Vec::with_capacity(PLAYERS_PER_TEAM);
        let mut away = Vec::with_capacity(PLAYERS_PER_TEAM);
        for side in [Side::Home, Side::Away] {
            let target = if side == Side::Home {
                &mut home
            } else {
                &mut away
            };
            for id in 0..PLAYERS_PER_TEAM {
                let (x, y) = formation(id);
                let point = Vec3::new(
                    x * s.field_length * 0.5 * side.sign(),
                    y * s.field_width * 0.5,
                    0.0,
                );
                target.push(Player {
                    id,
                    side,
                    position: point,
                    velocity: Vec3::ZERO,
                    home_position: point,
                    speed: if id == 0 { 5.0 } else { 6.2 },
                    human_controlled: side == Side::Home && id == 9,
                });
            }
        }
        Ok(Self {
            settings,
            home,
            away,
            ball: Ball {
                position: Vec3::new(0.0, 0.0, 0.11),
                velocity: Vec3::ZERO,
                radius: 0.11,
            },
            stats: Statistics::default(),
            phase: MatchPhase::FirstHalf,
            half_time: 0.0,
            steps: 0,
            controlled_player: 9,
            rng: Pcg32::new(seed, 0x853c49e6748fea9b),
            switch_latched: false,
            goal_pause: 0,
        })
    }

    /// Returns the home-team player currently controlled by the user.
    pub fn controlled(&self) -> Option<&Player> {
        self.home.get(self.controlled_player)
    }

    /// Advances exactly one fixed timestep using the provided input.
    pub fn step(&mut self, input: Input) -> Result<(), SimError> {
        self.step_dt(input, self.settings.fixed_dt)
    }

    /// Advances one step and validates that `dt` is the configured fixed timestep.
    pub fn step_dt(&mut self, input: Input, dt: f32) -> Result<(), SimError> {
        if !dt.is_finite() || (dt - self.settings.fixed_dt).abs() > self.settings.fixed_dt * 1.0e-5
        {
            return Err(SimError::InvalidTimestep);
        }
        if self.home.is_empty() {
            return Err(SimError::NoPlayers);
        }
        if self.phase == MatchPhase::Finished || self.steps >= self.settings.max_steps {
            self.phase = MatchPhase::Finished;
            return Ok(());
        }
        if self.phase == MatchPhase::HalfTime {
            self.phase = MatchPhase::SecondHalf;
            self.half_time = 0.0;
        }
        if self.phase == MatchPhase::FirstHalf || self.phase == MatchPhase::SecondHalf {
            self.half_time += dt;
            if self.half_time >= self.settings.half_seconds {
                self.half_time = 0.0;
                self.phase = if self.phase == MatchPhase::FirstHalf {
                    MatchPhase::HalfTime
                } else {
                    MatchPhase::Finished
                };
            }
        }
        self.steps = self.steps.saturating_add(1);
        if self.goal_pause > 0 {
            self.goal_pause -= 1;
            self.update_players(input);
            return Ok(());
        }
        if input.switch_player && !self.switch_latched {
            self.controlled_player = (self.controlled_player + 1) % self.home.len();
        }
        self.switch_latched = input.switch_player;
        self.update_players(input);
        self.apply_kick(input);
        self.update_ball(dt);
        self.resolve_player_ball_collisions();
        self.detect_goal();
        Ok(())
    }

    /// Computes a stable 64-bit hash of all gameplay-relevant state.
    pub fn state_hash(&self) -> u64 {
        let mut h = 0xcbf29ce484222325u64;
        fn add(h: &mut u64, v: u64) {
            *h ^= v;
            *h = h.wrapping_mul(0x100000001b3);
        }
        fn float(h: &mut u64, x: f32) {
            add(h, if x == 0.0 { 0 } else { x.to_bits() as u64 });
        }
        add(&mut h, self.steps);
        add(&mut h, self.phase as u64);
        float(&mut h, self.half_time);
        for p in self.home.iter().chain(self.away.iter()) {
            add(&mut h, p.id as u64);
            add(&mut h, p.side.index() as u64);
            for x in [
                p.position.x,
                p.position.y,
                p.position.z,
                p.velocity.x,
                p.velocity.y,
                p.velocity.z,
            ] {
                float(&mut h, x);
            }
        }
        for x in [
            self.ball.position.x,
            self.ball.position.y,
            self.ball.position.z,
            self.ball.velocity.x,
            self.ball.velocity.y,
            self.ball.velocity.z,
        ] {
            float(&mut h, x);
        }
        add(&mut h, self.stats.home_goals as u64);
        add(&mut h, self.stats.away_goals as u64);
        add(&mut h, self.stats.home_shots as u64);
        add(&mut h, self.stats.away_shots as u64);
        add(&mut h, self.stats.home_passes as u64);
        add(&mut h, self.stats.away_passes as u64);
        add(&mut h, self.controlled_player as u64);
        add(&mut h, self.rng.state);
        h
    }

    fn update_players(&mut self, input: Input) {
        let width = self.settings.field_width;
        let length = self.settings.field_length;
        let ball_pos = self.ball.position;
        let controlled = self.controlled_player;
        let dt = self.settings.fixed_dt;
        for (team_side, team) in [(Side::Home, &mut self.home), (Side::Away, &mut self.away)] {
            for p in team.iter_mut() {
                let target = if team_side == Side::Home && p.id == controlled {
                    let mut move_dir = Vec3::new(input.movement.x, input.movement.y, 0.0);
                    if move_dir.length_squared() > 1.0 {
                        move_dir = move_dir.normalize();
                    }
                    p.position + move_dir * p.speed * if input.sprint { 1.45 } else { 1.0 } * dt
                } else {
                    ai_target(p, ball_pos, length)
                };
                let delta = target - p.position;
                let desired = if delta.length() > 0.15 {
                    delta.normalize() * p.speed
                } else {
                    Vec3::ZERO
                };
                p.velocity = p.velocity.lerp(desired, (8.0 * dt).clamp(0.0, 1.0));
                p.position += p.velocity * dt;
                p.position.x = p.position.x.clamp(-length * 0.5 + 0.5, length * 0.5 - 0.5);
                p.position.y = p.position.y.clamp(-width * 0.5 + 0.5, width * 0.5 - 0.5);
                p.position.z = 0.0;
            }
        }
    }
    fn apply_kick(&mut self, input: Input) {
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
            let dir = Vec3::new(aim.x, aim.y + spread, aim.z.max(0.04)).normalize();
            self.ball.velocity = dir * 24.0;
            self.stats.home_shots = self.stats.home_shots.saturating_add(1);
        } else if input.pass {
            let receiver = self.home.iter().filter(|p| p.id != idx).min_by(|a, b| {
                let da = (a.position - player.position).length();
                let db = (b.position - player.position).length();
                da.total_cmp(&db)
            });
            let direction = receiver
                .map(|r| (r.position - player.position).normalize_or_zero())
                .filter(|v| v.length_squared() > 0.0)
                .unwrap_or(Vec3::X);
            self.ball.velocity = direction * 13.0 + Vec3::Z * 1.8;
            self.stats.home_passes = self.stats.home_passes.saturating_add(1);
        }
    }
    fn update_ball(&mut self, dt: f32) {
        let b = &mut self.ball;
        b.velocity.z -= 9.81 * dt;
        b.position += b.velocity * dt;
        let field_x = self.settings.field_length * 0.5;
        let field_y = self.settings.field_width * 0.5;
        if b.position.z <= b.radius {
            b.position.z = b.radius;
            if b.velocity.z < 0.0 {
                b.velocity.z = -b.velocity.z * 0.48;
            }
            let horizontal =
                Vec3::new(b.velocity.x, b.velocity.y, 0.0) * (0.985_f32.powf(dt * 60.0));
            b.velocity.x = horizontal.x;
            b.velocity.y = horizontal.y;
            if b.velocity.z.abs() < 0.8 {
                b.velocity.z = 0.0;
            }
        }
        if b.position.y.abs() > field_y - b.radius {
            b.position.y = b.position.y.clamp(-field_y + b.radius, field_y - b.radius);
            b.velocity.y = -b.velocity.y * 0.72;
        }
        if b.position.x.abs() > field_x - b.radius
            && (b.position.y.abs() > self.settings.goal_width * 0.5
                || b.position.z > self.settings.goal_height)
        {
            b.position.x = b.position.x.clamp(-field_x + b.radius, field_x - b.radius);
            b.velocity.x = -b.velocity.x * 0.68;
        }
        let max_speed = 35.0;
        if b.velocity.length() > max_speed {
            b.velocity = b.velocity.normalize() * max_speed;
        }
        b.position.z = b
            .position
            .z
            .clamp(b.radius, self.settings.goal_height + 15.0);
    }
    fn resolve_player_ball_collisions(&mut self) {
        for player in self.home.iter().chain(self.away.iter()) {
            let offset = self.ball.position - player.position;
            let distance = offset.length();
            let minimum = self.ball.radius + 0.42;
            if distance < minimum && distance > 1.0e-5 && self.ball.position.z < 1.6 {
                let normal = offset / distance;
                self.ball.position = player.position + normal * minimum;
                let inward = self.ball.velocity.dot(normal);
                if inward < 0.0 {
                    self.ball.velocity -= normal * (1.35 * inward);
                }
            }
        }
        self.ball.position.z = self.ball.position.z.max(self.ball.radius);
    }
    fn detect_goal(&mut self) {
        let x = self.settings.field_length * 0.5;
        if self.ball.position.x.abs() < x
            || self.ball.position.y.abs() > self.settings.goal_width * 0.5 - self.ball.radius
            || self.ball.position.z > self.settings.goal_height
        {
            return;
        }
        if self.ball.position.x > 0.0 {
            self.stats.home_goals = self.stats.home_goals.saturating_add(1);
        } else {
            self.stats.away_goals = self.stats.away_goals.saturating_add(1);
        }
        self.stats.goals = self.stats.goals.saturating_add(1);
        self.ball.position = Vec3::new(0.0, 0.0, self.ball.radius);
        self.ball.velocity = Vec3::ZERO;
        self.goal_pause = 60;
    }
}

fn formation(id: usize) -> (f32, f32) {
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

#[cfg(test)]
mod tests {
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
    fn crossing_goal_registers_once_and_resets_ball() {
        let mut game = Match::new(99, quick()).expect("valid settings");
        game.ball.position = Vec3::new(game.settings.field_length * 0.5 - 0.25, 0.0, 1.0);
        game.ball.velocity = Vec3::new(20.0, 0.0, 0.0);
        game.step(Input::default()).expect("step");
        game.step(Input::default()).expect("crossing step");
        assert_eq!(game.stats.home_goals, 1);
        assert_eq!(game.stats.goals, 1);
        assert_eq!(game.ball.position, Vec3::new(0.0, 0.0, game.ball.radius));
        for _ in 0..120 {
            game.step(Input::default()).expect("step");
        }
        assert_eq!(game.stats.goals, 1);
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
}
