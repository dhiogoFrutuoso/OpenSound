---
name: opensound-studio-ui
description: Pro-audio hardware and studio console UI design system for OpenSound. Load before building or refactoring any React/Tailwind/SVG/Canvas UI in OpenSound to enforce Ableton/Serato/Wave Link matte-dark aesthetics, custom tactile faders/knobs, canvas metering, and zero AI-slop.
---

# OpenSound Studio UI System

Integrates with `frontend-design`, `frontend-design-deslop`, `refactoring-ui`, `web-design-guidelines`, and `tailwind-design-system`.

## Design Tokens (Matte Hardware Chassis)

- **Surfaces (elevation by lightness, never glow):**
  - Chassis / Window base: `#0B0C0E`
  - Rack / Panel surface: `#131519`
  - Raised module / Active control bay: `#1A1D23`
  - Recessed well / Track slot / Meter trough: `#07080A`
  - Hairline hardware borders: `#242832` (default) and `#323846` (active/hover)
- **Typography:**
  - UI labels & headers: geometric neo-grotesk (`Inter` / `Segoe UI` fallback only for crisp Windows rendering, sentence case or technical micro-labels `10px–11px` uppercase tracked `0.08em` ONLY on hardware Silk-Screen legends like `MASTER`, `OUT`, `GAIN`, `BPM`).
  - Dynamic values (dB, time, BPM, sample rate, hotkeys, counts): `font-mono tabular-nums` mandatory. Zero layout jitter during updates.
- **Semantic Signal Palette (strictly functional, never decorative):**
  - Primary focus / Armed / Active transport: Technical Amber `#F59E0B` (muted amber `#D97706` fills)
  - Deck A / Routing / Info / Active selection: Technical Cyan-Blue `#38BDF8`
  - Signal nominal (`-18 dB` to `-6 dB`) / Online / Ready: Signal Green `#22C55E`
  - Hot / Caution (`-6 dB` to `-1 dB`): Signal Yellow `#EAB308`
  - Peak / Clip / Stop All / Destructive: Matte Crimson `#DC2626`
  - Text primary: `#E8ECF1` (never pure `#FFFFFF` on large blocks), secondary: `#8F98A8`, muted silkscreen: `#5B6475`.

## Hard Prohibitions (Anti-AI-Slop Gate)

1. **NO** indigo/violet/purple gradients or neon glows (`indigo-*`, `purple-*`, `violet-*`, `bg-gradient-to-*` decorative washes).
2. **NO** glassmorphism (`backdrop-blur-*` on normal panels; modals may use crisp dark scrim `bg-black/75`).
3. **NO** emojis anywhere in the interface — use crisp `1.5px` stroke `lucide-react` icons or custom technical SVG glyphs.
4. **NO** native `<input type="range">` for faders, gain controls, or master volume — always use `<StudioFader />` or `<StudioKnob />`.
5. **NO** slow CSS transitions (`duration-300+`, `hover:scale-*`, bouncy easing) on reactive audio controls or pads.
6. **NO** SaaS marketing copy, decorative badges, or fake non-functional buttons on Phase 2/3 screens.

## Tactile Control Contracts

- **`<StudioFader />` (Vertical or Horizontal):**
  - Custom SVG/DOM track with calibrated dB tick marks (`+6`, `0`, `-6`, `-12`, `-24`, `-∞`), unity detent notch at `0 dB`, metallic cap with grip ridge.
  - Pointer capture (`setPointerCapture`) for smooth drag; `Shift` = `0.15x` fine precision; double-click = instant reset to default (`0.0 dB` or `100%`).
  - Full keyboard accessibility (`role="slider"`, `aria-valuenow`, Arrow keys, Home/End, `Shift+Arrow`).
- **`<StudioKnob />`:**
  - Rotary potentiometer SVG with 270° sweep (`-135°` to `+135°`), bipolar arc when centered at `0 dB`, crisp pointer indicator line.
  - Vertical pointer drag (`Δy`), `Shift` fine mode, double-click reset to `0.0 dB`, mouse wheel support.
- **`<CanvasVuMeter />`:**
  - Rendered on `<canvas>` via `requestAnimationFrame` (zero React re-renders per frame!), segmented hardware LED bar (green / yellow / red peak hold with smooth decay).
- **Voicepad Performance Pads:**
  - Trigger audio on **`onPointerDown`** (button `0`) for minimum latency — never wait for `onClick` release.
  - Hardware-style MPC/StreamDeck pad face: matte recessed frame, thin top/left signal LED strip in pad color, clear hotkey keycap badge, crisp gain readout, zero blur glow.
