import React, { useEffect, useRef } from "react";
import { getDeckTelemetry } from "../../lib/djTelemetry";
import type { DeckId } from "../../types";

interface DjJogWheelCanvasProps {
  deck: DeckId;
  accentColor: string;
  size?: number;
  onJogTouch: (active: boolean) => void;
  onJogVelocity: (velocity: number) => void;
  onJogNudge: (delta: number) => void;
}

/**
 * Interactive 60 FPS hardware vinyl jog platter (`<canvas>`).
 * - Dragging the top vinyl platter engages Scratch mode (4-point Hermite playback in Rust).
 * - Dragging the outer knurled rim nudges/bends pitch smoothly for beatmatching.
 */
export const DjJogWheelCanvas: React.FC<DjJogWheelCanvasProps> = React.memo(
  ({
    deck,
    accentColor,
    size = 136,
    onJogTouch,
    onJogVelocity,
    onJogNudge,
  }) => {
    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const dragRef = useRef<{
      pointerId: number;
      mode: "scratch" | "nudge";
      lastAngle: number;
      lastTime: number;
    } | null>(null);

    useEffect(() => {
      let rafId = 0;

      const render = () => {
        const canvas = canvasRef.current;
        if (canvas) {
          const dpr = Math.min(window.devicePixelRatio || 1, 2);
          const targetPx = Math.floor(size * dpr);
          if (canvas.width !== targetPx || canvas.height !== targetPx) {
            canvas.width = targetPx;
            canvas.height = targetPx;
          }

          const ctx = canvas.getContext("2d");
          if (ctx) {
            const tel = getDeckTelemetry(deck);
            const cx = size * 0.5;
            const cy = size * 0.5;
            const outerR = size * 0.48;
            const vinylR = size * 0.41;
            const hubR = size * 0.17;

            ctx.save();
            ctx.scale(dpr, dpr);
            ctx.clearRect(0, 0, size, size);

            // Outer knurled aluminum pitch-bend rim
            ctx.beginPath();
            ctx.arc(cx, cy, outerR, 0, Math.PI * 2);
            ctx.fillStyle = "#131519";
            ctx.fill();
            ctx.lineWidth = 1.5;
            ctx.strokeStyle = tel.playing ? accentColor : "#323846";
            ctx.stroke();

            // Subtle strobe dots around outer rim
            const dotCount = 36;
            for (let i = 0; i < dotCount; i++) {
              const a = (i / dotCount) * Math.PI * 2 + tel.platterAngleRad * 0.35;
              const dx = cx + Math.cos(a) * (outerR - 3.5);
              const dy = cy + Math.sin(a) * (outerR - 3.5);
              ctx.fillStyle = i % 3 === 0 ? "#475066" : "#242832";
              ctx.fillRect(dx - 0.8, dy - 0.8, 1.6, 1.6);
            }

            // Matte vinyl platter surface
            ctx.beginPath();
            ctx.arc(cx, cy, vinylR, 0, Math.PI * 2);
            ctx.fillStyle = "#0B0C0E";
            ctx.fill();
            ctx.lineWidth = 1;
            ctx.strokeStyle = "#242832";
            ctx.stroke();

            // Concentric vinyl grooves
            ctx.strokeStyle = "#181B22";
            ctx.lineWidth = 0.8;
            for (let r = hubR + 7; r < vinylR - 4; r += 6) {
              ctx.beginPath();
              ctx.arc(cx, cy, r, 0, Math.PI * 2);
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
                -Math.PI * 0.5 + prog * Math.PI * 2
              );
              ctx.strokeStyle = tel.beatCutActive ? "#DC2626" : accentColor;
              ctx.lineWidth = 2.2;
              ctx.stroke();
            }

            // Rotating vinyl marker needle (scratch/spinback feedback)
            const angle = tel.platterAngleRad - Math.PI * 0.5;
            const mx1 = cx + Math.cos(angle) * (hubR + 3);
            const my1 = cy + Math.sin(angle) * (hubR + 3);
            const mx2 = cx + Math.cos(angle) * (vinylR - 4);
            const my2 = cy + Math.sin(angle) * (vinylR - 4);
            ctx.beginPath();
            ctx.moveTo(mx1, my1);
            ctx.lineTo(mx2, my2);
            ctx.strokeStyle = tel.reverseActive ? "#DC2626" : "#E8ECF1";
            ctx.lineWidth = 2.5;
            ctx.lineCap = "round";
            ctx.stroke();

            // Slip mode ghost ring indicator
            if (tel.slipActive) {
              ctx.beginPath();
              ctx.arc(cx, cy, hubR + 4, 0, Math.PI * 2);
              ctx.strokeStyle = "#22C55E";
              ctx.lineWidth = 1.5;
              ctx.stroke();
            }

            // Center machined display cap
            ctx.beginPath();
            ctx.arc(cx, cy, hubR, 0, Math.PI * 2);
            ctx.fillStyle = "#1A1D23";
            ctx.fill();
            ctx.lineWidth = 1.2;
            ctx.strokeStyle = "#323846";
            ctx.stroke();

            // Crisp live BPM readout inside spindle display
            ctx.fillStyle = tel.loaded ? "#E8ECF1" : "#5B6475";
            ctx.font = "bold 10px monospace";
            ctx.textAlign = "center";
            ctx.fillText(
              tel.loaded ? tel.effectiveBpm.toFixed(1) : "---",
              cx,
              cy + 1
            );
            ctx.fillStyle = accentColor;
            ctx.font = "8px monospace";
            ctx.fillText(
              tel.loaded
                ? `${tel.pitchPercent >= 0 ? "+" : ""}${tel.pitchPercent.toFixed(1)}%`
                : `DECK ${deck}`,
              cx,
              cy + 11
            );

            ctx.restore();
          }
        }
        rafId = window.requestAnimationFrame(render);
      };

      rafId = window.requestAnimationFrame(render);
      return () => window.cancelAnimationFrame(rafId);
    }, [deck, accentColor, size]);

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
        lastTime: performance.now(),
      };
      if (!isOuterRim) {
        onJogTouch(true);
      }
    };

    const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
      const drag = dragRef.current;
      if (!drag || drag.pointerId !== e.pointerId) return;

      const { angle } = getAngleAndDist(e);
      let deltaRad = angle - drag.lastAngle;
      if (deltaRad > Math.PI) deltaRad -= Math.PI * 2;
      if (deltaRad < -Math.PI) deltaRad += Math.PI * 2;

      const now = performance.now();
      const dtSec = Math.max(0.004, (now - drag.lastTime) / 1000);
      drag.lastAngle = angle;
      drag.lastTime = now;

      if (drag.mode === "scratch") {
        // 33.33 RPM nominal angular velocity = 3.49 rad/s -> velocity ratio
        const radPerSec = deltaRad / dtSec;
        const velocity = Math.max(-10, Math.min(10, radPerSec / 3.49));
        onJogVelocity(velocity);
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
        onJogTouch(false);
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
        style={{ width: size, height: size }}
        title="Prato Vinil Interativo: arraste o centro para Scratch · arraste a borda externa para Nudge"
        className="cursor-grab active:cursor-grabbing touch-none select-none shrink-0"
      />
    );
  }
);
DjJogWheelCanvas.displayName = "DjJogWheelCanvas";
