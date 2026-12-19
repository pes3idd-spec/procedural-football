#![forbid(unsafe_code)]
//! Native wgpu rendering for the procedural football game.

mod camera;
mod renderer;

pub use camera::FlyCamera;
pub use renderer::{FrameScene, PlayerFrame, RenderStats, Renderer};
pub use wgpu::SurfaceError;
