# Known limitations

The published `v0.1.0` is a playable prototype and engineering foundation, not the requested complete football game. The Windows x64 build, headless smoke test, screenshots and release workflow pass as described in `PROGRESS.md`; this does not establish full gameplay acceptance or the 60 FPS target.

## Rendering and assets

- M2 generates detailed 3k–6k-triangle players and tests 1.65–1.95 m heights, five hairstyles, six skin tones, five kit patterns, shirt numbers 1–99, and two gloved goalkeeper variants. The 18-entry `--viewer` catalog is arranged in six columns by three rows. Its M2 merge and post-merge Windows CI passed. The `--viewer --screenshot` probe produced a PNG with a valid signature (`PLAYER_VIEWER_PNG_OK`); this was not a visual inspection or interactive viewer session.
- The procedural 128×64 kit atlas is sampled into jersey vertex colors; the GPU does not sample the atlas as a texture. Procedural grass and ball textures, the exact complete FIFA marking set, worn turf, waving flags, detailed goal nets, advertising boards, roof/floodlight variants, and day/night presets remain incomplete.
- M3 adds CPU deformation for the keyboard-controlled player only. Teammates and catalog showcase models remain static, and the renderer has no GPU skeletal-skinning path. CPU cost and the 60 FPS Intel UHD target have not been measured. A basic crowd-like collection is present, but it is not instanced or animated as a responsive crowd.
- 4× MSAA, a batched HUD and M1's 2048² directional shadow map with 3×3 PCF are present. Windows screenshot CI exercised runtime pipeline creation and verified PNG signatures. Interactive rendering, visual correctness on user hardware, hemisphere lighting, broader tone-mapping/fog/sky polish, and the requested performance profiler remain unverified or incomplete.
- `--screenshot` uses hidden-window offscreen readback and attempts a fallback adapter. GPU capture should be skipped on test hosts where no compatible adapter/window is available.

## Animation and match simulation

- Existing clip sampling, named-event enumeration, pose blending, gait, analytic two-bone IK and foot-lock interpolation utilities remain. The M3 branch adds a 22-joint CPU skinning palette, a four-speed procedural idle/walk/jog/run pose blend, and a controlled-player path that locks stance ankle targets in world space and applies two-bone leg IK. Unit tests verify bind-pose identity, vertex deformation, target stability and reachable IK.
- This M3 slice is not the complete animation system. The required authored move/goalkeeper clip catalogue, full playback state machine, cross-fades, heading blend spaces, masked/additive layers, joint limits, production animation events, kick-contact synchronization, goalkeeper/head IK and under-2-cm foot-slide validation across gameplay remain incomplete. PR #5 merged the slice as `fecc0a6`; local checks, both Windows PR runs, and the post-merge `main` run passed. Interactive animation, visual correctness, and full-gameplay foot-slide behavior remain unverified.
- The simulator is deterministic and supports basic player movement, simple AI, ball interaction, score/clock and goal reset. It does not yet model full spin/Magnus/drag/post/net physics, receiving and dribbling quality, stamina/stats, tactical utility AI, goalkeeper behavior, formations, difficulty settings, throw-ins, corners, free kicks, penalties, fouls, advantage, cards or offside.
- The 90-minute seed-1 headless run reports 0–0. It verifies deterministic completion and bounds; it does not demonstrate a fully playable two-half match against complete AI.

## Game layer, sound and settings

- Implemented input is keyboard-only (move, pass, shoot, sprint, player switch). Xbox controllers, local two-player play, through balls/crosses/tackles and configurable control mapping are absent.
- M1 adds a keyboard fly camera (`C` toggles it; WASD moves, Q/E rises or falls, arrows look, Shift moves faster) alongside the simple damped follow view. Tactical, behind-player, goal-line, celebration cameras and smooth camera transitions are absent.
- The HUD is minimal: score, clock, control hints, optional diagnostics and a simple goal toast. Main menu, team selection, full match settings, radar, power bar, pause navigation, post-match statistics and accessibility/resolution-independent UI polish are incomplete.
- Replays and goal highlights are not implemented.
- Synthesized effects are present and missing audio devices are non-fatal, but the full mixer, ambient/reactive crowd, limiter, distance attenuation/panning, adjustable volume controls and complete sound set are not implemented or verified on Windows hardware.
- Settings persist a small set of values, but graphics presets, resolution selector, render scale, crowd density and full audio controls are not available.

## Delivery and verification

- The public repository's M2 [PR #4](https://github.com/pes3idd-spec/procedural-football/pull/4) merged as `c275ed87486aecef87cd78cd21a771b6f74513ca`. PR-head Windows runs [50490943709](https://github.com/pes3idd-spec/procedural-football/actions/runs/50490943709) and [50490947892](https://github.com/pes3idd-spec/procedural-football/actions/runs/50490947892), and post-merge `main` run [50491389491](https://github.com/pes3idd-spec/procedural-football/actions/runs/50491389491) passed. M3 [PR #5](https://github.com/pes3idd-spec/procedural-football/pull/5) merged as `fecc0a66f6fb46be2f8f6cc6482f53e15a0616a7`; its PR-head runs [50492812152](https://github.com/pes3idd-spec/procedural-football/actions/runs/50492812152) and [50492836652](https://github.com/pes3idd-spec/procedural-football/actions/runs/50492836652), and post-merge `main` run [50493281403](https://github.com/pes3idd-spec/procedural-football/actions/runs/50493281403) passed.
- The [v0.1.0 prerelease](https://github.com/pes3idd-spec/procedural-football/releases/tag/v0.1.0) includes the [Windows ZIP](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip) and [SHA-256 file](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip.sha256). The downloaded archive's checksum was verified; it contains `football.exe`, `README.md` and `LICENSE`. No v1.0 tag exists.
- The repository was empty at project start, so the bootstrap commit had to establish `main` directly. Subsequent milestone work has used dedicated branches and green pull requests.

These are explicit cuts, not implemented features. They remain open work rather than TODO stubs disguised as completion.
