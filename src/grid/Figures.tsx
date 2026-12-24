import { useLayoutEffect, useRef, useState } from "react";
import { Delete02Icon } from "@hugeicons/core-free-icons";
import { Icon } from "@/registry/lib/icons";
import type { Figure } from "../api";
import { useLook } from "../look";
import { drawFigure, type Point } from "../ui/figure";

interface Props {
  figure: Figure;
  zoom: number;
  left: number; top: number;
  /** The part of the sheet it may show in. */
  clip: { left: number; top: number; width: number; height: number };
  onMove(left: number, top: number): void;
  onRemove(): void;
}

/** One chart on the sheet. */
export function FigureBox({ figure, zoom, left, top, clip, onMove, onRemove }: Props) {
  const { chart, kept } = figure, { width, height } = chart.anchor;
  const canvas = useRef<HTMLCanvasElement>(null);
  const points = useRef<Point[]>([]);
  const [near, setNear] = useState<Point | null>(null);
  const [moved, setMoved] = useState<{ x: number; y: number } | null>(null);
  const from = useRef<{ x: number; y: number } | null>(null);
  const look = useLook();
  useLayoutEffect(() => { points.current = drawFigure(canvas.current!, width, height, (window.devicePixelRatio || 1) * zoom, chart); }, [chart, width, height, zoom, look]);

  const by = (e: React.PointerEvent) => ({ x: (e.clientX - from.current!.x) / zoom, y: (e.clientY - from.current!.y) / zoom });
  return (
    <div className="figure-clip" style={{ left: clip.left, top: clip.top, width: Math.max(0, clip.width), height: Math.max(0, clip.height) }}>
      <figure className={moved ? "figure moving" : "figure"} data-figure={chart.id} aria-label={chart.title || "Chart"} title={kept ? "Made in Excel" : undefined}
        style={{ left: left - clip.left + (moved?.x ?? 0), top: top - clip.top + (moved?.y ?? 0), width, height, cursor: kept ? "default" : "move" }}
        onDoubleClick={e => e.stopPropagation()}
        onPointerDown={e => {
          e.stopPropagation();
          if (kept || e.button || (e.target as HTMLElement).closest("button")) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          from.current = { x: e.clientX, y: e.clientY };
        }}
        onPointerMove={e => {
          e.stopPropagation();
          if (from.current) { const d = by(e); if (moved || Math.hypot(d.x, d.y) > 3) { setMoved(d); setNear(null); } return; }
          const box = canvas.current!.getBoundingClientRect(), x = (e.clientX - box.left) / zoom, y = (e.clientY - box.top) / zoom;
          const best = points.current.map(p => ({ p, d: Math.hypot(p.x - x, p.y - y) })).filter(k => k.d <= k.p.r).sort((a, b) => a.d - b.d)[0]?.p ?? null;
          if (best !== near) setNear(best);
        }}
        onPointerUp={e => { e.stopPropagation(); const d = from.current && moved ? by(e) : null; from.current = null; setMoved(null); if (d) onMove(left + d.x, top + d.y); }}
        onPointerCancel={() => { from.current = null; setMoved(null); }}
        onPointerLeave={() => setNear(null)}>
        <canvas ref={canvas} style={{ width, height }} />
        <button type="button" className="head-button figure-remove" aria-label="Remove chart" title="Remove chart" onClick={onRemove}><Icon icon={Delete02Icon} size={14} /></button>
        {near && <div className="chart-tip" style={{ left: Math.max(60, Math.min(width - 60, near.x)), top: Math.max(30, near.y) }}>{near.text}</div>}
      </figure>
    </div>
  );
}
