# Architecture

## Project shape

The application is a native Rust desktop executable. `winit` owns the OS window and event loop; `wgpu` submits custom WGSL render passes. No game engine, browser, WebView, ECS or scene-graph framework is used. Procedural geometry and all game logic live in this repository.

| Crate | Responsibility |
| --- | --- |
| `modelgen` | CPU-side mesh primitives, football pitch/stadium pieces, player/ball geometry, bounds and mesh validation. |
| `sim` | Deterministic fixed-step match state, teams, player movement, possession/receiving, event-timed pass/shot contact, ball behavior, goal-net spring state, scoring and basic AI. |
| `anim` | Custom animation primitives, interpolation/blending, procedural gait, analytic two-bone IK, and a Rust-authored short-kick clip with deterministic event playback. |
| `render` | Native surface/device setup, WGSL pipelines, procedural stadium/player/ball draw data, HUD pass and offscreen PNG readback. |
| `ui` | Resolution-aware batched rectangles, generated pixel glyphs and indexed 2D HUD geometry. |
| `audio` | Synthesized effect samples and optional Windows audio output; the absence of an audio device is non-fatal. |
| `football` | CLI, settings, panic logging, event loop, keyboard input, fixed-step scheduling and integration of the crates. |

## Runtime flow

The game initializes settings and a seeded match, then creates a native `winit` window and a `wgpu` surface/device. Input is collected from physical keyboard keys. Each rendered frame advances the match using an accumulator at a fixed 120 Hz step, updates generated player/HUD data, and submits a world pass followed by batched HUD geometry. Vsync and borderless fullscreen can be toggled during play.

The match simulator uses its own deterministic PCG32 generator and fixed-step input/state updates. Pass and shot inputs are separate rising-edge requests; simultaneous new presses favor shot. The simulation builds the authored short-kick clip from the generated 22-joint rig and advances its `EventCursor` at 120 Hz. The clip's `ball_contact` marker is the only point where a pass or shot changes ball velocity or shot statistics. Control is checked both when the request starts and at contact, held inputs do not repeat, and a pre-contact action is canceled if control or the selected player changes. Both input latches and the action cursor are included in the deterministic match hash. Possession attaches the ball to a stable player identity while receiving traps slow nearby balls; successful teammate receptions complete pending passes. Valid goals inject impulses into a damped 9×5 net-state grid. The renderer maps columns to pitch-width/world-Z and rows to height/world-Y; spring displacement moves each rear-net strand inward along signed world X for the positive- and negative-X goals. Bilinear sampling converts the node grid to strand positions, and reusable dynamic vertex/index buffers avoid per-frame geometry allocations. This is visual deformation only: there is no physical ball/net collision or absorption. Headless mode avoids creating a window or graphics device and runs the same simulation loop, which makes deterministic hashes and CI smoke tests repeatable. Screenshot mode creates a hidden native window, renders a single scene into an offscreen multisampled target, maps the image back to CPU memory, and encodes PNG bytes. Adapter selection first requests a high-performance compatible adapter and then asks for a fallback adapter (including WARP where exposed by the platform) if the preferred request fails.

`anim::short_kick_clip(&skeleton)` provides a sampleable, non-looping authored clip for a validated standard 22-joint skeleton. Keyframes contain full parent-local transforms copied from that skeleton bind pose, with authored local rotations composed onto bind rotations; callers must supply the same skeleton used for skinning. `EventCursor` advances monotonically in seconds and reports event labels crossed in `(previous_time, next_time]`; it clamps non-looping playback, orders repeated loop events by absolute occurrence, and rejects invalid advances. The simulation now consumes `ball_contact` for pass/shot effects, while sampling and rendering the kick pose remain unconnected.

## Dependency policy

External dependencies are limited to the specification’s low-level list: `winit`, `wgpu`, `pollster`, `glam`, `bytemuck`, `cpal` (Windows only), `serde`, `serde_json`, `log`, `env_logger`, `anyhow`, and `png` for screenshots. The `sim` crate depends on the workspace's `anim` and `modelgen` crates to use the authored clip and canonical generated rig; no external animation or physics framework is added. The entire workspace is pinned by `Cargo.lock`; every crate has `#![forbid(unsafe_code)]` where application code is defined. Transitive dependencies are locked, not vendored.

## Windows packaging

GitHub Actions targets `x86_64-pc-windows-msvc` on `windows-latest`. Desktop release builds use the default `hide-console` feature. CI uses a console-enabled executable for the 90-minute headless smoke test, then packages the hidden-console `football.exe` together with `README.md` and `LICENSE` in a ZIP. A tagged release also attaches a SHA-256 text file.

## Deliberate current simplifications

This is a prototype architecture, not a completed simulation or renderer. The renderer has a directional shadow map and dynamically deformed rear-net strands, but still uses low-poly generated meshes, CPU skinning only for the controlled player, a simple following camera, no multi-camera system and no high-performance crowd instancing. The simulator currently covers a deliberately small subset of football rules; net strands are visual only and do not absorb or collide with the ball. These features and their present state are listed in [known limitations](KNOWN_LIMITATIONS.md).
