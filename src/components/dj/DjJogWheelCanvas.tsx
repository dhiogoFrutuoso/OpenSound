import React, { useEffect, useRef } from "react";
import { getDeckTelemetry } from "../../lib/djTelemetry";
import type { DeckId } from "../../types";

/**
 * Authentic 33 1/3 RPM vinyl scaling at 48 kHz:
 * 1 full platter revolution (2π rad) = 1.8 seconds of audio = 86,400 stereo frames.
 */
const SAMPLES_PER_VINYL_REV = 86_400;
const TWO_PI = Math.PI * 2;
const SPINDLE_MIN_DIST_PX = 4;

interface DjJogWheelCanvasProps {
  deck: DeckId;
  accentColor: string;
  size?: number;
  responsive?: boolean;
  scratchSensitivity?: number;
  onPlatterTouch: (active: boolean) => void;
  onPlatterDelta: (deltaSamples: number) => void;
  onJogNudge: (delta: number) => void;
}

/**
 * Interactive 60 FPS hardware vinyl jog platter (`<canvas>`).
 * - Dragging the vinyl platter sends unwrapped angular displacement (`delta_samples`)
 *   into the lock-free spring-damper turntable physics engine in Rust.
 * - Dragging the outer knurled aluminum rim nudges/bends pitch smoothly for beatmatching.
 * - Visual platter rotation tracks Rust's actual `platterAngleRad` 1:1 with the sound.
 */
export const DjJogWheelCanvas: React.FC<DjJogWheelCanvasProps> = React.memo(
  ({
    deck,
    accentColor,
    size = 136,
    responsive = true,
    scratchSensitivity = 1.0,
    onPlatterTouch,
    onPlatterDelta,
    onJogNudge,
  }) => {
    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const dragRef = useRef<{
      pointerId: number;
      mode: "scratch" | "nudge";
      lastAngle: number;
    } | null>(null);

    useEffect(() => {
      let rafId = 0;

      const render = () => {
        const canvas = canvasRef.current;
        if (canvas) {
          const dpr = Math.min(window.devicePixelRatio || 1, 2);
          const rect = canvas.getBoundingClientRect();
          const cssSize = responsive
            ? Math.max(88, Math.floor(Math.min(rect.width, rect.height) || size))
            : size;
          const targetPx = Math.floor(cssSize * dpr);
          if (canvas.width !== targetPx || canvas.height !== targetPx) {
            canvas.width = targetPx;
            canvas.height = targetPx;
          }

          const ctx = canvas.getContext("2d");
          if (ctx) {
            const tel = getDeckTelemetry(deck);
            const cx = cssSize * 0.5;
            const cy = cssSize * 0.5;
            const outerR = cssSize * 0.48;
            const vinylR = cssSize * 0.41;
            const hubR = cssSize * 0.19;

            ctx.save();
            ctx.scale(dpr, dpr);
            ctx.clearRect(0, 0, cssSize, cssSize);

            // Outer knurled aluminum pitch-bend rim
            ctx.beginPath();
            ctx.arc(cx, cy, outerR, 0, TWO_PI);
            ctx.fillStyle = "#131519";
            ctx.fill();
            ctx.lineWidth = 1.5;
            ctx.strokeStyle = tel.platterTouched
              ? "#F59E0B"
              : tel.playing
                ? accentColor
                : "#323846";
            ctx.stroke();

            // Subtle strobe dots around outer rim
            const dotCount = 36;
            for (let i = 0; i < dotCount; i++) {
              const a = (i / dotCount) * TWO_PI + tel.platterAngleRad * 0.35;
              const dx = cx + Math.cos(a) * (outerR - 3.5);
              const dy = cy + Math.sin(a) * (outerR - 3.5);
              ctx.fillStyle = i % 3 === 0 ? "#475066" : "#242832";
              ctx.fillRect(dx - 0.8, dy - 0.8, 1.6, 1.6);
            }

            // Matte vinyl platter surface
            ctx.beginPath();
            ctx.arc(cx, cy, vinylR, 0, TWO_PI);
            ctx.fillStyle = "#0B0C0E";
            ctx.fill();
            ctx.lineWidth = tel.platterTouched ? 1.5 : 1;
            ctx.strokeStyle = tel.platterTouched ? accentColor : "#242832";
            ctx.stroke();

            // Concentric vinyl grooves
            ctx.strokeStyle = "#181B22";
            ctx.lineWidth = 0.8;
            for (let r = hubR + 7; r < vinylR - 4; r += 6) {
              ctx.beginPath();
              ctx.arc(cx, cy, r, 0, TWO_PI);
              ctx.stroke();
            }

            // Progress arc around inner platter ring
            if (tel.loaded && tel.durationMs > 0) {
              const prog = Math.min(1, tel.positionMs / tel.durationMs);
              ctx.beginPath();
              ctx.arc(
                cx,
                cy,
                vinylR - 2,
                -Math.PI * 0.5,
                -Math.PI * 0.5 + prog * TWO_PI
              );
              ctx.strokeStyle = tel.beatCutActive ? "#DC2626" : accentColor;
              ctx.lineWidth = 2.2;
              ctx.stroke();
            }

            // Rotating vinyl marker needle (1:1 synchronized with Rust playhead velocity)
            const angle = tel.platterAngleRad - Math.PI * 0.5;
            const mx1 = cx + Math.cos(angle) * (hubR + 3);
            const my1 = cy + Math.sin(angle) * (hubR + 3);
            const mx2 = cx + Math.cos(angle) * (vinylR - 4);
            const my2 = cy + Math.sin(angle) * (vinylR - 4);
            ctx.beginPath();
            ctx.moveTo(mx1, my1);
            ctx.lineTo(mx2, my2);
            ctx.strokeStyle = tel.reverseActive
              ? "#DC2626"
              : tel.platterTouched
                ? accentColor
                : "#E8ECF1";
            ctx.lineWidth = 2.5;
            ctx.lineCap = "round";
            ctx.stroke();

            // Slip mode ghost ring indicator
            if (tel.slipActive) {
              ctx.beginPath();
              ctx.arc(cx, cy, hubR + 4, 0, TWO_PI);
              ctx.strokeStyle = "#22C55E";
              ctx.lineWidth = 1.5;
              ctx.stroke();
            }

            // Center machined display cap
            ctx.beginPath();
            ctx.arc(cx, cy, hubR, 0, TWO_PI);
            ctx.fillStyle = "#1A1D23";
            ctx.fill();
            ctx.lineWidth = 1.2;
            ctx.strokeStyle = tel.platterTouched ? accentColor : "#323846";
            ctx.stroke();

            // Crisp live BPM / Scratch speed readout inside spindle display
            ctx.fillStyle = tel.loaded ? "#E8ECF1" : "#5B6475";
            ctx.font = cssSize < 116 ? "bold 9px monospace" : "bold 10px monospace";
            ctx.textAlign = "center";
            ctx.fillText(
              tel.loaded ? tel.effectiveBpm.toFixed(1) : "---",
              cx,
              cy + 1
            );
            ctx.fillStyle = tel.platterTouched ? "#F59E0B" : accentColor;
            ctx.font = cssSize < 116 ? "7.5px monospace" : "8px monospace";
            ctx.fillText(
              tel.platterTouched
                ? `${tel.speed >= 0 ? "+" : ""}${tel.speed.toFixed(1)}x`
                : tel.loaded
                  ? `${tel.pitchPercent >= 0 ? "+" : ""}${tel.pitchPercent.toFixed(1)}%`
                  : `DECK ${deck}`,
              cx,
              cy + (cssSize < 116 ? 10 : 11)
            );

            ctx.restore();
          }
        }
        rafId = window.requestAnimationFrame(render);
      };

      rafId = window.requestAnimationFrame(render);
      return () => window.cancelAnimationFrame(rafId);
    }, [deck, accentColor, size, responsive]);

    const getAngleAndDist = (e: React.PointerEvent<HTMLCanvasElement>) => {
      const rect = e.currentTarget.getBoundingClientRect();
      const cx = rect.left + rect.width * 0.5;
      const cy = rect.top + rect.height * 0.5;
      const dx = e.clientX - cx;
      const dy = e.clientY - cy;
      return {
        angle: Math.atan2(dy, dx),
        dist: Math.hypot(dx, dy),
        radius: rect.width * 0.5,
      };
    };

    const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
      if (e.button !== 0) return;
      e.preventDefault();
      const { angle, dist, radius } = getAngleAndDist(e);
      const isOuterRim = dist > radius * 0.84;
      e.currentTarget.setPointerCapture(e.pointerId);

      dragRef.current = {
        pointerId: e.pointerId,
        mode: isOuterRim ? "nudge" : "scratch",
        lastAngle: angle,
      };
      if (!isOuterRim) {
        onPlatterTouch(true);
      }
    };

    const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
      const drag = dragRef.current;
      if (!drag || drag.pointerId !== e.pointerId) return;

      const { angle, dist } = getAngleAndDist(e);
      if (dist < SPINDLE_MIN_DIST_PX) {
        return;
      }

      // Continuous angle unwrap across [-π, π] to prevent 180° wrap jumps
      let deltaRad = angle - drag.lastAngle;
      if (deltaRad > Math.PI) deltaRad -= TWO_PI;
      if (deltaRad < -Math.PI) deltaRad += TWO_PI;
      drag.lastAngle = angle;

      if (Math.abs(deltaRad) < 1e-5) return;

      if (drag.mode === "scratch") {
        // Authentic 33 1/3 RPM scale: 2π rad = 1.8 s = 86,400 samples @ 48 kHz
        const sens = Math.max(0.5, Math.min(2.0, scratchSensitivity));
        const deltaSamples = (deltaRad / TWO_PI) * SAMPLES_PER_VINYL_REV * sens;
        onPlatterDelta(deltaSamples);
      } else {
        onJogNudge(Math.max(-0.08, Math.min(0.08, deltaRad * 0.25)));
      }
    };

    const handlePointerUp = (e: React.PointerEvent<HTMLCanvasElement>) => {
      const drag = dragRef.current;
      if (!drag || drag.pointerId !== e.pointerId) return;
      if (e.currentTarget.hasPointerCapture(e.pointerId)) {
        e.currentTarget.releasePointerCapture(e.pointerId);
      }
      if (drag.mode === "scratch") {
        onPlatterTouch(false);
      }
      dragRef.current = null;
    };

    return (
      <canvas
        ref={canvasRef}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        style={
          responsive
            ? {
                width: "clamp(104px, 15vh, 146px)",
                height: "clamp(104px, 15vh, 146px)",
              }
            : { width: size, height: size }
        }
        title="Prato Vinil 33⅓ RPM: arraste o disco para Scratch real (funciona pausado ou tocando) · borda externa para Nudge"
        className="cursor-grab active:cursor-grabbing touch-none select-none shrink-0"
      />
    );
  }
);
DjJogWheelCanvas.displayName = "DjJogWheelCanvas";
