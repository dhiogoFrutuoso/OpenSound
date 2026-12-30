---
name: opensound-voicepad-dj-ux
description: Low-latency Tauri v2 backend, library persistence, file watcher, binary auto-installer, and YouTube/MyInstants downloader guidelines for OpenSound. Load before modifying commands, storage, downloader, hotkeys, or IPC streaming.
---

# OpenSound Backend, Library & Downloader Standards

Integrates with `tauri-v2`, `rust-best-practices`, `rust-async-patterns`, and `clean-code`.

## Typed Errors & Zero Unwraps

- Define a centralized `AppError` enum using `thiserror::Error` and implement `serde::Serialize` returning clean, actionable Portuguese messages to the frontend.
- **Zero `.unwrap()` / `.expect()`** in production code paths (I/O, JSON parsing, regex/selectors, locks, audio device enumeration, process spawning, HTTP requests). Use `?`, `ok_or_else`, or poisoned-lock recovery helpers.

## Portable Library & Storage Rules

- `config.json` and `library.json` live under `%APPDATA%\OpenSound\` (or OS config dir).
- **Always store relative paths** (`efeitos/airhorn.mp3`, `sons/beat.mp3`) with normalized forward slashes in `library.json` so moving the library directory never breaks metadata, hotkeys, gain, or hot cues.
- Atomic writes: write JSON to a `.tmp` sibling and rename/replace to avoid corrupted configs on abrupt shutdown.
- `notify` watcher: debounce filesystem bursts (300–400 ms), ignore temporary `.part`/`.tmp` files, and re-sync library + RAM cache automatically when audio files are added, renamed, or deleted externally.

## IPC & Telemetry (Tauri v2 Channel / Events)

- Never poll backend playback state from React with `setInterval`.
- Use Tauri v2 `Channel<T>` for command-scoped progress streams (YouTube download, binary installation) and push-based state snapshots/events (`audio:voice-state` + `audio:meter`) emitted only when state changes or while audio is actively playing (idle = 0 Hz, active = 25–30 Hz).

## Windows CLI Wrappers & Scrapers

- Auto-install `yt-dlp.exe` and `ffmpeg.exe` into `%APPDATA%\OpenSound\bin\` with SHA/existence checks and progress reporting via Tauri `Channel`.
- On Windows, always apply `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`) to `yt-dlp` and `ffmpeg` subprocesses so console windows never flash.
- Sanitize filenames strictly (strip Windows reserved chars `<>:"/\|?*`, control chars, trailing dots/spaces, Windows device names `CON/PRN/AUX/NUL/COM1..9/LPT1..9`).
- MyInstants HTML scraper: parse with resilient `scraper` selectors + regex fallback, resolve relative URLs against `https://www.myinstants.com`, and cover the parser with unit tests using fixture HTML.

## Global Hotkeys

- Validate and register shortcuts atomically; if registration fails (conflict with OS or another app), roll back without leaving stale hotkeys registered or corrupting `library.json`.
- On library reload or item deletion, unregister orphaned shortcuts cleanly.
