# Decisions

This log records implementation choices and scope boundaries so the project can continue without a user decision at every step.

## Foundation

| Decision | Rationale |
| --- | --- |
| Use one Cargo workspace with seven crates and a single `football` binary. | Separates procedural geometry, simulation, animation utilities, rendering, UI and audio without introducing a framework. |
| Pin Rust 1.97.1 and exact direct dependency versions; commit the single root `Cargo.lock`. | Keeps local builds and CI reproducible. Nested crate lockfiles are not used. |
| Use `winit` and low-level `wgpu` directly with WGSL. | Meets the native Windows requirement while avoiding engine/framework dependencies. |
| Keep the custom match simulation deterministic with PCG32 and a fixed 120 Hz step. | Makes seeded headless runs and regression hashes repeatable. |
| Build every visible mesh, pixel glyph and sound effect from code; use fictional Northstar and Copperfield teams. | Satisfies the no-imported-assets and original-content constraints. |
| Keep CPAL as a Windows-target dependency and make missing audio output non-fatal. | Preserves optional desktop sound while allowing silent/test environments to run. |
| Use a hidden native window for the first offscreen screenshot implementation; try a fallback graphics adapter if the high-performance request fails. | Reuses the renderer's surface-compatible pipelines and gives Windows a path to WARP/software fallback without a browser or external screenshot asset. |

## Scope and trade-offs

The implementation prioritizes a buildable native loop, procedural pitch/stadium/player/ball geometry, deterministic 11-v-11 simulation, basic keyboard play, a batched HUD, basic synthesized effects and a full-match headless smoke test. M1 adds a 2048² directional depth map with 3×3 PCF and a keyboard fly camera. The orthographic light frustum uses ±130 m X/Y bounds and is regression-tested against every generated static-stadium vertex; out-of-map PCF taps are treated as lit. This reduces edge artifacts while covering the stands and pitch. Windows CI run [50488414204](https://github.com/pes3idd-spec/procedural-football/actions/runs/50488414204) generated a valid screenshot PNG, validating runtime pipeline creation; interactive performance on a user's GPU remains unmeasured. Full GPU skinning, complete animation state/clip coverage, advanced rules, detailed AI, menus, gamepad, multi-camera, replay, crowd reactions and the full settings/UI feature set remain cut or incomplete in `KNOWN_LIMITATIONS.md`.

### M2 procedural player

- Generate a 128×64 RGBA kit atlas in code for each appearance, but sample its colors into jersey mesh panels because the current renderer consumes vertex colors; this delivers visible numbers/patterns without claiming texture sampling is implemented.
- Use a 22-bone bind skeleton and compute sparse four-slot weights from distance to bone segments with smooth falloff, normalize the active influences, and expose both with each generated model. The existing renderer does not yet deform vertices from those weights; runtime skinning remains future animation/render work.
- Keep an 18-entry static `--viewer` catalog with five hairstyle showcases, six skin-tone showcases, five kit-pattern showcases and two goalkeeper variants, arranged six by three to fit the current viewer framing. A catalog is used instead of procedural randomization so the required options remain directly inspectable and testable.

The release profile is optimized with fat LTO, one codegen unit and stripped symbols. Windows release packaging remains gated on a green Windows CI run. No v1.0 tag is appropriate until the acceptance criteria are met; the pipeline can publish a prerelease after the required M0 baseline is validated.

## Workflow choices

Use Conventional Commit messages and milestone-named feature branches with pull requests where a milestone branch can be established against a buildable `main`. The repository was empty when implementation began, so the bootstrap commit `adf813c` was pushed directly to `main` to establish the baseline. PR #1 (`fix/windows-ci-clippy`) merged as `dbc7741`; PR #2 (`docs/v0.1-release-status`) merged as `aba5cb7`. M1 is on `feat/m1-renderer`; PR #3 passed Windows CI, including the screenshot pipeline probe. This bootstrap exception is disclosed in `PROGRESS.md` rather than presented as a complete milestone history.

The Windows workflows pin the official `actions/checkout` major to `v7` and `actions/upload-artifact` to `v7`. These were selected from their official repository usage documentation: [actions/checkout](https://github.com/actions/checkout) and [actions/upload-artifact](https://github.com/actions/upload-artifact). The release workflow uses the runner's installed GitHub CLI rather than an extra release action.
