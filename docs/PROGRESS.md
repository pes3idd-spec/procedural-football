# Progress

## Current state

The public repository contains a native Rust prototype. The bootstrap was pushed directly to `main` as `adf813c` because the GitHub repository was empty. PRs #1–#3 are merged with green Windows checks; PR #3 delivered M1. The M0 prerelease [`v0.1.0`](https://github.com/pes3idd-spec/procedural-football/releases/tag/v0.1.0) is published; its [Windows x64 ZIP](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip) and [SHA-256 file](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip.sha256) were downloaded and verified.

M2 [PR #4](https://github.com/pes3idd-spec/procedural-football/pull/4) is merged as [`c275ed8`](https://github.com/pes3idd-spec/procedural-football/commit/c275ed87486aecef87cd78cd21a771b6f74513ca). Its push and pull-request Windows runs [50490943709](https://github.com/pes3idd-spec/procedural-football/actions/runs/50490943709) and [50490947892](https://github.com/pes3idd-spec/procedural-football/actions/runs/50490947892) passed, as did the post-merge `main` run [50491389491](https://github.com/pes3idd-spec/procedural-football/actions/runs/50491389491). M3 is implemented locally on `feat/m3-animation`: the branch adds a CPU-skinned procedural locomotion slice for the keyboard-controlled player and passes the full local validation sequence. It has not been committed, pushed, opened as a PR, or verified on Windows. This remains a prototype, not the requested complete game.

## Milestones

| Milestone | Status | Notes |
| --- | --- | --- |
| M0 — workspace and native window | Complete | Pinned seven-crate workspace, native event loop, wgpu surface, CLI and workflows are merged. Windows CI and the tag-triggered release workflow passed; `v0.1.0` is published as a prerelease. |
| M1 — renderer and screenshot | Verified | PR #3 adds a keyboard fly camera and 2048² directional depth shadow map with 3×3 PCF in window and screenshot passes. Windows CI run [50488414204](https://github.com/pes3idd-spec/procedural-football/actions/runs/50488414204) passed and logged `SCREENSHOT_PNG_OK`; the native release build and package also passed. |
| M2 — procedural models | Verified | PR #4 merged as `c275ed8`; both PR-head Windows runs and post-merge `main` run [50491389491](https://github.com/pes3idd-spec/procedural-football/actions/runs/50491389491) passed. The player generator covers 3k–6k triangles, 1.65–1.95 m heights, five hairstyles, six skin tones, five kit patterns, shirt numbers 1–99, two gloved goalkeeper variants, an 18-entry `--viewer` catalog, procedural kit atlas, 22-bone bind rig and normalized four-influence weights. Windows CI generated valid match and catalog PNGs (`SCREENSHOT_PNG_OK`, `PLAYER_VIEWER_PNG_OK`); this verifies PNG creation, not visual inspection or interactive play. |
| M3 — animation | Local implementation and validation complete; PR pending | Adds reusable CPU skinning, bind/pose transforms, a four-speed procedural locomotion blend, stance ankle anchors with two-bone leg IK, and controlled-player renderer integration. The full local workspace validation passed. The required authored move/keeper clip catalogue, full state machine, cross-fades/layers, joint limits, kick-contact events, GPU skinning and full gameplay validation remain incomplete; Windows CI for this branch has not run yet. |
| M4 — ball and basic play | Partial | Passing/shooting input, simple ball motion/collision and scoring exist. Detailed spin/drag/contact physics, receiving/dribbling, net/post interactions and animation-timed kick contact are incomplete. |
| M5 — 11v11 match | Partial | Deterministic teams, basic player movement/AI, match clock and goals exist. Full set pieces, referee flow, offside/fouls/cards, goalkeepers, formations and tactical/utility AI are incomplete. |
| M6 — game layer | Partial | Basic HUD, keyboard controls, following camera and synthesized effects exist. Menus, local multiplayer, controller support, radar, complete stats, replay and camera suite are not present. |
| M7 — polish | Not complete | Settings persistence, fullscreen, vsync and diagnostics are present. Presets, complete audio mixing, flags/celebrations, advanced rules, icon and optimization targets remain. |
| M8 — documentation and v1.0 | In progress | README, changelog, architecture, decisions, progress, known limitations and Windows workflows are present. No v1.0 release is published; substantial gameplay requirements remain incomplete. |

## Verification performed locally

The M2 implementation passed `cargo fmt --all -- --check`, strict workspace Clippy, `cargo test --workspace` (34 unit tests), `cargo check --workspace --all-targets`, an optimized Linux build, `git diff --check`, and the 90-minute deterministic simulation (`648120` steps, 0–0, hash `1e9ce61f58b4c686`; latest recorded run 1777 ms). Windows CI covered the x64 MSVC release build, packaging, simulation and both screenshot probes.

The M3 branch passed `cargo fmt --all -- --check`, strict workspace Clippy, `cargo test --workspace` (41 unit tests), `cargo check --workspace --all-targets`, `cargo build --release --bin football`, `git diff --check`, and the 90-minute seed-1 headless simulation (`648120` steps, 0–0, hash `1e9ce61f58b4c686`; 1797 ms). Animation tests include bind-pose identity, rotated-joint deformation, normalized/malformed skin weights, locomotion opposition, planted-foot world stability, pose IK reach, and deformation of a generated player model. This is Linux local validation; M3 Windows CI remains pending.

The Linux sandbox has no display or graphics device, so it cannot validate interactive rendering or visually inspect the generated PNGs. A valid Windows PNG signature confirms screenshot generation and pipeline execution, not visual correctness or an interactive playthrough. The 60 FPS target and the user's two-half keyboard/controller acceptance scenario remain unverified.

## Next

1. Commit and push the locally validated `feat/m3-animation`, open its PR, and merge only after all Windows CI checks pass.
2. Continue M4–M8 on dedicated branches with green Windows CI; do not publish `v1.0.0` until the original gameplay acceptance criteria are met.
