# Progress

## Current state

The public repository contains a native Rust prototype. The buildable bootstrap was pushed directly to `main` as `adf813c` because the GitHub repository was empty. PR #1, [fix/windows-ci-clippy](https://github.com/pes3idd-spec/procedural-football/pull/1), is open at `c52d923`. After fixing the smoke-test timer and HUD depth attachment, both Windows CI runs passed all checks: formatting, Clippy, workspace tests, the 90-minute simulation, screenshot PNG generation, Windows release build, packaging and artifact upload. The smoke test reported hash `1e9ce61f58b4c686` in 483 ms, and the ZIP artifact was inspected to confirm it contains `football.exe`, `README.md` and `LICENSE`. Merge and the M0 `v0.1.0` prerelease remain pending. This is a playable prototype, not the requested complete game.

## Milestones

| Milestone | Status | Notes |
| --- | --- | --- |
| M0 — workspace and native window | In progress | Pinned seven-crate workspace, native event loop, wgpu surface, CLI and workflows exist. Both Windows CI checks pass, including release build and ZIP artifact verification. Merge and the `v0.1.0` prerelease are the remaining M0 delivery steps. |
| M1 — renderer and screenshot | Partial | Procedural field/stadium/player/ball rendering, 4× MSAA, HUD and offscreen PNG code exist. Windows CI generated a valid screenshot PNG. No shadow map or fly camera. |
| M2 — procedural models | Partial | Low-poly generated players, ball, goals and crowd-like stadium geometry exist. Full kit atlas, all player variants, skeleton skinning, and `--viewer` catalog are not complete. |
| M3 — animation | Partial | Gait, clip/interpolation utilities and two-bone IK primitives have unit tests. Required authored clips, state machine, blend spaces, foot locking and runtime skeletal skinning are incomplete. |
| M4 — ball and basic play | Partial | Passing/shooting input, simple ball motion/collision and scoring exist. Detailed spin/drag/contact physics, receiving/dribbling, net/post interactions and animation-timed kick contact are incomplete. |
| M5 — 11v11 match | Partial | Deterministic teams, basic player movement/AI, match clock and goals exist. Full set pieces, referee flow, offside/fouls/cards, goalkeepers, formations and tactical/utility AI are incomplete. |
| M6 — game layer | Partial | Basic HUD, keyboard controls, following camera and synthesized effects exist. Menus, local multiplayer, controller support, radar, complete stats, replay and camera suite are not present. |
| M7 — polish | Not complete | Settings persistence, fullscreen, vsync and diagnostics are present. Presets, complete audio mixing, flags/celebrations, advanced rules, icon and optimization targets remain. |
| M8 — documentation and v1.0 | In progress | README, changelog, architecture, decisions, progress, known limitations and Windows workflows are present. No v1.0 release is published; substantial gameplay requirements remain incomplete. |

## Verification performed locally

On the Linux sandbox, the following passed after the screenshot CLI integration and lint/test fixes:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace` — 21 unit tests passed, plus doc-test harnesses.
- `cargo run -p football -- --headless-sim --seed 1 --minutes 90` — `HEADLESS_SIM_OK seed=1 minutes=90 home=0 away=0 steps=648120 hash=1e9ce61f58b4c686 elapsed_ms=1801`.
- `cargo check --workspace --all-targets`

Windows CI on `c52d923` also passed formatting, Clippy, workspace tests, the 90-minute simulation (483 ms), screenshot PNG generation, the `x86_64-pc-windows-msvc` release build and artifact upload. The downloaded ZIP was checked to contain `football.exe`, `README.md` and `LICENSE`. These checks do not verify audio hardware, an interactive playthrough on a user's GPU, or the 60 FPS performance target. The sandbox has no `DISPLAY`, `WAYLAND_DISPLAY` or `/dev/dri`, so local GPU capture is unavailable.

## Next

1. Merge PR #1 now that both required Windows CI checks are green.
2. Publish the `v0.1.0` prerelease from the merged M0 baseline.
3. Continue remaining milestones; do not publish `v1.0.0` until the documented limitations and acceptance requirements are addressed.
