import { forwardRef, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ArrowDown01Icon, FilterIcon } from "@hugeicons/core-free-icons";
import { Icon } from "@/registry/lib/icons";
import { cellName, columnName, type Cell, type Edit, type Layout, type WorkbookApi } from "../api";
import { draw, screenX, screenY, visible, type Box, type Scene } from "./draw";
import { axes, HEAD_H, HEAD_W, MAX_COL, MAX_ROW, visibleRow } from "./geometry";

export interface Selection { r: number; c: number; er: number; ec: number }
export interface Editing { r: number; c: number; value: string; mode: "enter" | "edit"; from: "cell" | "bar" }

export interface GridHandle { focus(): void; point(): void }

interface Props {
  api: WorkbookApi;
  sheet: number;
  layout: Layout;
  dataKey: string;
  selection: Selection;
  editing: Editing | null;
  onSelect(s: Selection): void;
  onEditing(e: Editing | null): void;
  onCommit(move?: [number, number]): void;
  onEdit(e: Edit): void;
  onFilter(col: number): void;
  onError(e: unknown): void;
}

export function bounds(s: Selection, merges: Layout["merges"]): Box {
  const box = { r0: Math.min(s.r, s.er), c0: Math.min(s.c, s.ec), r1: Math.max(s.r, s.er), c1: Math.max(s.c, s.ec) };
  const fullRows = box.c0 === 1 && box.c1 === MAX_COL, fullCols = box.r0 === 1 && box.r1 === MAX_ROW;
  if (fullRows || fullCols) return box;
  for (let grew = true; grew; ) {
    grew = false;
    for (const [r0, c0, r1, c1] of merges) {
      if (r0 > box.r1 || r1 < box.r0 || c0 > box.c1 || c1 < box.c0) continue;
      if (r0 < box.r0 || c0 < box.c0 || r1 > box.r1 || c1 > box.c1) {
        box.r0 = Math.min(box.r0, r0); box.c0 = Math.min(box.c0, c0);
        box.r1 = Math.max(box.r1, r1); box.c1 = Math.max(box.c1, c1);
        grew = true;
      }
    }
  }
  return box;
}

const clamp = (v: number, max: number) => Math.max(1, Math.min(max, v));
const OPERATOR = /[=(,+\-*/^&<>:;]\s*$/;

type Drag =
  | { kind: "select"; headers: "row" | "col" | null; anchor: { r: number; c: number } }
  | { kind: "resize"; column: boolean; index: number; start: number; size: number }
  | { kind: "fill"; source: Box }
  | { kind: "point"; anchor: { r: number; c: number }; prefix: string; suffix: string };

export const Grid = forwardRef<GridHandle, Props>(function Grid(props, ref) {
  const { api, sheet, layout, dataKey, selection, editing } = props;
  const host = useRef<HTMLDivElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const drag = useRef<Drag | null>(null);
  const pointed = useRef<{ prefix: string; suffix: string; value: string } | null>(null);
  const [size, setSize] = useState({ w: 800, h: 500 });
  const [scroll, setScroll] = useState({ x: 0, y: 0 });
  const [data, setData] = useState<{ key: string; cells: Map<string, Cell> }>({ key: "", cells: new Map() });
  const [preview, setPreview] = useState<Layout | null>(null);
  const [fillPreview, setFillPreview] = useState<Box | null>(null);
  const [pointing, setPointing] = useState<Box | null>(null);
  const [cursor, setCursor] = useState("cell");

  const shown = preview ?? layout;
  const { x, y } = useMemo(() => axes(shown), [shown]);
  const view = { width: size.w, height: size.h, scrollX: scroll.x, scrollY: scroll.y, layout: shown, x, y };
  const box = bounds(selection, layout.merges);

  const extentRows = Math.min(MAX_ROW, Math.max(layout.rows + 100, y.at(scroll.y + size.h) + 100, selection.er < MAX_ROW ? selection.er + 50 : 0, 200));
  const extentCols = Math.min(MAX_COL, Math.max(layout.cols + 10, x.at(scroll.x + size.w) + 10, selection.ec < MAX_COL ? selection.ec + 5 : 0, 26));

  useImperativeHandle(ref, () => ({
    focus: () => input.current?.focus({ preventScroll: true }),
    point: () => setPointing(null),
  }));

  useLayoutEffect(() => {
    const node = host.current!;
    const observer = new ResizeObserver(() => setSize({ w: node.clientWidth, h: node.clientHeight }));
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  useLayoutEffect(() => {
    scroller.current!.scrollTo(0, 0);
    setScroll({ x: 0, y: 0 });
  }, [sheet]);

  const boxes = visible(view);
  const want = boxes.map(q => `${q.r0 >> 5}:${q.r1 >> 5}:${q.c0 >> 3}:${q.c1 >> 3}`).join("|");
  useEffect(() => {
    let live = true;
    const ranges = boxes.map(q => ({
      sheet,
      r0: ((q.r0 >> 5) << 5) || 1, r1: Math.min(MAX_ROW, ((q.r1 >> 5) + 1) << 5),
      c0: ((q.c0 >> 3) << 3) || 1, c1: Math.min(MAX_COL, ((q.c1 >> 3) + 1) << 3),
    }));
    for (const [r0, c0, r1, c1] of layout.merges)
      if (ranges.some(g => r0 <= g.r1 && r1 >= g.r0 && c0 <= g.c1 && c1 >= g.c0)) ranges.push({ sheet, r0, c0, r1: r0, c1: c0 });
    Promise.all(ranges.map(r => api.cells(r))).then(parts => {
      if (!live) return;
      const cells = new Map<string, Cell>();
      for (const part of parts) for (const cell of part) cells.set(`${cell.r},${cell.c}`, cell);
      setData({ key: dataKey, cells });
    }, props.onError);
    return () => { live = false; };
  }, [want, dataKey, sheet, layout]);

  const [theme, setTheme] = useState(0);
  useEffect(() => {
    const observer = new MutationObserver(() => setTheme(t => t + 1));
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => observer.disconnect();
  }, []);

  useLayoutEffect(() => {
    const scene: Scene = { ...view, cells: data.cells, selection: box, active: selection, fillPreview, pointing: editing ? pointing : null };
    draw(canvas.current!, scene);
  }, [size, scroll, shown, data, selection, fillPreview, pointing, editing, theme]);

  const reveal = useCallback((r: number, c: number) => {
    const node = scroller.current!;
    const { frozenRows, frozenCols } = layout;
    let left = node.scrollLeft, top = node.scrollTop;
    if (c > frozenCols && c < MAX_COL) {
      const start = x.start(c), end = start + x.sizeOf(c), frozen = x.start(frozenCols + 1);
      if (start - left < frozen) left = start - frozen;
      else if (end - left > size.w - HEAD_W - 16) left = end - (size.w - HEAD_W - 16);
    }
    if (r > frozenRows && r < MAX_ROW) {
      const start = y.start(r), end = start + y.sizeOf(r), frozen = y.start(frozenRows + 1);
      if (start - top < frozen) top = start - frozen;
      else if (end - top > size.h - HEAD_H - 16) top = end - (size.h - HEAD_H - 16);
    }
    if (left !== node.scrollLeft || top !== node.scrollTop) node.scrollTo(left, top);
  }, [x, y, layout, size]);

  useLayoutEffect(() => { reveal(selection.er, selection.ec); }, [selection.er, selection.ec]);

  useLayoutEffect(() => {
    const node = input.current!;
    if (!editing) { node.value = ""; pointed.current = null; setPointing(null); return; }
    if (node.value !== editing.value) {
      node.value = editing.value;
      node.setSelectionRange(editing.value.length, editing.value.length);
    }
    if (editing.from === "cell" && document.activeElement !== node) node.focus({ preventScroll: true });
  }, [editing]);

  const isEditing = useRef(false);
  isEditing.current = !!editing;
  useEffect(() => {
    const node = input.current!;
    const enable = (e: Event) => { if (!isEditing.current) e.preventDefault(); };
    node.addEventListener("beforecopy", enable);
    node.addEventListener("beforecut", enable);
    return () => { node.removeEventListener("beforecopy", enable); node.removeEventListener("beforecut", enable); };
  }, []);

  const mergeAt = (r: number, c: number) => layout.merges.find(m => r >= m[0] && r <= m[2] && c >= m[1] && c <= m[3]);

  function hit(event: { clientX: number; clientY: number }) {
    const rect = host.current!.getBoundingClientRect();
    const px = event.clientX - rect.left, py = event.clientY - rect.top;
    const fx = x.start(shown.frozenCols + 1), fy = y.start(shown.frozenRows + 1);
    const gx = px - HEAD_W, gy = py - HEAD_H;
    const c = x.at(Math.max(0, gx < fx ? gx : gx + scroll.x));
    const r = y.at(Math.max(0, gy < fy ? gy : gy + scroll.y));
    return { px, py, r, c, onColHead: py < HEAD_H && px >= HEAD_W, onRowHead: px < HEAD_W && py >= HEAD_H, corner: px < HEAD_W && py < HEAD_H };
  }

  function edge(h: ReturnType<typeof hit>) {
    if (h.onColHead)
      for (const c of [h.c, h.c - 1])
        if (c >= 1 && Math.abs(screenX(view, c) + x.sizeOf(c) - h.px) <= 4) return { column: true, index: c };
    if (h.onRowHead)
      for (const r of [h.r, h.r - 1])
        if (r >= 1 && y.sizeOf(r) && Math.abs(screenY(view, r) + y.sizeOf(r) - h.py) <= 3) return { column: false, index: r };
    return null;
  }

  function onFillHandle(h: ReturnType<typeof hit>) {
    const hx = screenX(view, box.c1) + x.sizeOf(box.c1), hy = screenY(view, box.r1) + y.sizeOf(box.r1);
    return Math.abs(h.px - hx) <= 5 && Math.abs(h.py - hy) <= 5;
  }

  const canPoint = () => {
    const node = input.current!;
    if (!editing?.value.startsWith("=")) return false;
    if (pointed.current?.value === editing.value) return true;
    const caret = editing.from === "cell" ? node.selectionStart : editing.value.length;
    return OPERATOR.test(editing.value.slice(0, caret));
  };

  function insertReference(prefix: string, suffix: string, a: { r: number; c: number }, b: { r: number; c: number }) {
    const area = { r0: Math.min(a.r, b.r), c0: Math.min(a.c, b.c), r1: Math.max(a.r, b.r), c1: Math.max(a.c, b.c) };
    const name = area.r0 === area.r1 && area.c0 === area.c1 ? cellName(area.r0, area.c0) : `${cellName(area.r0, area.c0)}:${cellName(area.r1, area.c1)}`;
    const value = prefix + name + suffix;
    pointed.current = { prefix, suffix, value };
    setPointing(area);
    props.onEditing({ ...editing!, value });
  }

  function onPointerDown(event: React.PointerEvent) {
    const h = hit(event);
    if (event.target !== canvas.current) return;
    if (event.button === 2) {
      const inside = h.r >= box.r0 && h.r <= box.r1 && h.c >= box.c0 && h.c <= box.c1;
      if (h.onColHead) { if (!(h.c >= box.c0 && h.c <= box.c1 && box.r1 === MAX_ROW)) props.onSelect({ r: 1, c: h.c, er: MAX_ROW, ec: h.c }); }
      else if (h.onRowHead) { if (!(h.r >= box.r0 && h.r <= box.r1 && box.c1 === MAX_COL)) props.onSelect({ r: h.r, c: 1, er: h.r, ec: MAX_COL }); }
      else if (!inside) props.onSelect({ r: h.r, c: h.c, er: h.r, ec: h.c });
      return;
    }
    if (event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    if (editing && !h.onColHead && !h.onRowHead && !h.corner && canPoint()) {
      const last = pointed.current?.value === editing.value ? pointed.current : null;
      const caret = editing.from === "cell" ? input.current!.selectionStart : editing.value.length;
      const prefix = last ? last.prefix : editing.value.slice(0, caret);
      const suffix = last ? last.suffix : editing.value.slice(caret);
      drag.current = { kind: "point", anchor: { r: h.r, c: h.c }, prefix, suffix };
      insertReference(prefix, suffix, h, h);
      return;
    }
    if (editing) props.onCommit();
    input.current!.focus({ preventScroll: true });
    const resize = edge(h);
    if (resize) {
      const axis = resize.column ? x : y;
      drag.current = { kind: "resize", ...resize, start: resize.column ? event.clientX : event.clientY, size: axis.sizeOf(resize.index) };
      return;
    }
    if (h.corner) { props.onSelect({ r: 1, c: 1, er: MAX_ROW, ec: MAX_COL }); return; }
    if (h.onColHead) {
      const anchor = { r: 1, c: event.shiftKey ? selection.c : h.c };
      drag.current = { kind: "select", headers: "col", anchor };
      props.onSelect({ r: 1, c: anchor.c, er: MAX_ROW, ec: h.c });
      return;
    }
    if (h.onRowHead) {
      const anchor = { r: event.shiftKey ? selection.r : h.r, c: 1 };
      drag.current = { kind: "select", headers: "row", anchor };
      props.onSelect({ r: anchor.r, c: 1, er: h.r, ec: MAX_COL });
      return;
    }
    if (onFillHandle(h) && box.r1 < MAX_ROW && box.c1 < MAX_COL) { drag.current = { kind: "fill", source: box }; return; }
    const anchor = event.shiftKey ? { r: selection.r, c: selection.c } : { r: h.r, c: h.c };
    drag.current = { kind: "select", headers: null, anchor };
    props.onSelect({ ...anchor, er: h.r, ec: h.c });
  }

  function onPointerMove(event: React.PointerEvent) {
    const h = hit(event);
    const d = drag.current;
    if (!d) {
      const e = edge(h);
      setCursor(e ? (e.column ? "col-resize" : "row-resize") : onFillHandle(h) ? "crosshair" : h.onColHead || h.onRowHead ? "default" : "cell");
      return;
    }
    if (d.kind === "resize") {
      const next = Math.max(d.column ? 20 : 14, d.size + (d.column ? event.clientX : event.clientY) - d.start);
      const key = d.column ? "widths" : "heights";
      setPreview({ ...layout, [key]: { ...layout[key], [d.index]: next } });
      return;
    }
    reveal(h.r, h.c);
    if (d.kind === "point") insertReference(d.prefix, d.suffix, d.anchor, h);
    else if (d.kind === "select") {
      const next = d.headers === "col" ? { ...d.anchor, er: MAX_ROW, ec: h.c }
        : d.headers === "row" ? { ...d.anchor, er: h.r, ec: MAX_COL }
        : { ...d.anchor, er: h.r, ec: h.c };
      if (next.er !== selection.er || next.ec !== selection.ec) props.onSelect(next);
    } else {
      const s = d.source;
      const down = h.r > s.r1 ? h.r - s.r1 : h.r < s.r0 ? s.r0 - h.r : 0;
      const right = h.c > s.c1 ? h.c - s.c1 : h.c < s.c0 ? s.c0 - h.c : 0;
      setFillPreview(!down && !right ? null : down >= right
        ? { ...s, r0: Math.min(s.r0, h.r), r1: Math.max(s.r1, h.r) }
        : { ...s, c0: Math.min(s.c0, h.c), c1: Math.max(s.c1, h.c) });
    }
  }

  function onPointerUp() {
    const d = drag.current;
    drag.current = null;
    if (d?.kind === "point") { if (editing?.from === "cell") input.current!.focus({ preventScroll: true }); }
    else if (d?.kind === "resize" && preview) {
      const next = (d.column ? preview.widths : preview.heights)[d.index]!;
      const whole = d.column ? box.r1 === MAX_ROW : box.c1 === MAX_COL;
      const [from, to] = d.column ? [box.c0, box.c1] : [box.r0, box.r1];
      const many = whole && d.index >= from && d.index <= to && to - from < 2000;
      props.onEdit({ type: "resize", sheet, column: d.column, from: many ? from : d.index, to: many ? to : d.index, size: next });
    } else if (d?.kind === "fill" && fillPreview) {
      const s = d.source, f = fillPreview;
      const toRow = f.r1 > s.r1 ? f.r1 : f.r0 < s.r0 ? f.r0 : s.r0;
      const toCol = f.c1 > s.c1 ? f.c1 : f.c0 < s.c0 ? f.c0 : s.c0;
      props.onEdit({ type: "fill", source: { sheet, ...s }, toRow, toCol });
      props.onSelect({ r: f.r0, c: f.c0, er: f.r1, ec: f.c1 });
    }
    setPreview(null);
    setFillPreview(null);
  }

  async function startEdit(r: number, c: number, value?: string) {
    const m = mergeAt(r, c);
    if (m) [r, c] = m;
    const current = value ?? (await api.content(sheet, r, c));
    props.onEditing({ r, c, value: current, mode: value === undefined ? "edit" : "enter", from: "cell" });
  }

  function onDoubleClick(event: React.MouseEvent) {
    if (event.target !== canvas.current) return;
    const h = hit(event);
    const e = edge(h);
    if (e?.column) {
      const ctx = canvas.current!.getContext("2d")!;
      let width = 40;
      for (const cell of data.cells.values()) {
        if (cell.c !== e.index || !cell.t) continue;
        ctx.font = `${cell.s.font.b ? "600 " : ""}${cell.s.font.sz}px -apple-system`;
        width = Math.max(width, Math.min(600, ctx.measureText(cell.t).width + 14));
      }
      props.onEdit({ type: "resize", sheet, column: true, from: e.index, to: e.index, size: width });
      return;
    }
    if (!h.onColHead && !h.onRowHead && !h.corner && !editing) void startEdit(h.r, h.c);
  }

  function move(dr: number, dc: number, extend: boolean, jump: boolean) {
    let { r, c, er, ec } = selection;
    let row = extend ? er : r, col = extend ? ec : c;
    const m = mergeAt(row, col);
    if (m) {
      if (dr > 0) row = m[2]; if (dr < 0) row = m[0];
      if (dc > 0) col = m[3]; if (dc < 0) col = m[1];
    }
    if (dr) row = visibleRow(layout, clamp(jump ? (dr > 0 ? (row < layout.rows ? layout.rows : MAX_ROW) : 1) : Math.min(row, MAX_ROW) + dr, MAX_ROW), dr);
    if (dc) col = clamp(jump ? (dc > 0 ? (col < layout.cols ? layout.cols : MAX_COL) : 1) : Math.min(col, MAX_COL) + dc, MAX_COL);
    props.onSelect(extend ? { r, c, er: row, ec: col } : { r: row, c: col, er: row, ec: col });
  }

  function onKeyDown(event: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (event.nativeEvent.isComposing) return;
    const { key, shiftKey, metaKey, ctrlKey, altKey } = event;
    const arrows: Record<string, [number, number]> = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] };
    const arrow = arrows[key];
    if (editing) {
      if (key === "Escape") { event.preventDefault(); props.onEditing(null); }
      else if (key === "Enter" && (shiftKey || altKey)) {
        event.preventDefault();
        const node = event.currentTarget;
        node.setRangeText("\n", node.selectionStart, node.selectionEnd, "end");
        props.onEditing({ ...editing, value: node.value });
      } else if (key === "Enter") { event.preventDefault(); props.onCommit([1, 0]); }
      else if (key === "Tab") { event.preventDefault(); props.onCommit([0, shiftKey ? -1 : 1]); }
      else if (arrow && editing.mode === "enter" && !editing.value.startsWith("=")) { event.preventDefault(); props.onCommit(arrow); }
      else if (key === "F2") props.onEditing({ ...editing, mode: editing.mode === "edit" ? "enter" : "edit" });
      return;
    }
    if (arrow) { event.preventDefault(); move(arrow[0], arrow[1], shiftKey, metaKey || ctrlKey); return; }
    if (key === "Enter") { event.preventDefault(); move(shiftKey ? -1 : 1, 0, false, false); }
    else if (key === "Tab") { event.preventDefault(); move(0, shiftKey ? -1 : 1, false, false); }
    else if (key === "Backspace" || key === "Delete") { event.preventDefault(); props.onEdit({ type: "clear", range: { sheet, ...box }, what: "contents" }); }
    else if (key === "F2") { event.preventDefault(); void startEdit(selection.r, selection.c); }
    else if (key === "Home") { event.preventDefault(); const r = metaKey ? 1 : selection.r; props.onSelect({ r, c: 1, er: r, ec: 1 }); }
    else if (key === "PageDown" || key === "PageUp") {
      event.preventDefault();
      const page = Math.max(1, Math.floor((size.h - HEAD_H) / layout.defaultHeight) - 1);
      move(key === "PageDown" ? page : -page, 0, shiftKey, false);
    } else if (key === " " && ctrlKey) { event.preventDefault(); props.onSelect({ r: 1, c: selection.c, er: MAX_ROW, ec: selection.ec }); }
    else if (key === " " && shiftKey) { event.preventDefault(); props.onSelect({ r: selection.r, c: 1, er: selection.er, ec: MAX_COL }); }
  }

  function onInput(event: React.FormEvent<HTMLTextAreaElement>) {
    const value = event.currentTarget.value;
    pointed.current = null;
    setPointing(null);
    if (editing) props.onEditing({ ...editing, value, from: "cell" });
    else if (value) void startEdit(selection.r, selection.c, value);
  }

  function clipboard(event: React.ClipboardEvent, cut: boolean) {
    if (editing) return;
    event.preventDefault();
    api.copy({ sheet, ...box }, cut).catch(props.onError);
  }

  function filterButtons() {
    const f = layout.filter;
    if (!f) return null;
    const top = screenY(view, f.r0) + y.sizeOf(f.r0) - 19;
    if (top < HEAD_H - 4 || top > size.h) return null;
    const out = [];
    for (let c = f.c0; c <= Math.min(f.c1, f.c0 + 200); c++) {
      const left = screenX(view, c) + x.sizeOf(c) - 19;
      // Scrolled under the row numbers or the frozen columns, or off to the right.
      const edge = c > shown.frozenCols ? HEAD_W + x.start(shown.frozenCols + 1) : HEAD_W;
      if (left < edge || left > size.w - 12) continue;
      const active = f.active.includes(c);
      out.push(
        <button key={c} type="button" className={active ? "filter-button active" : "filter-button"} style={{ left, top }}
          aria-label={`Filter column ${columnName(c)}${active ? " (filtered)" : ""}`} title={active ? "Filtered" : "Filter"}
          onPointerDown={e => e.stopPropagation()} onDoubleClick={e => e.stopPropagation()}
          onClick={() => props.onFilter(c)}>
          <Icon icon={active ? FilterIcon : ArrowDown01Icon} size={14} />
        </button>,
      );
    }
    return out;
  }

  let editorStyle: React.CSSProperties = { left: HEAD_W, top: HEAD_H, width: 1, height: 1, opacity: 0 };
  if (editing && editing.from === "cell") {
    const m = mergeAt(editing.r, editing.c);
    const left = screenX(view, editing.c), top = screenY(view, editing.r);
    const width = m ? screenX(view, m[3]) + x.sizeOf(m[3]) - left : x.sizeOf(editing.c);
    const height = m ? screenY(view, m[2]) + y.sizeOf(m[2]) - top : y.sizeOf(editing.r);
    const lines = editing.value.split("\n");
    const grow = Math.max(width, Math.min(size.w - left - 8, Math.max(...lines.map(l => l.length)) * 7.5 + 20));
    editorStyle = { left: left - 1, top: top - 1, width: grow + 1, height: Math.max(height + 1, lines.length * 17 + 6) };
  }

  return (
    <div ref={host} className="grid" style={{ cursor }} onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={onPointerUp} onDoubleClick={onDoubleClick}>
      <div ref={scroller} className="grid-scroller" onScroll={e => setScroll({ x: e.currentTarget.scrollLeft, y: e.currentTarget.scrollTop })}>
        <canvas ref={canvas} className="grid-canvas" style={{ width: size.w, height: size.h }} aria-label={`Spreadsheet, ${cellName(selection.r, selection.c)} selected`} />
        <div style={{ width: HEAD_W + x.start(extentCols + 1), height: Math.max(0, HEAD_H + y.start(extentRows + 1) - size.h) }} />
      </div>
      {filterButtons()}
      <textarea
        ref={input}
        className={editing?.from === "cell" ? "cell-editor" : "cell-editor idle"}
        style={editorStyle}
        aria-label={`Cell ${cellName(selection.r, selection.c)}`}
        spellCheck={false} autoCorrect="off" autoCapitalize="off" wrap="off" autoFocus
        onKeyDown={onKeyDown}
        onInput={onInput}
        onCopy={e => clipboard(e, false)}
        onCut={e => clipboard(e, true)}
        onPaste={e => {
          if (editing) return;
          e.preventDefault();
          const text = e.clipboardData.getData("text/plain");
          if (text) props.onEdit({ type: "paste", sheet, r: box.r0, c: box.c0, text });
        }}
      />
    </div>
  );
});
