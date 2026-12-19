# Progress

## Current state

The public repository contains a native Rust prototype. The buildable bootstrap was pushed directly to `main` as `adf813c` because the GitHub repository was empty. PR #1, [fix/windows-ci-clippy](https://github.com/pes3idd-spec/procedural-football/pull/1), merged as `dbc7741`, and PR #2, [docs/v0.1-release-status](https://github.com/pes3idd-spec/procedural-football/pull/2), merged as `aba5cb7`; both had green Windows checks. The M0 prerelease [`v0.1.0`](https://github.com/pes3idd-spec/procedural-football/releases/tag/v0.1.0) is published; download the [Windows x64 ZIP](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip) and its [SHA-256 file](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip.sha256). The downloaded release ZIP's checksum was verified and its contents are `football.exe`, `README.md` and `LICENSE`. This is a playable prototype, not the requested complete game.

## Milestones

| Milestone | Status | Notes |
| --- | --- | --- |
| M0 — workspace and native window | Complete | Pinned seven-crate workspace, native event loop, wgpu surface, CLI and workflows are merged. Windows CI and the tag-triggered release workflow passed; `v0.1.0` is published as a prerelease. |
| M1 — renderer and screenshot | Verified | PR #3 adds a keyboard fly camera and 2048² directional depth shadow map with 3×3 PCF in window and screenshot passes. Windows CI run [50488414204](https://github.com/pes3idd-spec/procedural-football/actions/runs/50488414204) passed and logged `SCREENSHOT_PNG_OK`; the native release build and package also passed. The full game remains incomplete. |
| M2 — procedural models | Partial | Low-poly generated players, ball, goals and crowd-like stadium geometry exist. Full kit atlas, all player variants, skeleton skinning, and `--viewer` catalog are not complete. |
| M3 — animation | Partial | Gait, clip/interpolation utilities and two-bone IK primitives have unit tests. Required authored clips, state machine, blend spaces, foot locking and runtime skeletal skinning are incomplete. |
| M4 — ball and basic play | Partial | Passing/shooting input, simple ball motion/collision and scoring exist. Detailed spin/drag/contact physics, receiving/dribbling, net/post interactions and animation-timed kick contact are incomplete. |
| M5 — 11v11 match | Partial | Deterministic teams, basic player movement/AI, match clock and goals exist. Full set pieces, referee flow, offside/fouls/cards, goalkeepers, formations and tactical/utility AI are incomplete. |
| M6 — game layer | Partial | Basic HUD, keyboard controls, following camera and synthesized effects exist. Menus, local multiplayer, controller support, radar, complete stats, replay and camera suite are not present. |
| M7 — polish | Not complete | Settings persistence, fullscreen, vsync and diagnostics are present. Presets, complete audio mixing, flags/celebrations, advanced rules, icon and optimization targets remain. |
| M8 — documentation and v1.0 | In progress | README, changelog, architecture, decisions, progress, known limitations and Windows workflows are present. No v1.0 release is published; substantial gameplay requirements remain incomplete. |

## Verification performed locally

On the Linux sandbox, these checks passed on `feat/m1-renderer` after the shadow-frustum and PCF-edge fixes:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace` — 25 unit tests passed, plus doc-test harnesses.
- `cargo run -p football -- --headless-sim --seed 1 --minutes 90` — `HEADLESS_SIM_OK seed=1 minutes=90 home=0 away=0 steps=648120 hash=1e9ce61f58b4c686 elapsed_ms=1793`.
- `cargo check --workspace --all-targets`
- `git diff --check`

The local machine has no display or graphics device, so it cannot validate runtime WGSL pipeline creation or capture a screenshot. Windows CI run [50488414204](https://github.com/pes3idd-spec/procedural-football/actions/runs/50488414204) exercised the runtime screenshot path and logged `SCREENSHOT_PNG_OK` for the M1 branch.

Windows CI passed formatting, Clippy, workspace tests, the 90-minute simulation (483 ms), screenshot PNG generation, the `x86_64-pc-windows-msvc` release build and ZIP artifact upload. The main-branch run and the tag-triggered Windows Release run also succeeded. The tagged release ZIP and SHA-256 file were downloaded; checksum verification passed, and the archive contains `football.exe`, `README.md` and `LICENSE`. These checks do not verify audio hardware, an interactive playthrough on a user's GPU, or the 60 FPS performance target. The sandbox has no `DISPLAY`, `WAYLAND_DISPLAY` or `/dev/dri`, so local GPU capture is unavailable.

## Next

1. Merge the verified M1 PR, then continue M2–M8 on dedicated branches with green PR checks.
2. Do not publish `v1.0.0` until the documented limitations and gameplay acceptance requirements are addressed.
