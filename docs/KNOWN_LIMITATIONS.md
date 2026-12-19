# Known limitations

This build is a playable prototype and engineering foundation, not the requested complete football game. Its tested properties are the local Rust tests and headless simulation plus the Windows CI checks reported in `PROGRESS.md`. CI built the Windows release executable, generated a valid screenshot PNG and uploaded the package; a tagged prerelease and interactive playthrough on a user's GPU are still pending.

## Rendering and assets

- The renderer uses simple low-poly geometry and generated colour values. It does not yet include the requested procedural grass/kit/ball texture atlases, exact complete FIFA marking set, worn turf, waving flags, detailed goal nets, advertising boards, roofs/floodlight variants, or day/night presets.
- A basic crowd-like collection of generated meshes is present, but not instanced or animated as a responsive crowd. The 60 FPS Intel UHD target has not been measured.
- 4× MSAA and batched HUD rendering are present. Directional shadow maps/PCF, hemisphere lighting, tone mapping/fog/sky polish, GPU skeletal skinning and the requested performance profiler are not implemented.
- Player geometry is a low-poly procedural model, not the complete 3k–6k-triangle anatomical player with all kit/hair/skin/goalkeeper variants and procedural number atlas. The `--viewer` flag currently only selects a viewer-labelled screen; it does not cycle through every model variant.
- `--screenshot` uses hidden-window offscreen readback and attempts a fallback adapter. No PNG is checked into the repository, but Windows CI generated a valid PNG and verified its signature after the HUD/depth pipeline fix. GPU capture should be skipped on test hosts where no compatible adapter exists.

## Animation and match simulation

- The animation crate provides small primitives, gait and IK utilities, but not a 22-bone skinned skeleton, full keyframe DSL, required move/keeper clip catalogue, complete state machine, layered blend spaces, joint limits, animation events or tested foot locking.
- The simulator is deterministic and supports basic player movement, simple AI, ball interaction, score/clock and goal reset. It does not yet model the full requested ball spin/Magnus/drag/post/net physics, receiving and dribbling quality, stamina/stats, tactical utility AI, goalkeeper behavior, formations, difficulty settings, throw-ins, corners, free kicks, penalties, fouls, advantage, cards or offside.
- The headless run currently reports 0–0 for the 90-minute seed-1 smoke test. This test checks deterministic completion and bounds; it does not demonstrate a fully playable two-half match against complete AI.

## Game layer, sound and settings

- Implemented input is keyboard-only (move, pass, shoot, sprint, player switch). Xbox controllers, local two-player play, through balls/crosses/tackles and configurable control mapping are absent.
- The current camera is a simple damped follow view. Tactical, behind-player, goal-line, celebration cameras and smooth camera transitions are absent.
- The HUD is minimal: score, clock, control hints, optional diagnostics and simple goal toast. Main menu, team selection, full match settings, radar, power bar, pause navigation, post-match statistics and accessibility/resolution-independent UI polish are incomplete.
- Replays and goal highlights are not implemented.
- Sound effects are synthesized and missing audio devices are non-fatal, but the full mixer, ambient/reactive crowd, limiter, distance attenuation/panning, adjustable volume controls and complete sound set are not implemented or verified on Windows hardware.
- Settings persist a small set of values, but graphics presets, resolution selector, render scale, crowd density and full audio controls are not available.

## Delivery and verification

- The public GitHub repository has bootstrap commit `adf813c` on `main`; PR #1 (`fix/windows-ci-clippy`) is open at `c52d923`. Both push and PR Windows CI runs passed; the run verified formatting, Clippy, workspace tests, the 90-minute smoke test, screenshot PNG generation, release build, package creation and artifact upload. The uploaded ZIP was inspected and contains `football.exe`, `README.md` and `LICENSE`. PR merge and the v0.1.0 prerelease are still pending; no v1.0 tag exists.
- Linux validation passed locally. Windows CI verified the native `x86_64-pc-windows-msvc` build, and the uploaded ZIP contents were checked. The final tagged release executable has not yet been downloaded and inspected.
- The repository was empty at project start, so the bootstrap commit had to establish `main` directly. Subsequent change is now being handled on a dedicated branch and pull request; continue milestone work through branches and green PRs.

These are explicit cuts, not implemented features. They remain open work rather than TODO stubs disguised as completion.
