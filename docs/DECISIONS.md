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
- Keep the required authored move/keeper clip catalogue, complete transition/state machine, masked/additive layers, joint limits and GPU skinning explicitly open; one pass/shot event path does not complete M3. The current rendering follow-up closes only the short-kick pose handoff, pending Windows CI and merge.
- Group the three joint indices used by pose-level two-bone IK in a `TwoBoneChain` descriptor instead of suppressing strict Clippy's argument-count lint; the descriptor makes limb topology explicit at call sites.
- Author one right-foot short kick against a supplied, validated 22-joint `Skeleton`; copy the full bind pose into every keyframe, add pelvis translation deltas to bind offsets, and compose degree-authored rotation deltas onto bind rotations. The simulation builds this clip from `modelgen::PLAYER_SKELETON` and consumes its `ball_contact` marker rather than duplicating its time in gameplay code.
- Validate clip duration, strictly increasing keyframe times, transform finiteness and event bounds before cursor playback. Use an absolute f64 cursor and the open/closed crossing interval `(previous, next]`; loop markers are enumerated then stably ordered by absolute occurrence. Clamp non-looping clips at their end and reject backwards/non-finite advances, advances spanning over 100,000 durations, and positive deltas that cannot advance the f64 cursor or occurrence to avoid nonterminating loops.
- Treat the clip and event cursor as a focused M3 slice only. Pass and shot are separate rising-edge actions; simultaneous rising edges resolve to shot. The controller checks ball control when an action starts and at contact, cancels pre-contact playback if control or the selected player changes, and retains follow-through after contact. The playback cursor, contact state, and input latches participate in the match hash. This does not render the kick pose or add the rest of the authored catalogue, full state machine, cross-fades/layers, and IK-to-ball contact pose integration.
- Expose active kick player ID and elapsed time from `Match`, copy the matching time into the home player's `PlayerFrame`, and sample the same authored short-kick clip into the controlled player's existing CPU pose buffer. Continue updating the locomotion/stance-foot IK base during the kick so the masked support leg remains planted, then return to locomotion after playback clears. `Clip::sample_into` avoids per-frame pose allocation; focused tests cover time advancement/completion and finite non-bind vertex deformation. This branch is a rendering slice, not the full M3 animation system.
- Use a 0.12-second smoothstep blend at both ends of the authored short-kick clip, mixing its sampled pose over the current locomotion pose. Keep reusable locomotion, kick and output buffers, and evaluate the locomotion base with stance-foot IK throughout the kick so the transition neither allocates per frame nor discards the live gait. This does not implement the complete state machine or cross-fades for the required move/keeper catalogue; the new branch has Linux unit/build/smoke evidence but no Windows or interactive visual validation yet.
- Apply the short-kick clip as a per-bone masked layer over the locomotion/IK pose: keep the left support-leg chain from locomotion so its stance-foot solution survives the overlay, while allowing the upper body and right striking leg to follow the authored kick. Validate mask shape and finite entries up front, clamp blend factors to [0, 1], and reuse output storage. This is one runtime layer use, not the complete masked/additive animation system or state machine.
- Drive striking-foot IK from the authored `ball_contact` event time rather than a second hard-coded gameplay clock. During a smooth ±0.08-second window, convert the ball center to player-local space and target the right ankle 0.30 m behind and 0.11 m above it to account approximately for the toe offset and maintain a reachable limb pose; blend the solve without changing the masked left support leg. This is one short-kick contact pose, not a general clip system, and needs visual/gameplay validation.

### M4 goal-frame physics slice

- Represent the six goal-frame members as custom capsule segments with 0.06 m radius and 0.72 restitution. Sweep the ball's per-step path against them so frame contacts are not missed when the ball travels farther than the frame diameter in one 120 Hz tick.
- Treat `goal_width` as the post-center separation used by the current procedural goals. Register a goal only when the ball center crosses the goal plane by one ball radius; interpolate the crossing point and require clearance from the post and crossbar radii.
- Track angular velocity in deterministic match state; derive bounded sidespin from lateral pass/shot input, apply quadratic air drag and capped Magnus acceleration while airborne, and apply a friction-limited tangential impulse to velocity and spin on impacts. Spin/contact coefficients are functional approximations, not validated or calibrated against measured football data.
- Add possession as a stable side/player pair. A controlled ball sits 0.58 m ahead of its owner; an unowned ground ball can be trapped within 0.92 m when relative speed is at most 12.5 m/s and its center is below 0.72 m. A pass is counted only when a different teammate gains control, not when the kick is attempted. These thresholds are deterministic gameplay approximations and still need balance validation.
- On a valid goal, keep the ball moving during a deterministic 60-tick goal pause instead of resetting immediately; this gives fast shots time to reach the rear net while the score remains latched once. Sweep the ball path against a rear panel at `field_half_length + 2.2 m`, require the interpolated crossing point to fit inside the goal opening with ball-radius clearance, apply `0.10` restitution, and map the same impact point/speed into the matching 9×5 damped net grid. Include pause ticks and net displacement/velocity in the match hash. Tests cover both goal sides, a same-tick score/rear-panel crossing, absorption, ripple damping and delayed reset. This is a bounded rear-plane approximation, not collision against the side/top surfaces or a continuous net sheet; visual behavior and physical coefficients remain uncalibrated.
- Correct keyboard movement by applying its direction directly as desired velocity; keep the 0.15 m target deadzone only for AI steering. The earlier shared deadzone compared against a per-tick keyboard target shorter than 0.15 m at 120 Hz and therefore prevented controlled movement.
- Keep stat-based kick power, AI kick decisions, interactive visual validation and the remaining M4 acceptance work open; this follow-up only times keyboard pass/shot effects from the authored contact event and does not complete the milestone.
- For the first M5 rules slice, detect a full-ball exit when the ball center crosses the pitch-line plane by one radius, and select the earliest swept boundary crossing; if goal-line and touchline times tie exactly at a corner, prefer the goal line. Award a throw-in opposite the latest recorded player touch, with Away as the deterministic no-touch fallback. For a no-goal goal-line exit, award a goal kick to the defending side when the attacking side was last recorded touching the ball or no touch was recorded; otherwise award a corner to the attacking side. Place goal kicks 5.5 m inside the goal line, corners at the pitch corner, and throw-ins at the clamped crossing point. Pause the match clock for a 60-fixed-tick dead-ball countdown, then resume automatically with possession and last touch assigned to the nearest player on the awarded side. Record last touch on possession, authored keyboard-kick contact, and physical player-ball contact. This bounded slice has no restart animation or full referee flow.

### M5 player stamina slice

- Give each generated player a deterministic pace rating in the inclusive 0–100 range and map it linearly to a fresh top speed of 6.5–9.5 m/s. Continue to derive keyboard/AI desired velocity from this shared stat, with keyboard movement direction and sprint input retained.
- Track stamina as a normalized 0–1 value in match state. Apply per-fixed-step exertion drain while running (more at near-sprint effort), recover only while nearly stationary, and reduce attainable pace smoothly down to 72% of fresh speed at empty stamina. These rates are first-pass playability values, not empirically calibrated football data.
- Hash pace and stamina so fixed-step seeded runs include fatigue in their deterministic state identity. This slice does not implement tactical substitutions, injury/fatigue UI or full stamina-aware AI utility decision-making; M5 remains incomplete.
- Add a narrow deterministic chase-sprint heuristic: an outfield AI player uses sprint speed only when its target is more than 2.0 m away, the player is within 22.0 m of the ball, and stamina exceeds 0.25. Other AI movement uses non-sprint speed. This is not utility scoring, off-ball role logic or a balance-calibrated fatigue model.

### M5 goalkeeper positioning slice

- Reserve stable roster ID 0 as the goalkeeper for each side. During AI movement, place the keeper 1.0 m in front of its defended goal line, track the ball's current lateral coordinate, and predict a goal-line crossing only when the ball is moving toward that goal and would arrive within 2.0 s. Clamp the target 0.5 m inside each post center and reuse ordinary acceleration, pace and stamina handling. This positioning baseline only positions the keeper; the separate bounded body-block below adds a limited fast-shot deflection. Keeper catches, diving saves, rushing, distribution, dedicated animation/IK and goal-kick behavior remain incomplete, so this is not full goalkeeper AI.

### M5 goalkeeper body-save slice

- Reuse the existing swept closest-segment math to resolve fast (>8 m/s goalward X component) ball paths against the active keeper's upright body capsule (0.42 m radius, 0.35–1.85 m above the pitch). Push the ball to the capsule surface and apply a 0.35-restitution contact impulse; if any goalward velocity remains, reflect that component back into play. Skip dismissed keepers and balls already beyond the keeper's goal-side plane.
- Count Home/Away body-block saves in `Statistics` and deterministic state hashing, and record the keeper as last touch so subsequent goal-line restarts use the correct award. Keeper contacts use the shared live-touch handler, including the restart double-touch restriction. Slow balls remain subject to ordinary possession control.
- This is a deterministic, upright body-block approximation, not a glove catch, dive, rushing save, distribution decision, penalty-specific save, or keeper animation/IK. The contact radius, speed threshold and restitution are first-pass tuning values, not visually or empirically calibrated.

### M5 goalkeeper lateral-reach save proxy

- Extend the existing swept fast-shot save with a horizontal capsule from 0.70 m to either side of the keeper at 1.20 m above the pitch, with a 0.14 m radius. Test this alongside the upright body capsule and resolve the contact with the deeper overlap; reuse the existing touch, save-stat, and rebound behavior. Keep the existing >8 m/s goalward-speed gate, so this does not add low-speed possession or pickup behavior.
- This is a fixed collision envelope for limited lateral reach, not an articulated arm, visible save animation, dive, glove catch, penalty-specific save, or quality model. Dimensions are deterministic first-pass values and remain uncalibrated; M5 goalkeeper behavior is still incomplete.

### M5 AI goalkeeper goal-kick distribution

- For an Away AI goal kick, ignore human directional input and choose a non-dismissed teammate ahead of the restart spot, 8–40 m away. Score candidates for a 26 m preferred range, distance from the nearest active defender, and forward progress; break ties by stable roster ID. Aim toward the chosen receiver's position predicted 0.6 s along its current velocity, with a straight-upfield fallback if no eligible receiver exists.
- Keep the existing 24 m/s horizontal and 6 m/s upward launch profile. Home goal kicks remain user-aimed. This is one deterministic goal-kick distribution choice, not keeper throws, catches, dives, rushing, or a full distribution utility model.

### M5 halftime and end-switch slice

- Stop the simulation on the first-half boundary in `HalfTime`; begin the second half on the next fixed-step call. Flip each player's position, velocity and formation anchor across the pitch, then use the Away 60-tick kickoff setup after the ends switch. Hash the switched-end flag and use each team's current attack direction for AI positioning, keeper positioning, keyboard shots, goal attribution and goal-line restart awards. The halftime break is currently one simulation step; referee sequencing and dedicated restart animation/release flows remain open.

### M5 kickoff setup slice

- Use a 60-fixed-tick kickoff setup at both half starts. Put Home player ID 9 at midfield for the opening kick and Away player ID 9 there after the halftime end switch; place every other player in their own half at least 9.4 m from the spot and outside the 9.15 m center circle. Keep the ball at midfield and pause the match clock until each setup ends, then assign possession to the kicking side. Kickoffs are not counted as throw-ins, corners or goal kicks; user pass/shot and limited AI kick effects use the authored `ball_contact` event. This covers both lineup/countdown setups, not the remaining referee whistle flow or dedicated throw-in/corner/goal-kick releases.

### M5 limited AI kick-decision slice

- When possession belongs to a non-human player, reuse the authored short-kick controller and apply the pass/shot only at `ball_contact`. Choose a shot for a non-goalkeeper within 22 m of the attacking goal and within 16 m of the pitch center; otherwise choose an active, onside teammate as the pass receiver. Track the correct team statistics and carry side identity through the active kick animation so both teams can render it. This remains a narrow deterministic kick-decision rule, not utility AI: pressure-aware choice, dribble/clear decisions, off-ball runs, difficulty and tactical team behavior remain out of scope.
- Rank AI pass candidates by pass-lane clearance (weight 3), receiver space at arrival (weight 2), proximity to a preferred 15 m range, and forward progress. Estimate arrival using half the flight time capped at 0.8 s; break equal scores by stable roster ID. Keep human-controlled Home passing on its established nearest-teammate target behavior so the AI improvement does not change player-directed controls. These are deterministic heuristic weights, not balance-calibrated values.

### M5 AI shot-lane targeting

- Evaluate five deterministic lateral goal points at fractions `[-0.72, -0.36, 0.0, 0.36, 0.72]` of the usable half-width. Score each by the nearest active defender's planar distance to the ball-to-target segment, capped at 20 m, plus a small 0.15 centrality preference; ignore sent-off defenders and use a stable lateral tie-break. Preserve the center target for the human-controlled Home player; AI-controlled shots, including non-controlled Home players, use the open-lane choice.
- This is a geometric shot-placement heuristic, not a goalkeeper reach/reaction model, shot-power/trajectory optimizer, or calibrated utility score. The five sample points and center bonus are deterministic initial balance choices.

### M5 Away AI penalty targeting

- For an Away AI penalty, aim at a point on the goal plane one quarter of the full goal width from center, on the lateral side opposite active Home goalkeeper ID 0. A centered or unavailable goalkeeper deterministically selects positive world Y. Preserve the existing 27 m/s horizontal and 1.5 m/s upward launch; human-controlled Home penalties continue to use the player's lateral movement input.
- This is a narrow deterministic placement rule using only the goalkeeper's current lateral coordinate. The at-least-0.5 m margin from post centers and centered-keeper tie-break are initial choices. Keeper response is a separate fixed-delay shared simulation path and does not inform the target choice; shooter-stat adjustment and trajectory optimization are absent.

### M5 goalkeeper loose-ball rush

- During live play, let an AI goalkeeper target the ball's ground projection only when no player controls it, no restart or pending restart exists, and no goal pause is active. The ball must be in the goalkeeper's penalty area (16.5 m depth, 20.15 m half-width), at or below 0.72 m, and moving at 8 m/s or less; existing AI acceleration, pace and stamina handling still determine the approach.
- Otherwise retain the existing goal-line positioning and crossing prediction. This is a bounded movement behavior, not a catch, dive, save-quality model, keeper distribution choice, penalty-specific behavior, or keeper animation/IK. The thresholds are deterministic first-pass values, not calibrated tuning.

### M5 goalkeeper low-ball pickup

- Let an active goalkeeper claim a free ball only within its own penalty area, at or below 0.72 m, no faster than 4 m/s, and within 1.25 m. Compare this candidate with ordinary player control by distance and stable side/player ID; the closest eligible player wins, so a nearby outfielder is not displaced by a keeper claim.
- Route the claim through the existing possession/live-touch path so last touch, offside, pass completion and restart double-touch rules remain shared. Skip claims during restarts, goal pauses and after the match. This is a deterministic low-ball possession pickup without a glove/catch animation, dive, high-ball handling, reaction delay or general distribution utility; thresholds are initial choices, not calibrated.

### M5 goalkeeper high-ball possession catch

- For a live loose ball in the keeper's own penalty area, model a standing high-ball claim when the ball center is above 0.72 m and no higher than 2.1 m, total speed is at most 8 m/s, and planar distance to the keeper is at most 1.25 m. Exclude dismissed keepers and reuse the existing live-touch/possession path.
- Treat this as a bounded deterministic possession rule, not a rendered glove catch: do not imply a catch animation, hand IK, dive, reaction model or distribution behavior. These first-pass bounds need future visual/gameplay balance validation.

### M5 goalkeeper deliberate-pass handling

- Use the existing pending-pass origin and last-touch record to recognize only represented `Pass` actions that have not had another tracked player touch. If a goalkeeper claims that ball and the pass came from its own side, award an indirect free kick to the opposition at the keeper's contact point through the existing dead-ball countdown. Apply this to the current low/high pickup paths; an opposing pass or a pass touched by another player remains legal for the keeper to claim.
- This is a narrow deterministic back-pass proxy, not full Law 12: it does not classify deliberate non-pass kicks, accidental deflections, or the specific body part used, and it adds no whistle/keeper animation or hand IK.

### M5 primary defensive chaser

- During movement updates, assign at most one primary pursuer per defending team: the nearest eligible outfielder within a strict 19 m planar radius of the ball's ground projection. Exclude the goalkeeper, sent-off players, and the Home human-controlled player; resolve equal distances by stable roster ID. If the team has possession, assign no defensive pursuer. Keep the AI ball carrier on its existing target toward the attacking goal so separating the defensive chase role does not make an attacking carrier return to its formation anchor.
- This is a deterministic pursuit allocation, not role-aware marking, pressing triggers, tactical transition logic, or a balance-calibrated team AI model. The 19 m threshold preserves the prior individual chase boundary while preventing multiple nearby teammates from pursuing the same ball.

### M5 AI carrier dribble/pass decision

- Prioritize the existing shot rule for an AI outfielder within 22 m of goal and within 16 m of the pitch center. Outside that shot zone, let a non-goalkeeper retain possession and continue toward the attacking goal when no active opponent is within 5.5 m; request the existing event-timed pass when an active opponent is at or inside that planar distance. Keep AI goalkeepers on the existing distribution path instead of dribbling.
- This is a single deterministic pressure threshold, not utility AI. It does not score dribble lanes, body orientation, support runs, formations, tactical transitions, difficulty or passing options against the pressure state. The 5.5 m threshold is an initial playability choice, not calibrated balance data.

### M5 low-stamina AI carrier pass

- Preserve shot priority and emergency-clear behavior. Outside those cases, when an AI-controlled non-goalkeeper carrier has stamina at or below 0.30, request the existing event-timed pass only if the shared offside-candidate filter finds at least one active teammate eligible to receive; otherwise retain the current carry/pass decision. Existing pressure-triggered passes remain unchanged, and human-controlled Home players and goalkeepers do not gain this new decision.
- The inclusive 0.30 threshold is a bounded first-pass heuristic, not calibrated fatigue utility. Reuse the existing pass target scoring, `ball_contact` event, offside candidate handling and state-hashed stamina; add no new state or dependency. This does not model team energy, tactical substitution, pass success probability or full utility AI.

### M5 AI emergency clearance

- Preserve the existing shot priority, then let a non-goalkeeper AI carrier clear only when it is within its own penalty area (`0..=16.5 m` from its own goal line and `|y| <= 20.15 m`) and an active opponent is within 3.0 m. Outside those conditions, keep the existing 5.5 m pass/carry rule; goalkeepers continue to distribute.
- Reuse the short-kick animation and authored `ball_contact` event rather than applying the effect when the decision is made. At contact, launch the ball at 22 m/s along the team's attacking direction and 4 m/s upward. The trigger and launch values are deterministic initial choices, not calibrated football-balance values; this is not a dedicated clearance animation or a full AI utility model.

### M5 restart control handoff

- When a restart countdown gives the nearest awarded-side player possession, stage that taker 0.58 m behind the restart spot along the team attack direction and clear its velocity; the normal possession sync then attaches the ball beside the taker on the first live step, subject to player pitch bounds. Also select that taker for human control if Home is awarded; keep the current Home selection when Away is awarded. This makes restart possession reachable without claiming a dedicated throw-in, corner or goal-kick release.

### M5 executable set-piece release

- Keep the dead-ball countdown and staged possession, then wait for a fresh rising-edge `R` input before Home releases a throw-in, corner or goal kick; Away AI releases deterministically on its next step. Keep the half clock paused while a Home taker waits, and hash both pending release state and the input latch so replays remain deterministic. Use bounded direct ball-launch profiles aimed inward for throw-ins, into the central penalty area for corners, and away from the defending goal for goal kicks. The current authored animation is a short foot kick, so do not reuse it as a throw or goalkeeper set-piece clip. The headless smoke harness supplies the release input. This adds playable ball releases, not legal throw-in form, a referee sequence, controller mapping or dedicated goalkeeper/throw animations.

### M5 Away AI corner targeting

- For an Away AI corner, consider active teammates 6–36 m from the restart, within 2–22 m of the attacking goal line, and inside the penalty-area half-width (20.15 m). Score open space three times more heavily than goal-depth fit, with a modest distance-to-corner fit; predict the receiver 0.4 seconds ahead and break exact score ties by lower roster ID. Keep the 18 m/s horizontal and 6 m/s upward delivery. If there is no eligible receiver, retain the deterministic central fallback; Home corners remain user-aimed.
- This is a deterministic first-pass receiver choice, not a full tactical set-piece routine, defender-screening model, dedicated corner animation or balance-calibrated utility score.

### M5 Away AI throw-in distribution

- For an Away AI throw-in, consider active teammates 4–18 m from the restart and at least 1.5 m inside the field. Score receiver space three times more heavily than fit around a preferred 10 m range, add a small forward-progress factor, predict the receiver 0.4 seconds ahead and break score ties by lower roster ID. Preserve the existing 1.95 m release height and 9 m/s horizontal plus 5.5 m/s upward launch; if no receiver qualifies, aim by the existing inward-forward fallback. Home throw-ins retain their existing direction.
- This selects only a deterministic launch direction; it does not adjust speed to guarantee arrival, adjudicate tactical pressure or complete the throw-in, referee or animation systems.

### M5 post-goal kickoff

- Track the scoring side during the 60-tick goal pause, pause the half clock for that celebration, then run the existing kickoff setup/countdown for the team that conceded. Reset player positions from formation anchors and hash the pending kickoff side so the transition is deterministic in either half. This closes the goal-to-kickoff handoff only; stoppage time, celebration/replay flow and the rest of the referee rules remain open.

### M5 basic offside-to-indirect-free-kick slice

- At the authored `ball_contact` event for a pass, snapshot eligible attackers in the attacking half who are strictly ahead of both the ball and the second-last opponent, using the current attacking direction. A player level with the line or in their own half is onside. Store the candidates as stable side-indexed roster bitmasks; hash the masks and the default-enabled `Settings::offside_enabled` switch.
- Do not stop play merely because a player is in an offside position. Call the offense only when a candidate receives or physically touches the ball; a non-candidate possession or other player touch ends that candidate window. Check the crossing point before goal/restart handling on a boundary tick so a candidate touch cannot be scored first.
- Award an indirect free kick to the defending side at the candidate's clamped position, use the existing 60-tick paused-clock restart and taker assignment, then release with a bounded forward-capable launch. Home still needs a fresh `R` press; Away releases on its next step. The pass candidates, toggle, restart, and counters are represented in deterministic match hashing.
- This is an intentionally narrow playable rule, not complete offside law: screening/interference, rebounds and deliberate-save nuances, referee animation/toasts, player tactical avoidance, and an in-game toggle remain open. The narrow penalty and missed-standing-tackle rules are recorded below; advantage, cards and stoppage time remain separate M5 gaps.

### M5 tackle and direct-free-kick slice

- Map `K` to a rising-edge standing tackle and `L` to a rising-edge slide tackle for the Home-controlled player. Resolve this slice only against an Away ball carrier; standing tackles win when both carrier and ball are within 1.2 m, while a slide wins cleanly when the carrier is within 1.6 m and the ball within 0.9 m. A standing attempt within 1.2 m of the carrier that misses the ball is a foul. The attempt and input latches participate in deterministic match state.
- Treat a close missed standing or slide tackle as a foul. Outside the carrier's penalty area, award the direct free kick to the victim at the clamped ball location, pause the clock for the existing 60-tick restart, stage Away's opposing three-player wall at up to 9.15 m, and re-stage it through the countdown. Home must press `R` freshly to release; Away AI releases automatically with the bounded 22 m/s horizontal and 5 m/s vertical profile. Hash foul/restart statistics and restart/wall player state through the normal match state.
- Detection covers close missed Home standing/slide tackles against an Away carrier; Away AI's separate standing-tackle rule is recorded below. Other standing-foul cases, Away AI sliding/caution behavior, broader advantage coverage beyond the bounded window below, cards, referee animation and stoppage time remain explicit M5 work.

### M5 deterministic Away AI standing tackle

- During live play, after player movement and Home's user-triggered tackle resolution, synchronize the ball with the current Home carrier and let only the nearest active Away outfielder within 1.2 m attempt a standing tackle. Exclude stable roster ID 0 (the goalkeeper) and sent-off players; choose by carrier distance then stable player ID.
- Reuse the common tackle resolver: a reachable ball changes possession; a missed ball within player reach follows the existing foul path to a direct free kick, penalty or bounded advantage. Suppress automatic attempts while a Home advantage is pending so one persistent close defender cannot record a new foul each fixed tick.
- This standing-tackle slice is a deterministic close-pressure heuristic and does not add tactical utility scoring, tackle animation or a broader referee/card model. Linux, Windows CI and acceptance evidence are tracked in `PROGRESS.md`.

### M5 deterministic Away AI sliding tackle

- Keep the existing candidate safeguards and stable nearest-player tie-break. When the selected active Away outfielder is farther than 1.2 m but no farther than 1.6 m from the Home carrier, classify that attempt as a slide; at or inside 1.2 m it remains a standing tackle. Do not generate a second attempt from another defender in the same fixed step.
- Pass the selected tackle type through the shared resolver. A slide can win only when the ball is within the existing 0.9 m slide-ball reach; a missed slide uses the existing foul path and caution behavior, including penalty or bounded advantage when those conditions apply and a second-yellow dismissal where relevant. Preserve the pending-advantage guard.
- Boundary regression values pin standing at 1.2 m, sliding at 1.2001 m and 1.6 m, plus the 0.9 m clean-ball reach. The final head `2f9d3c874459d09e4633a5736719d86669d5c426` passed exact-head Windows CI run [50606128697](https://github.com/pes3idd-spec/procedural-football/actions/runs/50606128697), including tests, 90-minute smoke, release build, packaging and upload; artifact details and Linux verification are in `PROGRESS.md`.
- This bounded distance heuristic does not add tackle animation, tactical utility scoring, straight-red/other-misconduct decisions or a full referee sequence. The uploaded artifact was not independently downloaded or inspected, and downloaded-executable acceptance remains separate.

### M5 penalty restart slice

- For an implemented close missed Home slide or standing tackle against an Away carrier, call a foul and award an in-box penalty when the ball is in the carrier's penalty area. Place it on the center axis 11 m from the goal line for the current attacking direction, so halftime end switches reverse the mark correctly. Count penalty awards and include both restart kind and count in deterministic state hashing.
- Reuse the 60-tick dead-ball countdown and awarded-side possession. Do not stage a direct-free-kick wall; release the ball using the existing Home fresh-`R` or Away automatic path with a bounded 27 m/s horizontal and 1.5 m/s vertical profile. This is a playable, deterministic restart, not a calibrated shot or referee/keeper animation. A later slice adds only a shared delayed simulation response for the defending keeper; penalty-specific keeper animation/IK, calibration and other-player encroachment staging remain outside this decision.
- Foul coverage remains restricted to close missed Home standing/slide tackles against Away carriers. Other foul types, Away AI tackles, broader advantage coverage beyond the bounded window below, cards, dismissals and stoppage time remain separate M5 gaps.

### M5 bounded missed-tackle advantage

- Apply advantage only to a covered missed Home standing/slide tackle against an Away carrier when the foul occurs outside the penalty area and at least 10% of pitch length beyond midfield in the fouled side's attacking direction. Keep penalty-area fouls immediate penalties.
- Continue play for 120 fixed ticks (2 seconds) while the fouled side has a chance to establish possession. If it does so within the window, clear the pending foul; otherwise, opponent possession, a boundary exit before advantage materializes, or timer expiry awards the direct free kick at the stored foul spot. Hash the pending foul and timer, and clear them on goal/dead-ball transitions.
- This bounded heuristic keeps advantage deterministic without prematurely adding an unverified referee presentation or a sprawling law model. The advantage slice itself does not cover other foul types, contexts outside the attacking-progress threshold, carding or stoppage time; the separate missed-slide rule below now covers only second-yellow dismissal, while broader card/referee behavior remains M5 work.

### M5 missed-slide caution and second-yellow dismissal

- Treat a covered missed Home slide-tackle foul against an Away carrier as caution-worthy, whether it leads to advantage, a direct free kick or a penalty. Clean slide tackles and missed standing-tackle fouls do not receive this caution.
- Record up to two yellow cards per fouler for this heuristic; the second caution sends the player off regardless of whether the foul yields advantage, a direct free kick or a penalty. Keep the roster slot and stable player ID, but exclude sent-off players from movement, selection, ball contact, offside, restart choice and rendering; after a controlled Home player is dismissed, select the next available teammate.
- Hash player caution/dismissal state and team yellow/red totals. Compare the cumulative team totals around each fixed simulation tick; display a 3.2-second team-labelled yellow/red toast and play the existing synthesized whistle when a total increases. If second-yellow dismissal increments both yellow and red totals, show the red card. Keep event state as an enum with static labels rather than allocating a formatted string. This presentation covers only the implemented missed-slide heuristic; straight reds, other misconduct, Away AI tackle bookings and broader referee flow remain open.

### M5 bounded referee-event toast extension

- Reuse the per-fixed-step statistics snapshot to detect already-counted foul and offside events, and display static team-labelled toasts with the synthesized whistle. Keep this as a game-layer presentation change; do not broaden foul/offside simulation rules in the HUD task.
- Use one 3.2-second toast slot with priority red card, yellow card, offside, then generic foul. This preserves the red-over-yellow result when a second caution dismisses a player and gives the specific offside notice precedence over the generic foul increment on any same-tick change. The visible notices cover only currently implemented rule counters, not a complete referee flow.

### M5 bounded stoppage-time accounting

- Credit each 60-tick non-kickoff dead-ball countdown, goal pause and post-goal kickoff setup toward a per-half added-play allowance. Keep the existing clock freeze during the pause; after regulation, allow live play until the earned allowance is used. Exclude the opening/second-half kickoff setup and the non-simulation wait for a human `R` release.
- Cap the allowance at 10% of configured half duration, reset it at halftime, and include it in deterministic state hashing. In the HUD, display elapsed added play as the nominal period minute plus the rounded-up added minute (`45+1` or `90+1` at the default half length). This reports simulated elapsed added play; it does not announce a referee-selected fixed `+N` allowance or model referee discretion.
- Preserve full M5 gaps: other time-loss sources, broader card/referee behavior and the required two-half downloaded-executable acceptance remain incomplete.

### M5 throw-in release profile

- Keep the throw-in restart spot on the touchline after whole-ball exit; retain the existing countdown, nearest-taker selection and staging about 0.5 m inside the touchline. Home uses a fresh `R` edge after the countdown and Away releases automatically.
- Launch the ball from `restart.position + Vec3::Z * 1.95` with a deterministic 9 m/s horizontal, 5.5 m/s upward profile, directed inward with a small attacking-direction component. The elevated release is an overhead-style playable throw, not an authored two-handed animation.
- Full foot-fault/lifting calls, retake rules and a dedicated throw-in animation remain open M5 work; the bounded second-touch whistle is recorded below.

### M5 restart and kickoff double-touch whistle

- On release of a throw-in, corner, goal kick, direct or indirect free kick, or penalty, record the restart taker. For the opening and second-half kickoffs, track the kicker's first live touch and then apply the same restriction. If that same player next regains control, physically deflects the ball, or makes an event-timed kick before another player touches the ball, award an indirect free kick to the opponents at the clamped contact position.
- Clear the restriction after another player's recorded touch or a new dead-ball transition. Hash the active taker and the first-touch simulation step; the step guard prevents a collision later in the same kickoff tick from being misclassified as a second touch. The implementation covers the simulator's live-touch routes, including goalkeeper body contacts, but is not a full referee sequence, dedicated set-piece animation, or complete restart-law model.

### M5 goalkeeper direct throw-in handling

- Record the throw-in taker when a throw-in is released. If the active goalkeeper claims the ball for the same side before any other recorded player touch, award an indirect free kick to the opponents at the keeper's contact position. Clear this restriction after another player's recorded touch or a new dead-ball transition, and do not set it for other restart types. Reuse the existing low/high goalkeeper possession paths and include the taker identity in `state_hash`.
- This is a narrow simulation proxy: the model does not identify hand versus foot contact or capture unrecorded contacts, and it is not complete Law 12 adjudication or a rendered catch/hand animation.

### M5 goalkeeper hand-versus-foot handling proxy

- Apply the existing teammate-pass and direct-throw-in handling restrictions only when possession comes from an explicit low/high goalkeeper catch candidate. If the goalkeeper instead wins ordinary low-ball foot control, treat the touch as legal, clear the throw-in restriction through the shared live-touch path, complete an eligible teammate pass, and do not start the hand-control timer.
- This closes the false-positive case in the represented possession paths; it still does not detect physical hand contact outside those explicit catch candidates or complete Law 12 adjudication. Regressions cover both defending sides, legal foot control, illegal low/high catch claims, legal opponent passes and intervening touches.

### M5 goalkeeper eight-second hand-control limit

- Start a deterministic fixed-step timer only when an active goalkeeper claims the ball through the explicit low- or high-ball catch path inside that goalkeeper's own penalty area. Ordinary foot possession does not start it. Allow exactly eight seconds; if `8.0 / fixed_dt` is effectively integral, tolerate floating-point division error when computing the last allowed step. At 120 Hz the offence occurs on the 961st step after the timer begins, not at exactly eight seconds.
- If control continues beyond the limit, award a corner to the opposition at the nearest corner to the goalkeeper's lateral position, using the current defended end so halftime switching is respected. Include the timer in `state_hash`; clear it on release, dead-ball/goal transitions, loss of active goalkeeper control, leaving the penalty area, or non-live phases.
- This implements the bounded duration and restart outcomes in [The FA / IFAB Law 12 (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-12---fouls-and-misconduct) and uses the nearest-corner placement in [Law 17](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-17---the-corner-kick). At this historical stage, the HUD had a numeric final-five-second cue; the later static raised-hand symbol is recorded below. Outside-area handling adjudication and catch/hand animation remain separate work.

### M5 goalkeeper handling outside the penalty area

- Adjudicate only represented low/high goalkeeper catch claims and an already active explicit hand-control timer. If the modeled catch is outside the keeper's own penalty area, or controlled handling leaves that area, award the opponents a direct free kick at the clamped ball/contact position.
- Keep ordinary foot possession distinct from explicit hand-control candidacy; when a catch and foot-control candidate tie in distance, prefer foot possession. Regressions cover both defending sides/end directions, modeled catch routes, area-boundary exits, restart award/position and normal foot control.
- This is limited to contacts represented by the current pickup paths. It is not general hand-contact detection or complete Law 12; the numeric final-five-second countdown and later static 2D raised-hand cue are documented below. A 3D/animated referee signal and catch/hand animation remain separate work.

### M5 goalkeeper hand-control countdown HUD

- Reuse the existing fixed-step timer rather than creating additional match state. Show a numeric countdown only when `0 < 8 seconds - elapsed <= 5 seconds`; round positive remaining time up to the next integer and hide the display outside that window. This makes the count available through the same deterministic timer and leaves `state_hash` unchanged.
- At this earlier checkpoint, render the static label `KEEPER HAND CONTROL: N` in a top-centred HUD panel using predeclared strings, avoiding per-frame text allocation. The later M5 HUD follow-up adds a separate static raised-hand symbol; neither cue adds a referee model, keeper catch animation or hand IK.
- Regressions cover the hidden and displayed timing boundaries, values 5 through 1, the 2.99/3.01-second transition around entry to the window, and invalid HUD values. Source: [The FA / IFAB Law 12 (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-12---fouls-and-misconduct).

### M5 direct throw-in goal handling

- While the released throw-in's tracked no-other-player-touch restriction is active, skip goal registration. Reuse the existing goal-line restart classifier: direct entry into the opponent's goal becomes a goal kick, while direct entry into the thrower's own goal becomes a corner. A recorded touch by another player clears the restriction, after which ordinary goal scoring applies.
- Keep this rule on the existing touch-invalidation state rather than adding a second throw-in state variable. Regressions cover both teams and both goal ends, the correct restart and awarded team, and scoring after a recorded intervening touch. The result is limited by the simulator's recorded-touch coverage and does not imply full throw-in-law or interactive-gameplay acceptance.

### M5 indirect-free-kick direct-goal restriction

- Track the taker of every released indirect free kick until another player records a live touch. While active, suppress direct goals at either end: the existing goal-line classifier awards a goal kick for direct entry into the opponents' goal and a corner for direct entry into the taker's own goal. Clear the marker after another player's recorded touch or a dead-ball/kickoff transition, and include it in deterministic `state_hash`.
- Keep this independent from the throw-in marker and apply it to all indirect-free-kick restarts. Regressions cover both teams, both field-direction states, both goal outcomes, the restart recipient, and scoring after a same-side or opponent touch. This is a bounded Law 13 goal-outcome rule, not full free-kick procedure, wall management, or interactive acceptance. Source: [IFAB Law 13 — Free Kicks](https://www.theifab.com/laws/latest/free-kicks/).

### M5 direct-free-kick own-goal restriction

- At release of a `DirectFreeKick`, track the taker until another player records a live touch. Suppress only a direct entry into the taker's own goal while the marker is active; the existing goal-line classifier then awards a corner to the opponents. A direct entry into the opponents' goal remains a valid goal. Clear the marker on another player's recorded live touch and dead-ball/kickoff transitions, and include it in `state_hash`.
- Keep the state scoped to direct-free-kick restarts and independent from the indirect-free-kick and throw-in markers. Regressions cover both teams, switched ends, the own-goal corner, a direct opponent-goal score, and own-goal scoring after either team's intervening touch. This implements only the bounded Law 13 direct-free-kick outcomes; touch recognition depends on the simulator's recorded contacts. Sources: [IFAB Law 13 — Free Kicks](https://www.theifab.com/laws/latest/free-kicks/) and [The FA Law 13 — Free Kicks (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-13---free-kicks).

### M5 corner own-goal restriction

- On a released corner, track the restart taker until another player records a live touch. A direct entry into the taker's own goal is not a goal; reuse the existing goal-line classifier to award a corner to the opposing team. A direct entry into the opponents' goal remains valid. Clear this marker after an intervening touch or dead-ball/kickoff transition and include it in `state_hash`.
- Keep this rule independent from throw-in and free-kick restrictions. Regressions cover both sides and switched ends for the own-goal award and valid opponent-goal score, plus scoring an own goal after either team's intervening touch. This is only the bounded Law 17 direct-goal outcome; touch detection is limited to contacts recorded by the simulator. Source: [IFAB Law 17 — The Corner Kick](https://www.theifab.com/laws/latest/the-corner-kick/).

### M5 goal-kick own-goal restriction

- On a released goal kick, track its taker until another player records a live touch. A direct entry into the taker's own goal is not a goal; reuse the goal-line classifier to award a corner to the opponents. A direct entry into the opponents' goal remains valid. Clear the state after an intervening touch or a dead-ball/kickoff transition and include the active taker in `state_hash`.
- Keep the marker independent of corner and free-kick restrictions, and only apply it to `GoalKick` releases. This is a bounded Law 16 outcome, not the full goal-kick procedure, penalty-area positioning, retakes or referee flow; touch attribution is limited to recorded contacts. Sources: [IFAB Law 16 — The Goal Kick](https://www.theifab.com/laws/latest/the-goal-kick/) and [The FA, IFAB Laws 2026–27, Law 16](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-16---the-goal-kick).

### M5 goal-kick opponent positioning slice

- At goal-kick setup, place active opponents outside the penalty area by at least 0.5 m beyond its current boundary toward midfield; reapply this placement after each movement update during the 60-tick countdown. Derive the defended goal direction from current side switching, and leave the awarded team, sent-off players, and the existing restart countdown unchanged.
- This is a bounded implementation of the opponent-position requirement in [The FA / IFAB Law 16 (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-16---the-goal-kick). It does not model the exception for an opponent who had no time to leave, or retake the kick if an opponent touches/challenges for the ball before it is in play; the current restart countdown has no such pre-play contact adjudication.

### M5 corner-kick opponent clearance

- Law 17 requires opponents to stay at least 9.15 m from the corner arc until the ball is in play. Law 1 defines the arc as a quarter-circle with a 1 m radius from the flagpost. Use a deterministic 10.15 m minimum between an opponent's ground-position point and the flagpost (`1.0 + 9.15 m`) as a conservative approximation rather than a point-to-quarter-circle distance calculation.
- On corner setup, move active opponents who fall inside that radius to the 10.15 m boundary along their current inward radial direction; use the diagonal toward the pitch when a player is exactly at the flag. Reapply this after each movement update during the existing 60-tick countdown so the clearance holds through setup. Do not reposition the awarded team or sent-off players, and do not add a separate timer or state hash field.
- The gameplay applies repositioning, not gradual movement or referee adjudication for a retake. Sources: [The FA / IFAB Law 17 — The Corner Kick (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-17---the-corner-kick) and [The FA / IFAB Law 1 — The Field of Play (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-1---the-field-of-play).

### M5 free-kick opponent clearance

- Apply Law 13 positioning to active opponents for both direct and indirect free kicks: keep them at least 9.15 m from the ball and outside the penalty area when the kick occurs inside it. Preserve the narrow own-goal-line-between-posts exception using the simulator's approximate player-position check.
- Reuse the existing fixed 60-tick restart countdown and re-enforce placement after player movement each tick. Search 32 deterministic radial directions, starting at 9.15 m and increasing the radius by 0.25 m up to 32 m to find a pitch-bounded candidate. For direct free kicks, place the existing three-player wall first, then apply the shared clearance to active opponents; do not introduce new restart state.
- This is deterministic repositioning rather than gradual movement. Leave the attacking-player 1 m clearance from a wall, offence/retake adjudication, and referee presentation out of this slice. Source: [The FA / IFAB Law 13 — Free Kicks (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-13---free-kicks).

### M5 free-kick attacker-to-wall clearance

- For direct free kicks where the existing setup has a three-player wall, recognize that modeled wall only when active players 1–3 are present and each adjacent pair is within 1.5 m. Measure an attacker's ground-point clearance to the nearest point on the wall's two connected segments, rather than to one center player.
- Reuse the deterministic 32-direction placement search, with 0.25 m radial increments up to 4 m, clipping candidates to pitch bounds. Enforce at setup and after each player-movement update during the existing 60-tick countdown, without introducing new restart state. Skip incomplete walls and do not apply this slice to indirect free kicks, which do not use the modeled wall.
- This bounded geometry preserves deterministic behavior while addressing the 1 m Law 13 positioning requirement for the wall currently represented. It does not detect every possible wall formation, model gradual walking, or adjudicate an infringement/retake. Source: [The FA / IFAB Law 13 — Free Kicks (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-13---free-kicks).

### M5 kickoff own-goal restriction

- For opening and second-half kickoffs, begin a separate own-goal marker when the taker makes the first recorded live touch. Suppress only a direct entry into that taker's own goal and let the existing goal-line classifier award the opponents a corner; a direct entry into the opponents' goal remains valid. Clear the marker after another player's recorded touch or a dead-ball/kickoff transition, and include it in `state_hash`.
- Keep the direct-goal marker separate from `kickoff_taker`, which tracks the first touch for the distinct double-touch rule. This implements only the bounded Law 8 direct-goal outcome; unrecorded contacts remain outside the rule model. Source: [The FA, IFAB Laws 2026–27, Law 8 — The Start and Restart of Play](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-8---the-start-and-restart-of-play).

### M5 goalkeeper raised-hand warning presentation

- Show a static 2D hand/forearm icon and the `REFEREE ARM UP` label beside the existing goalkeeper hand-control countdown only while the timer displays 1–5 seconds. Build both from procedural HUD geometry/pixel glyphs and reuse the current timer; add no referee simulation state or per-frame text formatting.
- The user-visible cue represents the raised-hand warning described by [The FA / IFAB Law 12 (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-12---fouls-and-misconduct), but remain explicit that it is not a 3D referee, animated arm, complete referee flow, or visual-acceptance evidence. This keeps the bounded HUD slice testable without implying the broader referee and animation requirements are complete.

### M5 in-game offside toggle

- Keep offside enabled by default and bind `O` to a rising-edge toggle. Sample the pressed state until key-up so the action survives a render frame with no fixed simulation step; the simulation latch turns it into one edge and prevents repeat toggles across later steps while held. Include the latch in `state_hash`. Disabling offside clears pass-time candidate masks immediately; re-enabling applies only to later passes.
- Show a persistent `OFFSIDE: ON/OFF` HUD label and list the key in the control strip and README. This exposes only the existing basic pass-position/reception rule; it does not add broader offside adjudication or a referee sequence.

### M5 throw-in foot placement and retake

- Stage the restart taker's ground-plane anchor on the touchline. Treat up to 0.12 m inward from the line as a representative shoe-contact envelope; if the anchor is farther inside at release, award a new throw-in to the opponents from the same spot. Reuse the deterministic restart countdown and include no new random or persistent state.
- This is a bounded positional proxy for the Law 15 requirement that part of each foot remain on the line or on the ground outside. It does not model foot orientation/animation, body facing, hand path, or a ball touching the ground before entering the field; opponent clearance and the five-second delay are separate deterministic slices. Source: [The FA / IFAB Law 15 — The Throw-in (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-15---the-throw-in).

### M5 throw-in opponent clearance

- Keep active opponents at least 2 m from the throw-in point using ground-plane distance. If a player is inside the clearance, choose the nearest valid point on a deterministic 32-direction, 2 m ring within player field margins; leave the awarded team, sent-off players and already-clear opponents unchanged, and stop their velocity when repositioned.
- Apply this both when the restart is awarded and after each movement update during its existing 60-tick countdown; add no new timer or hashed state. This is immediate deterministic repositioning, not gradual movement or pre-play infringement/retake adjudication. Source: [The FA / IFAB Law 15 — The Throw-in (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-15---the-throw-in).

### M5 five-second throw-in delay

- Start a deterministic five-second countdown when a Home throw-in reaches the ready/pending-release state. Away AI releases its throw-in automatically and does not wait on this timer. At timeout, award a new throw-in to the opponents from the same spot; process a fresh Home release input first, so a release on the final countdown step succeeds. Count waiting steps as stoppage time, and reuse `RestartState::ticks_remaining` so the deadline remains part of the existing deterministic match hash.
- The [2026–27 Law 15](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-15---the-throw-in) starts the countdown only when the referee judges unfair delay, then whistles and signals with a raised hand. Treating readiness as that judgment is a bounded deterministic proxy: the simulation does not model the referee's decision, whistle or visual hand signal. Excessive-delay caution and a complete throw-in referee flow remain separate work.

The release profile is optimized with fat LTO, one codegen unit and stripped symbols. Windows release packaging is gated on green Windows CI. No v1.0 tag is appropriate until the original acceptance criteria are met; the pipeline can publish a prerelease after the M0 baseline is validated.

## Workflow choices

Use Conventional Commit messages and milestone-named feature branches with pull requests where a milestone branch can be established against a buildable `main`. The repository was empty when implementation began, so bootstrap commit `adf813c` was pushed directly to `main`. PR #9 merged dynamic net rendering as `6d9a317c157e101c4c758197c86fa80de0ace0cc`; its Windows push/PR runs [50499748933](https://github.com/pes3idd-spec/procedural-football/actions/runs/50499748933), [50499762592](https://github.com/pes3idd-spec/procedural-football/actions/runs/50499762592), and post-merge run [50500109289](https://github.com/pes3idd-spec/procedural-football/actions/runs/50500109289) passed. PR #10 merged the authored kick clip as `207fbd51b09abcc562eca62ca0a05e9de3697824`; Windows push/PR runs [50502160156](https://github.com/pes3idd-spec/procedural-football/actions/runs/50502160156), [50502176740](https://github.com/pes3idd-spec/procedural-football/actions/runs/50502176740), and post-merge run [50502543185](https://github.com/pes3idd-spec/procedural-football/actions/runs/50502543185) passed. PR #11 merged event-timed keyboard pass/shot effects as `1fcc0db9fdc35cf197451b8f28d97abbdd4d628f`; exact-head Windows push/PR runs [50504470212](https://github.com/pes3idd-spec/procedural-football/actions/runs/50504470212) and [50504494344](https://github.com/pes3idd-spec/procedural-football/actions/runs/50504494344), plus post-merge `main` run [50504897602](https://github.com/pes3idd-spec/procedural-football/actions/runs/50504897602), passed. PRs #1–#11 have used dedicated branches after the bootstrap exception. M3 and M4 remain incomplete; broader requirements are tracked in `PROGRESS.md` and `KNOWN_LIMITATIONS.md`.

The Windows workflows pin the official `actions/checkout` and `actions/upload-artifact` actions to major version `v7`. The release workflow uses the runner's installed GitHub CLI rather than an extra release action.


### M5 penalty participant staging under Law 14

- Before a penalty is kicked, preserve compliant active-player positions and deterministically reposition only non-kickers who violate a pre-kick location: at least 9.15 m from the mark, behind the mark in the awarded side's attacking direction, inside the field, and outside the penalty area. Exclude the assigned penalty taker and the defending goalkeeper, whose goal-line staging is handled separately. Reapply at restart setup, after player movement during the countdown, and after possession is assigned to the actual taker; add no match state or hash field.
- Search 32 fixed directions at 0.25 m radial increments from 9.15 m through 32 m, retain a 0.5 m field-edge margin, and prefer at least 0.8 m between reserved positions. Preserve existing legal placements and choose the least-displacing candidate at the first radius with a suitably spaced location. This is deterministic staging rather than gradual movement or adjudication.
- Tests cover Law 14 boundary conditions, both teams/ends, deterministic countdown enforcement, Home's pending-release wait, and preservation of the actual assigned taker. The source is [The FA / IFAB Law 14 (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-14---the-penalty-kick). Detecting infringement, sanctions/retakes, and the remaining penalty/referee flow stay outside this slice.

### M5 penalty goalkeeper line staging

- During a penalty restart, place the active defending goalkeeper on the defended goal-line plane and keep its lateral center within the existing 0.5 m post-clearance margin. Reapply the placement after player steering throughout the setup countdown; preserve the staged position while Home waits for the fresh release input. Use no additional match state, and allow normal movement again after the kick is released.
- This deterministic projection covers only the goalkeeper's pre-kick line position. It does not model foot-level contact with the line, facing direction, encroachment by other players, a penalty-specific save model, or a keeper animation/IK; those remain open M5 work.

### M5 goal-kick opponent contact before play

- Reuse the live player/ball contact radius (`PLAYER_BALL_COLLISION_RADIUS = 0.42 m`) for this Law 16 check. While a goal kick is still pending release, if a non-dismissed opponent remains inside the awarded side's penalty area and is within the combined ball/player contact radius of the stationary ball, retake the goal kick for the same side from the same spot using the existing restart countdown. Add no new match state; after release, opponent contact remains an ordinary live touch.
- Cover both awarded sides and switched ends, repeat-retake prevention, teammate/goalkeeper contact, a distant opponent inside the area, deterministic state hashes, and the live touch after release. The 2026–27 law also covers an opponent challenging without recorded contact and exempts an opponent who had no time to leave; neither case is modeled. Sources: [IFAB Law 16 — The Goal Kick](https://www.theifab.com/laws/latest/the-goal-kick/) and [The FA, IFAB Laws 2026–27, Law 16](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-16---the-goal-kick).

### M5 penalty-award HUD notice

- Detect the already-counted penalty event by comparing `MatchStats.penalties` across fixed steps, then reuse the existing 3.2-second referee-toast and whistle path. Give the static `PENALTY AWARDED` event priority after red/yellow cards and before offside and generic foul, so the more specific penalty notice wins over a same-step generic foul.
- Keep this as a game-layer presentation change: do not add simulation state or alter the match hash, and do not imply that offence detection, penalty adjudication, sanctions/retakes, or the broader referee sequence are complete. The event label is deliberately generic rather than attributing a side not represented by the aggregate counter.

### M5 Law 13 attacker-to-wall offence at release

- The 2026–27 Law 13 text says that if, when a free kick is taken, an attacker is less than 1 m from a wall formed by three or more defenders, the opponents receive an indirect free kick. Use the [IFAB current Law 13](https://www.theifab.com/laws/latest/free-kicks/) and [The FA's 2026–27 Law 13 text](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-13---free-kicks) as the rule sources.
- Reuse the simulator's existing wall model: active defending IDs 1–3 with each adjacent pair no farther apart than the shared 1.5 m formation-spacing limit. At release of a direct free kick only, measure active attackers' planar distance to the nearest point on the modeled wall. Treat exactly 1 m as legal; for a closer attacker, award the defending side an indirect free kick at that player's ground position clamped to field bounds, through the existing dead-ball restart path. Add no new match state.
- This release-time rule complements, but does not replace, the earlier setup positioning. It does not detect all possible wall formations, adjudicate an unmodeled challenge or later encroachment, retake the kick, or complete Law 13/referee flow; M5 remains partial.


### M5 bounded off-ball support run

Add only one deterministic support runner per update, chosen from active, non-dismissed outfield roster IDs 8–10; exclude the current ball carrier. Limit the behavior to the ball being in the attacking half and within 32 m of goal, with a target no more than 5 m ahead of the ball. Compute the offside line from the ball and second-last opponent, then keep the chosen target at least 0.5 m onside of that line. If these limits leave no valid forward target, do not extend the run beyond them. These are bounded first-pass movement thresholds, not calibrated tactical utility.

Add no persistent simulation state or crate dependency; test candidate eligibility, distance/offside boundaries, and both attack directions. This addresses the explicit M5 requirement for players to run off the ball only in one narrow case; coordinated team runs, role/formation logic, opponent-aware selection, and full tactical AI remain open.

### M5 complementary second support runner

Extend the existing single support run to allow one secondary runner from the remaining active, non-dismissed forwards with roster IDs 8–10, excluding the carrier and primary runner. Select the primary exactly as before (most advanced formation anchor in the current attack direction); select the secondary by greatest lateral separation from that anchor, requiring at least 2.0 m separation, then prefer greater forward anchor progress and lower stable roster ID for ties. Give both selected players the existing 5 m forward lead, 32 m attacking-range limit, and 0.5 m offside clearance; do not add persistent state or dependencies. This adds only a two-player support pair, not coordinated 11-player tactical runs.

### M5 AI goalkeeper distribution after a hand catch

- Reuse the existing explicit low/high catch and eight-second hand-control state; do not treat foot possession as a hand catch. For a keeper owned by AI (including Home's keeper while the user controls another player), hold the ball at a 1.6 m hand-height proxy, then release after 0.5 s with an overarm-style trajectory toward the eligible receiver chosen by the existing deterministic AI pass evaluator. Use 16 m/s planar speed and 4.5 m/s upward speed; retain the evaluator's onside/lane/receiver-space scoring and stable tie-breaking.
- Record the release through the shared live-touch path, clear possession/hand control, and set the existing pending-pass and offside-candidate state for the keeper. Reuse hashed hand-control ticks for the delay; add no persistent state or dependency. Do not override a Home goalkeeper currently controlled by the user.
- Test the delay boundary, both defending directions, AI-controlled Home and Away keepers, user-control exclusion, receiver/offside selection, touch/pass bookkeeping and deterministic continuation. This is simulation behavior only: no rendered overarm animation, arm IK, user-triggered keeper throw or complete goalkeeper distribution model is added.

### M5 simulation-only goalkeeper dive response

- Start a deterministic defending-goalkeeper response only when a `Shot` action is released. Require an on-target goal-bound trajectory before extending the existing save collision. Use a 0.18 s reaction delay, rounded up to fixed ticks; after that delay, allow one swept contact at the keeper's goal-plane crossing when the ball center is within 1.25 m laterally and 0.25–2.25 m vertically of the keeper's reach envelope. The target predictor uses current lateral velocity and gravity only; it omits air drag and spin. Preserve the existing body and fixed lateral-reach collision paths, speed threshold, touch accounting, bounce and save statistics.
- Track the defending side and reaction ticks in match state and `state_hash`; clear the response on a new kick, save, goal, restart, or when the shot is no longer on target. Add no dependency. Test both defending ends, reaction boundary, lateral/height limits, hash determinism, and no duplicate save.
- This is a bounded physics proxy for a directional dive, not a visible dive animation, keeper pose/IK, a calibrated save probability model, or complete goalkeeper AI. The required goalkeeper animation catalogue remains a separate M3/M5 limitation.


### M5 penalty goalkeeper save response

- Extend the existing deterministic goalkeeper dive-response path to penalty releases only: when a pending `Penalty` restart is released, arm the defending keeper with the same `ceil(0.18 / fixed_dt)` reaction delay used by ordinary `Shot` actions. Reuse the current on-target predictor, body/reach envelopes, contact impulse, touch accounting, save statistics, and deterministic state hashing; add no dependency or new persistent state. Keep the current Away penalty aim and Home manual aim and launch profiles unchanged. Do not arm the response for other restart types.
- Test both defending sides and switched goal directions, exact reaction timing, an on-target save, off-target reset, state-hash determinism, unchanged penalty release/last-touch behavior, and that non-penalty restarts do not arm the response.
- This is a simulation-only penalty response using existing approximations, not a visible dive or penalty animation, goalkeeper IK, calibrated save model, user-directed keeper control, complete Law 14/referee behavior, M5 completion, or downloaded-Windows acceptance.


### M5 التسلل بعد الارتداد غير المسيطر

- يُعامل تصادم لاعب بالكرة لا يمنح الاستحواذ كارتداد غير متعمد، لا كلعب متعمد يمحو مرشحي التسلل؛ لذا تُحفظ أقنعة المرشحين الملتقطة عند التمريرة حتى يلمس لاعب مؤهل الكرة أو يسيطر عليها لاعب آخر. يبقى استحواذ الخصم الفعلي عبر مسار التحكم القائم كافياً لإنهاء مرشحي التمريرة. لا تُضاف حالة أو dependency، ولا تُستنتج نية لعب من تصادم لا يمنح الاستحواذ.
- تغطي الانحدارات الارتداد الجسدي قبل وصول الكرة إلى المرشح، ثم احتساب التسلل عند لعب المرشح للكرة، مع اتجاهي الهجوم وتبديل النهايات، وتُبقي اختبار استحواذ الخصم القائم لإثبات إلغاء المرشحين عند السيطرة المتعمدة. هذا تحسين محدود لقانون التسلل؛ لا يضيف كشف التداخل/إعاقة الخصم أو تصنيف اللعب المتعمد في المسارات الأخرى.

### M5 إنذار حتمي محدود للانتهاكات المتكررة

- تتبع مخالفات اللاعب التي يسجلها المحاكي ضمن محاولات التدخل الواقف/الانزلاقي الفائتة. بعد المخالفة الثالثة منذ آخر إنذار، أضف إنذاراً واحداً، ثم صفّر عداد المخالفات منذ الإنذار؛ أي إنذار آخر ضمن المسار نفسه (بما فيه missed slide أو DOGSO داخل المنطقة) يصفر العداد أيضاً. استخدم آلية الإنذار والطرد الثانية وإحصاءات الفريق والـHUD القائمة، وأدرج العداد في `state_hash`.
- الرقم 3 عتبة تشغيلية حتمية لهذا النموذج فقط، وليس معياراً قانونياً: قانون IFAB 12 يصنف المخالفات المستمرة كسبب للإنذار وينص على أنه لا يوجد عدد أو نمط محدد يجعل المخالفات «مستمرة». لا يطبق القرار على مخالفات غير ممثلة ولا يدعي اكتمال التحكيم أو M5. المصدر: [The FA / IFAB Law 12 (2026–27)](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-12---fouls-and-misconduct).

### M5: طرد مباشر محدود لمنع فرصة هدف محققة (DOGSO)

- أوسّع فقط مسار مخالفة التدخل القائم على حامل الكرة إلى تقييم حتمي محافظ: يجب أن يكون الحامل مستحوذاً بالفعل، ومتحركاً نحو مرمى الخصم بسرعة طولية أكبر من 0.25 م/ث، وأن يكون موضع المخالفة على مسافة أفقية لا تتجاوز 22 م من مركز المرمى. لا يُعدّ وجود حارس المرمى وحده مدافع تغطية؛ لكن تُرفض الحالة إذا كان المخالف متقدماً بأكثر من 0.5 م عن الحامل أو وُجد مدافع ميداني نشط آخر على مسافة لا تتجاوز 3 م من المقطع بين الحامل ومركز المرمى.
- خارج منطقة جزاء الفريق المدافع، تُسجَّل البطاقة الحمراء المباشرة ويُمنح الفريق المتضرر ركلة حرة مباشرة؛ لا يُطبّق مسار الميزة الآلي على هذه الحالة. داخل منطقة الجزاء، لأن التدخل المُمثّل محاولة لعب/تحدٍ على الكرة، لا تُمنح حمراء مباشرة: تسجَّل بطاقة صفراء لهذا الـDOGSO حتى في التدخل الواقف، ثم تُنفّذ ركلة الجزاء الحالية؛ الإنذار الثاني يبقى مطبقاً. يمنع المسار إضافة إنذار ثانٍ إلى التدخل الانزلاقي الذي كان يُنذر به أصلاً.
- هذا تقريب محدود لحالات missed standing/slide tackle ضد حامل الكرة فقط، بعتبات أولية غير معايرة؛ لا يصنف كل DOGSO قانونياً، ولا يضيف الطرد بسبب اللعب العنيف أو اليد المتعمدة أو المخالفات الأخرى. المرجع هو [قانون IFAB 12، نص الاتحاد الإنجليزي](https://www.thefa.com/football-rules-governance/lawsandrules/laws/football-11-11/law-12---fouls-and-misconduct): يذكر القانون المسافة إلى المرمى، واتجاه اللعب، واحتمال الاحتفاظ/الحصول على الكرة، ومواقع وعدد المدافعين/المهاجمين، واستثناء تحدي الكرة داخل منطقة الجزاء عند احتساب ركلة جزاء.


### M5 selectable formation presets

- Add four deterministic 11-player anchor presets matching the specification: 4-4-2, 4-3-3, 3-5-2 and 4-2-3-1. Preserve the current anchors exactly as the default 4-3-3 and keep roster ID 0 as goalkeeper. Assign IDs 1–4/5–8/9–10 to defenders/midfielders/forwards in 4-4-2; 1–4/5–7/8–10 in 4-3-3; 1–3/4–8/9–10 in 3-5-2; and 1–4/5–6/7–9/10 to defenders/holding midfielders/attacking midfielders/striker in 4-2-3-1. Mirror X coordinates for Away while retaining shared pitch-relative Y coordinates.
- Store independent Home and Away formation choices in simulation `Settings`, and expose the starting choices through `--home-formation` and `--away-formation` CLI values. This keeps match-setup selection testable without starting M6 menus. At halftime, retain each team's selected shape and rely on the existing X-axis end switch to mirror its anchor positions.
- Hash formation anchor coordinates because AI uses them as future targets. Do not add in-match formation changes, team/role customization, tactical utility or marking/pressing changes, menu selection, or persistence of the CLI choice. Formation geometry and anchor use remain deterministic initial gameplay data, not calibrated tactics.

### M5: one opponent-aware back-line shadow marker

- During open play only while the opponent has possession, allow at most one active AI-controlled non-goalkeeper back-line player—excluding the primary chaser and the Home human-controlled player—to shade one active outfield opponent other than the carrier. Treat a player as back-line only when its current formation anchor is at or behind 31% of the half-pitch depth relative to its attacking direction. Select an off-ball threat within 18 m of the ball by greatest progress toward the defending goal, breaking ties by lower roster ID; select the nearest eligible defender within 24 m of that threat, also breaking ties by lower ID. Target a point 1.5 m goal-side of the threat, clamped to the playable field.
- This is a stateless, deterministic proximity heuristic, not complete zonal/man marking, persistent assignment, opponent-intent prediction, pressing or coordinated defending. Do not alter possession, rules, tackles, formations, or add simulation state/hash fields or dependencies. Test both attack directions, threat/defender tie breaks, chaser/human/keeper/sent-off exclusions, range cutoffs, no-assignment cases, and gameplay movement. Keep M5 partial until the remaining milestone requirements and downloaded-Windows interactive acceptance are met.
