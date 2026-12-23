import { useState, type CSSProperties, type KeyboardEvent, type PointerEvent as ReactPointerEvent } from "react";
import { isHex } from "./color";
import s from "./theme.module.css";

interface Hsv { h: number; s: number; v: number }
function toHsv(hex: string): Hsv {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255), v = Math.max(r, g, b), d = v - Math.min(r, g, b);
  const h = !d ? 0 : v === r ? ((g - b) / d + 6) % 6 : v === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return { h: h * 60, s: v ? d / v : 0, v };
}
function toHex({ h, s, v }: Hsv) {
  const f = (n: number) => { const k = (n + h / 60) % 6; return Math.round((v - v * s * Math.max(0, Math.min(k, 4 - k, 1))) * 255).toString(16).padStart(2, "0"); };
  return `#${f(5)}${f(3)}${f(1)}`;
}
const unit = (n: number) => Math.min(1, Math.max(0, n));

export function Picker({ value, onChange, ideas }: { value: string; onChange: (hex: string) => void; ideas: string[] }) {
  // Kept as hue, saturation and brightness: grey and black have no hue, and the slider must not jump there.
  const [hsv, setHsv] = useState(() => toHsv(value)), [text, setText] = useState<string | null>(null);
  const now = toHex(hsv) === value ? hsv : toHsv(value);
  const put = (next: Hsv) => { setHsv(next); setText(null); onChange(toHex(next)); };
  const at = (e: ReactPointerEvent<HTMLDivElement>) => { const r = e.currentTarget.getBoundingClientRect(); put({ ...now, s: unit((e.clientX - r.left) / r.width), v: 1 - unit((e.clientY - r.top) / r.height) }); };
  const key = (e: KeyboardEvent) => {
    const step = e.shiftKey ? 0.1 : 0.01, by = ({ ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] } as Record<string, number[]>)[e.key];
    if (by) { e.preventDefault(); put({ ...now, s: unit(now.s + by[0]), v: unit(now.v + by[1]) }); }
  };
  const type = (raw: string) => {
    setText(raw);
    const t = raw.trim().replace(/^#?/, "#"), hex = (/^#[0-9a-f]{3}$/i.test(t) ? `#${[...t.slice(1)].map((c) => c + c).join("")}` : t).toLowerCase();
    if (isHex(hex)) { setHsv(toHsv(hex)); onChange(hex); }
  };
  return (
    <div className={s.pick} style={{ "--hue": `hsl(${now.h} 100% 50%)` } as CSSProperties}>
      <div className={s.area} role="slider" tabIndex={0} aria-label="Saturation and brightness" aria-valuenow={Math.round(now.s * 100)} aria-valuetext={`Saturation ${Math.round(now.s * 100)}%, brightness ${Math.round(now.v * 100)}%`}
        onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); at(e); }} onPointerMove={(e) => e.currentTarget.hasPointerCapture(e.pointerId) && at(e)} onKeyDown={key}>
        <span style={{ left: `${now.s * 100}%`, top: `${100 - now.v * 100}%`, background: value }} />
      </div>
      <input className={s.hue} type="range" min={0} max={359} aria-label="Hue" value={Math.round(now.h)} onChange={(e) => put({ ...now, h: Number(e.target.value) })} />
      <div className={s.hexRow}>
        <input className={s.hex} aria-label="Hex color" spellCheck={false} value={text ?? value} onChange={(e) => type(e.target.value)} onBlur={() => setText(null)} />
        {ideas.map((c) => <button key={c} type="button" aria-label={`Use ${c}`} title={c} style={{ background: c }} onClick={() => put(toHsv(c))} />)}
      </div>
    </div>
  );
}
