# Known limitations

The published `v0.1.0` is a playable prototype and engineering foundation, not the requested complete football game. Local Rust tests and headless simulation plus Windows CI and the release workflow passed as described in `PROGRESS.md`. The release ZIP and SHA-256 were downloaded and verified; an interactive playthrough on a user's GPU and the complete v1.0 feature set remain outstanding.

## Rendering and assets

- The renderer uses simple low-poly geometry and generated colour values. M2 adds a procedural 128×64 kit atlas and samples its pixels into jersey vertex colors; the GPU does not yet sample that atlas as a texture. Procedural grass and ball textures, the exact complete FIFA marking set, worn turf, waving flags, detailed goal nets, advertising boards, roof/floodlight variants, and day/night presets remain incomplete.
- A basic crowd-like collection of generated meshes is present, but not instanced or animated as a responsive crowd. The 60 FPS Intel UHD target has not been measured.
- 4× MSAA and batched HUD rendering are present. M1 adds a 2048² directional shadow map with 3×3 PCF and keyboard fly camera; the shadow frustum is regression-tested against all generated stadium vertices. Windows CI run [50488414204](https://github.com/pes3idd-spec/procedural-football/actions/runs/50488414204) created a valid screenshot PNG, exercising runtime pipeline creation. Interactive rendering and the 60 FPS Intel UHD target are not measured on user hardware. Hemisphere lighting, broader tone-mapping/fog/sky polish, GPU skeletal skinning and the requested performance profiler are not implemented.
- M2 now generates procedural players in the 3k–6k triangle range and tests 1.65–1.95 m heights, five hairstyles, six skin tones, five kit patterns, shirt-number atlas generation and two gloved goalkeeper variants. The 18-entry `--viewer` catalog is wired as a six-column, three-row lineup. These branch changes have passed local code/test checks, but Windows CI and actual GPU rendering of the catalog are pending. The 22-bone bind skeleton and normalized four-influence weights are data only: no CPU/GPU skinning or animation is applied by the renderer yet.
- `--screenshot` uses hidden-window offscreen readback and attempts a fallback adapter. No PNG is checked into the repository, but Windows CI generated a valid PNG and verified its signature after the HUD/depth pipeline fix. GPU capture should be skipped on test hosts where no compatible adapter exists.

## Animation and match simulation

- The animation crate provides small primitives, gait and IK utilities. The model generator now supplies a 22-bone bind skeleton and normalized sparse weights (at most four influences), but the renderer does not deform vertices from them. The full keyframe DSL, required move/keeper clip catalogue, complete state machine, layered blend spaces, joint limits, animation events and tested foot locking remain incomplete.
- The simulator is deterministic and supports basic player movement, simple AI, ball interaction, score/clock and goal reset. It does not yet model the full requested ball spin/Magnus/drag/post/net physics, receiving and dribbling quality, stamina/stats, tactical utility AI, goalkeeper behavior, formations, difficulty settings, throw-ins, corners, free kicks, penalties, fouls, advantage, cards or offside.
- The headless run currently reports 0–0 for the 90-minute seed-1 smoke test. This test checks deterministic completion and bounds; it does not demonstrate a fully playable two-half match against complete AI.

## Game layer, sound and settings

- Implemented input is keyboard-only (move, pass, shoot, sprint, player switch). Xbox controllers, local two-player play, through balls/crosses/tackles and configurable control mapping are absent.
- M1 adds a keyboard fly camera (`C` toggles it; WASD moves, Q/E rises or falls, arrows look, Shift moves faster) alongside the simple damped follow view. Windows CI exercised the screenshot path; tactical, behind-player, goal-line, celebration cameras and smooth camera transitions are absent.
- The HUD is minimal: score, clock, control hints, optional diagnostics and simple goal toast. Main menu, team selection, full match settings, radar, power bar, pause navigation, post-match statistics and accessibility/resolution-independent UI polish are incomplete.
- Replays and goal highlights are not implemented.
- Sound effects are synthesized and missing audio devices are non-fatal, but the full mixer, ambient/reactive crowd, limiter, distance attenuation/panning, adjustable volume controls and complete sound set are not implemented or verified on Windows hardware.
- Settings persist a small set of values, but graphics presets, resolution selector, render scale, crowd density and full audio controls are not available.

## Delivery and verification

- The public GitHub repository has bootstrap commit `adf813c` on `main`; PR #1 merged as `dbc7741` and PR #2 as `aba5cb7`, both after green Windows CI. The [v0.1.0 prerelease](https://github.com/pes3idd-spec/procedural-football/releases/tag/v0.1.0) is published with the [Windows ZIP](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip) and [SHA-256 file](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip.sha256). The downloaded ZIP's SHA-256 validated and it contains `football.exe`, `README.md` and `LICENSE`. No v1.0 tag exists.
- Linux validation passed locally; Windows CI verified the native `x86_64-pc-windows-msvc` M0 build and M1 branch. The M0 tagged archive was downloaded, its checksum checked, and its contents listed. The M1 screenshot probe generated a valid PNG, but the program was not launched interactively on a user's GPU in this Linux sandbox.
- The repository was empty at project start, so the bootstrap commit had to establish `main` directly. Subsequent changes have used dedicated branches and green pull requests. M2 is on its milestone branch with local checks green; Windows CI and merge are still pending.

These are explicit cuts, not implemented features. They remain open work rather than TODO stubs disguised as completion.
