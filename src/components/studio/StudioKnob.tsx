import React, { useCallback, useRef } from "react";

interface StudioKnobProps {
  value: number;
  min: number;
  max: number;
  step?: number;
  defaultValue?: number;
  bipolarCenter?: number;
  size?: number;
  label: string;
  accentColor?: string;
  onChange: (next: number) => void;
  onCommit?: (finalValue: number) => void;
}

const START_ANGLE = -135;
const END_ANGLE = 135;
const SWEEP = END_ANGLE - START_ANGLE;

function polarToCartesian(cx: number, cy: number, r: number, angleDeg: number) {
  const rad = ((angleDeg - 90) * Math.PI) / 180;
  return {
    x: cx + r * Math.cos(rad),
    y: cy + r * Math.sin(rad),
  };
}

function describeArc(
  cx: number,
  cy: number,
  r: number,
  startDeg: number,
  endDeg: number
) {
  if (Math.abs(endDeg - startDeg) < 0.5) return "";
  const from = Math.min(startDeg, endDeg);
  const to = Math.max(startDeg, endDeg);
  const start = polarToCartesian(cx, cy, r, to);
  const end = polarToCartesian(cx, cy, r, from);
  const largeArc = to - from <= 180 ? "0" : "1";
  return `M ${start.x.toFixed(2)} ${start.y.toFixed(2)} A ${r.toFixed(2)} ${r.toFixed(2)} 0 ${largeArc} 0 ${end.x.toFixed(2)} ${end.y.toFixed(2)}`;
}

/**
 * Precision 270-degree studio rotary potentiometer (`<StudioKnob />`).
 * Vertical pointer drag, `Shift` fine precision, double-click reset to `defaultValue` (0.0 dB),
 * scroll-wheel micro-adjust, and ARIA slider keyboard controls.
 */
export const StudioKnob: React.FC<StudioKnobProps> = ({
  value,
  min,
  max,
  step = 0.5,
  defaultValue = 0,
  bipolarCenter = 0,
  size = 34,
  label,
  accentColor = "#F59E0B",
  onChange,
  onCommit,
}) => {
  const dragRef = useRef<{
    pointerId: number;
    startY: number;
    startVal: number;
  } | null>(null);
  const latestVal = useRef(value);
  latestVal.current = value;

  const clampAndSnap = useCallback(
    (raw: number) => {
      const clamped = Math.max(min, Math.min(max, raw));
      const snapped = Math.round(clamped / step) * step;
      return Number(Math.max(min, Math.min(max, snapped)).toFixed(2));
    },
    [min, max, step]
  );

  const ratio = max > min ? (value - min) / (max - min) : 0;
  const centerRatio =
    max > min ? Math.max(0, Math.min(1, (bipolarCenter - min) / (max - min))) : 0.5;
  const angle = START_ANGLE + ratio * SWEEP;
  const centerAngle = START_ANGLE + centerRatio * SWEEP;

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = {
      pointerId: e.pointerId,
      startY: e.clientY,
      startVal: value,
    };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    const deltaY = drag.startY - e.clientY;
    const pixelsPerFullRange = e.shiftKey ? 480 : 120;
    const next = clampAndSnap(
      drag.startVal + (deltaY / pixelsPerFullRange) * (max - min)
    );
    if (next !== latestVal.current) {
      latestVal.current = next;
      onChange(next);
    }
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    dragRef.current = null;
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
    e.stopPropagation();
    const dir = e.deltaY < 0 ? 1 : -1;
    const mult = e.shiftKey ? 1 : 2;
    const next = clampAndSnap(latestVal.current + dir * step * mult);
    if (next !== latestVal.current) {
      latestVal.current = next;
      onChange(next);
      onCommit?.(next);
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const mult = e.shiftKey ? 1 : 2;
    let next: number | null = null;
    if (e.key === "ArrowUp" || e.key === "ArrowRight") {
      next = clampAndSnap(value + step * mult);
    } else if (e.key === "ArrowDown" || e.key === "ArrowLeft") {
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

  const cx = 20;
  const cy = 20;
  const trackRadius = 15.5;
  const capRadius = 11.5;
  const bgArc = describeArc(cx, cy, trackRadius, START_ANGLE, END_ANGLE);
  const valueArc = describeArc(cx, cy, trackRadius, centerAngle, angle);
  const pointerOuter = polarToCartesian(cx, cy, capRadius - 1.5, angle);
  const pointerInner = polarToCartesian(cx, cy, 3.5, angle);
  const activeStroke = value > bipolarCenter + 0.05 ? accentColor : "#38BDF8";

  return (
    <div
      role="slider"
      tabIndex={0}
      aria-label={label}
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
      style={{ width: size, height: size }}
      title={`${label} (Arraste vertical · Shift fino · Duplo clique = 0 dB)`}
      className="relative inline-flex items-center justify-center cursor-ns-resize touch-none select-none shrink-0"
    >
      <svg
        width={size}
        height={size}
        viewBox="0 0 40 40"
        className="overflow-visible"
      >
        {/* Outer recessed arc */}
        <path
          d={bgArc}
          fill="none"
          stroke="#242832"
          strokeWidth="2.5"
          strokeLinecap="butt"
        />

        {/* Active bipolar value arc */}
        {valueArc && (
          <path
            d={valueArc}
            fill="none"
            stroke={activeStroke}
            strokeWidth="2.5"
            strokeLinecap="butt"
          />
        )}

        {/* Machined rotary cap */}
        <circle
          cx={cx}
          cy={cy}
          r={capRadius}
          fill="#1A1D23"
          stroke="#323846"
          strokeWidth="1.2"
        />

        {/* Pointer ridge */}
        <line
          x1={pointerInner.x}
          y1={pointerInner.y}
          x2={pointerOuter.x}
          y2={pointerOuter.y}
          stroke={Math.abs(value - bipolarCenter) < 0.05 ? "#9BA3B4" : activeStroke}
          strokeWidth="1.8"
          strokeLinecap="round"
        />
      </svg>
    </div>
  );
};
