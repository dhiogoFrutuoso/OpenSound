import React, { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import type { MeterPayload } from "../../types";

interface CanvasVuMeterProps {
  width?: number;
  height?: number;
  segments?: number;
}

/**
 * Hardware-style stereo L/R segmented LED peak meter rendered directly on `<canvas>`.
 * Zero React re-renders per frame; runs `requestAnimationFrame` only while signal is active
 * or decaying so idle CPU usage stays at 0%.
 */
export const CanvasVuMeter: React.FC<CanvasVuMeterProps> = ({
  width = 136,
  height = 18,
  segments = 24,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const stateRef = useRef({
    levelL: 0,
    levelR: 0,
    targetL: 0,
    targetR: 0,
    holdL: 0,
    holdR: 0,
    holdDecayL: 0,
    holdDecayR: 0,
    rafId: 0,
  });

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const toNormalizedMeter = (peak: number): number => {
      if (peak <= 0.001) return 0;
      const db = 20 * Math.log10(peak);
      // Map -48 dB..0 dB onto 0..1
      return Math.max(0, Math.min(1, (db + 48) / 48));
    };

    const draw = () => {
      const s = stateRef.current;

      // Fast attack, smooth studio ballistic release
      s.levelL =
        s.targetL > s.levelL
          ? s.targetL
          : Math.max(0, s.levelL * 0.86 - 0.003);
      s.levelR =
        s.targetR > s.levelR
          ? s.targetR
          : Math.max(0, s.levelR * 0.86 - 0.003);

      // Peak hold bars
      if (s.levelL >= s.holdL) {
        s.holdL = s.levelL;
        s.holdDecayL = 22;
      } else if (s.holdDecayL > 0) {
        s.holdDecayL -= 1;
      } else {
        s.holdL = Math.max(0, s.holdL - 0.025);
      }

      if (s.levelR >= s.holdR) {
        s.holdR = s.levelR;
        s.holdDecayR = 22;
      } else if (s.holdDecayR > 0) {
        s.holdDecayR -= 1;
      } else {
        s.holdR = Math.max(0, s.holdR - 0.025);
      }

      ctx.save();
      ctx.scale(dpr, dpr);
      ctx.clearRect(0, 0, width, height);

      // Recessed meter housing
      ctx.fillStyle = "#07080A";
      ctx.fillRect(0, 0, width, height);

      const padX = 3;
      const padY = 3;
      const gapX = 1.5;
      const barGapY = 2;
      const usableW = width - padX * 2;
      const segW = (usableW - gapX * (segments - 1)) / segments;
      const barH = (height - padY * 2 - barGapY) / 2;

      const drawChannel = (y: number, level: number, hold: number) => {
        const litCount = Math.round(level * segments);
        const holdIdx = hold > 0.02 ? Math.min(segments - 1, Math.floor(hold * segments)) : -1;

        for (let i = 0; i < segments; i++) {
          const x = padX + i * (segW + gapX);
          const pos = (i + 1) / segments;
          const isLit = i < litCount || i === holdIdx;

          if (pos > 0.92) {
            ctx.fillStyle = isLit ? "#DC2626" : "#261315";
          } else if (pos > 0.75) {
            ctx.fillStyle = isLit ? "#EAB308" : "#252112";
          } else {
            ctx.fillStyle = isLit ? "#22C55E" : "#122119";
          }
          ctx.fillRect(x, y, segW, barH);
        }
      };

      drawChannel(padY, s.levelL, s.holdL);
      drawChannel(padY + barH + barGapY, s.levelR, s.holdR);
      ctx.restore();

      const stillActive =
        s.levelL > 0.002 ||
        s.levelR > 0.002 ||
        s.holdL > 0.002 ||
        s.holdR > 0.002 ||
        s.targetL > 0.002 ||
        s.targetR > 0.002;

      if (stillActive) {
        s.rafId = window.requestAnimationFrame(draw);
      } else {
        s.rafId = 0;
      }
    };

    // Draw initial idle dark LED state
    draw();

    const unlistenPromise = listen<MeterPayload>("audio:meter", (event) => {
      const s = stateRef.current;
      s.targetL = toNormalizedMeter(event.payload.peakL);
      s.targetR = toNormalizedMeter(event.payload.peakR);
      if (s.rafId === 0) {
        s.rafId = window.requestAnimationFrame(draw);
      }
    });

    return () => {
      if (stateRef.current.rafId !== 0) {
        window.cancelAnimationFrame(stateRef.current.rafId);
        stateRef.current.rafId = 0;
      }
      void unlistenPromise.then((fn) => fn());
    };
  }, [width, height, segments]);

  return (
    <div className="flex items-center gap-1.5 shrink-0">
      <div className="flex flex-col justify-between h-[18px] text-[8px] font-mono leading-none text-ink-muted select-none">
        <span>L</span>
        <span>R</span>
      </div>
      <canvas
        ref={canvasRef}
        style={{ width, height }}
        aria-label="Medidor de nível estéreo Master"
        className="border border-chassis-700 rounded-[2px] block"
      />
    </div>
  );
};
