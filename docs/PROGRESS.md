# Progress

## Current state

The public repository contains a native Rust prototype. The buildable bootstrap was pushed directly to `main` as `adf813c` because the GitHub repository was empty. The first follow-up fix is on branch `fix/windows-ci-clippy` in [PR #1](https://github.com/pes3idd-spec/procedural-football/pull/1), commit `6f6568d`; its Windows formatting, Clippy and workspace tests passed, but the smoke-test step timed the first Cargo build and failed the 60-second threshold. The pending PR changes build the console-enabled binary before timing direct simulation execution and make screenshot startup failures return a nonzero result, so an unavailable Windows display can be detected by the probe. These fixes and the documentation updates are awaiting a new Windows Actions run. No release tag or downloadable release exists yet. This is a playable prototype, not the requested complete game.

## Milestones

| Milestone | Status | Notes |
| --- | --- | --- |
| M0 — workspace and native window | Partial | Pinned seven-crate workspace, event loop, wgpu surface, CLI and build profiles exist. Formatting, Clippy and workspace tests passed on Windows CI; the smoke-test timing and screenshot-probe corrections are awaiting rerun. The `v0.1.0` prerelease has not been completed. |
| M1 — renderer and screenshot | Partial | Procedural field/stadium/player/ball rendering, 4× MSAA, HUD and offscreen PNG code exist. No shadow map or fly camera; screenshot output has not been exercised because this Linux sandbox has no display or GPU device. |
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
- `cargo run -p football -- --headless-sim --seed 1 --minutes 90` — `HEADLESS_SIM_OK seed=1 minutes=90 home=0 away=0 steps=648120 hash=1e9ce61f58b4c686 elapsed_ms=1776`.
- `cargo check --workspace --all-targets`

These results do not verify audio hardware, interactive Windows rendering or screenshot PNG contents. The sandbox has no `DISPLAY`, `WAYLAND_DISPLAY` or `/dev/dri`, so GPU screenshot execution is unavailable here. The Windows CI has already verified formatting, Clippy and workspace tests; the corrected smoke-test timing, Windows release build, packaging and adapter-dependent screenshot probe still need a green run.

## Next

1. Push the smoke-timer and screenshot-probe corrections with current documentation on PR #1; address any new Windows CI failures.
2. Merge PR #1 only after all required Windows checks are green.
3. Publish `v0.1.0` only after M0 CI is green. Continue milestone branches/PRs and do not publish `v1.0.0` until the documented limitations and acceptance requirements are addressed.
