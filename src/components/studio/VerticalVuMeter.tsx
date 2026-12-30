import React, { useEffect, useRef } from "react";
import {
  getLastMeterTimestamp,
  getMasterMeter,
  getStripMeter,
} from "../../lib/mixerMeters";

interface VerticalVuMeterProps {
  channelId: string;
  kind: "strip" | "master";
  width?: number;
  height?: number;
  segments?: number;
}

/**
 * Hardware-grade vertical stereo L/R LED VU meter rendered directly on `<canvas>`.
 * Pulls peak + RMS telemetry from the zero-rerender `mixerMeters` map at display refresh
 * rate without triggering React re-renders.
 */
export const VerticalVuMeter: React.FC<VerticalVuMeterProps> = ({
  channelId,
  kind,
  width = 16,
  height = 148,
  segments = 24,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let rafId = 0;
    let levelL = 0;
    let levelR = 0;
    let rmsL = 0;
    let rmsR = 0;
    let holdL = 0;
    let holdR = 0;
    let holdTimerL = 0;
    let holdTimerR = 0;

    const toNorm = (amp: number): number => {
      if (!Number.isFinite(amp) || amp <= 0.0008) return 0;
      const db = 20 * Math.log10(amp);
      // Calibrated console range: -54 dB .. 0 dB
      return Math.max(0, Math.min(1, (db + 54) / 54));
    };

    const draw = () => {
      const now = performance.now();
      const stale = now - getLastMeterTimestamp() > 250;
      const sample = stale
        ? undefined
        : kind === "strip"
          ? getStripMeter(channelId)
          : getMasterMeter(channelId);

      const targetPeakL = sample ? toNorm(sample.peakL) : 0;
      const targetPeakR = sample ? toNorm(sample.peakR) : 0;
      const targetRmsL = sample ? toNorm(sample.rmsL) : 0;
      const targetRmsR = sample ? toNorm(sample.rmsR) : 0;

      // Fast attack, calibrated studio release ballistics
      levelL =
        targetPeakL > levelL ? targetPeakL : Math.max(0, levelL * 0.85 - 0.004);
      levelR =
        targetPeakR > levelR ? targetPeakR : Math.max(0, levelR * 0.85 - 0.004);
      rmsL = targetRmsL > rmsL ? targetRmsL : Math.max(0, rmsL * 0.82 - 0.004);
      rmsR = targetRmsR > rmsR ? targetRmsR : Math.max(0, rmsR * 0.82 - 0.004);

      if (levelL >= holdL) {
        holdL = levelL;
        holdTimerL = 26;
      } else if (holdTimerL > 0) {
        holdTimerL -= 1;
      } else {
        holdL = Math.max(0, holdL - 0.022);
      }

      if (levelR >= holdR) {
        holdR = levelR;
        holdTimerR = 26;
      } else if (holdTimerR > 0) {
        holdTimerR -= 1;
      } else {
        holdR = Math.max(0, holdR - 0.022);
      }

      ctx.save();
      ctx.scale(dpr, dpr);
      ctx.fillStyle = "#07080A";
      ctx.fillRect(0, 0, width, height);

      const padX = 2;
      const padY = 2;
      const colGap = 2;
      const segGap = 1.5;
      const colW = (width - padX * 2 - colGap) / 2;
      const usableH = height - padY * 2;
      const segH = (usableH - segGap * (segments - 1)) / segments;

      const drawColumn = (x: number, peak: number, rms: number, hold: number) => {
        const litPeak = Math.round(peak * segments);
        const litRms = Math.round(rms * segments);
        const holdIdx =
          hold > 0.025 ? Math.min(segments - 1, Math.floor(hold * segments)) : -1;

        for (let i = 0; i < segments; i++) {
          const y = height - padY - (i + 1) * segH - i * segGap;
          const pos = (i + 1) / segments;
          const isPeakLit = i < litPeak || i === holdIdx;
          const isRmsLit = i < litRms;

          if (pos > 0.9) {
            ctx.fillStyle = isPeakLit ? "#DC2626" : "#241214";
          } else if (pos > 0.75) {
            ctx.fillStyle = isPeakLit ? "#EAB308" : "#242012";
          } else if (isRmsLit) {
            ctx.fillStyle = "#22C55E";
          } else if (isPeakLit) {
            ctx.fillStyle = "#16A34A";
          } else {
            ctx.fillStyle = "#101D17";
          }
          ctx.fillRect(x, y, colW, segH);
        }
      };

      drawColumn(padX, levelL, rmsL, holdL);
      drawColumn(padX + colW + colGap, levelR, rmsR, holdR);
      ctx.restore();

      rafId = window.requestAnimationFrame(draw);
    };

    rafId = window.requestAnimationFrame(draw);
    return () => {
      if (rafId !== 0) {
        window.cancelAnimationFrame(rafId);
      }
    };
  }, [channelId, kind, width, height, segments]);

  return (
    <canvas
      ref={canvasRef}
      style={{ width, height }}
      aria-label={`Medidor VU estéreo ${channelId}`}
      className="border border-chassis-700 rounded-[2px] block shrink-0"
    />
  );
};
