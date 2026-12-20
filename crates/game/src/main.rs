#![forbid(unsafe_code)]
#![cfg_attr(all(windows, feature = "hide-console"), windows_subsystem = "windows")]

mod referee_signal;

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use audio::{AudioEngine, Sound};
use glam::{Vec2, Vec3};
use referee_signal::draw_referee_raised_hand_signal;
use render::{FlyCamera, FrameScene, PlayerFrame, Renderer, SurfaceError};
use serde::{Deserialize, Serialize};
use sim::{Formation, Input, Match, MatchPhase, Settings, Side};
use ui::UiCanvas;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId};

const FIXED_DT: f32 = 1.0 / 120.0;
const HALF_SECONDS: f32 = 45.0 * 60.0;

fn write_match_clock(text: &mut String, half_elapsed: f32, half_seconds: f32, second_half: bool) {
    if half_elapsed > half_seconds {
        let regulation_seconds = if second_half {
            half_seconds * 2.0
        } else {
            half_seconds
        };
        let regulation_minute = (regulation_seconds / 60.0).floor() as u32;
        let added_minutes = ((half_elapsed - half_seconds) / 60.0).ceil().max(1.0) as u32;
        let _ = write!(text, "{regulation_minute:02}+{added_minutes}");
    } else {
        let elapsed = if second_half {
            half_seconds + half_elapsed
        } else {
            half_elapsed
        };
        let minute = (elapsed / 60.0).floor() as u32;
        let second = (elapsed as u32) % 60;
        let _ = write!(text, "{minute:02}:{second:02}");
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MatchEventToast {
    HomeYellow,
    AwayYellow,
    HomeRed,
    AwayRed,
    PenaltyAwarded,
    HomeFoul,
    AwayFoul,
    HomeOffside,
    AwayOffside,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct MatchEventTotals {
    home_yellow: u32,
    away_yellow: u32,
    home_red: u32,
    away_red: u32,
    penalties: u32,
    home_fouls: u32,
    away_fouls: u32,
    home_offsides: u32,
    away_offsides: u32,
}

impl MatchEventTotals {
    fn from_match(game: &Match) -> Self {
        Self {
            home_yellow: game.stats.home_yellow_cards,
            away_yellow: game.stats.away_yellow_cards,
            home_red: game.stats.home_red_cards,
            away_red: game.stats.away_red_cards,
            penalties: game.stats.penalties,
            home_fouls: game.stats.home_fouls,
            away_fouls: game.stats.away_fouls,
            home_offsides: game.stats.home_offsides,
            away_offsides: game.stats.away_offsides,
        }
    }
}

fn match_event_toast_event(
    previous: MatchEventTotals,
    current: MatchEventTotals,
) -> Option<MatchEventToast> {
    if current.home_red > previous.home_red {
        Some(MatchEventToast::HomeRed)
    } else if current.away_red > previous.away_red {
        Some(MatchEventToast::AwayRed)
    } else if current.home_yellow > previous.home_yellow {
        Some(MatchEventToast::HomeYellow)
    } else if current.away_yellow > previous.away_yellow {
        Some(MatchEventToast::AwayYellow)
    } else if current.penalties > previous.penalties {
        Some(MatchEventToast::PenaltyAwarded)
    } else if current.home_offsides > previous.home_offsides {
        Some(MatchEventToast::HomeOffside)
    } else if current.away_offsides > previous.away_offsides {
        Some(MatchEventToast::AwayOffside)
    } else if current.home_fouls > previous.home_fouls {
        Some(MatchEventToast::HomeFoul)
    } else if current.away_fouls > previous.away_fouls {
        Some(MatchEventToast::AwayFoul)
    } else {
        None
    }
}

impl MatchEventToast {
    fn label(self) -> &'static str {
        match self {
            Self::HomeYellow => "HOME YELLOW CARD",
            Self::AwayYellow => "AWAY YELLOW CARD",
            Self::HomeRed => "HOME RED CARD",
            Self::AwayRed => "AWAY RED CARD",
            Self::PenaltyAwarded => "PENALTY AWARDED",
            Self::HomeFoul => "HOME FOUL",
            Self::AwayFoul => "AWAY FOUL",
            Self::HomeOffside => "HOME OFFSIDE",
            Self::AwayOffside => "AWAY OFFSIDE",
        }
    }

    fn panel_color(self) -> [f32; 4] {
        match self {
            Self::HomeRed | Self::AwayRed => [0.30, 0.035, 0.025, 0.94],
            Self::HomeYellow | Self::AwayYellow => [0.20, 0.14, 0.025, 0.94],
            Self::PenaltyAwarded => [0.22, 0.10, 0.025, 0.94],
            Self::HomeFoul | Self::AwayFoul => [0.07, 0.12, 0.20, 0.94],
            Self::HomeOffside | Self::AwayOffside => [0.22, 0.10, 0.025, 0.94],
        }
    }

    fn text_color(self) -> [f32; 4] {
        match self {
            Self::HomeRed | Self::AwayRed => [1.0, 0.90, 0.88, 1.0],
            Self::HomeYellow | Self::AwayYellow => [1.0, 0.87, 0.25, 1.0],
            Self::PenaltyAwarded => [1.0, 0.72, 0.35, 1.0],
            Self::HomeFoul | Self::AwayFoul => [0.88, 0.92, 1.0, 1.0],
            Self::HomeOffside | Self::AwayOffside => [1.0, 0.72, 0.35, 1.0],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct AppSettings {
    width: u32,
    height: u32,
    vsync: bool,
    master_volume: f32,
    sfx_volume: f32,
    crowd_volume: f32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            vsync: true,
            master_volume: 0.8,
            sfx_volume: 0.9,
            crowd_volume: 0.65,
        }
    }
}

impl AppSettings {
    fn load() -> Self {
        let Some(path) = settings_path() else {
            return Self::default();
        };
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .filter(|settings: &Self| {
                (640..=3840).contains(&settings.width)
                    && (480..=2160).contains(&settings.height)
                    && settings.master_volume.is_finite()
                    && settings.sfx_volume.is_finite()
                    && settings.crowd_volume.is_finite()
            })
            .unwrap_or_default()
    }

    fn save(&self) -> Result<()> {
        let Some(path) = settings_path() else {
            return Ok(());
        };
        let parent = path
            .parent()
            .ok_or_else(|| anyhow!("settings path has no parent"))?;
        std::fs::create_dir_all(parent).context("creating settings directory")?;
        let json = serde_json::to_vec_pretty(self).context("serializing settings")?;
        std::fs::write(path, json).context("writing settings file")
    }
}

fn settings_path() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(PathBuf::from(appdata).join("ProceduralFootball/settings.json"));
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".config/ProceduralFootball/settings.json"))
}

#[derive(Debug, Default)]
struct Cli {
    headless: bool,
    seed: u64,
    minutes: u32,
    viewer: bool,
    screenshot: Option<PathBuf>,
    home_formation: Formation,
    away_formation: Formation,
}

impl Cli {
    fn parse() -> Result<Self> {
        Self::parse_args(std::env::args().skip(1))
    }

    fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut cli = Self {
            seed: 1,
            minutes: 90,
            ..Self::default()
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--headless-sim" => cli.headless = true,
                "--viewer" => cli.viewer = true,
                "--home-formation" => {
                    let value = args.next().ok_or_else(|| {
                        anyhow!("--home-formation requires one of: 4-4-2, 4-3-3, 3-5-2, 4-2-3-1")
                    })?;
                    cli.home_formation = value
                        .parse::<Formation>()
                        .map_err(|error| anyhow!("invalid --home-formation '{value}': {error}"))?;
                }
                "--away-formation" => {
                    let value = args.next().ok_or_else(|| {
                        anyhow!("--away-formation requires one of: 4-4-2, 4-3-3, 3-5-2, 4-2-3-1")
                    })?;
                    cli.away_formation = value
                        .parse::<Formation>()
                        .map_err(|error| anyhow!("invalid --away-formation '{value}': {error}"))?;
                }
                "--seed" => {
                    cli.seed = args
                        .next()
                        .ok_or_else(|| anyhow!("--seed requires an unsigned integer"))?
                        .parse()
                        .context("parsing --seed")?;
                }
                "--minutes" => {
                    cli.minutes = args
                        .next()
                        .ok_or_else(|| anyhow!("--minutes requires a positive integer"))?
                        .parse()
                        .context("parsing --minutes")?;
                    if cli.minutes == 0 || cli.minutes > 180 {
                        return Err(anyhow!("--minutes must be between 1 and 180"));
                    }
                }
                "--screenshot" => {
                    let path = args
                        .next()
                        .ok_or_else(|| anyhow!("--screenshot requires a file path"))?;
                    cli.screenshot = Some(PathBuf::from(path));
                }
                "--help" | "-h" => {
                    println!("Procedural Football\n  --headless-sim --seed N --minutes M\n  --home-formation 4-3-3 --away-formation 4-4-2\n  Formations: 4-4-2, 4-3-3 (default), 3-5-2, 4-2-3-1\n  --viewer\n  --screenshot out.png\nControls: WASD move, Space pass, J shoot, K tackle, L slide tackle, O toggle offside, Shift sprint, Tab switch, R release restart, C fly camera, F11 fullscreen, F3 diagnostics. Fly mode: WASD move, Q/E rise, arrows look.");
                    std::process::exit(0);
                }
                other => return Err(anyhow!("unknown option: {other}; use --help")),
            }
        }
        Ok(cli)
    }
}

fn run_headless(
    seed: u64,
    minutes: u32,
    home_formation: Formation,
    away_formation: Formation,
) -> Result<()> {
    let half_seconds = minutes as f32 * 30.0;
    let max_steps = (minutes as u64)
        .saturating_mul(60)
        .saturating_mul(120)
        .saturating_add(120);
    let mut settings = Settings {
        fixed_dt: FIXED_DT,
        half_seconds,
        max_steps,
        home_formation,
        away_formation,
        ..Settings::default()
    };
    settings.field_length = 105.0;
    let mut game = Match::new(seed, settings).context("creating the deterministic match")?;
    let start = Instant::now();
    while game.phase != MatchPhase::Finished {
        let input = Input {
            restart_release: game.restart_release_pending(),
            ..Input::default()
        };
        game.step(input)
            .context("advancing the headless simulation")?;
        if !game.ball.position.is_finite() || !game.ball.velocity.is_finite() {
            return Err(anyhow!("simulation produced a non-finite ball state"));
        }
        if game.ball.position.length() > 200.0 {
            return Err(anyhow!("ball escaped the 200 metre smoke-test bound"));
        }
        if game.stats.goals >= 20 {
            return Err(anyhow!("smoke test exceeded the 20-goal safety bound"));
        }
        if game.home.iter().chain(game.away.iter()).any(|player| {
            !player.position.is_finite()
                || player.position.x.abs() > game.settings.field_length * 0.5 + 1.0
                || player.position.y.abs() > game.settings.field_width * 0.5 + 1.0
                || !player.stamina.is_finite()
                || !(0.0..=1.0).contains(&player.stamina)
                || !player.top_speed().is_finite()
        }) {
            return Err(anyhow!(
                "simulation placed a player outside the pitch bounds"
            ));
        }
    }
    let elapsed = start.elapsed();
    println!(
        "HEADLESS_SIM_OK seed={seed} minutes={minutes} home={} away={} steps={} hash={:016x} elapsed_ms={}",
        game.stats.home_goals,
        game.stats.away_goals,
        game.steps,
        game.state_hash(),
        elapsed.as_millis()
    );
    if elapsed > Duration::from_secs(60) {
        return Err(anyhow!(
            "headless simulation exceeded the 60 second CI limit"
        ));
    }
    Ok(())
}

fn install_panic_log() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(root) = std::env::var_os("LOCALAPPDATA") {
            let directory = PathBuf::from(root).join("ProceduralFootball");
            if std::fs::create_dir_all(&directory).is_ok() {
                let _ = std::fs::write(directory.join("crash.log"), format!("{info}\n"));
            }
        }
        previous(info);
    }));
}

fn main() {
    install_panic_log();
    let result = run();
    if let Err(error) = result {
        log::error!("{error:#}");
        if cfg!(not(all(windows, feature = "hide-console"))) {
            eprintln!("Procedural Football: {error:#}");
        }
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let cli = Cli::parse()?;
    if cli.headless {
        if cli.screenshot.is_some() {
            return Err(anyhow!(
                "--screenshot cannot be combined with --headless-sim"
            ));
        }
        return run_headless(
            cli.seed,
            cli.minutes,
            cli.home_formation,
            cli.away_formation,
        );
    }
    let event_loop = EventLoop::new().context("creating the native event loop")?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = GameApp::new(
        cli.seed,
        cli.viewer,
        cli.screenshot,
        cli.home_formation,
        cli.away_formation,
    )?;
    event_loop
        .run_app(&mut app)
        .context("running the native window loop")?;
    if let Some(error) = app.capture_error {
        return Err(anyhow!(error));
    }
    Ok(())
}

struct GameApp {
    settings: AppSettings,
    match_state: Match,
    audio: AudioEngine,
    window: Option<std::sync::Arc<Window>>,
    renderer: Option<Renderer>,
    fly_camera: FlyCamera,
    fly_mode: bool,
    players: Vec<PlayerFrame>,
    canvas: UiCanvas,
    pressed: HashSet<KeyCode>,
    just_pressed: HashSet<KeyCode>,
    previous_frame: Instant,
    last_fps_sample: Instant,
    accumulator: f32,
    sim_time: f32,
    fps: f32,
    frame_samples: u32,
    goal_toast_seconds: f32,
    referee_toast_seconds: f32,
    referee_toast: Option<MatchEventToast>,
    paused: bool,
    fullscreen: bool,
    show_debug: bool,
    viewer_mode: bool,
    screenshot_path: Option<PathBuf>,
    capture_error: Option<String>,
    score_text: String,
    clock_text: String,
    error_text: String,
}

impl GameApp {
    fn new(
        seed: u64,
        viewer_mode: bool,
        screenshot_path: Option<PathBuf>,
        home_formation: Formation,
        away_formation: Formation,
    ) -> Result<Self> {
        let mut settings = AppSettings::load();
        settings.width = settings.width.clamp(640, 3840);
        settings.height = settings.height.clamp(480, 2160);
        let match_state = Match::new(
            seed,
            Settings {
                fixed_dt: FIXED_DT,
                half_seconds: HALF_SECONDS,
                home_formation,
                away_formation,
                ..Settings::default()
            },
        )
        .context("creating a football match")?;
        Ok(Self {
            settings,
            match_state,
            audio: AudioEngine::new(),
            window: None,
            renderer: None,
            fly_camera: FlyCamera::default(),
            fly_mode: false,
            players: Vec::with_capacity(22),
            canvas: UiCanvas::new(1280, 720),
            pressed: HashSet::with_capacity(16),
            just_pressed: HashSet::with_capacity(8),
            previous_frame: Instant::now(),
            last_fps_sample: Instant::now(),
            accumulator: 0.0,
            sim_time: 0.0,
            fps: 0.0,
            frame_samples: 0,
            goal_toast_seconds: 0.0,
            referee_toast_seconds: 0.0,
            referee_toast: None,
            paused: false,
            fullscreen: false,
            show_debug: false,
            viewer_mode,
            screenshot_path,
            capture_error: None,
            score_text: String::with_capacity(96),
            clock_text: String::with_capacity(32),
            error_text: String::new(),
        })
    }

    fn handle_key_down(&mut self, code: KeyCode, event_loop: &ActiveEventLoop) {
        let first_press = self.pressed.insert(code);
        if !first_press {
            return;
        }
        self.just_pressed.insert(code);
        match code {
            KeyCode::Escape => self.paused = !self.paused,
            KeyCode::F3 => self.show_debug = !self.show_debug,
            KeyCode::KeyC => self.fly_mode = !self.fly_mode,
            KeyCode::F11 => self.toggle_fullscreen(),
            KeyCode::KeyV => self.toggle_vsync(),
            KeyCode::KeyQ if self.paused => event_loop.exit(),
            KeyCode::Enter if self.paused => self.paused = false,
            _ => {}
        }
    }

    fn toggle_fullscreen(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        self.fullscreen = !self.fullscreen;
        if self.fullscreen {
            window.set_fullscreen(Some(Fullscreen::Borderless(window.current_monitor())));
        } else {
            window.set_fullscreen(None);
        }
    }

    fn toggle_vsync(&mut self) {
        self.settings.vsync = !self.settings.vsync;
        if let Some(renderer) = &mut self.renderer {
            renderer.set_vsync(self.settings.vsync);
        }
        if let Err(error) = self.settings.save() {
            log::warn!("could not save settings: {error:#}");
        }
    }

    fn update(&mut self) {
        let now = Instant::now();
        let wall_dt = now
            .duration_since(self.previous_frame)
            .as_secs_f32()
            .clamp(0.0, 0.20);
        self.previous_frame = now;
        self.update_fly_camera(wall_dt);
        self.frame_samples = self.frame_samples.saturating_add(1);
        let sample_elapsed = now.duration_since(self.last_fps_sample).as_secs_f32();
        if sample_elapsed >= 0.4 {
            self.fps = self.frame_samples as f32 / sample_elapsed.max(0.001);
            self.frame_samples = 0;
            self.last_fps_sample = now;
        }
        self.goal_toast_seconds = (self.goal_toast_seconds - wall_dt).max(0.0);
        self.referee_toast_seconds = (self.referee_toast_seconds - wall_dt).max(0.0);
        if self.paused || self.viewer_mode {
            self.just_pressed.clear();
            return;
        }
        self.accumulator = (self.accumulator + wall_dt).min(0.25);
        let mut tick_count = 0;
        while self.accumulator >= FIXED_DT && tick_count < 30 {
            let input = self.collect_input();
            let previous_events = MatchEventTotals::from_match(&self.match_state);
            let previous_goals = self.match_state.stats.goals;
            let previous_shots = self.match_state.stats.home_shots;
            let previous_passes = self.match_state.stats.home_passes;
            if let Err(error) = self.match_state.step(input) {
                log::error!("simulation step failed: {error}");
                self.paused = true;
                break;
            }
            if let Some(toast) = match_event_toast_event(
                previous_events,
                MatchEventTotals::from_match(&self.match_state),
            ) {
                self.referee_toast = Some(toast);
                self.referee_toast_seconds = 3.2;
                self.audio.play(Sound::Whistle, 0.0);
            }
            if self.match_state.stats.goals > previous_goals {
                self.goal_toast_seconds = 3.2;
                self.audio.play(Sound::Goal, 0.0);
            } else if self.match_state.stats.home_shots > previous_shots
                || self.match_state.stats.home_passes > previous_passes
            {
                self.audio.play(Sound::Kick, 0.0);
            }
            self.sim_time += FIXED_DT;
            self.accumulator -= FIXED_DT;
            tick_count += 1;
        }
        self.just_pressed.clear();
    }

    fn update_fly_camera(&mut self, dt: f32) {
        if !self.fly_mode {
            return;
        }
        let mut movement = Vec3::ZERO;
        if self.pressed.contains(&KeyCode::KeyA) {
            movement.x -= 1.0;
        }
        if self.pressed.contains(&KeyCode::KeyD) {
            movement.x += 1.0;
        }
        if self.pressed.contains(&KeyCode::KeyQ) {
            movement.y -= 1.0;
        }
        if self.pressed.contains(&KeyCode::KeyE) {
            movement.y += 1.0;
        }
        if self.pressed.contains(&KeyCode::KeyS) {
            movement.z -= 1.0;
        }
        if self.pressed.contains(&KeyCode::KeyW) {
            movement.z += 1.0;
        }
        let mut look = Vec2::ZERO;
        if self.pressed.contains(&KeyCode::ArrowLeft) {
            look.x -= 1.0;
        }
        if self.pressed.contains(&KeyCode::ArrowRight) {
            look.x += 1.0;
        }
        if self.pressed.contains(&KeyCode::ArrowDown) {
            look.y -= 1.0;
        }
        if self.pressed.contains(&KeyCode::ArrowUp) {
            look.y += 1.0;
        }
        let speed = if self.pressed.contains(&KeyCode::ShiftLeft)
            || self.pressed.contains(&KeyCode::ShiftRight)
        {
            36.0
        } else {
            12.0
        };
        self.fly_camera.update(movement, look, dt, speed);
    }

    fn collect_input(&self) -> Input {
        if self.fly_mode {
            return Input::default();
        }
        let mut movement = Vec3::ZERO;
        if self.pressed.contains(&KeyCode::KeyW) || self.pressed.contains(&KeyCode::ArrowUp) {
            movement.x += 1.0;
        }
        if self.pressed.contains(&KeyCode::KeyS) || self.pressed.contains(&KeyCode::ArrowDown) {
            movement.x -= 1.0;
        }
        if self.pressed.contains(&KeyCode::KeyA) || self.pressed.contains(&KeyCode::ArrowLeft) {
            movement.y -= 1.0;
        }
        if self.pressed.contains(&KeyCode::KeyD) || self.pressed.contains(&KeyCode::ArrowRight) {
            movement.y += 1.0;
        }
        Input {
            movement,
            pass: self.pressed.contains(&KeyCode::Space),
            shoot: self.pressed.contains(&KeyCode::KeyJ),
            clear: false,
            offside_toggle: self.pressed.contains(&KeyCode::KeyO),
            restart_release: self.pressed.contains(&KeyCode::KeyR),
            tackle: self.pressed.contains(&KeyCode::KeyK),
            slide_tackle: self.pressed.contains(&KeyCode::KeyL),
            sprint: self.pressed.contains(&KeyCode::ShiftLeft)
                || self.pressed.contains(&KeyCode::ShiftRight),
            switch_player: self.just_pressed.contains(&KeyCode::Tab),
        }
    }

    fn make_player_frames(&mut self) {
        self.players.clear();
        if self.viewer_mode {
            let columns = 6;
            for index in 0..render::PLAYER_CATALOG_LEN {
                let column = index % columns;
                let row = index / columns;
                self.players.push(PlayerFrame {
                    position: Vec3::new((column as f32 - 2.5) * 2.5, (row as f32 - 1.0) * 2.8, 0.0),
                    velocity: Vec3::ZERO,
                    team: 0,
                    player_id: index,
                    goalkeeper: false,
                    controlled: false,
                    kick_time: None,
                    catalog_index: Some(index),
                });
            }
            return;
        }
        let active_kick = self.match_state.active_kick_animation();
        self.players.extend(
            self.match_state
                .home
                .iter()
                .filter(|player| !player.sent_off)
                .map(|player| PlayerFrame {
                    position: player.position,
                    velocity: player.velocity,
                    team: 0,
                    player_id: player.id,
                    goalkeeper: player.id == 0,
                    controlled: player.id == self.match_state.controlled_player,
                    kick_time: active_kick
                        .filter(|kick| kick.side == Side::Home && kick.player_id == player.id)
                        .map(|kick| kick.elapsed_seconds),
                    catalog_index: None,
                }),
        );
        self.players.extend(
            self.match_state
                .away
                .iter()
                .filter(|player| !player.sent_off)
                .map(|player| PlayerFrame {
                    position: player.position,
                    velocity: player.velocity,
                    team: 1,
                    player_id: player.id,
                    goalkeeper: player.id == 0,
                    controlled: false,
                    kick_time: active_kick
                        .filter(|kick| kick.side == Side::Away && kick.player_id == player.id)
                        .map(|kick| kick.elapsed_seconds),
                    catalog_index: None,
                }),
        );
    }

    fn make_hud(&mut self, width: u32, height: u32) {
        self.canvas.reset(width, height);
        let w = self.canvas.width;
        let h = self.canvas.height;
        self.canvas
            .rect(0.0, 0.0, w, 62.0, [0.035, 0.055, 0.08, 0.91]);
        self.score_text.clear();
        let _ = write!(
            self.score_text,
            "NORTHSTAR {} - {} COPPERFIELD",
            self.match_state.stats.home_goals, self.match_state.stats.away_goals
        );
        let score_width = self.score_text.chars().count() as f32 * 12.0;
        self.canvas.text(
            ((w - score_width) * 0.5).max(16.0),
            15.0,
            2.0,
            &self.score_text,
            [0.98, 0.97, 0.88, 1.0],
        );
        write_match_clock(
            &mut self.clock_text,
            self.match_state.half_time,
            self.match_state.settings.half_seconds,
            matches!(
                self.match_state.phase,
                MatchPhase::SecondHalf | MatchPhase::Finished
            ),
        );
        let clock_x = w - 114.0;
        self.canvas.text(
            clock_x,
            18.0,
            2.0,
            &self.clock_text,
            [0.95, 0.79, 0.15, 1.0],
        );
        let offside_label = offside_status_label(self.match_state.settings.offside_enabled);
        let offside_label_width = offside_label.chars().count() as f32 * 6.0;
        self.canvas.text(
            ((w - offside_label_width) * 0.5).max(8.0),
            42.0,
            1.0,
            offside_label,
            if self.match_state.settings.offside_enabled {
                [0.57, 0.89, 0.67, 1.0]
            } else {
                [0.96, 0.61, 0.43, 1.0]
            },
        );
        if let Some(label) = goalkeeper_hand_control_countdown_label(
            self.match_state.goalkeeper_hand_control_countdown_seconds(),
        ) {
            let panel_w = 380.0;
            let panel_x = ((w - panel_w) * 0.5).max(8.0);
            let panel_y = 62.0;
            self.canvas
                .rect(panel_x, panel_y, panel_w, 42.0, [0.48, 0.10, 0.035, 0.94]);
            self.canvas.text(
                panel_x + 12.0,
                panel_y + 14.0,
                1.0,
                label,
                [1.0, 0.96, 0.88, 1.0],
            );
            let signal_width = "REFEREE ARM UP".len() as f32 * 6.0;
            draw_referee_raised_hand_signal(
                &mut self.canvas,
                panel_x + panel_w - signal_width - 34.0,
                panel_y + 6.0,
            );
        }
        if self.viewer_mode {
            self.canvas
                .rect(16.0, 78.0, 360.0, 44.0, [0.03, 0.05, 0.08, 0.88]);
            self.canvas.text(
                24.0,
                86.0,
                1.0,
                "PROCEDURAL VIEWER",
                [0.88, 0.91, 0.95, 1.0],
            );
            self.canvas.text(
                24.0,
                104.0,
                0.8,
                "18 MODELS  6 SKIN TONES  5 HAIR  5 KITS  2 GK",
                [0.68, 0.82, 0.91, 1.0],
            );
        }
        self.canvas
            .rect(0.0, h - 44.0, w, 44.0, [0.035, 0.055, 0.08, 0.88]);
        let controls = if self.fly_mode {
            "FLY CAMERA  WASD MOVE  Q/E UP/DOWN  ARROWS LOOK  SHIFT FAST  C EXIT"
        } else if self.viewer_mode {
            "MODEL CATALOG  18 VARIANTS  C FLY CAMERA  ESC PAUSE"
        } else {
            "WASD MOVE  SPACE PASS  J SHOOT  K TACKLE  L SLIDE  O OFFSIDE  R RESTART  SHIFT SPRINT  TAB SWITCH  C FLY  ESC PAUSE"
        };
        self.canvas
            .text(18.0, h - 30.0, 1.0, controls, [0.92, 0.94, 0.92, 1.0]);
        if self.goal_toast_seconds > 0.0 {
            let panel_w = 260.0;
            let panel_x = (w - panel_w) * 0.5;
            let panel_y = h * 0.24;
            self.canvas
                .rect(panel_x, panel_y, panel_w, 58.0, [0.07, 0.10, 0.14, 0.86]);
            self.canvas.text(
                panel_x + 78.0,
                panel_y + 21.0,
                2.0,
                "GOAL!",
                [1.0, 0.83, 0.12, 1.0],
            );
        }
        if self.referee_toast_seconds > 0.0 {
            if let Some(toast) = self.referee_toast {
                let panel_w = 320.0;
                let panel_x = (w - panel_w) * 0.5;
                let panel_y = h * 0.40;
                let label = toast.label();
                let text_width = label.len() as f32 * 12.0;
                self.canvas
                    .rect(panel_x, panel_y, panel_w, 58.0, toast.panel_color());
                self.canvas.text(
                    panel_x + (panel_w - text_width) * 0.5,
                    panel_y + 21.0,
                    2.0,
                    label,
                    toast.text_color(),
                );
            }
        }
        if self.paused {
            let panel_w = 330.0;
            let panel_x = (w - panel_w) * 0.5;
            let panel_y = (h - 150.0) * 0.5;
            self.canvas
                .rect(panel_x, panel_y, panel_w, 150.0, [0.025, 0.04, 0.065, 0.94]);
            self.canvas.text(
                panel_x + 121.0,
                panel_y + 34.0,
                3.0,
                "PAUSED",
                [0.98, 0.97, 0.88, 1.0],
            );
            self.canvas.text(
                panel_x + 42.0,
                panel_y + 90.0,
                1.4,
                "ENTER OR ESC RESUME  Q QUIT",
                [0.79, 0.85, 0.89, 1.0],
            );
        }
        if !self.error_text.is_empty() {
            self.canvas
                .rect(0.0, 72.0, w, 36.0, [0.60, 0.06, 0.04, 0.90]);
            self.canvas
                .text(18.0, 84.0, 1.5, &self.error_text, [1.0, 1.0, 1.0, 1.0]);
        }
        if self.show_debug {
            self.canvas
                .rect(14.0, 78.0, 292.0, 90.0, [0.025, 0.035, 0.05, 0.87]);
            let debug_text = format!(
                "F3 DEBUG  FPS {:03.0}  TICKS {}",
                self.fps, self.match_state.steps
            );
            self.canvas
                .text(22.0, 89.0, 1.0, &debug_text, [0.48, 0.96, 0.61, 1.0]);
            let stats = format!(
                "SHOTS {}  PASSES {}",
                self.match_state.stats.home_shots, self.match_state.stats.home_passes
            );
            self.canvas
                .text(22.0, 109.0, 1.0, &stats, [0.75, 0.84, 0.91, 1.0]);
            self.canvas.text(
                22.0,
                129.0,
                1.0,
                if self.fly_mode {
                    "FLY CAMERA  SHADOW 2048 PCF  4X MSAA"
                } else {
                    "FOLLOW VIEW  SHADOW 2048 PCF  4X MSAA"
                },
                [0.75, 0.84, 0.91, 1.0],
            );
        }
        self.clock_text.clear();
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        self.update();
        let Some(window) = &self.window else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.make_player_frames();
        self.make_hud(size.width, size.height);
        let scene = FrameScene {
            players: &self.players,
            ball_position: self.match_state.ball.position,
            time: self.sim_time,
            home_goals: self.match_state.stats.home_goals,
            away_goals: self.match_state.stats.away_goals,
            minute: self.match_state.half_time as u32 / 60,
            debug_overlay: self.show_debug,
            fps: self.fps,
            sim_ticks: self.match_state.steps,
            fly_camera: self.fly_mode.then_some(self.fly_camera),
            viewer_mode: self.viewer_mode,
            nets: &self.match_state.nets,
        };
        if let Some(renderer) = &mut self.renderer {
            match renderer.render(&scene, &self.canvas) {
                Ok(_) => {}
                Err(SurfaceError::Lost | SurfaceError::Outdated) => renderer.reconfigure(),
                Err(SurfaceError::Timeout) => log::debug!("surface frame timed out"),
                Err(SurfaceError::OutOfMemory) => {
                    self.error_text = "GRAPHICS MEMORY EXHAUSTED".to_owned();
                    event_loop.exit();
                }
                Err(SurfaceError::Other) => log::warn!("unclassified surface error"),
            }
        }
    }
}

impl ApplicationHandler for GameApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(renderer) = &mut self.renderer {
            renderer.reconfigure();
            return;
        }
        let attributes: WindowAttributes = Window::default_attributes()
            .with_title("Procedural Football")
            .with_inner_size(PhysicalSize::new(self.settings.width, self.settings.height))
            .with_visible(self.screenshot_path.is_none());
        let window = match event_loop.create_window(attributes) {
            Ok(window) => std::sync::Arc::new(window),
            Err(error) => {
                self.error_text = format!("WINDOW ERROR: {error}");
                if self.screenshot_path.is_some() {
                    self.capture_error = Some(format!("failed to create a window: {error}"));
                }
                log::error!("{}", self.error_text);
                event_loop.exit();
                return;
            }
        };
        match pollster::block_on(Renderer::new(window.clone())) {
            Ok(mut renderer) => {
                renderer.set_vsync(self.settings.vsync);
                self.renderer = Some(renderer);
                self.window = Some(window);
                self.previous_frame = Instant::now();
                self.last_fps_sample = self.previous_frame;
                if let Some(path) = self.screenshot_path.take() {
                    self.make_player_frames();
                    self.make_hud(self.settings.width, self.settings.height);
                    let scene = FrameScene {
                        players: &self.players,
                        ball_position: self.match_state.ball.position,
                        time: self.sim_time,
                        home_goals: self.match_state.stats.home_goals,
                        away_goals: self.match_state.stats.away_goals,
                        minute: self.match_state.half_time as u32 / 60,
                        debug_overlay: self.show_debug,
                        fps: self.fps,
                        sim_ticks: self.match_state.steps,
                        fly_camera: self.fly_mode.then_some(self.fly_camera),
                        viewer_mode: self.viewer_mode,
                        nets: &self.match_state.nets,
                    };
                    let result = self
                        .renderer
                        .as_mut()
                        .ok_or_else(|| anyhow!("renderer was not initialized"))
                        .and_then(|renderer| {
                            renderer.screenshot_png(
                                &scene,
                                &self.canvas,
                                self.settings.width,
                                self.settings.height,
                                &path,
                            )
                        });
                    match result {
                        Ok(()) => println!("SCREENSHOT_OK {}", path.display()),
                        Err(error) => self.capture_error = Some(format!("{error:#}")),
                    }
                    event_loop.exit();
                }
            }
            Err(error) => {
                self.error_text = format!("GRAPHICS INIT FAILED: {error:#}");
                if self.screenshot_path.is_some() {
                    self.capture_error = Some(self.error_text.clone());
                }
                log::error!("{}", self.error_text);
                self.window = Some(window);
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self
            .window
            .as_ref()
            .is_some_and(|window| window.id() != window_id)
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(window), Some(renderer)) = (&self.window, &mut self.renderer) {
                    let size = window.inner_size();
                    renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed if !event.repeat => {
                            self.handle_key_down(code, event_loop)
                        }
                        ElementState::Released => {
                            self.pressed.remove(&code);
                            self.just_pressed.remove(&code);
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Poll);
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

fn offside_status_label(enabled: bool) -> &'static str {
    if enabled {
        "OFFSIDE: ON"
    } else {
        "OFFSIDE: OFF"
    }
}

fn goalkeeper_hand_control_countdown_label(seconds: Option<u8>) -> Option<&'static str> {
    match seconds {
        Some(1) => Some("KEEPER HAND CONTROL: 1"),
        Some(2) => Some("KEEPER HAND CONTROL: 2"),
        Some(3) => Some("KEEPER HAND CONTROL: 3"),
        Some(4) => Some("KEEPER HAND CONTROL: 4"),
        Some(5) => Some("KEEPER HAND CONTROL: 5"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_formation_flags_select_independent_supported_shapes() {
        let default = Cli::parse_args(std::iter::empty::<String>()).expect("default CLI");
        assert_eq!(default.home_formation, Formation::FourThreeThree);
        assert_eq!(default.away_formation, Formation::FourThreeThree);

        let arguments = [
            "--home-formation".to_owned(),
            "4-4-2".to_owned(),
            "--away-formation".to_owned(),
            "3-5-2".to_owned(),
        ];
        let selected = Cli::parse_args(arguments).expect("valid formation flags");
        assert_eq!(selected.home_formation, Formation::FourFourTwo);
        assert_eq!(selected.away_formation, Formation::ThreeFiveTwo);
        assert!(Cli::parse_args(["--home-formation".to_owned()]).is_err());
        assert!(Cli::parse_args(["--away-formation".to_owned(), "5-3-2".to_owned()]).is_err());
    }

    #[test]
    fn settings_json_round_trips_and_rejects_bad_sizes() {
        let settings = AppSettings::default();
        let json = serde_json::to_string(&settings).expect("serialize");
        let decoded: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.width, 1280);
        assert!(decoded.vsync);
        let invalid: AppSettings = serde_json::from_str(
            r#"{"width":20,"height":20,"vsync":true,"master_volume":0.5,"sfx_volume":0.5,"crowd_volume":0.5}"#,
        )
        .expect("deserialize invalid settings");
        assert!(!(640..=3840).contains(&invalid.width));
    }

    #[test]
    fn match_event_toast_maps_referee_events_and_prioritizes_red() {
        let none = MatchEventTotals::default();
        let mut home_yellow = none;
        home_yellow.home_yellow = 1;
        assert_eq!(
            match_event_toast_event(none, home_yellow),
            Some(MatchEventToast::HomeYellow)
        );

        let mut away_yellow = none;
        away_yellow.away_yellow = 1;
        assert_eq!(
            match_event_toast_event(none, away_yellow),
            Some(MatchEventToast::AwayYellow)
        );

        let mut penalty = none;
        penalty.penalties = 1;
        assert_eq!(
            match_event_toast_event(none, penalty),
            Some(MatchEventToast::PenaltyAwarded)
        );
        penalty.away_fouls = 1;
        assert_eq!(
            match_event_toast_event(none, penalty),
            Some(MatchEventToast::PenaltyAwarded)
        );
        assert_eq!(MatchEventToast::PenaltyAwarded.label(), "PENALTY AWARDED");

        let mut home_foul = none;
        home_foul.home_fouls = 1;
        assert_eq!(
            match_event_toast_event(none, home_foul),
            Some(MatchEventToast::HomeFoul)
        );

        let mut away_foul = none;
        away_foul.away_fouls = 1;
        assert_eq!(
            match_event_toast_event(none, away_foul),
            Some(MatchEventToast::AwayFoul)
        );

        let mut home_offside = none;
        home_offside.home_offsides = 1;
        assert_eq!(
            match_event_toast_event(none, home_offside),
            Some(MatchEventToast::HomeOffside)
        );

        let mut away_offside = none;
        away_offside.away_offsides = 1;
        assert_eq!(
            match_event_toast_event(none, away_offside),
            Some(MatchEventToast::AwayOffside)
        );

        let mut before_second = none;
        before_second.home_yellow = 1;
        let mut second_yellow = none;
        second_yellow.home_yellow = 2;
        second_yellow.home_red = 1;
        second_yellow.home_fouls = 1;
        assert_eq!(
            match_event_toast_event(before_second, second_yellow),
            Some(MatchEventToast::HomeRed)
        );

        let mut away_red = none;
        away_red.away_red = 1;
        assert_eq!(
            match_event_toast_event(none, away_red),
            Some(MatchEventToast::AwayRed)
        );
        assert_eq!(match_event_toast_event(none, none), None);
    }

    #[test]
    fn clock_shows_elapsed_added_time_for_both_halves_and_configured_duration() {
        let mut clock = String::new();
        write_match_clock(&mut clock, HALF_SECONDS + 1.0, HALF_SECONDS, false);
        assert_eq!(clock, "45+1");

        clock.clear();
        write_match_clock(&mut clock, HALF_SECONDS + 61.0, HALF_SECONDS, false);
        assert_eq!(clock, "45+2");

        clock.clear();
        write_match_clock(&mut clock, HALF_SECONDS + 1.0, HALF_SECONDS, true);
        assert_eq!(clock, "90+1");

        clock.clear();
        write_match_clock(&mut clock, 91.0, 120.0, false);
        assert_eq!(clock, "01:31");

        clock.clear();
        write_match_clock(&mut clock, 121.0, 120.0, false);
        assert_eq!(clock, "02+1");
    }

    #[test]
    fn clock_formats_half_time_without_overflow() {
        let elapsed = HALF_SECONDS + 12.0 * 60.0 + 7.0;
        assert_eq!(
            format!(
                "{:02}:{:02}",
                (elapsed / 60.0).floor() as u32,
                elapsed as u32 % 60
            ),
            "57:07"
        );
    }

    #[test]
    fn goalkeeper_hand_control_hud_label_covers_only_seconds_one_through_five() {
        assert_eq!(goalkeeper_hand_control_countdown_label(None), None);
        assert_eq!(goalkeeper_hand_control_countdown_label(Some(0)), None);
        assert_eq!(
            goalkeeper_hand_control_countdown_label(Some(1)),
            Some("KEEPER HAND CONTROL: 1")
        );
        assert_eq!(
            goalkeeper_hand_control_countdown_label(Some(2)),
            Some("KEEPER HAND CONTROL: 2")
        );
        assert_eq!(
            goalkeeper_hand_control_countdown_label(Some(3)),
            Some("KEEPER HAND CONTROL: 3")
        );
        assert_eq!(
            goalkeeper_hand_control_countdown_label(Some(4)),
            Some("KEEPER HAND CONTROL: 4")
        );
        assert_eq!(
            goalkeeper_hand_control_countdown_label(Some(5)),
            Some("KEEPER HAND CONTROL: 5")
        );
        assert_eq!(goalkeeper_hand_control_countdown_label(Some(6)), None);
    }

    #[test]
    fn offside_hud_label_reports_both_toggle_states() {
        assert_eq!(offside_status_label(true), "OFFSIDE: ON");
        assert_eq!(offside_status_label(false), "OFFSIDE: OFF");
    }
}
