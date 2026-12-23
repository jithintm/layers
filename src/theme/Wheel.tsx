import { useRef, type CSSProperties, type KeyboardEvent, type PointerEvent as ReactPointerEvent } from "react";
import { fromLch, toLch } from "./color";
import s from "./theme.module.css";

const VIVID = 0.24;
const RING = `conic-gradient(from 90deg, ${Array.from({ length: 25 }, (_, i) => fromLch({ l: 0.74, c: VIVID, h: 360 - i * 15 })).join(", ")})`;

/** Colours as dots: the direction is the hue, the distance from the middle is how vivid it is. */
export function Wheel({ colors, onChange }: { colors: string[]; onChange: (colors: string[]) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const put = (i: number, next: { c?: number; h?: number }) => {
    const now = toLch(colors[i]), c = Math.min(VIVID, Math.max(0, next.c ?? now.c));
    // Very light or dark colours cannot be vivid, so moving outwards brings them towards the middle.
    onChange(colors.map((x, k) => (k === i ? fromLch({ l: Math.min(0.85, Math.max(0.45, now.l)), c, h: ((next.h ?? now.h) + 360) % 360 }) : x)));
  };
  const drag = (e: ReactPointerEvent<HTMLButtonElement>) => {
    e.preventDefault(); e.currentTarget.focus(); e.currentTarget.setPointerCapture(e.pointerId);
  };
  const move = (e: ReactPointerEvent<HTMLButtonElement>, i: number) => {
    if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
    const r = box.current!.getBoundingClientRect(), x = (e.clientX - r.left) / r.width - 0.5, y = (e.clientY - r.top) / r.height - 0.5;
    put(i, { c: Math.min(1, Math.hypot(x, y) * 2) * VIVID, h: (-Math.atan2(y, x) * 180) / Math.PI });
  };
  const key = (e: KeyboardEvent, i: number) => {
    const { c, h } = toLch(colors[i]), step = e.shiftKey ? 5 : 1;
    const next = ({ ArrowLeft: { h: h + 3 * step }, ArrowRight: { h: h - 3 * step }, ArrowUp: { c: c + 0.008 * step }, ArrowDown: { c: c - 0.008 * step } } as Record<string, { c?: number; h?: number }>)[e.key];
    if (next) { e.preventDefault(); put(i, next); }
  };
  return (
    <div ref={box} className={s.wheel} style={{ "--ring": RING } as CSSProperties}>
      {colors.map((color, i) => {
        const { c, h } = toLch(color), r = Math.min(1, c / VIVID) * 50, a = (h * Math.PI) / 180;
        return <button key={i} type="button" className={s.dot} role="slider" aria-label={`Color ${i + 1}`} aria-valuemin={0} aria-valuemax={360} aria-valuenow={Math.round(h)} aria-valuetext={color} title={color}
          style={{ left: `${50 + r * Math.cos(a)}%`, top: `${50 - r * Math.sin(a)}%`, background: color }} data-main={i === 0 || undefined}
          onPointerDown={(e) => drag(e)} onPointerMove={(e) => move(e, i)} onKeyDown={(e) => key(e, i)} />;
      })}
    </div>
  );
}
