# CLAUDE.md

See [AGENTS.md](./AGENTS.md) for the complete OpenSound architecture rules, installed skills catalog (`.agents/skills/`), specialized sub-agents (`.agents/agents/`), and mandatory verification checklist.

## Quick Mandatory Rules
- **UI:** Pro-audio hardware aesthetic only (`#0B0C0E` / `#131519` / `#1A1D23`, `1px` crisp borders, semantic signal colors, `font-mono tabular-nums`, custom `<StudioFader />` / `<StudioKnob />` / `<CanvasVuMeter />`, `onPointerDown` pad triggers). Zero emojis, zero purple/indigo gradients, zero glassmorphism, zero native range inputs for audio controls.
- **Audio Engine (`src-tauri/src/audio/`):** Lock-free `cpal` callback using `ringbuf` + atomics, zero allocations, 48 kHz f32 stereo, 3–5 ms anti-click ramps, output soft limiter.
- **Tauri Backend:** Typed `AppError` via `thiserror`, zero `.unwrap()`/`.expect()` outside tests, relative paths in `library.json`, Tauri `Channel` for streaming progress, `CREATE_NO_WINDOW` for Windows subprocesses.
- **Verification Gate:** Always run `npx tsc --noEmit`, `npm run build`, `cargo check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` before claiming completion.
- **Mandatory Release Policy:** Every new change to the app MUST bump the version, build the Windows installers (`npm run tauri build`), commit, push, and publish a new GitHub Release (`gh release create vX.Y.Z`).
