# Progress

## Current state

The public repository contains a native Rust prototype. The buildable bootstrap was pushed directly to `main` as `adf813c` because the GitHub repository was empty. PR #1, [fix/windows-ci-clippy](https://github.com/pes3idd-spec/procedural-football/pull/1), was merged as `dbc7741` after green Windows checks. The M0 prerelease [`v0.1.0`](https://github.com/pes3idd-spec/procedural-football/releases/tag/v0.1.0) is published; download the [Windows x64 ZIP](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip) and its [SHA-256 file](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip.sha256). The downloaded release ZIP's checksum was verified and its contents are `football.exe`, `README.md` and `LICENSE`. This is a playable prototype, not the requested complete game.

## Milestones

| Milestone | Status | Notes |
| --- | --- | --- |
| M0 — workspace and native window | Complete | Pinned seven-crate workspace, native event loop, wgpu surface, CLI and workflows are merged. Windows CI and the tag-triggered release workflow passed; `v0.1.0` is published as a prerelease. |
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

Windows CI passed formatting, Clippy, workspace tests, the 90-minute simulation (483 ms), screenshot PNG generation, the `x86_64-pc-windows-msvc` release build and ZIP artifact upload. The main-branch run and the tag-triggered Windows Release run also succeeded. The tagged release ZIP and SHA-256 file were downloaded; checksum verification passed, and the archive contains `football.exe`, `README.md` and `LICENSE`. These checks do not verify audio hardware, an interactive playthrough on a user's GPU, or the 60 FPS performance target. The sandbox has no `DISPLAY`, `WAYLAND_DISPLAY` or `/dev/dri`, so local GPU capture is unavailable.

## Next

1. Continue M1 and later work on dedicated branches with green PR checks.
2. Do not publish `v1.0.0` until the documented limitations and gameplay acceptance requirements are addressed.
