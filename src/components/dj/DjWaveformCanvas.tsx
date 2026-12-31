import React, { useEffect, useRef } from "react";
import { getDeckTelemetry } from "../../lib/djTelemetry";
import { formatDurationMs } from "../../lib/tauri";
import type { DeckId, HotCue, WaveformPeak } from "../../types";

interface DjWaveformCanvasProps {
  deck: DeckId;
  peaks: WaveformPeak[];
  hotCues: HotCue[];
  durationMs: number;
  accentColor: string;
  onSeek: (positionMs: number) => void;
}

/**
 * 60 FPS hardware studio waveform canvas reading directly from `djTelemetryRef`
 * (zero React state re-renders per frame). Displays frequency-tinted bars,
 * active Loop/Roll region, colored Hot Cue markers, primary playhead, and Slip Mode ghost needle.
 */
export const DjWaveformCanvas: React.FC<DjWaveformCanvasProps> = React.memo(
  ({ deck, peaks, hotCues, durationMs, accentColor, onSeek }) => {
    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const draggingRef = useRef(false);
    const peaksRef = useRef(peaks);
    const cuesRef = useRef(hotCues);
    const durRef = useRef(durationMs);

    peaksRef.current = peaks;
    cuesRef.current = hotCues;
    durRef.current = durationMs;

    useEffect(() => {
      let rafId = 0;

      const draw = () => {
        const canvas = canvasRef.current;
        if (canvas) {
          const dpr = Math.min(window.devicePixelRatio || 1, 2);
          const rect = canvas.getBoundingClientRect();
          const w = Math.max(120, Math.floor(rect.width));
          const h = Math.max(36, Math.floor(rect.height));

          if (
            canvas.width !== Math.floor(w * dpr) ||
            canvas.height !== Math.floor(h * dpr)
          ) {
            canvas.width = Math.floor(w * dpr);
            canvas.height = Math.floor(h * dpr);
          }

          const ctx = canvas.getContext("2d");
          if (ctx) {
            ctx.save();
            ctx.scale(dpr, dpr);

            // Recessed matte oscilloscope well
            ctx.fillStyle = "#07080A";
            ctx.fillRect(0, 0, w, h);

            // Subtle horizontal center axis
            const midY = h * 0.5;
            ctx.fillStyle = "#1A1D23";
            ctx.fillRect(0, Math.floor(midY), w, 1);

            const tel = getDeckTelemetry(deck);
            const totalMs = Math.max(1, tel.durationMs || durRef.current || 1);
            const posRatio = Math.max(0, Math.min(1, tel.positionMs / totalMs));
            const slipRatio = Math.max(
              0,
              Math.min(1, tel.slipPositionMs / totalMs)
            );
            const playheadX = posRatio * w;

            // Active Auto-Loop or Beat Roll highlight zone
            if (
              (tel.loopActive || tel.rollActive) &&
              tel.loopEndMs > tel.loopStartMs
            ) {
              const lx1 = (tel.loopStartMs / totalMs) * w;
              const lx2 = (tel.loopEndMs / totalMs) * w;
              ctx.fillStyle = tel.rollActive
                ? "rgba(245, 158, 11, 0.22)"
                : "rgba(34, 197, 94, 0.18)";
              ctx.fillRect(lx1, 0, Math.max(2, lx2 - lx1), h);
              ctx.fillStyle = tel.rollActive ? "#F59E0B" : "#22C55E";
              ctx.fillRect(lx1, 0, 1.5, h);
              ctx.fillRect(lx2, 0, 1.5, h);
            }

            // Draw precomputed frequency-tinted waveform peaks
            const curPeaks = peaksRef.current;
            if (curPeaks.length > 0) {
              const barCount = Math.min(curPeaks.length, Math.floor(w / 2));
              const step = curPeaks.length / barCount;
              const barW = Math.max(1, w / barCount - 0.5);

              for (let i = 0; i < barCount; i++) {
                const idx = Math.min(
                  curPeaks.length - 1,
                  Math.floor(i * step)
                );
                const p = curPeaks[idx];
                const x = (i / barCount) * w;
                const amp = Math.max(0.03, p.peak);
                const barH = amp * (h * 0.86);
                const topY = midY - barH * 0.5;
                const played = x < playheadX;

                // Frequency-tinted studio palette: heavy low = warmer/deeper, high = crisp cyan/ice
                if (played) {
                  ctx.fillStyle =
                    deck === "A"
                      ? "rgba(56, 189, 248, 0.35)"
                      : "rgba(245, 158, 11, 0.35)";
                } else if (p.low > 0.52) {
                  ctx.fillStyle = deck === "A" ? "#38BDF8" : "#F59E0B";
                } else if (p.high > 0.38) {
                  ctx.fillStyle = "#B8C4D6";
                } else {
                  ctx.fillStyle = deck === "A" ? "#2589BD" : "#C98212";
                }
                ctx.fillRect(x, topY, barW, barH);
              }
            } else {
              ctx.fillStyle = "#5B6475";
              ctx.font = "10px monospace";
              ctx.textAlign = "center";
              ctx.fillText(
                "ARRASTE UM BEAT DE /SONS OU USE A GAVETA ABAIXO",
                w / 2,
                midY + 3
              );
            }

            // Hot Cue markers
            for (const cue of cuesRef.current) {
              const cx = Math.max(
                1,
                Math.min(w - 2, (cue.positionMs / totalMs) * w)
              );
              ctx.fillStyle = cue.color || "#F59E0B";
              ctx.fillRect(cx, 0, 1.5, h);
              ctx.fillRect(cx, 0, 11, 11);
              ctx.fillStyle = "#0B0C0E";
              ctx.font = "bold 8px monospace";
              ctx.textAlign = "center";
              ctx.fillText(String(cue.index + 1), cx + 5.5, 8.5);
            }

            // Ghost Slip Mode needle (visible whenever slip diverges from playhead)
            if (tel.slipActive && Math.abs(slipRatio - posRatio) > 0.001) {
              const sx = slipRatio * w;
              ctx.save();
              ctx.strokeStyle = "#22C55E";
              ctx.lineWidth = 1.5;
              ctx.setLineDash([3, 2]);
              ctx.beginPath();
              ctx.moveTo(sx, 0);
              ctx.lineTo(sx, h);
              ctx.stroke();
              ctx.restore();
            }

            // Primary playhead needle
            if (tel.loaded) {
              ctx.fillStyle = tel.beatCutActive ? "#DC2626" : "#E8ECF1";
              ctx.fillRect(playheadX - 1, 0, 2, h);
              ctx.fillStyle = accentColor;
              ctx.beginPath();
              ctx.moveTo(playheadX - 4, 0);
              ctx.lineTo(playheadX + 4, 0);
              ctx.lineTo(playheadX, 5);
              ctx.closePath();
              ctx.fill();

              // Crisp corner timecode overlay (tabular mono)
              const elapsed = formatDurationMs(tel.positionMs);
              const remain = `-${formatDurationMs(
                Math.max(0, totalMs - tel.positionMs)
              )}`;
              ctx.fillStyle = "rgba(11, 12, 14, 0.78)";
              ctx.fillRect(4, h - 15, 42, 12);
              ctx.fillRect(w - 50, h - 15, 46, 12);
              ctx.fillStyle = "#E8ECF1";
              ctx.font = "10px monospace";
              ctx.textAlign = "left";
              ctx.fillText(elapsed, 7, h - 6);
              ctx.textAlign = "right";
              ctx.fillStyle = "#8F98A8";
              ctx.fillText(remain, w - 7, h - 6);
            }

            ctx.restore();
          }
        }
        rafId = window.requestAnimationFrame(draw);
      };

      rafId = window.requestAnimationFrame(draw);
      return () => window.cancelAnimationFrame(rafId);
    }, [deck, accentColor]);

    const seekFromPointer = (clientX: number, el: HTMLCanvasElement) => {
      const tel = getDeckTelemetry(deck);
      const totalMs = tel.durationMs || durRef.current;
      if (!totalMs) return;
      const rect = el.getBoundingClientRect();
      const ratio = Math.max(
        0,
        Math.min(1, (clientX - rect.left) / Math.max(1, rect.width))
      );
      onSeek(Math.round(ratio * totalMs));
    };

    return (
      <canvas
        ref={canvasRef}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.preventDefault();
          draggingRef.current = true;
          e.currentTarget.setPointerCapture(e.pointerId);
          seekFromPointer(e.clientX, e.currentTarget);
        }}
        onPointerMove={(e) => {
          if (!draggingRef.current) return;
          seekFromPointer(e.clientX, e.currentTarget);
        }}
        onPointerUp={(e) => {
          if (!draggingRef.current) return;
          draggingRef.current = false;
          if (e.currentTarget.hasPointerCapture(e.pointerId)) {
            e.currentTarget.releasePointerCapture(e.pointerId);
          }
        }}
        onPointerCancel={() => {
          draggingRef.current = false;
        }}
        style={{ height: "clamp(42px, 6.5vh, 58px)" }}
        className="w-full shrink-0 rounded-[3px] border border-chassis-700 cursor-crosshair block touch-none select-none"
      />
    );
  }
);
DjWaveformCanvas.displayName = "DjWaveformCanvas";
