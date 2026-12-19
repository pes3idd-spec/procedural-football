#![forbid(unsafe_code)]
//! Native wgpu rendering for the procedural football game.

mod renderer;

pub use renderer::{FrameScene, PlayerFrame, RenderStats, Renderer};
pub use wgpu::SurfaceError;
