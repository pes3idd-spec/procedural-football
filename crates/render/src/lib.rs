#![forbid(unsafe_code)]
//! Native wgpu rendering for the procedural football game.

mod camera;
mod goal_net;
mod renderer;

/// Number of generated model appearances available to the native viewer.
pub const PLAYER_CATALOG_LEN: usize = modelgen::PLAYER_CATALOG_LEN;

pub use camera::FlyCamera;
pub use renderer::{FrameScene, PlayerFrame, RenderStats, Renderer};
pub use wgpu::SurfaceError;
