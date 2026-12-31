import type { DeckId, DjDeckTelemetry, DjTelemetryFrame } from "../types";

/**
 * Strictly zero-React-rerender mutable telemetry store fed by the 60 FPS Tauri `Channel`
 * from Rust (`subscribe_dj_telemetry`).
 * `<DjWaveformCanvas />`, `<DjJogWheelCanvas />`, and deck readouts pull from this ref inside
 * `requestAnimationFrame` — NEVER storing playhead positions in React `useState`.
 */
const emptyDeck = (): DjDeckTelemetry => ({
  loaded: false,
  playing: false,
  positionMs: 0,
  slipPositionMs: 0,
  durationMs: 0,
  effectiveBpm: 120,
  baseBpm: 120,
  pitchPercent: 0,
  speed: 0,
  platterAngleRad: 0,
  slipEnabled: false,
  slipActive: false,
  keyLock: false,
  cueEnabled: false,
  phoneEnabled: true,
  callEnabled: true,
  platterTouched: false,
  loopActive: false,
  loopStartMs: 0,
  loopEndMs: 0,
  loopBeats: 4,
  rollActive: false,
  beatCutActive: false,
  reverseActive: false,
  echoOutActive: false,
  peakL: 0,
  peakR: 0,
});

export const djTelemetryRef: {
  frame: DjTelemetryFrame;
  lastUpdatedAt: number;
} = {
  frame: {
    deckA: emptyDeck(),
    deckB: emptyDeck(),
    crossfader: 0,
    masterPeakL: 0,
    masterPeakR: 0,
    cuePeakL: 0,
    cuePeakR: 0,
  },
  lastUpdatedAt: 0,
};

export function ingestDjTelemetryFrame(frame: DjTelemetryFrame): void {
  djTelemetryRef.frame = frame;
  djTelemetryRef.lastUpdatedAt = performance.now();
}

export function getDeckTelemetry(deck: DeckId): DjDeckTelemetry {
  return deck === "A" ? djTelemetryRef.frame.deckA : djTelemetryRef.frame.deckB;
}

export function clearDjTelemetry(): void {
  djTelemetryRef.frame = {
    deckA: emptyDeck(),
    deckB: emptyDeck(),
    crossfader: 0,
    masterPeakL: 0,
    masterPeakR: 0,
    cuePeakL: 0,
    cuePeakR: 0,
  };
  djTelemetryRef.lastUpdatedAt = 0;
}
