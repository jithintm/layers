import type { Cell, Layout, Spark } from "../api";
import { columnName } from "../api";
import { Axis, HEAD_H, HEAD_W } from "./geometry";

export interface Box { r0: number; c0: number; r1: number; c1: number }

export interface Scene {
  width: number; height: number; scrollX: number; scrollY: number;
  layout: Layout; x: Axis; y: Axis; cells: Map<string, Cell>;
  selection: Box; active: { r: number; c: number }; fillPreview: Box | null; pointing: Box | null;
  zoom: number;
  /** Cells of the formula being typed, each in the colour its name has. */
  outlines: { box: Box; color: string }[];
  /** Found cells, as `row,column`, and the one the search is at. */
  marks: Set<string>; mark: string | null;
  /** Cells with a comment, as `row,column`. */
  notes: Set<string>;
  sparks: Map<string, Spark>; links: Set<string>;
  /** For a picture: only the sheet, without the selection and the arrows. */
  bare?: boolean;
}

/** Room for the arrow of a cell with a list, and the narrowest cell that shows one. */
export const ARROW = 20, ARROW_MIN = 44;
let ruler: CanvasRenderingContext2D | null = null;
const fontOf = (font: Cell["s"]["font"]) => `${font.i ? "italic " : ""}${font.b ? "600 " : ""}${Math.max(6, font.sz || 12)}px ${FONT}`;
/** Whether the arrow goes in the cell. A number that only just fits keeps the room for itself. */
export function arrowFits(cell: Cell | undefined, width: number) {
  if (width < ARROW_MIN) return false;
  if (!cell?.t || cell.k !== "number") return true;
  ruler ??= document.createElement("canvas").getContext("2d")!;
  ruler.font = fontOf(cell.s.font);
  const text = ruler.measureText(cell.t).width;
  return text <= width - ARROW - 6 || text > width - 8;
}

/** Runs of grouped rows, and the row under each that folds it. */
export interface Group { from: number; to: number; level: number; row: number }
export function groupsOf(levels: Record<string, number>): Group[] {
  const rows = Object.keys(levels).map(Number).filter(r => levels[r]).sort((a, b) => a - b), out: Group[] = [], open: Group[] = [];
  let last = 0;
  const shut = (above: number) => { while (open.length && open.at(-1)!.level > above) { const g = open.pop()!; g.to = last; g.row = last + 1; } };
  for (const r of rows) {
    if (r !== last + 1) shut(0);
    const level = levels[r]!;
    shut(level);
    for (let l = (open.at(-1)?.level ?? 0) + 1; l <= level; l++) { const g = { from: r, to: r, level: l, row: r + 1 }; open.push(g); out.push(g); }
    last = r;
  }
  shut(0);
  return out;
}
/** How far right the line and arrow of a group are. Deeper ones sit further in. */
export const groupX = (level: number) => 2 + Math.min(level - 1, 2) * 6;

function spark(ctx: CanvasRenderingContext2D, k: Spark, left: number, top: number, w: number, h: number, ink: string) {
  const values = k.values.map(v => (k.kind === "winLoss" && v !== null ? Math.sign(v) : v)), known = values.filter((v): v is number => v !== null);
  if (!known.length || w < 12 || h < 8) return;
  const bars = k.kind !== "line", x0 = left + 4, wide = w - 9, y0 = top + 4, high = h - 8;
  const low = Math.min(...known, ...(bars ? [0] : [])), peak = Math.max(...known, ...(bars ? [0] : [])), span = peak - low || 1;
  const y = (v: number) => y0 + high - ((v - low) / span) * high;
  ctx.fillStyle = ctx.strokeStyle = k.color || ink;
  if (bars) {
    const step = wide / values.length;
    values.forEach((v, i) => { if (v !== null) ctx.fillRect(x0 + i * step, Math.min(y(v), y(0)), Math.max(1, step - 1.5), Math.max(1, Math.abs(y(v) - y(0)))); });
    return;
  }
  const x = (i: number) => (values.length === 1 ? x0 + wide / 2 : x0 + (i / (values.length - 1)) * wide);
  ctx.lineWidth = 1.5; ctx.lineJoin = "round"; ctx.beginPath();
  let pen = false, end = 0;
  values.forEach((v, i) => { if (v === null) { pen = false; return; } if (pen) ctx.lineTo(x(i), y(v)); else ctx.moveTo(x(i), y(v)); pen = true; end = i; });
  ctx.stroke();
  ctx.beginPath(); ctx.arc(x(end), y(values[end]!), 2, 0, Math.PI * 2); ctx.fill();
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
  const ratio = (window.devicePixelRatio || 1) * s.zoom;
  if (canvas.width !== Math.round(s.width * ratio) || canvas.height !== Math.round(s.height * ratio)) {
    canvas.width = Math.round(s.width * ratio);
    canvas.height = Math.round(s.height * ratio);
  }
  const ctx = canvas.getContext("2d")!;
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  const css = getComputedStyle(document.documentElement);
  const color = (name: string, fallback: string) => css.getPropertyValue(name).trim() || fallback;
  const bg = color("--cell-fill", color("--surface", "#fff")), fg = color("--cell-foreground", color("--foreground", "#111"));
  const line = color("--cell-line", color("--grid-line", color("--border-subtle", "#e5e5e5"))), strong = color("--cell-strong", color("--border-strong", "#bbb"));
  const muted = color("--cell-secondary", color("--text-secondary", "#666")), danger = color("--cell-danger", color("--danger", "#c00"));
  const accent = color("--cell-accent", color("--accent", "#0f62e6")), found = "#f2a600";
  const { layout: l, x, y } = s;
  // Cleared first: the background may be see-through, and filling alone would leave what was there.
  const blank = (left: number, top: number, w: number, h: number, fill = bg) => { ctx.clearRect(left, top, w, h); ctx.fillStyle = fill; ctx.fillRect(left, top, w, h); };
  blank(0, 0, s.width, s.height);

  const rect = (b: Box) => {
    const left = screenX(s, b.c0), top = screenY(s, b.r0);
    return { left, top, w: screenX(s, b.c1) + x.sizeOf(b.c1) - left, h: screenY(s, b.r1) + y.sizeOf(b.r1) - top };
  };
  const merged = new Map<string, [number, number, number, number]>();
  for (const m of l.merges)
    for (const q of visible(s))
      for (let r = Math.max(m[0], q.r0); r <= Math.min(m[2], q.r1); r++)
        for (let c = Math.max(m[1], q.c0); c <= Math.min(m[3], q.c1); c++) merged.set(`${r},${c}`, m);

  const listed = (r: number, c: number) => !s.bare && l.lists.some(b => r >= b[0] && r <= b[2] && c >= b[1] && c <= b[3]);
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
    // Rows are what the eye follows, so the lines between columns are fainter.
    ctx.globalAlpha = 0.6; ctx.stroke(); ctx.globalAlpha = 1;
    ctx.beginPath();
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
        if (!cell && !m && !s.notes.has(`${r},${c}`) && !s.sparks.has(`${r},${c}`)) continue;
        if (!m && !y.sizeOf(r)) continue;
        items.push({ r: ar, c: ac, cell, box: rect(m ? { r0: m[0], c0: m[1], r1: m[2], c1: m[3] } : { r0: r, c0: c, r1: r, c1: c }) });
      }

    for (const { cell, box, r, c } of items) {
      const fill = cell?.s.fill.color;
      if (fill || merged.has(`${r},${c}`)) {
        blank(box.left, box.top, box.w - 1, box.h - 1, fill || bg);
      }
      const bar = cell?.s.bar;
      if (bar) {
        const room = box.w - 7, axis = box.left + 3 + room * bar.axis, end = box.left + 3 + room * bar.value;
        ctx.globalAlpha = 0.4; ctx.fillStyle = bar.color || accent;
        ctx.fillRect(Math.min(axis, end), box.top + 2, Math.abs(end - axis), box.h - 5); ctx.globalAlpha = 1;
      }
      const key = `${r},${c}`;
      if (s.marks.has(key)) {
        ctx.globalAlpha = key === s.mark ? 0.55 : 0.22; ctx.fillStyle = found;
        ctx.fillRect(box.left, box.top, box.w - 1, box.h - 1); ctx.globalAlpha = 1;
      }
    }

    if (s.sparks.size) for (const { box, r, c } of items) {
      const k = s.sparks.get(`${r},${c}`);
      if (k) spark(ctx, k, box.left, box.top, box.w, box.h, accent);
    }

    for (const { cell, box: all, r, c } of items) {
      if (!cell?.t) continue;
      // Text ends before the arrow.
      const room = listed(r, c) && arrowFits(cell, all.w) ? ARROW - 2 : 0, box = { ...all, w: all.w - room };
      const linked = s.links.has(`${r},${c}`);
      const { font, alignment, fill } = cell.s;
      const size = Math.max(6, font.sz || 12);
      ctx.font = fontOf(font);
      const ink = linked && !fill.color ? accent : font.color && !(font.color.toUpperCase() === "#000000" && !fill.color) ? font.color : fill.color ? "#111111" : fg;
      ctx.fillStyle = cell.k === "error" ? danger : ink;
      let align = alignment?.horizontal;
      if (!align || align === "general") align = cell.k === "number" ? "right" : cell.k === "bool" || cell.k === "error" ? "center" : "left";
      align = align === "right" ? "right" : align.startsWith("center") ? "center" : "left";
      const isWrap = !!alignment?.wrap_text;
      let text = cell.t;
      let clipW = box.w;
      const width = ctx.measureText(text).width;
      if (width > box.w - 8 && !isWrap) {
        if (cell.k === "number") text = "#".repeat(Math.max(1, Math.floor((box.w - 8) / ctx.measureText("#").width)));
        else if (align === "left" && !room && !merged.has(`${r},${c}`)) {
          for (let n = c + 1; clipW < width + 8 && n <= q.c1 && !s.cells.get(`${r},${n}`)?.t && !merged.has(`${r},${n}`) && !listed(r, n); n++) {
            ctx.save(); blank(box.left + clipW - 1, box.top, 1, box.h - 1, fill.color || bg); ctx.restore();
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
      const plain = (!v || v === "bottom") && lines.length === 1 && box.h <= l.defaultHeight + 0.5;
      const top = v === "top" ? box.top + 3 : v === "center" || plain ? box.top + (box.h - block) / 2 : box.top + box.h - block - 2;
      lines.forEach((t, i) => {
        const ty = top + i * lh + lh / 2;
        ctx.fillText(t, tx, ty);
        if (font.u || font.strike || linked) {
          const w = ctx.measureText(t).width;
          const left = align === "right" ? tx - w : align === "center" ? tx - w / 2 : tx;
          if (font.u || linked) ctx.fillRect(left, ty + size * 0.48, w, 1);
          if (font.strike) ctx.fillRect(left, ty, w, 1);
        }
      });
      ctx.restore();
    }

    for (const { cell, box } of items) {
      if (!cell) continue;
      for (const [side, b] of Object.entries(cell.s.border)) {
        if (!b || typeof b !== "object") continue;
        // Black is the usual ink, so it follows the theme like text does.
        ctx.strokeStyle = b.color && !(b.color.toUpperCase() === "#000000" && !cell.s.fill.color) ? b.color : fg;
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

    ctx.fillStyle = accent;
    for (const { box, r, c } of items) {
      if (!s.notes.has(`${r},${c}`)) continue;
      const right = box.left + box.w - 1;
      ctx.beginPath(); ctx.moveTo(right - 7, box.top); ctx.lineTo(right, box.top); ctx.lineTo(right, box.top + 7); ctx.fill();
    }

    // Cells with a list show it, also while they are empty.
    if (!s.bare) {
      ctx.lineWidth = 1.4; ctx.lineCap = ctx.lineJoin = "round";
      const drawn = new Set<string>();
      for (const b of l.lists)
        for (let r = Math.max(b[0], q.r0); r <= Math.min(b[2], q.r1); r++) {
          if (!y.sizeOf(r)) continue;
          for (let c = Math.max(b[1], q.c0); c <= Math.min(b[3], q.c1); c++) {
            const m = merged.get(`${r},${c}`), key = m ? `${m[0]},${m[1]}` : `${r},${c}`;
            if (drawn.has(key)) continue;
            drawn.add(key);
            const e = rect(m ? { r0: m[0], c0: m[1], r1: m[2], c1: m[3] } : { r0: r, c0: c, r1: r, c1: c });
            if (e.h < 10 || !arrowFits(s.cells.get(key), e.w)) continue;
            const cx = e.left + e.w - 10, cy = e.top + e.h / 2, look = s.cells.get(key)?.s;
            ctx.strokeStyle = look?.fill.color ? look.font.color || "#111111" : muted;
            ctx.globalAlpha = 0.7;
            ctx.beginPath(); ctx.moveTo(cx - 3.5, cy - 1.75); ctx.lineTo(cx, cy + 1.75); ctx.lineTo(cx + 3.5, cy - 1.75); ctx.stroke();
            ctx.globalAlpha = 1;
          }
        }
      ctx.lineCap = "butt"; ctx.lineJoin = "miter";
    }

    if (s.bare) { ctx.restore(); continue; }
    const sel = rect(s.selection);
    const one = s.selection.r0 === s.selection.r1 && s.selection.c0 === s.selection.c1;
    ctx.globalAlpha = one ? 0.06 : 0.1; ctx.fillStyle = accent; ctx.fillRect(sel.left, sel.top, sel.w, sel.h); ctx.globalAlpha = 1;
    ctx.strokeStyle = accent;
    ctx.lineWidth = 2;
    ctx.beginPath(); ctx.roundRect(sel.left - 0.5, sel.top - 0.5, sel.w, sel.h, Math.min(4, sel.w / 2, sel.h / 2)); ctx.stroke();
    ctx.fillStyle = accent;
    ctx.beginPath(); ctx.roundRect(sel.left + sel.w - 4, sel.top + sel.h - 4, 7, 7, 2); ctx.fill();
    for (const { box, color } of s.outlines) {
      const e = rect({ ...box, r1: Math.min(box.r1, Math.max(q.r1, box.r0)), c1: Math.min(box.c1, Math.max(q.c1, box.c0)) });
      ctx.strokeStyle = ctx.fillStyle = color;
      ctx.globalAlpha = 0.1; ctx.fillRect(e.left, e.top, e.w - 1, e.h - 1); ctx.globalAlpha = 1;
      ctx.strokeRect(e.left, e.top, e.w - 1, e.h - 1);
    }
    ctx.strokeStyle = accent;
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
  const groups = groupsOf(l.levels);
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
        const selected = !s.bare && (horizontal ? i >= s.selection.c0 && i <= s.selection.c1 : i >= s.selection.r0 && i <= s.selection.r1);
        const [rx, ry, rw, rh] = horizontal ? [pos, 0, size, HEAD_H] : [0, pos, HEAD_W, size];
        blank(rx, ry, rw, rh);
        if (selected) { ctx.globalAlpha = 0.16; ctx.fillStyle = accent; ctx.fillRect(rx, ry, rw, rh); ctx.globalAlpha = 1; }
        ctx.fillStyle = selected ? fg : muted;
        // Beside the lines of groups there is only room at the right.
        if (!horizontal && groups.length) { ctx.textAlign = "right"; ctx.fillText(String(i), rx + rw - 6, ry + rh / 2 + 0.5); ctx.textAlign = "center"; }
        else ctx.fillText(horizontal ? columnName(i) : String(i), rx + rw / 2, ry + rh / 2 + 0.5);
      }
      if (!horizontal) {
        ctx.fillStyle = strong;
        for (const g of groups) {
          if (g.to < a || g.from > b) continue;
          const from = screenY(s, Math.max(a, g.from)), to = screenY(s, Math.min(b, g.to)) + y.sizeOf(Math.min(b, g.to));
          if (to > from) ctx.fillRect(groupX(g.level) + 6, from + (g.from >= a ? 4 : 0), 1, Math.max(0, to - from - (g.from >= a ? 4 : 0)));
        }
      }
      ctx.restore();
    }
  };
  header(true);
  header(false);
  blank(0, 0, HEAD_W, HEAD_H);
  ctx.strokeStyle = strong;
  ctx.lineWidth = 1;
  ctx.beginPath();
  if (l.frozenCols) { ctx.moveTo(fx - 0.5, 0); ctx.lineTo(fx - 0.5, s.height); }
  if (l.frozenRows) { ctx.moveTo(0, fy - 0.5); ctx.lineTo(s.width, fy - 0.5); }
  ctx.stroke();
  ctx.strokeStyle = line;
  ctx.beginPath();
  ctx.moveTo(HEAD_W - 0.5, 0); ctx.lineTo(HEAD_W - 0.5, s.height);
  ctx.moveTo(0, HEAD_H - 0.5); ctx.lineTo(s.width, HEAD_H - 0.5);
  ctx.stroke();

  // Locked rows and columns cast a shadow once something has scrolled under them.
  const shade = (x0: number, y0: number, w: number, h: number, across: boolean) => {
    const fade = ctx.createLinearGradient(x0, y0, across ? x0 + w : x0, across ? y0 : y0 + h);
    fade.addColorStop(0, `rgb(0 0 0 / ${(document.documentElement.dataset.sheet ?? document.documentElement.dataset.theme) === "dark" ? 0.6 : 0.16})`); fade.addColorStop(1, "rgb(0 0 0 / 0)");
    ctx.fillStyle = fade; ctx.fillRect(x0, y0, w, h);
  };
  if (l.frozenCols && s.scrollX > 0) shade(fx, 0, 8, s.height, true);
  if (l.frozenRows && s.scrollY > 0) shade(0, fy, s.width, 8, false);
}
