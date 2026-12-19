# Progress

## Current state

The repository contains a native Rust prototype and is being prepared for its first push. The current worktree has not yet been committed or pushed, the GitHub repository has no branches or releases, and Windows CI has not run. Do not treat the project as a finished game or downloadable Windows release.

## Milestones

| Milestone | Status | Notes |
| --- | --- | --- |
| M0 — workspace and native window | Partial | Pinned seven-crate workspace, event loop, wgpu surface, CLI and build profiles exist. Windows CI and the `v0.1.0` prerelease have not been completed. |
| M1 — renderer and screenshot | Partial | Procedural field/stadium/player/ball rendering, 4× MSAA, HUD and offscreen PNG code exist. No shadow map or fly camera; screenshot output has not been exercised because this Linux sandbox has no display or GPU device. |
| M2 — procedural models | Partial | Low-poly generated players, ball, goals and crowd-like stadium geometry exist. Full kit atlas, all player variants, skeleton skinning, and `--viewer` catalog are not complete. |
| M3 — animation | Partial | Gait, clip/interpolation utilities and two-bone IK primitives have unit tests. Required authored clips, state machine, blend spaces, foot locking and runtime skeletal skinning are incomplete. |
| M4 — ball and basic play | Partial | Passing/shooting input, simple ball motion/collision and scoring exist. Detailed spin/drag/contact physics, receiving/dribbling, net/post interactions and animation-timed kick contact are incomplete. |
| M5 — 11v11 match | Partial | Deterministic teams, basic player movement/AI, match clock and goals exist. Full set pieces, referee flow, offside/fouls/cards, goalkeepers, formations and tactical/utility AI are incomplete. |
| M6 — game layer | Partial | Basic HUD, keyboard controls, following camera and synthesized effects exist. Menus, local multiplayer, controller support, radar, complete stats, replay and camera suite are not present. |
| M7 — polish | Not complete | Settings persistence, fullscreen, vsync and diagnostics are present. Presets, complete audio mixing, flags/celebrations, advanced rules, icon and optimization targets remain. |
| M8 — documentation and v1.0 | In progress | README, changelog, architecture, decisions, progress, known limitations and Windows workflows are being prepared. No v1.0 release is published. |

## Verification performed locally

On the Linux sandbox, the following passed after the screenshot CLI integration and lint/test fixes:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace` — 21 unit tests passed, plus doc-test harnesses.
- `cargo run -p football -- --headless-sim --seed 1 --minutes 90` — `HEADLESS_SIM_OK seed=1 minutes=90 home=0 away=0 steps=648120 hash=1e9ce61f58b4c686 elapsed_ms=1776`.
- `cargo check --workspace --all-targets`

These results do not verify Windows compilation, audio hardware, interactive Windows rendering or screenshot PNG contents. The sandbox has no `DISPLAY`, `WAYLAND_DISPLAY` or `/dev/dri`, so GPU screenshot execution is unavailable here. The Windows CI workflow must verify the target build and smoke test after the first push.

## Next

1. Finish and inspect the documentation and Windows CI/release workflows.
2. Run formatting, Clippy, tests and headless smoke test again after documentation/workflow changes.
3. Push the buildable baseline through the authenticated GitHub connector and run Windows CI; repair any platform-specific failures.
4. Publish `v0.1.0` only after the M0 pipeline is green. Continue milestone branches/PRs and do not publish `v1.0.0` until the documented limitations and acceptance requirements are addressed.
