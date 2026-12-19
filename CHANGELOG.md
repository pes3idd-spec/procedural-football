# Changelog

## [Unreleased] — M1 verified

- Added a keyboard fly camera (`C` toggle; WASD move, Q/E rise or descend, arrows look, Shift faster) and a 2048² directional shadow map with 3×3 PCF in the window and screenshot render paths.
- Expanded shadow-frustum coverage and added a regression test checking every generated stadium vertex. Windows CI run [50488414204](https://github.com/pes3idd-spec/procedural-football/actions/runs/50488414204) generated a valid screenshot PNG and built the native release package. This M1 work does not complete the full game.

## [0.1.0] — M0 prerelease (2026-12-19)

**Release assets:** [GitHub prerelease](https://github.com/pes3idd-spec/procedural-football/releases/tag/v0.1.0) · [Windows x64 ZIP](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip) · [SHA-256 file](https://github.com/pes3idd-spec/procedural-football/releases/download/v0.1.0/football-windows-x64.zip.sha256)

- Established the pinned Rust 1.97.1 Cargo workspace with seven focused crates and a committed workspace lockfile.
- Added procedural football pitch, stadium shell, low-poly players, goals, ball and pixel-style HUD geometry.
- Added deterministic 120 Hz 11-v-11 simulation, basic player control/AI, match clock and score tracking.
- Added custom `wgpu` rendering, synthesized sound effects, keyboard controls, settings persistence and basic diagnostics.
- Added offscreen PNG screenshot capture with a fallback graphics-adapter attempt.
- Verified Windows formatting, strict Clippy, workspace tests, a 90-minute headless simulation, screenshot PNG generation, `x86_64-pc-windows-msvc` release build and ZIP packaging in GitHub Actions. The package contains `football.exe`, `README.md` and `LICENSE`.
- This is an M0 engineering baseline, not the complete v1.0 game. Full football rules, menus, replays, complete procedural character/animation content and the final gameplay acceptance remain outstanding; see `docs/KNOWN_LIMITATIONS.md`.
