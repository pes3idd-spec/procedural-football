#![forbid(unsafe_code)]
//! Deterministic, lightweight association-football simulation primitives.
//!
//! The simulation uses a fixed timestep, a custom PCG32 generator, planar player
//! movement, and a bounded three-dimensional ball model. It has no engine runtime.

use glam::Vec3;
mod formations;
mod free_kick_clearance;
mod gameplay;
mod net;
mod penalty_staging;
mod physics;
mod possession;
mod referees;
mod restarts;
#[cfg(test)]
mod tests;

pub use formations::Formation;
pub use net::{GoalNet, GOAL_NET_COLUMNS, GOAL_NET_ROWS};

/// Number of players in a team.
pub const PLAYERS_PER_TEAM: usize = 11;
/// Default number of seconds per regulation half.
pub const DEFAULT_HALF_SECONDS: f32 = 45.0 * 60.0;
const RESTART_PAUSE_TICKS: u16 = 60;
const THROW_IN_DELAY_SECONDS: f32 = 5.0;
const MAX_STOPPAGE_FRACTION: f32 = 0.10;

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

    fn opponent(self) -> Self {
        match self {
            Self::Home => Self::Away,
            Self::Away => Self::Home,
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

/// Restart awarded after the ball fully crosses a touchline or goal line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartKind {
    /// Opening kick-off at midfield.
    KickOff,
    /// Throw-in awarded to the team that did not touch the ball last.
    ThrowIn,
    /// Corner kick awarded after a defender last touched a goal-line exit.
    Corner,
    /// Goal kick awarded after an attacker last touched a goal-line exit.
    GoalKick,
    /// Indirect free kick awarded after a basic offside offense.
    IndirectFreeKick,
    /// Direct free kick awarded after a foul outside the penalty area.
    DirectFreeKick,
    /// Penalty kick awarded after a foul inside the penalty area.
    Penalty,
}

/// Current restart award and remaining deterministic restart countdown state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RestartState {
    /// Restart type.
    pub kind: RestartKind,
    /// Team awarded the restart.
    pub awarded_to: Side,
    /// Ball placement for the restart, in simulation coordinates.
    pub position: Vec3,
    /// Fixed steps remaining in setup or in a pending throw-in delay countdown.
    pub ticks_remaining: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingAdvantage {
    victim: Possession,
    position: Vec3,
    ticks_remaining: u16,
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
    /// Whether passes use the basic offside-position rule.
    pub offside_enabled: bool,
    /// Starting formation used by the Home team.
    pub home_formation: Formation,
    /// Starting formation used by the Away team.
    pub away_formation: Formation,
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
            offside_enabled: true,
            home_formation: Formation::FourThreeThree,
            away_formation: Formation::FourThreeThree,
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
    /// Number of cautions received under the bounded simulation rules.
    pub yellow_cards: u8,
    /// Recorded fouls since this player's last caution, for a limited persistence heuristic.
    pub fouls_since_last_caution: u8,
    /// Whether this player has been sent off after a second caution.
    pub sent_off: bool,
    /// Whether this player is controlled by the user.
    pub human_controlled: bool,
}
/// Active authored kick playback state exposed to the presentation layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KickAnimationState {
    /// Team side of the player whose kick clip is active.
    pub side: Side,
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
    /// Rising edge requests an emergency clearance; AI uses it at `ball_contact`.
    pub clear: bool,
    /// Rising edge toggles the basic offside rule on or off.
    pub offside_toggle: bool,
    /// Rising edge releases a pending set piece, indirect free kick, or direct free kick.
    pub restart_release: bool,
    /// Rising edge attempts a standing tackle against the current ball carrier.
    pub tackle: bool,
    /// Rising edge attempts a slide tackle; a late attempt can be called as a foul.
    pub slide_tackle: bool,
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
    /// Goalkeeper body-block saves made by Home.
    pub home_saves: u32,
    /// Goalkeeper body-block saves made by Away.
    pub away_saves: u32,
    /// Home completed passes.
    pub home_passes: u32,
    /// Away completed passes.
    pub away_passes: u32,
    /// Number of goals registered in the match.
    pub goals: u32,
    /// Throw-ins awarded after touchline exits.
    pub throw_ins: u32,
    /// Corners awarded after defender-last-touch goal-line exits.
    pub corners: u32,
    /// Goal kicks awarded after attacker-last-touch goal-line exits.
    pub goal_kicks: u32,
    /// Home offside offenses called.
    pub home_offsides: u32,
    /// Away offside offenses called.
    pub away_offsides: u32,
    /// Indirect free kicks awarded after an offside offense.
    pub indirect_free_kicks: u32,
    /// Fouls committed by Home.
    pub home_fouls: u32,
    /// Fouls committed by Away.
    pub away_fouls: u32,
    /// Home yellow cards for covered missed slide-tackle fouls.
    pub home_yellow_cards: u32,
    /// Away yellow cards for covered missed slide-tackle fouls.
    pub away_yellow_cards: u32,
    /// Home players dismissed after a second covered slide-tackle caution.
    pub home_red_cards: u32,
    /// Away players dismissed after a second covered slide-tackle caution.
    pub away_red_cards: u32,
    /// Direct free kicks awarded after a foul.
    pub direct_free_kicks: u32,
    /// Penalty kicks awarded after a foul inside the penalty area.
    pub penalties: u32,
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
    /// Most recent player recorded as touching or controlling the ball.
    pub last_touch: Option<Possession>,
    /// Active out-of-play restart countdown, if any.
    pub restart: Option<RestartState>,
    restart_taker: Option<Possession>,
    restart_taker_since_step: Option<u64>,
    /// Throw-in taker whose restart still forbids a goalkeeper hand claim.
    throw_in_handling_restriction: Option<Possession>,
    /// Fixed steps of explicit goalkeeper hand control inside the penalty area.
    goalkeeper_hand_control_ticks: Option<u64>,
    /// Remaining fixed steps before a shot-triggered goalkeeper dive can reach beyond its stance.
    goalkeeper_dive_reaction_ticks: [Option<u16>; 2],
    /// Indirect-free-kick taker whose restart still forbids a direct goal.
    indirect_free_kick_goal_restriction: Option<Possession>,
    /// Direct-free-kick taker whose own goal cannot count without another touch.
    direct_free_kick_own_goal_restriction: Option<Possession>,
    /// Corner taker whose own goal cannot count without another touch.
    corner_own_goal_restriction: Option<Possession>,
    /// Goal-kick taker whose own goal cannot count without another touch.
    goal_kick_own_goal_restriction: Option<Possession>,
    /// Kickoff taker whose direct entry into their own goal cannot count.
    kickoff_own_goal_restriction: Option<Possession>,
    kickoff_taker: Option<Possession>,
    pending_advantage: Option<PendingAdvantage>,
    pending_restart: Option<RestartState>,
    pending_kickoff: Option<Side>,
    restart_release_latched: bool,
    tackle_latched: bool,
    slide_tackle_latched: bool,
    offside_toggle_latched: bool,
    /// Damped spring grids for the positive-X and negative-X goal nets.
    pub nets: [GoalNet; 2],
    /// Match statistics.
    pub stats: Statistics,
    /// Current match phase.
    pub phase: MatchPhase,
    /// Whether teams have switched attacking ends for the second half.
    switched_ends: bool,
    /// Simulated time in the current half, including added play.
    pub half_time: f32,
    /// Bounded added-play allowance earned from dead-ball pauses this half.
    stoppage_seconds: f32,
    /// Total fixed steps completed.
    pub steps: u64,
    /// Controlled home-team player ID.
    pub controlled_player: usize,
    rng: Pcg32,
    switch_latched: bool,
    goal_pause: u16,
    pending_pass: Option<PassOrigin>,
    offside_candidates: [u16; 2],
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
            let formation = match side {
                Side::Home => s.home_formation,
                Side::Away => s.away_formation,
            };
            for id in 0..PLAYERS_PER_TEAM {
                let (x, y) = formation.anchor(id);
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
                    yellow_cards: 0,
                    fouls_since_last_caution: 0,
                    sent_off: false,
                    human_controlled: side == Side::Home && id == 9,
                });
            }
        }
        let kick_controller =
            gameplay::KickController::new().map_err(|_| SimError::InvalidAnimation)?;
        let mut game = Self {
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
            last_touch: None,
            restart: None,
            restart_taker: None,
            restart_taker_since_step: None,
            throw_in_handling_restriction: None,
            goalkeeper_hand_control_ticks: None,
            goalkeeper_dive_reaction_ticks: [None; 2],
            indirect_free_kick_goal_restriction: None,
            direct_free_kick_own_goal_restriction: None,
            corner_own_goal_restriction: None,
            goal_kick_own_goal_restriction: None,
            kickoff_own_goal_restriction: None,
            kickoff_taker: None,
            pending_advantage: None,
            pending_restart: None,
            pending_kickoff: None,
            restart_release_latched: false,
            tackle_latched: false,
            slide_tackle_latched: false,
            offside_toggle_latched: false,
            nets: [GoalNet::default(); 2],
            stats: Statistics::default(),
            phase: MatchPhase::FirstHalf,
            switched_ends: false,
            half_time: 0.0,
            stoppage_seconds: 0.0,
            steps: 0,
            controlled_player: 9,
            rng: Pcg32::new(seed, 0x853c49e6748fea9b),
            switch_latched: false,
            goal_pause: 0,
            pending_pass: None,
            offside_candidates: [0; 2],
            kick_controller,
        };
        game.start_kickoff(Side::Home, Input::default());
        Ok(game)
    }

    /// Returns the home-team player currently controlled by the user.
    pub fn controlled(&self) -> Option<&Player> {
        self.home
            .get(self.controlled_player)
            .filter(|player| !player.sent_off)
    }

    fn next_active_home_index(&self) -> Option<usize> {
        if self.home.is_empty() {
            return None;
        }
        (1..=self.home.len())
            .map(|offset| (self.controlled_player + offset) % self.home.len())
            .find(|&index| !self.home[index].sent_off)
    }

    fn ensure_controlled_home_player_active(&mut self) {
        if self.controlled().is_some() {
            return;
        }
        if let Some(index) = self.next_active_home_index() {
            self.controlled_player = index;
        }
    }

    /// Returns whether a non-kickoff restart is waiting for a release action.
    pub fn restart_release_pending(&self) -> bool {
        self.pending_restart.is_some()
    }

    fn attacking_sign(&self, side: Side) -> f32 {
        side.sign() * if self.switched_ends { -1.0 } else { 1.0 }
    }

    /// Returns the active kick clip player and elapsed time for rendering.
    pub fn active_kick_animation(&self) -> Option<KickAnimationState> {
        self.kick_controller
            .active_animation()
            .map(|(side, player_id, elapsed_seconds)| KickAnimationState {
                side,
                player_id,
                elapsed_seconds,
            })
    }

    fn start_restart(&mut self, exit: physics::BoundaryExit, input: Input) {
        let field_x = self.settings.field_length * 0.5;
        let field_y = self.settings.field_width * 0.5;
        let ball_radius = self.ball.radius;
        let (kind, awarded_to, position) = match exit {
            physics::BoundaryExit::Touchline {
                positive_y,
                crossing,
            } => {
                let awarded_to = self
                    .last_touch
                    .map_or(Side::Away, |touch| touch.side.opponent());
                let y = if positive_y { field_y } else { -field_y };
                (
                    RestartKind::ThrowIn,
                    awarded_to,
                    Vec3::new(crossing.x.clamp(-field_x, field_x), y, ball_radius),
                )
            }
            physics::BoundaryExit::GoalLine {
                positive_x,
                crossing,
            } => {
                let home_attacks_positive = self.attacking_sign(Side::Home) > 0.0;
                let attacking_side = if positive_x == home_attacks_positive {
                    Side::Home
                } else {
                    Side::Away
                };
                let last_touch_side = self.last_touch.map_or(attacking_side, |touch| touch.side);
                if last_touch_side == attacking_side {
                    let x = if positive_x {
                        field_x - 5.5
                    } else {
                        -field_x + 5.5
                    };
                    (
                        RestartKind::GoalKick,
                        attacking_side.opponent(),
                        Vec3::new(x, 0.0, ball_radius),
                    )
                } else {
                    let x = if positive_x { field_x } else { -field_x };
                    let y = if crossing.y >= 0.0 { field_y } else { -field_y };
                    (
                        RestartKind::Corner,
                        attacking_side,
                        Vec3::new(x, y, ball_radius),
                    )
                }
            }
        };

        self.start_dead_ball_restart(kind, awarded_to, position, input);
    }

    fn record_stoppage_pause(&mut self, ticks: u16) {
        if !matches!(self.phase, MatchPhase::FirstHalf | MatchPhase::SecondHalf) {
            return;
        }
        let maximum = self.settings.half_seconds * MAX_STOPPAGE_FRACTION;
        let paused_seconds = ticks as f32 * self.settings.fixed_dt;
        self.stoppage_seconds = (self.stoppage_seconds + paused_seconds).min(maximum);
    }

    fn start_dead_ball_restart(
        &mut self,
        kind: RestartKind,
        awarded_to: Side,
        position: Vec3,
        input: Input,
    ) {
        match kind {
            RestartKind::KickOff => {}
            RestartKind::ThrowIn => {
                self.stats.throw_ins = self.stats.throw_ins.saturating_add(1);
            }
            RestartKind::Corner => {
                self.stats.corners = self.stats.corners.saturating_add(1);
            }
            RestartKind::GoalKick => {
                self.stats.goal_kicks = self.stats.goal_kicks.saturating_add(1);
            }
            RestartKind::IndirectFreeKick => {
                self.stats.indirect_free_kicks = self.stats.indirect_free_kicks.saturating_add(1);
            }
            RestartKind::DirectFreeKick => {
                self.stats.direct_free_kicks = self.stats.direct_free_kicks.saturating_add(1);
            }
            RestartKind::Penalty => {
                self.stats.penalties = self.stats.penalties.saturating_add(1);
            }
        }
        if kind != RestartKind::KickOff {
            self.record_stoppage_pause(RESTART_PAUSE_TICKS);
        }
        self.possession = None;
        self.goalkeeper_hand_control_ticks = None;
        self.goalkeeper_dive_reaction_ticks = [None; 2];
        self.restart_taker = None;
        self.restart_taker_since_step = None;
        self.throw_in_handling_restriction = None;
        self.indirect_free_kick_goal_restriction = None;
        self.direct_free_kick_own_goal_restriction = None;
        self.corner_own_goal_restriction = None;
        self.goal_kick_own_goal_restriction = None;
        self.kickoff_own_goal_restriction = None;
        self.kickoff_taker = None;
        self.pending_advantage = None;
        self.pending_pass = None;
        self.offside_candidates = [0; 2];
        self.pending_restart = None;
        self.ball.position = position;
        self.ball.velocity = Vec3::ZERO;
        self.ball.spin = Vec3::ZERO;
        self.restart = Some(RestartState {
            kind,
            awarded_to,
            position,
            ticks_remaining: RESTART_PAUSE_TICKS,
        });
        if kind == RestartKind::ThrowIn {
            self.stage_throw_in_opponents_outside_distance(awarded_to, position);
        }
        if kind == RestartKind::GoalKick {
            self.stage_goal_kick_opponents_outside_penalty_area(awarded_to);
        }
        if kind == RestartKind::Penalty {
            self.stage_penalty_goalkeeper_on_line(awarded_to);
            self.stage_penalty_players(awarded_to, position);
        }
        if kind == RestartKind::Corner {
            self.stage_corner_opponents_outside_arc(awarded_to, position);
        }
        if kind == RestartKind::DirectFreeKick {
            self.stage_direct_free_kick_wall(awarded_to, position);
        }
        if matches!(
            kind,
            RestartKind::DirectFreeKick | RestartKind::IndirectFreeKick
        ) {
            self.stage_free_kick_opponents_outside_distance(awarded_to, position);
        }
        if kind == RestartKind::DirectFreeKick {
            self.stage_direct_free_kick_attackers_clear_of_wall(awarded_to);
        }
        self.kick_controller.cancel_for_dead_ball(input);
    }

    fn is_offside_candidate(&self, player: Possession) -> bool {
        if !self.settings.offside_enabled || player.player_id >= u16::BITS as usize {
            return false;
        }
        self.offside_candidates[player.side.index()] & (1u16 << player.player_id) != 0
    }

    fn call_offside(&mut self, player: Possession, position: Vec3, input: Input) {
        match player.side {
            Side::Home => {
                self.stats.home_offsides = self.stats.home_offsides.saturating_add(1);
            }
            Side::Away => {
                self.stats.away_offsides = self.stats.away_offsides.saturating_add(1);
            }
        }
        self.last_touch = Some(player);
        let field_x = self.settings.field_length * 0.5;
        let field_y = self.settings.field_width * 0.5;
        let restart_position = Vec3::new(
            position.x.clamp(-field_x + 0.5, field_x - 0.5),
            position.y.clamp(-field_y + 0.5, field_y - 0.5),
            self.ball.radius,
        );
        self.start_dead_ball_restart(
            RestartKind::IndirectFreeKick,
            player.side.opponent(),
            restart_position,
            input,
        );
    }

    fn start_kickoff(&mut self, side: Side, input: Input) {
        let field_x = self.settings.field_length * 0.5;
        let field_y = self.settings.field_width * 0.5;
        let minimum_distance = 9.4_f32;
        let maximum_distance = field_x - 0.5;
        let home_attack_sign = self.attacking_sign(Side::Home);
        let away_attack_sign = self.attacking_sign(Side::Away);
        for player in self.home.iter_mut().chain(self.away.iter_mut()) {
            if player.sent_off {
                continue;
            }
            player.velocity = Vec3::ZERO;
            if player.side == side && player.id == 9 {
                player.position = Vec3::ZERO;
                continue;
            }
            let own_half_distance = player
                .home_position
                .x
                .abs()
                .clamp(minimum_distance, maximum_distance);
            let attack_sign = if player.side == Side::Home {
                home_attack_sign
            } else {
                away_attack_sign
            };
            player.position = Vec3::new(
                -attack_sign * own_half_distance,
                player.home_position.y.clamp(-field_y + 0.5, field_y - 0.5),
                0.0,
            );
        }
        self.ball.position = Vec3::new(0.0, 0.0, self.ball.radius);
        self.ball.velocity = Vec3::ZERO;
        self.ball.spin = Vec3::ZERO;
        self.possession = None;
        self.last_touch = None;
        self.pending_pass = None;
        self.goalkeeper_dive_reaction_ticks = [None; 2];
        self.offside_candidates = [0; 2];
        self.pending_restart = None;
        self.restart_taker = None;
        self.restart_taker_since_step = None;
        self.throw_in_handling_restriction = None;
        self.indirect_free_kick_goal_restriction = None;
        self.direct_free_kick_own_goal_restriction = None;
        self.corner_own_goal_restriction = None;
        self.goal_kick_own_goal_restriction = None;
        self.kickoff_own_goal_restriction = None;
        self.kickoff_taker = None;
        self.pending_advantage = None;
        self.pending_kickoff = None;
        self.goal_pause = 0;
        self.restart = Some(RestartState {
            kind: RestartKind::KickOff,
            awarded_to: side,
            position: self.ball.position,
            ticks_remaining: RESTART_PAUSE_TICKS,
        });
        self.kick_controller.cancel_for_dead_ball(input);
        self.switch_latched = input.switch_player;
    }

    fn assign_restart_possession(
        &mut self,
        side: Side,
        restart_position: Vec3,
        restart_kind: RestartKind,
    ) {
        let owner = self
            .home
            .iter()
            .chain(self.away.iter())
            .filter(|player| player.side == side && !player.sent_off)
            .min_by(|first, second| {
                first
                    .position
                    .distance_squared(self.ball.position)
                    .total_cmp(&second.position.distance_squared(self.ball.position))
                    .then_with(|| first.id.cmp(&second.id))
            })
            .map(|player| Possession {
                side: player.side,
                player_id: player.id,
            });
        if let Some(owner) = owner {
            let field_x = self.settings.field_length * 0.5;
            let field_y = self.settings.field_width * 0.5;
            let behind_ball = restart_position - Vec3::X * (self.attacking_sign(owner.side) * 0.58);
            let taker_y = if restart_kind == RestartKind::ThrowIn {
                restart_position.y
            } else {
                behind_ball.y.clamp(-field_y + 0.5, field_y - 0.5)
            };
            let team = if owner.side == Side::Home {
                &mut self.home
            } else {
                &mut self.away
            };
            if let Some(taker) = team.iter_mut().find(|player| player.id == owner.player_id) {
                taker.position = Vec3::new(
                    behind_ball.x.clamp(-field_x + 0.5, field_x - 0.5),
                    taker_y,
                    0.0,
                );
                taker.velocity = Vec3::ZERO;
            }
            if owner.side == Side::Home {
                if let Some(index) = self
                    .home
                    .iter()
                    .position(|player| player.id == owner.player_id)
                {
                    self.controlled_player = index;
                }
            }
        }
        self.possession = owner;
        self.last_touch = owner;
    }

    fn start_second_half(&mut self, input: Input) {
        self.switched_ends = true;
        for player in self.home.iter_mut().chain(self.away.iter_mut()) {
            if player.sent_off {
                continue;
            }
            player.position.x = -player.position.x;
            player.velocity.x = -player.velocity.x;
            player.home_position.x = -player.home_position.x;
        }
        self.ball.position = Vec3::new(0.0, 0.0, self.ball.radius);
        self.ball.velocity = Vec3::ZERO;
        self.ball.spin = Vec3::ZERO;
        self.possession = None;
        self.goalkeeper_hand_control_ticks = None;
        self.last_touch = None;
        self.pending_pass = None;
        self.offside_candidates = [0; 2];
        self.goal_pause = 0;
        self.restart = None;
        self.phase = MatchPhase::SecondHalf;
        self.half_time = 0.0;
        self.stoppage_seconds = 0.0;
        self.start_kickoff(Side::Away, input);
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
        let restart_release_edge = input.restart_release && !self.restart_release_latched;
        self.restart_release_latched = input.restart_release;
        let tackle_edge = input.tackle && !self.tackle_latched;
        self.tackle_latched = input.tackle;
        let slide_tackle_edge = input.slide_tackle && !self.slide_tackle_latched;
        self.slide_tackle_latched = input.slide_tackle;
        let offside_toggle_edge = input.offside_toggle && !self.offside_toggle_latched;
        self.offside_toggle_latched = input.offside_toggle;
        if offside_toggle_edge {
            self.settings.offside_enabled = !self.settings.offside_enabled;
            if !self.settings.offside_enabled {
                self.offside_candidates = [0; 2];
            }
        }
        if self.phase == MatchPhase::HalfTime && self.restart.is_none() {
            self.start_second_half(input);
        }
        let restart_active =
            self.restart.is_some() || self.pending_restart.is_some() || self.goal_pause > 0;
        if !restart_active
            && (self.phase == MatchPhase::FirstHalf || self.phase == MatchPhase::SecondHalf)
        {
            let period_end = self.settings.half_seconds + self.stoppage_seconds;
            self.half_time = (self.half_time + dt).min(period_end);
            if self.half_time >= period_end && self.pending_advantage.is_none() {
                self.phase = if self.phase == MatchPhase::FirstHalf {
                    MatchPhase::HalfTime
                } else {
                    MatchPhase::Finished
                };
                self.steps = self.steps.saturating_add(1);
                return Ok(());
            }
        }
        self.steps = self.steps.saturating_add(1);
        if self.advance_goalkeeper_hand_control(input) {
            return Ok(());
        }
        for net in &mut self.nets {
            net.step(dt);
        }
        if self.goal_pause > 0 {
            self.goal_pause -= 1;
            self.kick_controller.cancel_for_dead_ball(input);
            let previous_ball_position = self.ball.position;
            let _ = self.update_ball(dt, previous_ball_position, input);
            if self.goal_pause == 0 {
                if let Some(awarded_to) = self.pending_kickoff.take() {
                    self.record_stoppage_pause(RESTART_PAUSE_TICKS);
                    self.start_kickoff(awarded_to, input);
                    return Ok(());
                }
                self.ball.position = Vec3::new(0.0, 0.0, self.ball.radius);
                self.ball.velocity = Vec3::ZERO;
                self.ball.spin = Vec3::ZERO;
            }
            self.update_players(input);
            return Ok(());
        }
        if let Some(mut restart) = self.restart {
            restart.ticks_remaining = restart.ticks_remaining.saturating_sub(1);
            let restart_finished = restart.ticks_remaining == 0;
            self.restart = (!restart_finished).then_some(restart);
            self.kick_controller.cancel_for_dead_ball(input);
            self.switch_latched = input.switch_player;
            if restart.kind != RestartKind::KickOff {
                self.update_players(input);
                if restart.kind == RestartKind::ThrowIn {
                    self.stage_throw_in_opponents_outside_distance(
                        restart.awarded_to,
                        restart.position,
                    );
                }
                if restart.kind == RestartKind::GoalKick {
                    self.stage_goal_kick_opponents_outside_penalty_area(restart.awarded_to);
                }
                if restart.kind == RestartKind::Penalty {
                    self.stage_penalty_goalkeeper_on_line(restart.awarded_to);
                    self.stage_penalty_players(restart.awarded_to, restart.position);
                }
                if restart.kind == RestartKind::Corner {
                    self.stage_corner_opponents_outside_arc(restart.awarded_to, restart.position);
                }
                if restart.kind == RestartKind::DirectFreeKick {
                    self.stage_direct_free_kick_wall(restart.awarded_to, restart.position);
                }
                if matches!(
                    restart.kind,
                    RestartKind::DirectFreeKick | RestartKind::IndirectFreeKick
                ) {
                    self.stage_free_kick_opponents_outside_distance(
                        restart.awarded_to,
                        restart.position,
                    );
                }
                if restart.kind == RestartKind::DirectFreeKick {
                    self.stage_direct_free_kick_attackers_clear_of_wall(restart.awarded_to);
                }
            }
            if restart_finished {
                self.assign_restart_possession(restart.awarded_to, restart.position, restart.kind);
                if restart.kind == RestartKind::Penalty {
                    self.stage_penalty_players(restart.awarded_to, restart.position);
                }
                if restart.kind == RestartKind::KickOff {
                    self.kickoff_taker = self.possession;
                }
                if restart.kind != RestartKind::KickOff {
                    if restart.kind == RestartKind::ThrowIn {
                        let delay_ticks = (THROW_IN_DELAY_SECONDS / self.settings.fixed_dt).ceil();
                        restart.ticks_remaining = delay_ticks.clamp(1.0, u16::MAX as f32) as u16;
                    }
                    self.pending_restart = Some(restart);
                }
            }
            return Ok(());
        }
        if let Some(restart) = self.pending_restart {
            self.sync_possession_ball();
            self.switch_latched = input.switch_player;
            if restart.kind == RestartKind::GoalKick
                && self.goal_kick_opponent_contacts_ball_before_play(restart.awarded_to)
            {
                self.start_dead_ball_restart(
                    RestartKind::GoalKick,
                    restart.awarded_to,
                    restart.position,
                    input,
                );
                return Ok(());
            }
            if restart.awarded_to != Side::Home || restart_release_edge {
                self.release_pending_restart(restart, input);
            }
            if restart.kind == RestartKind::ThrowIn {
                let timed_out = self.pending_restart.as_mut().is_some_and(|pending| {
                    pending.ticks_remaining = pending.ticks_remaining.saturating_sub(1);
                    pending.ticks_remaining == 0
                });
                if self.pending_restart.is_some() {
                    self.record_stoppage_pause(1);
                }
                if timed_out {
                    self.start_dead_ball_restart(
                        RestartKind::ThrowIn,
                        restart.awarded_to.opponent(),
                        restart.position,
                        input,
                    );
                }
            }
            return Ok(());
        }
        if input.switch_player && !self.switch_latched {
            if let Some(index) = self.next_active_home_index() {
                self.controlled_player = index;
            }
        }
        self.switch_latched = input.switch_player;
        self.update_players(input);
        if self.resolve_tackle(tackle_edge, slide_tackle_edge, input) {
            return Ok(());
        }
        self.sync_possession_ball();
        if self.resolve_away_ai_tackle(input) {
            return Ok(());
        }
        let player_id = self.home[self.controlled_player.min(self.home.len() - 1)].id;
        let user_owns_ball = self
            .possession
            .is_some_and(|owner| owner.side == Side::Home && owner.player_id == player_id);
        let ai_owner = self.possession.filter(|_| !user_owns_ball);
        let (kick_side, kick_player_id, kick_input, has_control) =
            if let Some((side, player_id)) = self.kick_controller.contacted_owner() {
                (side, player_id, input, false)
            } else if let Some(owner) = ai_owner {
                let action = self.ai_kick_action(owner.side, owner.player_id);
                let kick_input = match action {
                    Some(gameplay::KickAction::Pass) => Input {
                        pass: true,
                        ..Input::default()
                    },
                    Some(gameplay::KickAction::Shot) => Input {
                        shoot: true,
                        ..Input::default()
                    },
                    Some(gameplay::KickAction::Clear) => Input {
                        clear: true,
                        ..Input::default()
                    },
                    None => Input::default(),
                };
                (owner.side, owner.player_id, kick_input, true)
            } else {
                (
                    Side::Home,
                    player_id,
                    input,
                    self.can_control_ball_for_kick(),
                )
            };
        let contact = self
            .kick_controller
            .advance(kick_input, kick_side, kick_player_id, has_control, dt)
            .map_err(|_| SimError::InvalidAnimation)?;
        if let Some(action) = contact {
            self.apply_kick(kick_side, kick_player_id, action, kick_input);
            if self.restart.is_some() {
                return Ok(());
            }
        }
        let previous_ball_position = self.ball.position;
        let boundary_exit = self.update_ball(dt, previous_ball_position, input);
        if self.restart.is_some() {
            return Ok(());
        }
        if let Some(exit) = boundary_exit {
            let crossing = match exit {
                physics::BoundaryExit::Touchline { crossing, .. }
                | physics::BoundaryExit::GoalLine { crossing, .. } => crossing,
            };
            if self.call_offside_at_boundary(crossing, input) {
                return Ok(());
            }
            self.detect_goal(previous_ball_position);
            if self.goal_pause == 0 {
                if self.recall_advantage_for_boundary(input) {
                    return Ok(());
                }
                self.start_restart(exit, input);
            }
            return Ok(());
        }
        self.resolve_player_ball_collisions(input);
        self.detect_goal(previous_ball_position);
        self.advance_pending_advantage(input);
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
        add(&mut h, u64::from(self.switched_ends));
        add(&mut h, u64::from(self.settings.offside_enabled));
        add(&mut h, u64::from(self.goal_pause));
        add(
            &mut h,
            self.pending_kickoff
                .map_or(0, |side| side.index() as u64 + 1),
        );
        float(&mut h, self.half_time);
        float(&mut h, self.stoppage_seconds);
        for (tag, restart) in [(1u64, self.restart), (2u64, self.pending_restart)] {
            if let Some(restart) = restart {
                add(&mut h, tag);
                add(
                    &mut h,
                    match restart.kind {
                        RestartKind::KickOff => 4,
                        RestartKind::ThrowIn => 1,
                        RestartKind::Corner => 2,
                        RestartKind::GoalKick => 3,
                        RestartKind::IndirectFreeKick => 5,
                        RestartKind::DirectFreeKick => 6,
                        RestartKind::Penalty => 7,
                    },
                );
                add(&mut h, restart.awarded_to.index() as u64);
                for value in [restart.position.x, restart.position.y, restart.position.z] {
                    float(&mut h, value);
                }
                add(&mut h, u64::from(restart.ticks_remaining));
            } else {
                add(&mut h, 0);
            }
        }
        add(&mut h, u64::from(self.restart_release_latched));
        add(&mut h, u64::from(self.tackle_latched));
        add(&mut h, u64::from(self.slide_tackle_latched));
        add(&mut h, u64::from(self.offside_toggle_latched));
        if let Some(taker) = self.restart_taker {
            add(&mut h, 1);
            add(&mut h, taker.side.index() as u64);
            add(&mut h, taker.player_id as u64);
            add(&mut h, self.restart_taker_since_step.unwrap_or(0));
        } else {
            add(&mut h, 0);
        }
        if let Some(taker) = self.kickoff_taker {
            add(&mut h, 1);
            add(&mut h, taker.side.index() as u64);
            add(&mut h, taker.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        if let Some(taker) = self.kickoff_own_goal_restriction {
            add(&mut h, 1);
            add(&mut h, taker.side.index() as u64);
            add(&mut h, taker.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        if let Some(taker) = self.throw_in_handling_restriction {
            add(&mut h, 1);
            add(&mut h, taker.side.index() as u64);
            add(&mut h, taker.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        if let Some(taker) = self.indirect_free_kick_goal_restriction {
            add(&mut h, 1);
            add(&mut h, taker.side.index() as u64);
            add(&mut h, taker.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        if let Some(taker) = self.direct_free_kick_own_goal_restriction {
            add(&mut h, 1);
            add(&mut h, taker.side.index() as u64);
            add(&mut h, taker.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        if let Some(taker) = self.corner_own_goal_restriction {
            add(&mut h, 1);
            add(&mut h, taker.side.index() as u64);
            add(&mut h, taker.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        if let Some(taker) = self.goal_kick_own_goal_restriction {
            add(&mut h, 1);
            add(&mut h, taker.side.index() as u64);
            add(&mut h, taker.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        if let Some(advantage) = self.pending_advantage {
            add(&mut h, 1);
            add(&mut h, advantage.victim.side.index() as u64);
            add(&mut h, advantage.victim.player_id as u64);
            for value in [
                advantage.position.x,
                advantage.position.y,
                advantage.position.z,
            ] {
                float(&mut h, value);
            }
            add(&mut h, u64::from(advantage.ticks_remaining));
        } else {
            add(&mut h, 0);
        }
        if let Some(touch) = self.last_touch {
            add(&mut h, 1);
            add(&mut h, touch.side.index() as u64);
            add(&mut h, touch.player_id as u64);
        } else {
            add(&mut h, 0);
        }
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
                p.home_position.x,
                p.home_position.y,
                p.home_position.z,
            ] {
                float(&mut h, x);
            }
            add(&mut h, p.pace as u64);
            float(&mut h, p.stamina);
            add(&mut h, p.yellow_cards as u64);
            add(&mut h, p.fouls_since_last_caution as u64);
            add(&mut h, u64::from(p.sent_off));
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
        if let Some(ticks) = self.goalkeeper_hand_control_ticks {
            add(&mut h, 1);
            add(&mut h, ticks);
        } else {
            add(&mut h, 0);
        }
        for ticks in self.goalkeeper_dive_reaction_ticks {
            if let Some(ticks) = ticks {
                add(&mut h, 1);
                add(&mut h, u64::from(ticks));
            } else {
                add(&mut h, 0);
            }
        }
        if let Some(pass) = self.pending_pass {
            add(&mut h, 1);
            add(&mut h, pass.side.index() as u64);
            add(&mut h, pass.player_id as u64);
        } else {
            add(&mut h, 0);
        }
        add(&mut h, self.offside_candidates[0] as u64);
        add(&mut h, self.offside_candidates[1] as u64);
        for net in &self.nets {
            for value in net.state_values() {
                float(&mut h, value);
            }
        }
        add(&mut h, self.stats.home_goals as u64);
        add(&mut h, self.stats.away_goals as u64);
        add(&mut h, self.stats.home_shots as u64);
        add(&mut h, self.stats.away_shots as u64);
        add(&mut h, self.stats.home_saves as u64);
        add(&mut h, self.stats.away_saves as u64);
        add(&mut h, self.stats.home_passes as u64);
        add(&mut h, self.stats.away_passes as u64);
        add(&mut h, self.stats.throw_ins as u64);
        add(&mut h, self.stats.corners as u64);
        add(&mut h, self.stats.goal_kicks as u64);
        add(&mut h, self.stats.home_offsides as u64);
        add(&mut h, self.stats.away_offsides as u64);
        add(&mut h, self.stats.indirect_free_kicks as u64);
        add(&mut h, self.stats.home_fouls as u64);
        add(&mut h, self.stats.away_fouls as u64);
        add(&mut h, self.stats.home_yellow_cards as u64);
        add(&mut h, self.stats.away_yellow_cards as u64);
        add(&mut h, self.stats.home_red_cards as u64);
        add(&mut h, self.stats.away_red_cards as u64);
        add(&mut h, self.stats.direct_free_kicks as u64);
        add(&mut h, self.stats.penalties as u64);
        add(&mut h, self.controlled_player as u64);
        for value in self.kick_controller.hash_values() {
            add(&mut h, value);
        }
        add(&mut h, self.rng.state);
        h
    }
}
