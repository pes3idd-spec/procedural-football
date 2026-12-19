#![forbid(unsafe_code)]
//! Deterministic, lightweight association-football simulation primitives.
//!
//! The simulation uses a fixed timestep, a custom PCG32 generator, planar player
//! movement, and a bounded three-dimensional ball model. It has no engine runtime.

use glam::Vec3;
mod gameplay;
mod net;
mod physics;
mod possession;
#[cfg(test)]
mod tests;

pub use net::{GoalNet, GOAL_NET_COLUMNS, GOAL_NET_ROWS};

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

/// Team and player currently controlling the ball.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Possession {
    /// Side of the player controlling the ball.
    pub side: Side,
    /// Stable player identifier within that side.
    pub player_id: usize,
}

#[derive(Clone, Copy, Debug)]
struct PassOrigin {
    side: Side,
    player_id: usize,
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
    /// Pace rating from 0 (slowest) to 100 (fastest).
    pub pace: u8,
    /// Remaining stamina, normalized to the inclusive range from 0 to 1.
    pub stamina: f32,
    /// Whether this player is controlled by the user.
    pub human_controlled: bool,
}
/// Active authored kick playback state exposed to the presentation layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KickAnimationState {
    /// Stable ID of the player whose kick clip is active.
    pub player_id: usize,
    /// Elapsed clip-local time in seconds.
    pub elapsed_seconds: f32,
}

impl Player {
    /// Returns the fresh-player maximum running speed in metres per second.
    ///
    /// Pace maps linearly to the design range 6.5–9.5 m/s. Values outside
    /// the documented rating range are safely clamped.
    pub fn top_speed(&self) -> f32 {
        6.5 + 3.0 * (self.pace.min(100) as f32 / 100.0)
    }
}

/// Ball position, linear and angular velocity, and physical properties.
#[derive(Clone, Debug)]
pub struct Ball {
    /// Ball center position.
    pub position: Vec3,
    /// Ball velocity in metres per second.
    pub velocity: Vec3,
    /// Angular velocity in radians per second.
    pub spin: Vec3,
    /// Ball radius in metres.
    pub radius: f32,
}

/// User input sampled for a single fixed simulation step.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    /// Desired planar movement direction; normalized internally if necessary.
    pub movement: Vec3,
    /// Rising edge requests a forward pass; the authored `ball_contact` event applies it.
    pub pass: bool,
    /// Rising edge requests a shot; the authored `ball_contact` event applies it.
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
    /// The generated kick animation or its event data is invalid.
    InvalidAnimation,
}

impl std::fmt::Display for SimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSettings => write!(f, "invalid simulation settings"),
            Self::InvalidTimestep => {
                write!(f, "step duration must equal configured fixed timestep")
            }
            Self::NoPlayers => write!(f, "no players are available"),
            Self::InvalidAnimation => write!(f, "kick animation data is invalid"),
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
    /// Player currently controlling the ball, if any.
    pub possession: Option<Possession>,
    /// Damped spring grids for the positive-X and negative-X goal nets.
    pub nets: [GoalNet; 2],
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
    pending_pass: Option<PassOrigin>,
    kick_controller: gameplay::KickController,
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
                let (x, y) = gameplay::formation(id);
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
                    pace: ((id * 13 + side.index() * 7) % 101) as u8,
                    stamina: 1.0,
                    human_controlled: side == Side::Home && id == 9,
                });
            }
        }
        let kick_controller =
            gameplay::KickController::new().map_err(|_| SimError::InvalidAnimation)?;
        Ok(Self {
            settings,
            home,
            away,
            ball: Ball {
                position: Vec3::new(0.0, 0.0, 0.11),
                velocity: Vec3::ZERO,
                spin: Vec3::ZERO,
                radius: 0.11,
            },
            possession: None,
            nets: [GoalNet::default(); 2],
            stats: Statistics::default(),
            phase: MatchPhase::FirstHalf,
            half_time: 0.0,
            steps: 0,
            controlled_player: 9,
            rng: Pcg32::new(seed, 0x853c49e6748fea9b),
            switch_latched: false,
            goal_pause: 0,
            pending_pass: None,
            kick_controller,
        })
    }

    /// Returns the home-team player currently controlled by the user.
    pub fn controlled(&self) -> Option<&Player> {
        self.home.get(self.controlled_player)
    }

    /// Returns the active kick clip player and elapsed time for rendering.
    pub fn active_kick_animation(&self) -> Option<KickAnimationState> {
        self.kick_controller
            .active_animation()
            .map(|(player_id, elapsed_seconds)| KickAnimationState {
                player_id,
                elapsed_seconds,
            })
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
        for net in &mut self.nets {
            net.step(dt);
        }
        if self.goal_pause > 0 {
            self.goal_pause -= 1;
            self.kick_controller.cancel_during_goal_pause(input);
            let previous_ball_position = self.ball.position;
            self.update_ball(dt, previous_ball_position);
            if self.goal_pause == 0 {
                self.ball.position = Vec3::new(0.0, 0.0, self.ball.radius);
                self.ball.velocity = Vec3::ZERO;
                self.ball.spin = Vec3::ZERO;
            }
            self.update_players(input);
            return Ok(());
        }
        if input.switch_player && !self.switch_latched {
            self.controlled_player = (self.controlled_player + 1) % self.home.len();
        }
        self.switch_latched = input.switch_player;
        self.update_players(input);
        self.sync_possession_ball();
        let player_id = self.home[self.controlled_player.min(self.home.len() - 1)].id;
        let has_control = self.can_control_ball_for_kick();
        let contact = self
            .kick_controller
            .advance(input, player_id, has_control, dt)
            .map_err(|_| SimError::InvalidAnimation)?;
        if let Some(action) = contact {
            self.apply_kick(action, input);
        }
        let previous_ball_position = self.ball.position;
        self.update_ball(dt, previous_ball_position);
        self.resolve_player_ball_collisions();
        self.detect_goal(previous_ball_position);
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
        add(&mut h, u64::from(self.goal_pause));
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
            add(&mut h, p.pace as u64);
            float(&mut h, p.stamina);
        }
        for x in [
            self.ball.position.x,
            self.ball.position.y,
            self.ball.position.z,
            self.ball.velocity.x,
            self.ball.velocity.y,
            self.ball.velocity.z,
            self.ball.spin.x,
            self.ball.spin.y,
            self.ball.spin.z,
        ] {
            float(&mut h, x);
        }
        if let Some(possession) = self.possession {
            add(&mut h, 1);
            add(&mut h, possession.side.index() as u64);
            add(&mut h, possession.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        if let Some(pass) = self.pending_pass {
            add(&mut h, 1);
            add(&mut h, pass.side.index() as u64);
            add(&mut h, pass.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        for net in &self.nets {
            for value in net.state_values() {
                float(&mut h, value);
            }
        }
        add(&mut h, self.stats.home_goals as u64);
        add(&mut h, self.stats.away_goals as u64);
        add(&mut h, self.stats.home_shots as u64);
        add(&mut h, self.stats.away_shots as u64);
        add(&mut h, self.stats.home_passes as u64);
        add(&mut h, self.stats.away_passes as u64);
        add(&mut h, self.controlled_player as u64);
        for value in self.kick_controller.hash_values() {
            add(&mut h, value);
        }
        add(&mut h, self.rng.state);
        h
    }
}
