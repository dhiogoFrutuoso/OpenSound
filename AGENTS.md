# OpenSound — Central Engineering & Agent Orchestration Guide

OpenSound is a low-latency, open-source Windows desktop audio suite built with **Tauri v2 + Rust + React/TypeScript + Tailwind CSS + Zustand**, unifying a **Multi-App Audio Mixer** (Phase 2), **Voicepad + YouTube/MyInstants Downloader** (Phase 1), and **Live DJ Performance Panel** (Phase 3).

---

## 1. Installed Skills Catalog (`.agents/skills/`)

Always load the matching skill(s) before designing, implementing, refactoring, or reviewing code:

### Design, Studio UI & Anti-AI-Slop
| Skill | Source | Purpose |
| :--- | :--- | :--- |
| `opensound-studio-ui` | Local domain skill | Matte-dark hardware console palette (`#0B0C0E` / `#131519` / `#1A1D23`), `<StudioFader />`, `<StudioKnob />`, `<CanvasVuMeter />`, zero AI-slop rules |
| `frontend-design` | `anthropics/skills` | Intentional, non-templated visual direction and disciplined copywriting |
| `frontend-design-deslop` | `samber/cc-skills` | Eliminating generic AI UI fingerprints, token-first architecture, dark mode discipline |
| `refactoring-ui` | `wondelai/skills` | Visual hierarchy, constrained spacing/type scales, contrast and depth systems |
| `web-design-guidelines` | `vercel-labs/agent-skills` | Accessibility, keyboard focus, semantic controls, and UI polish audit |

### React, TypeScript & Styling
| Skill | Source | Purpose |
| :--- | :--- | :--- |
| `vercel-react-best-practices` | `vercel-labs/agent-skills` | Render optimization, memoization, event-driven updates, zero waterfalls |
| `tailwind-design-system` | `wshobson/agents` | Token hierarchy, component variants, and consistent styling architecture |
| `typescript-advanced-types` | `wshobson/agents` | Strict typing, discriminated unions, safe IPC contracts without `any` |

### Rust, Real-Time Audio & Tauri v2
| Skill | Source | Purpose |
| :--- | :--- | :--- |
| `opensound-realtime-audio` | Local domain skill | Lock-free `cpal` + `ringbuf` + atomics audio engine, 48 kHz f32 stereo, anti-click ramps, soft limiter, Phase 2/3 DSP readiness |
| `opensound-voicepad-dj-ux` | Local domain skill | Relative-path `library.json`, `notify` watcher, `%APPDATA%\OpenSound\bin\` provisioning, Tauri `Channel` IPC, global hotkeys |
| `rust-best-practices` | `apollographql/skills` | Idiomatic ownership, `thiserror`, zero `.unwrap()`, clippy discipline, unit testing |
| `rust-async-patterns` | `wshobson/agents` | Non-blocking Tokio I/O, structured concurrency, never holding locks across `.await` |
| `tauri-v2` | `nodnarbnitram/claude-code-extensions` | Tauri v2 commands, `Channel` streaming, capabilities, plugin permissions, Windows desktop runtime |

### Engineering, Debugging & Quality Assurance
| Skill | Source | Purpose |
| :--- | :--- | :--- |
| `clean-code` | `wondelai/skills` | Meaningful naming, cohesive functions, error handling, clean tests |
| `systematic-debugging` | `obra/superpowers` | Root-cause investigation before any fix |
| `verification-before-completion` | `obra/superpowers` | Evidence-based verification gate before claiming completion |

---

## 2. Specialized Sub-Agents (`.agents/agents/`)

Invoke or adopt the strict discipline of each specialist based on the area being modified:

1. **`pro-audio-ui-craftsman`** (`.agents/agents/pro-audio-ui-craftsman.md`)
   - **Scope:** `src/components/`, `src/index.css`, `tailwind.config.js`, SVG/Canvas audio controls.
   - **When to activate:** Creating or refactoring any screen, pad grid, fader, knob, meter, modal, or layout.
   - **Skills:** `opensound-studio-ui`, `frontend-design`, `frontend-design-deslop`, `refactoring-ui`, `web-design-guidelines`, `vercel-react-best-practices`, `tailwind-design-system`.

2. **`rust-audio-engine-architect`** (`.agents/agents/rust-audio-engine-architect.md`)
   - **Scope:** `src-tauri/src/audio/` (engine, mixer bus, DSP, decoder, peak metering, WASAPI loopback in Phase 2, DJ decks in Phase 3).
   - **When to activate:** Any change to audio playback, decoding, resampling, volume ramping, limiting, device switching, or telemetry.
   - **Skills:** `opensound-realtime-audio`, `rust-best-practices`, `rust-async-patterns`.

3. **`tauri-systems-engineer`** (`.agents/agents/tauri-systems-engineer.md`)
   - **Scope:** `src-tauri/src/{commands,downloader,error,hotkeys,lib,models,storage,watcher}.rs`, `src-tauri/capabilities/`, `src-tauri/tauri.conf.json`, `src/lib/tauri.ts`, `src/store/useAppStore.ts`.
   - **When to activate:** Any change to Tauri IPC commands/channels, `config.json`/`library.json`, `notify` watcher, global hotkeys, `yt-dlp`/`ffmpeg` provisioning, YouTube trim/download, or MyInstants scraper.
   - **Skills:** `opensound-voicepad-dj-ux`, `tauri-v2`, `rust-best-practices`, `rust-async-patterns`, `typescript-advanced-types`.

4. **`qa-refactor-auditor`** (`.agents/agents/qa-refactor-auditor.md`)
   - **Scope:** Whole repository pre-completion audit, clean-code enforcement, anti-AI-slop inspection, build/lint/test verification.
   - **When to activate:** Before finishing any milestone, phase, or major refactor.
   - **Skills:** `clean-code`, `systematic-debugging`, `verification-before-completion`, `web-design-guidelines`, `rust-best-practices`.

---

## 3. Non-Negotiable Architecture Rules

- **Studio Hardware Visual Standard:** Matte dark chassis (`#0B0C0E`, `#131519`, `#1A1D23`), crisp `1px` borders (`#242832`), semantic signal colors only (amber `#F59E0B`, tech-blue `#38BDF8`, signal-green `#22C55E`, matte-red `#DC2626`). Zero purple/indigo gradients, zero glassmorphism, zero emojis, zero native `<input type="range">` sliders for audio controls. All live numbers (dB, time, BPM, kHz) MUST use `font-mono tabular-nums`. Pads fire on `onPointerDown`.
- **Lock-Free Real-Time Audio:** Inside the `cpal` output callback, NEVER acquire blocking locks (`Mutex`/`RwLock`), NEVER allocate on the heap, and NEVER perform I/O. Use `ringbuf` SPSC queues + atomics. Internal canonical format: **48 kHz / `f32` / stereo**. Apply 3–5 ms anti-click ramps on master gain and voice stops, plus a soft limiter on the master output.
- **Typed Rust Errors & Zero Unwraps:** Use `AppError` (`thiserror`) with clear Portuguese error messages. Zero `.unwrap()` / `.expect()` outside `#[cfg(test)]`.
- **Portable Relative Library:** `library.json` stores relative forward-slash paths (`efeitos/...`, `sons/...`) so relocating the library folder preserves all metadata, gains, hotkeys, and hot cues.
- **Event & Channel IPC:** Use Tauri v2 `Channel` for download/install progress and push events for playback/metering state. Never use frontend `setInterval` polling for audio state.
- **Mandatory Release on Every App Change:** Every new change to the OpenSound application MUST bump the version (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, and UI version labels), build the Windows release artifacts (`npm run tauri build` with WinLibs 64-bit `mingw64\bin` first on `PATH`), commit & push, and publish a new GitHub Release (`gh release create vX.Y.Z`) with the generated installers attached.

---

## 4. Mandatory Verification Checklist (Every Phase / PR)

Before marking any task complete, run and confirm zero errors:

1. `npx tsc --noEmit`
2. `npm run build`
3. `cargo check` (inside `src-tauri/`)
4. `cargo clippy --all-targets -- -D warnings` (inside `src-tauri/`)
5. `cargo test` (inside `src-tauri/`)
6. Manual QA review via `qa-refactor-auditor`:
   - Zero `.unwrap()` / `.expect()` in non-test Rust code
   - Zero `<input type="range">` in audio controls
   - Zero emojis or generic indigo/purple AI gradients in UI
   - Zero dead code or broken placeholder buttons on Phase 2/3 screens
