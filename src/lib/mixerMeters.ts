import type { ChannelMeterLevel, MixerMeterFrame } from "../types";

/**
 * Zero-rerender module-level telemetry store fed directly by the ~45 FPS Tauri `Channel`
 * from Rust. `<VerticalVuMeter />` and DSP indicators read from this map inside
 * `requestAnimationFrame` without touching React state or Zustand.
 */
const stripMeters = new Map<string, ChannelMeterLevel>();
const masterMeters = new Map<string, ChannelMeterLevel>();

let lastFrameTimestamp = 0;

export function ingestMixerMeterFrame(frame: MixerMeterFrame): void {
  for (const s of frame.strips) {
    stripMeters.set(s.id, s);
  }
  for (const m of frame.masters) {
    masterMeters.set(m.id, m);
  }
  lastFrameTimestamp = performance.now();
}

export function getStripMeter(id: string): ChannelMeterLevel | undefined {
  return stripMeters.get(id);
}

export function getMasterMeter(id: string): ChannelMeterLevel | undefined {
  return masterMeters.get(id);
}

export function getLastMeterTimestamp(): number {
  return lastFrameTimestamp;
}

export function clearMixerMeters(): void {
  stripMeters.clear();
  masterMeters.clear();
  lastFrameTimestamp = 0;
}
