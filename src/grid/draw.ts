import type { Cell, Layout } from "../api";
import { columnName } from "../api";
import { Axis, HEAD_H, HEAD_W } from "./geometry";

export interface Box { r0: number; c0: number; r1: number; c1: number }

export interface Scene {
  width: number; height: number; scrollX: number; scrollY: number;
  layout: Layout; x: Axis; y: Axis; cells: Map<string, Cell>;
  selection: Box; active: { r: number; c: number }; fillPreview: Box | null; pointing: Box | null;
}

const FONT = '-apple-system, "Inter Variable", sans-serif';

export function screenX(s: Pick<Scene, "x" | "scrollX" | "layout">, c: number) {
  return HEAD_W + s.x.start(c) - (c > s.layout.frozenCols ? s.scrollX : 0);
}
export function screenY(s: Pick<Scene, "y" | "scrollY" | "layout">, r: number) {
  return HEAD_H + s.y.start(r) - (r > s.layout.frozenRows ? s.scrollY : 0);
}

export function visible(s: Pick<Scene, "width" | "height" | "scrollX" | "scrollY" | "layout" | "x" | "y">): Box[] {
  const { layout: l, x, y } = s;
  const fx = x.start(l.frozenCols + 1), fy = y.start(l.frozenRows + 1);
  const c0 = x.at(fx + s.scrollX), c1 = x.at(s.scrollX + s.width - HEAD_W);
  const r0 = y.at(fy + s.scrollY), r1 = y.at(s.scrollY + s.height - HEAD_H);
  const rows: [number, number][] = [[r0, r1]], cols: [number, number][] = [[c0, c1]];
  if (l.frozenRows) rows.unshift([1, l.frozenRows]);
  if (l.frozenCols) cols.unshift([1, l.frozenCols]);
  return rows.flatMap(([a, b]) => cols.map(([c, d]) => ({ r0: a, r1: b, c0: c, c1: d })));
}

function wrap(ctx: CanvasRenderingContext2D, text: string, width: number) {
  const lines: string[] = [];
  for (const paragraph of text.split("\n")) {
    let line = "";
    for (const word of paragraph.split(" ")) {
      const next = line ? `${line} ${word}` : word;
      if (line && ctx.measureText(next).width > width) { lines.push(line); line = word; }
      else line = next;
    }
    lines.push(line);
  }
  return lines;
}

export function draw(canvas: HTMLCanvasElement, s: Scene) {
  const ratio = window.devicePixelRatio || 1;
  if (canvas.width !== Math.round(s.width * ratio) || canvas.height !== Math.round(s.height * ratio)) {
    canvas.width = Math.round(s.width * ratio);
    canvas.height = Math.round(s.height * ratio);
  }
  const ctx = canvas.getContext("2d")!;
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  const css = getComputedStyle(document.documentElement);
  const color = (name: string, fallback: string) => css.getPropertyValue(name).trim() || fallback;
  const bg = color("--surface", "#fff"), fg = color("--foreground", "#111");
  const line = color("--border-subtle", "#e5e5e5"), strong = color("--border-strong", "#bbb");
  const head = color("--surface-muted", "#f4f4f4"), muted = color("--text-secondary", "#666");
  const accent = color("--accent", "#0f62e6");
  const { layout: l, x, y } = s;
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, s.width, s.height);

  const rect = (b: Box) => {
    const left = screenX(s, b.c0), top = screenY(s, b.r0);
    return { left, top, w: screenX(s, b.c1) + x.sizeOf(b.c1) - left, h: screenY(s, b.r1) + y.sizeOf(b.r1) - top };
  };
  const merged = new Map<string, [number, number, number, number]>();
  for (const m of l.merges)
    for (const q of visible(s))
      for (let r = Math.max(m[0], q.r0); r <= Math.min(m[2], q.r1); r++)
        for (let c = Math.max(m[1], q.c0); c <= Math.min(m[3], q.c1); c++) merged.set(`${r},${c}`, m);

  const fx = HEAD_W + x.start(l.frozenCols + 1), fy = HEAD_H + y.start(l.frozenRows + 1);
  for (const q of visible(s)) {
    const frozenC = q.c1 <= l.frozenCols, frozenR = q.r1 <= l.frozenRows;
    const clipX = frozenC ? HEAD_W : fx, clipY = frozenR ? HEAD_H : fy;
    ctx.save();
    ctx.beginPath();
    ctx.rect(clipX, clipY, frozenC ? fx - HEAD_W : s.width - fx, frozenR ? fy - HEAD_H : s.height - fy);
    ctx.clip();

    ctx.strokeStyle = line;
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let c = q.c0; c <= q.c1; c++) {
      const px = Math.round(screenX(s, c) + x.sizeOf(c)) - 0.5;
      ctx.moveTo(px, clipY); ctx.lineTo(px, s.height);
    }
    for (let r = q.r0; r <= q.r1; r++) {
      const py = Math.round(screenY(s, r) + y.sizeOf(r)) - 0.5;
      ctx.moveTo(clipX, py); ctx.lineTo(s.width, py);
    }
    ctx.stroke();

    const items: { r: number; c: number; box: ReturnType<typeof rect>; cell?: Cell }[] = [];
    const seen = new Set<string>();
    for (let r = q.r0; r <= q.r1; r++)
      for (let c = q.c0; c <= q.c1; c++) {
        const m = merged.get(`${r},${c}`);
        const ar = m ? m[0] : r, ac = m ? m[1] : c;
        if (m) {
          if (seen.has(`${ar},${ac}`)) continue;
          seen.add(`${ar},${ac}`);
        }
        const cell = s.cells.get(`${ar},${ac}`);
        if (!cell && !m) continue;
        if (!m && !y.sizeOf(r)) continue;
        items.push({ r: ar, c: ac, cell, box: rect(m ? { r0: m[0], c0: m[1], r1: m[2], c1: m[3] } : { r0: r, c0: c, r1: r, c1: c }) });
      }

    for (const { cell, box, r, c } of items) {
      const fill = cell?.s.fill.color;
      if (fill || merged.has(`${r},${c}`)) {
        ctx.fillStyle = fill || bg;
        ctx.fillRect(box.left, box.top, box.w - 1, box.h - 1);
      }
    }

    for (const { cell, box, r, c } of items) {
      if (!cell?.t) continue;
      const { font, alignment, fill } = cell.s;
      const size = Math.max(6, font.sz || 12);
      ctx.font = `${font.i ? "italic " : ""}${font.b ? "600 " : ""}${size}px ${FONT}`;
      const ink = font.color && !(font.color.toUpperCase() === "#000000" && !fill.color) ? font.color : fill.color ? "#111111" : fg;
      ctx.fillStyle = cell.k === "error" ? color("--danger", "#c00") : ink;
      let align = alignment?.horizontal;
      if (!align || align === "general") align = cell.k === "number" ? "right" : cell.k === "bool" || cell.k === "error" ? "center" : "left";
      align = align === "right" ? "right" : align.startsWith("center") ? "center" : "left";
      const isWrap = !!alignment?.wrap_text;
      let text = cell.t;
      let clipW = box.w;
      const width = ctx.measureText(text).width;
      if (width > box.w - 8 && !isWrap) {
        if (cell.k === "number") text = "#".repeat(Math.max(1, Math.floor((box.w - 8) / ctx.measureText("#").width)));
        else if (align === "left" && !merged.has(`${r},${c}`)) {
          for (let n = c + 1; clipW < width + 8 && n <= q.c1 && !s.cells.get(`${r},${n}`)?.t && !merged.has(`${r},${n}`); n++) {
            ctx.save(); ctx.fillStyle = fill.color || bg; ctx.fillRect(box.left + clipW - 1, box.top, 1, box.h - 1); ctx.restore();
            clipW += x.sizeOf(n);
          }
        }
      }
      ctx.save();
      ctx.beginPath();
      ctx.rect(box.left, box.top, clipW - 1, box.h);
      ctx.clip();
      ctx.textAlign = align as CanvasTextAlign;
      ctx.textBaseline = "middle";
      const tx = align === "right" ? box.left + box.w - 5 : align === "center" ? box.left + box.w / 2 : box.left + 4;
      const lines = isWrap ? wrap(ctx, text, box.w - 8) : text.split("\n");
      const lh = size * 1.3, block = lines.length * lh;
      const v = alignment?.vertical;
      const top = v === "top" ? box.top + 3 : v === "center" ? box.top + (box.h - block) / 2 : box.top + box.h - block - 2;
      lines.forEach((t, i) => {
        const ty = top + i * lh + lh / 2;
        ctx.fillText(t, tx, ty);
        if (font.u || font.strike) {
          const w = ctx.measureText(t).width;
          const left = align === "right" ? tx - w : align === "center" ? tx - w / 2 : tx;
          if (font.u) ctx.fillRect(left, ty + size * 0.48, w, 1);
          if (font.strike) ctx.fillRect(left, ty, w, 1);
        }
      });
      ctx.restore();
    }

    for (const { cell, box } of items) {
      if (!cell) continue;
      for (const [side, b] of Object.entries(cell.s.border)) {
        if (!b || typeof b !== "object") continue;
        ctx.strokeStyle = muted;
        ctx.lineWidth = b.style === "thick" ? 2.5 : b.style?.startsWith("medium") ? 2 : 1;
        ctx.beginPath();
        const l0 = box.left - 0.5, r0 = box.left + box.w - 0.5, t0 = box.top - 0.5, b0 = box.top + box.h - 0.5;
        if (side === "left") { ctx.moveTo(l0, t0); ctx.lineTo(l0, b0); }
        if (side === "right") { ctx.moveTo(r0, t0); ctx.lineTo(r0, b0); }
        if (side === "top") { ctx.moveTo(l0, t0); ctx.lineTo(r0, t0); }
        if (side === "bottom") { ctx.moveTo(l0, b0); ctx.lineTo(r0, b0); }
        ctx.stroke();
      }
    }

    const sel = rect(s.selection);
    if (s.selection.r0 !== s.selection.r1 || s.selection.c0 !== s.selection.c1) {
      ctx.globalAlpha = 0.1; ctx.fillStyle = accent; ctx.fillRect(sel.left, sel.top, sel.w, sel.h); ctx.globalAlpha = 1;
    }
    ctx.strokeStyle = accent;
    ctx.lineWidth = 2;
    ctx.strokeRect(sel.left - 0.5, sel.top - 0.5, sel.w, sel.h);
    ctx.fillStyle = accent;
    ctx.fillRect(sel.left + sel.w - 4, sel.top + sel.h - 4, 7, 7);
    for (const extra of [s.fillPreview, s.pointing]) {
      if (!extra) continue;
      const e = rect(extra);
      ctx.setLineDash([4, 3]); ctx.strokeRect(e.left, e.top, e.w - 1, e.h - 1); ctx.setLineDash([]);
    }
    ctx.restore();
  }

  ctx.font = `11px ${FONT}`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  const header = (horizontal: boolean) => {
    const frozen = horizontal ? l.frozenCols : l.frozenRows;
    const axis = horizontal ? x : y;
    for (const q of visible(s)) {
      const [a, b] = horizontal ? [q.c0, q.c1] : [q.r0, q.r1];
      ctx.save();
      ctx.beginPath();
      const edge = horizontal ? fx : fy, origin = horizontal ? HEAD_W : HEAD_H;
      const from = b <= frozen ? origin : edge;
      const span = b <= frozen ? edge - origin : (horizontal ? s.width : s.height) - edge;
      if (horizontal) ctx.rect(from, 0, span, HEAD_H); else ctx.rect(0, from, HEAD_W, span);
      ctx.clip();
      for (let i = a; i <= b; i++) {
        const pos = horizontal ? screenX(s, i) : screenY(s, i);
        const size = axis.sizeOf(i);
        if (!size) continue;
        const selected = horizontal ? i >= s.selection.c0 && i <= s.selection.c1 : i >= s.selection.r0 && i <= s.selection.r1;
        const [rx, ry, rw, rh] = horizontal ? [pos, 0, size, HEAD_H] : [0, pos, HEAD_W, size];
        ctx.fillStyle = head; ctx.fillRect(rx, ry, rw, rh);
        if (selected) { ctx.globalAlpha = 0.16; ctx.fillStyle = accent; ctx.fillRect(rx, ry, rw, rh); ctx.globalAlpha = 1; }
        ctx.strokeStyle = strong; ctx.lineWidth = 0.5; ctx.strokeRect(rx - 0.5, ry - 0.5, rw, rh);
        ctx.fillStyle = selected ? fg : muted;
        ctx.fillText(horizontal ? columnName(i) : String(i), rx + rw / 2, ry + rh / 2 + 0.5);
      }
      ctx.restore();
    }
  };
  header(true);
  header(false);
  ctx.fillStyle = head;
  ctx.fillRect(0, 0, HEAD_W, HEAD_H);
  ctx.strokeStyle = strong;
  ctx.lineWidth = 1;
  ctx.beginPath();
  if (l.frozenCols) { ctx.moveTo(fx - 0.5, 0); ctx.lineTo(fx - 0.5, s.height); }
  if (l.frozenRows) { ctx.moveTo(0, fy - 0.5); ctx.lineTo(s.width, fy - 0.5); }
  ctx.moveTo(HEAD_W - 0.5, 0); ctx.lineTo(HEAD_W - 0.5, s.height);
  ctx.moveTo(0, HEAD_H - 0.5); ctx.lineTo(s.width, HEAD_H - 0.5);
  ctx.stroke();
}
