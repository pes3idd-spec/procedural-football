# Decisions

This log records implementation choices and scope boundaries so the project can continue without a user decision at every step.

## Foundation

| Decision | Rationale |
| --- | --- |
| Use one Cargo workspace with seven crates and a single `football` binary. | Separates procedural geometry, simulation, animation utilities, rendering, UI and audio without introducing a framework. |
| Pin Rust 1.97.1 and exact direct dependency versions; commit the single root `Cargo.lock`. | Keeps local builds and CI reproducible. Nested crate lockfiles are not used. |
| Use `winit` and low-level `wgpu` directly with WGSL. | Meets the native Windows requirement while avoiding an engine or framework. |
| Keep the custom match simulation deterministic with PCG32 and a fixed 120 Hz step. | Makes seeded headless runs and regression hashes repeatable. |
| Build every visible mesh, pixel glyph and sound effect from code; use fictional Northstar and Copperfield teams. | Satisfies the no-imported-assets and original-content constraints. |
| Keep CPAL as a Windows-target dependency and make missing audio output non-fatal. | Preserves optional desktop sound while allowing silent/test environments to run. |
| Use a hidden native window for offscreen screenshots and try a fallback graphics adapter if the high-performance request fails. | Reuses surface-compatible pipelines and gives Windows a path to WARP/software fallback without browser technology or imported assets. |
| Render the 9×5 spring grid as bilinearly sampled rear-net strands: simulation columns map to world Z across goal width, rows map to world Y height, and displacement maps along signed world X inward for each goal. | The simulation impact coordinates are normalized across-width/height and both goals are positioned at opposite X ends; the signed mapping preserves corresponding left/right visual response. Strand vertices/indices append into reusable dynamic buffers rather than allocating mesh objects per frame. The dynamic visual strands are implemented, but this is visual deformation only; net collision and ball absorption are absent, and interactive visual validation has not been performed. |

## Scope and trade-offs

The implementation prioritizes a buildable native loop, procedural pitch/stadium/player/ball geometry, deterministic 11-v-11 simulation, basic keyboard play, a batched HUD, synthesized effects and a full-match headless smoke test. M1 adds a 2048² directional depth map with 3×3 PCF and a keyboard fly camera. The orthographic light frustum uses ±130 m X/Y bounds and is regression-tested against generated stadium vertices. Windows CI verified screenshot PNG generation, but interactive performance on user hardware remains unmeasured. Advanced rules, detailed AI, menus, gamepad, multi-camera, replay, crowd reactions and the full settings/UI feature set remain incomplete in `KNOWN_LIMITATIONS.md`.

### M2 procedural player

- Generate a 128×64 RGBA kit atlas in code for each appearance, but sample its colors into jersey mesh panels because the current renderer consumes vertex colors; this delivers visible numbers/patterns without claiming texture sampling is implemented.
- Use a 22-bone bind skeleton and compute sparse four-slot weights from distance to bone segments with smooth falloff, normalize the influences, and expose both with each generated model. PR #4 is merged, but its data did not deform vertices; M3 introduces a separate, scoped CPU deformation path.
- Keep an 18-entry static `--viewer` catalog with five hairstyle showcases, six skin-tone showcases, five kit-pattern showcases and two goalkeeper variants, arranged six by three. A catalog makes the generated options inspectable and testable.

### M3 animation slice

- Convert the generated bind-segment origins into parent-relative animation transforms and verify that evaluated bind joints reproduce their generated model-space origins. Precompute inverse-bind matrices and reuse pose, joint-matrix and vertex-output storage.
- Apply CPU skinning only to the keyboard-controlled player. Teammates and catalog models stay static to limit per-frame work. This does not satisfy the separate GPU-skinning requirement, and performance has not been measured.
- Use four procedural speed samples (idle, walk, jog and run) in a one-dimensional pose blend. Derive cycle phase from accumulated simulation time and the current movement speed so the animation remains deterministic and stationary players blend to idle.
- Hold ankle targets in world space during each stance interval and solve the leg with the existing analytic two-bone IK. Reset anchors when control switches players or movement stops. Current tests check target invariance and reachable IK, not the full gameplay under-2-cm slide criterion.
- Keep the required authored move/keeper clip catalogue, complete transition/state machine, masked/additive layers, joint limits, kick-contact pose integration and GPU skinning explicitly open; one pass/shot event path does not complete M3.
- Group the three joint indices used by pose-level two-bone IK in a `TwoBoneChain` descriptor instead of suppressing strict Clippy's argument-count lint; the descriptor makes limb topology explicit at call sites.
- Author one right-foot short kick against a supplied, validated 22-joint `Skeleton`; copy the full bind pose into every keyframe, add pelvis translation deltas to bind offsets, and compose degree-authored rotation deltas onto bind rotations. The simulation builds this clip from `modelgen::PLAYER_SKELETON` and consumes its `ball_contact` marker rather than duplicating its time in gameplay code.
- Validate clip duration, strictly increasing keyframe times, transform finiteness and event bounds before cursor playback. Use an absolute f64 cursor and the open/closed crossing interval `(previous, next]`; loop markers are enumerated then stably ordered by absolute occurrence. Clamp non-looping clips at their end and reject backwards/non-finite advances, advances spanning over 100,000 durations, and positive deltas that cannot advance the f64 cursor or occurrence to avoid nonterminating loops.
- Treat the clip and event cursor as a focused M3 slice only. Pass and shot are separate rising-edge actions; simultaneous rising edges resolve to shot. The controller checks ball control when an action starts and at contact, cancels pre-contact playback if control or the selected player changes, and retains follow-through after contact. The playback cursor, contact state, and input latches participate in the match hash. This does not render the kick pose or add the rest of the authored catalogue, full state machine, cross-fades/layers, and IK-to-ball contact pose integration.

### M4 goal-frame physics slice

- Represent the six goal-frame members as custom capsule segments with 0.06 m radius and 0.72 restitution. Sweep the ball's per-step path against them so frame contacts are not missed when the ball travels farther than the frame diameter in one 120 Hz tick.
- Treat `goal_width` as the post-center separation used by the current procedural goals. Register a goal only when the ball center crosses the goal plane by one ball radius; interpolate the crossing point and require clearance from the post and crossbar radii.
- Track angular velocity in deterministic match state; derive bounded sidespin from lateral pass/shot input, apply quadratic air drag and capped Magnus acceleration while airborne, and apply a friction-limited tangential impulse to velocity and spin on impacts. Spin/contact coefficients are functional approximations, not validated or calibrated against measured football data.
- Add possession as a stable side/player pair. A controlled ball sits 0.58 m ahead of its owner; an unowned ground ball can be trapped within 0.92 m when relative speed is at most 12.5 m/s and its center is below 0.72 m. A pass is counted only when a different teammate gains control, not when the kick is attempted. These thresholds are deterministic gameplay approximations and still need balance validation.
- On a valid goal, inject a localized speed-scaled impulse into a 9×5 damped spring grid for the corresponding net. Include displacement and velocity in the match hash so ripple state remains deterministic. Bilinearly sample the grid into dynamic rear-net strands on both goals. The ball still resets when the score is registered; physical net collision/absorption is not implemented, and dynamic rendering has not been interactively visually validated.
- Correct keyboard movement by applying its direction directly as desired velocity; keep the 0.15 m target deadzone only for AI steering. The earlier shared deadzone compared against a per-tick keyboard target shorter than 0.15 m at 120 Hz and therefore prevented controlled movement.
- Keep stat-based kick power, AI kick decisions, interactive visual validation and the remaining M4 acceptance work open; this follow-up only times keyboard pass/shot effects from the authored contact event and does not complete the milestone.

The release profile is optimized with fat LTO, one codegen unit and stripped symbols. Windows release packaging is gated on green Windows CI. No v1.0 tag is appropriate until the original acceptance criteria are met; the pipeline can publish a prerelease after the M0 baseline is validated.

## Workflow choices

Use Conventional Commit messages and milestone-named feature branches with pull requests where a milestone branch can be established against a buildable `main`. The repository was empty when implementation began, so bootstrap commit `adf813c` was pushed directly to `main`. PR #9 merged dynamic net rendering as `6d9a317c157e101c4c758197c86fa80de0ace0cc`; its Windows push/PR runs [50499748933](https://github.com/pes3idd-spec/procedural-football/actions/runs/50499748933), [50499762592](https://github.com/pes3idd-spec/procedural-football/actions/runs/50499762592), and post-merge run [50500109289](https://github.com/pes3idd-spec/procedural-football/actions/runs/50500109289) passed. PR #10 merged the authored kick clip as `207fbd51b09abcc562eca62ca0a05e9de3697824`; Windows push/PR runs [50502160156](https://github.com/pes3idd-spec/procedural-football/actions/runs/50502160156), [50502176740](https://github.com/pes3idd-spec/procedural-football/actions/runs/50502176740), and post-merge run [50502543185](https://github.com/pes3idd-spec/procedural-football/actions/runs/50502543185) passed. PRs #1–#10 have used dedicated branches after the bootstrap exception. M3 and M4 remain incomplete; broader requirements are tracked in `PROGRESS.md` and `KNOWN_LIMITATIONS.md`.

The Windows workflows pin the official `actions/checkout` and `actions/upload-artifact` actions to major version `v7`. The release workflow uses the runner's installed GitHub CLI rather than an extra release action.
