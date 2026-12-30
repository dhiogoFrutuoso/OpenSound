import React, { useRef } from "react";
import { formatDurationMs } from "../../lib/tauri";

interface ScrubBarProps {
  positionMs: number;
  durationMs: number;
  onSeek: (targetMs: number) => void;
}

/**
 * Technical preview timeline scrubber replacing native `<input type="range">`.
 * Supports pointer capture scrubbing and keyboard seek (+/- 5s).
 */
export const ScrubBar: React.FC<ScrubBarProps> = ({
  positionMs,
  durationMs,
  onSeek,
}) => {
  const barRef = useRef<HTMLDivElement | null>(null);
  const draggingRef = useRef<number | null>(null);

  const safeDuration = Math.max(1, durationMs);
  const pct = Math.max(0, Math.min(100, (positionMs / safeDuration) * 100));

  const seekFromClientX = (clientX: number) => {
    const el = barRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    onSeek(Math.round(ratio * durationMs));
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    draggingRef.current = e.pointerId;
    seekFromClientX(e.clientX);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (draggingRef.current !== e.pointerId) return;
    seekFromClientX(e.clientX);
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (draggingRef.current !== e.pointerId) return;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    draggingRef.current = null;
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const stepMs = e.shiftKey ? 1000 : 5000;
    if (e.key === "ArrowRight") {
      e.preventDefault();
      onSeek(Math.min(durationMs, positionMs + stepMs));
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      onSeek(Math.max(0, positionMs - stepMs));
    } else if (e.key === "Home") {
      e.preventDefault();
      onSeek(0);
    }
  };

  return (
    <div className="flex items-center gap-2.5 select-none">
      <span className="text-[11px] font-mono tabular-nums text-signal-blue w-10">
        {formatDurationMs(positionMs)}
      </span>

      <div
        ref={barRef}
        role="slider"
        tabIndex={0}
        aria-label="Linha do tempo do preview"
        aria-valuemin={0}
        aria-valuemax={durationMs}
        aria-valuenow={positionMs}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        onKeyDown={handleKeyDown}
        className="relative flex-1 h-4 flex items-center cursor-pointer touch-none"
      >
        <div className="w-full h-1.5 bg-well border border-chassis-700 rounded-[1px] overflow-hidden">
          <div
            className="h-full bg-signal-blue"
            style={{ width: `${pct}%` }}
          />
        </div>
        <div
          className="absolute top-1/2 -translate-y-1/2 -translate-x-1/2 w-[3px] h-3.5 bg-ink-primary pointer-events-none"
          style={{ left: `${pct}%` }}
        />
      </div>

      <span className="text-[11px] font-mono tabular-nums text-ink-muted w-10 text-right">
        {formatDurationMs(durationMs)}
      </span>
    </div>
  );
};
