import React, { useCallback, useRef } from "react";

interface StudioFaderProps {
  value: number;
  min: number;
  max: number;
  step?: number;
  defaultValue: number;
  unityValue?: number;
  orientation?: "horizontal" | "vertical";
  label: string;
  accentColor?: string;
  onChange: (next: number) => void;
  onCommit?: (finalValue: number) => void;
  className?: string;
}

/**
 * Hardware-grade calibrated fader replacing native `<input type="range">`.
 * Supports pointer capture drag, `Shift` fine precision (0.15x), double-click reset,
 * mouse wheel fine adjustments, and full ARIA keyboard slider accessibility.
 */
export const StudioFader: React.FC<StudioFaderProps> = ({
  value,
  min,
  max,
  step = 0.01,
  defaultValue,
  unityValue,
  orientation = "horizontal",
  label,
  accentColor = "#F59E0B",
  onChange,
  onCommit,
  className = "",
}) => {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const dragState = useRef<{
    pointerId: number;
    startClient: number;
    startVal: number;
    trackSpan: number;
  } | null>(null);
  const latestVal = useRef(value);
  latestVal.current = value;

  const clampAndSnap = useCallback(
    (raw: number) => {
      const clamped = Math.max(min, Math.min(max, raw));
      const snapped = Math.round(clamped / step) * step;
      return Number(Math.max(min, Math.min(max, snapped)).toFixed(4));
    },
    [min, max, step]
  );

  const ratio = max > min ? (value - min) / (max - min) : 0;
  const unityRatio =
    unityValue !== undefined && max > min
      ? Math.max(0, Math.min(1, (unityValue - min) / (max - min)))
      : null;

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || !trackRef.current) return;
    e.preventDefault();
    const rect = trackRef.current.getBoundingClientRect();
    const span = orientation === "horizontal" ? rect.width : rect.height;
    if (span <= 0) return;

    // Jump directly to clicked position unless Shift is held (fine-adjust from current)
    let baseVal = value;
    if (!e.shiftKey) {
      const posRatio =
        orientation === "horizontal"
          ? (e.clientX - rect.left) / rect.width
          : 1 - (e.clientY - rect.top) / rect.height;
      baseVal = clampAndSnap(min + posRatio * (max - min));
      latestVal.current = baseVal;
      onChange(baseVal);
    }

    e.currentTarget.setPointerCapture(e.pointerId);
    dragState.current = {
      pointerId: e.pointerId,
      startClient: orientation === "horizontal" ? e.clientX : e.clientY,
      startVal: baseVal,
      trackSpan: span,
    };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragState.current;
    if (!drag || drag.pointerId !== e.pointerId) return;

    const currentClient = orientation === "horizontal" ? e.clientX : e.clientY;
    const rawDeltaPx =
      orientation === "horizontal"
        ? currentClient - drag.startClient
        : drag.startClient - currentClient;

    const sensitivity = e.shiftKey ? 0.15 : 1.0;
    const deltaVal = (rawDeltaPx / drag.trackSpan) * (max - min) * sensitivity;
    const next = clampAndSnap(drag.startVal + deltaVal);
    if (next !== latestVal.current) {
      latestVal.current = next;
      onChange(next);
    }
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragState.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    dragState.current = null;
    onCommit?.(latestVal.current);
  };

  const handleDoubleClick = (e: React.MouseEvent<HTMLDivElement>) => {
    e.stopPropagation();
    const reset = clampAndSnap(defaultValue);
    latestVal.current = reset;
    onChange(reset);
    onCommit?.(reset);
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    e.preventDefault();
    const dir = e.deltaY < 0 ? 1 : -1;
    const fineFactor = e.shiftKey ? 1 : 4;
    const next = clampAndSnap(latestVal.current + dir * step * fineFactor);
    if (next !== latestVal.current) {
      latestVal.current = next;
      onChange(next);
      onCommit?.(next);
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const mult = e.shiftKey ? 1 : 5;
    let next: number | null = null;
    if (e.key === "ArrowRight" || e.key === "ArrowUp") {
      next = clampAndSnap(value + step * mult);
    } else if (e.key === "ArrowLeft" || e.key === "ArrowDown") {
      next = clampAndSnap(value - step * mult);
    } else if (e.key === "Home") {
      next = min;
    } else if (e.key === "End") {
      next = max;
    } else if (e.key === "0" || e.key === "Backspace") {
      next = clampAndSnap(defaultValue);
    }

    if (next !== null) {
      e.preventDefault();
      latestVal.current = next;
      onChange(next);
      onCommit?.(next);
    }
  };

  if (orientation === "vertical") {
    const hasCustomHeight = /\b(h-|flex-1)\b/.test(className);
    return (
      <div
        ref={trackRef}
        role="slider"
        tabIndex={0}
        aria-label={label}
        aria-orientation="vertical"
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuenow={value}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        onDoubleClick={handleDoubleClick}
        onWheel={handleWheel}
        onKeyDown={handleKeyDown}
        title={`${label} (Arraste · Shift fino · Duplo clique reseta)`}
        className={`relative w-7 ${hasCustomHeight ? "" : "h-36"} flex items-center justify-center cursor-ns-resize touch-none select-none ${className}`}
      >
        {/* Recessed track slot */}
        <div className="relative w-1.5 h-full bg-well border border-chassis-700 rounded-[2px] overflow-hidden">
          <div
            className="absolute bottom-0 left-0 right-0"
            style={{
              height: `${ratio * 100}%`,
              backgroundColor: accentColor,
              opacity: 0.7,
            }}
          />
        </div>

        {/* Unity 0 dB notch */}
        {unityRatio !== null && (
          <div
            className="absolute left-0 right-0 h-px bg-chassis-600 pointer-events-none"
            style={{ bottom: `${unityRatio * 100}%` }}
          />
        )}

        {/* Machined fader cap */}
        <div
          className="absolute left-0.5 right-0.5 h-4 -translate-y-1/2 rounded-[2px] bg-chassis-800 border border-chassis-600 flex items-center justify-center pointer-events-none"
          style={{ bottom: `calc(${ratio * 100}% - 8px)` }}
        >
          <span
            className="w-3.5 h-[2px] rounded-full"
            style={{ backgroundColor: accentColor }}
          />
        </div>
      </div>
    );
  }

  return (
    <div
      ref={trackRef}
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-orientation="horizontal"
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={value}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerUp}
      onDoubleClick={handleDoubleClick}
      onWheel={handleWheel}
      onKeyDown={handleKeyDown}
      title={`${label} (Arraste · Shift fino · Duplo clique reseta)`}
      className={`relative h-6 flex items-center cursor-ew-resize touch-none select-none ${className}`}
    >
      {/* Calibrated recessed fader channel */}
      <div className="relative w-full h-2 bg-well border border-chassis-700 rounded-[2px] overflow-hidden">
        <div
          className="h-full"
          style={{
            width: `${ratio * 100}%`,
            backgroundColor: accentColor,
            opacity: 0.85,
          }}
        />
      </div>

      {/* Unity 0 dB detent tick */}
      {unityRatio !== null && (
        <div
          className="absolute top-0 bottom-0 w-px bg-ink-muted/60 pointer-events-none"
          style={{ left: `${unityRatio * 100}%` }}
        />
      )}

      {/* Tactile hardware fader thumb */}
      <div
        className="absolute top-1/2 -translate-y-1/2 -translate-x-1/2 w-3.5 h-5 rounded-[2px] bg-[#262B36] border border-[#475066] flex items-center justify-center pointer-events-none"
        style={{ left: `${ratio * 100}%` }}
      >
        <span className="w-[1.5px] h-2.5 bg-ink-primary" />
      </div>
    </div>
  );
};
