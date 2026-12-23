import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { Button } from "@/registry/components/button/button";
import { Checkbox } from "@/registry/components/checkbox/checkbox";
import { Dialog, DialogContent } from "@/registry/components/dialog/dialog";
import { ToggleGroup, ToggleGroupItem } from "@/registry/components/toggle-group/toggle-group";
import { api, type Cell, type Layout, type Range, type WorkbookApi } from "../api";
import { axes } from "../grid/geometry";
import { Pick } from "./Pick";

const PAPER = { a4: { label: "A4", w: 794, h: 1123, css: "210mm 297mm" }, letter: { label: "US Letter", w: 816, h: 1056, css: "8.5in 11in" } };
type Paper = keyof typeof PAPER;
const MARGIN = 45, FOOT = 26, MAX_PAGES = 200;

interface Props { open: boolean; file: WorkbookApi; layout: Layout; sheet: number; name: string; sheetName: string; selection: Range | null; onClose(): void; onError(e: unknown): void }
interface Placed { key: string; left: number; top: number; width: number; height: number; cell: Cell; spill: boolean }

/** Cuts rows or columns into runs that fit in `room`. */
function runs(from: number, to: number, size: (i: number) => number, room: number) {
  const out: [number, number][] = [];
  for (let i = from, first = from, used = 0; i <= to; i++) {
    const s = size(i);
    if (used && used + s > room) { out.push([first, i - 1]); first = i; used = 0; }
    used += s;
    if (i === to) out.push([first, to]);
  }
  return out;
}

const border = (b?: { style: string; color?: string }) => (b ? `${b.style === "thick" ? 2.5 : b.style?.startsWith("medium") ? 2 : 1}px ${b.style === "dotted" ? "dotted" : /dash/i.test(b.style) ? "dashed" : b.style === "double" ? "double" : "solid"} ${b.color || "#000"}` : undefined);

function barOf(bar: Cell["s"]["bar"]) {
  if (!bar) return undefined;
  const a = `${Math.min(bar.axis, bar.value) * 100}%`, b = `${Math.max(bar.axis, bar.value) * 100}%`;
  return `linear-gradient(to right, transparent ${a}, color-mix(in srgb, ${bar.color || "#2D7FF9"} 40%, white) ${a} ${b}, transparent ${b})`;
}

function look({ cell: { s, k, t }, left, top, width, height, spill }: Placed, lines: boolean): CSSProperties {
  const h = s.alignment?.horizontal, side = h && h !== "general" ? h : k === "number" ? "right" : k === "bool" || k === "error" ? "center" : "left";
  const v = s.alignment?.vertical;
  return {
    left, top, width, height, fontSize: s.font.sz, fontWeight: s.font.b ? 600 : undefined, fontStyle: s.font.i ? "italic" : undefined, color: s.font.color || "#000", background: s.fill.color || undefined, backgroundImage: barOf(s.bar),
    textDecoration: [s.font.u && "underline", s.font.strike && "line-through"].filter(Boolean).join(" ") || undefined,
    justifyContent: side === "right" ? "flex-end" : side.startsWith("center") ? "center" : "flex-start", textAlign: side === "right" ? "right" : side.startsWith("center") ? "center" : "left",
    alignItems: v === "top" ? "flex-start" : v === "center" ? "center" : "flex-end", whiteSpace: s.alignment?.wrap_text ? "pre-wrap" : "pre", overflow: spill ? "visible" : "hidden",
    borderLeft: border(s.border.left), borderTop: border(s.border.top),
    borderRight: border(s.border.right) ?? (lines ? "1px solid #d0d0d0" : undefined), borderBottom: border(s.border.bottom) ?? (lines ? "1px solid #d0d0d0" : undefined),
    zIndex: t ? 1 : 0,
  };
}

export function PrintDialog({ open, file, layout, sheet, name, sheetName, selection, onClose, onError }: Props) {
  const [paper, setPaper] = useState<Paper>(/^America\//.test(Intl.DateTimeFormat().resolvedOptions().timeZone) ? "letter" : "a4");
  const [wide, setWide] = useState(false);
  const [fit, setFit] = useState(true);
  const [lines, setLines] = useState(true);
  const [part, setPart] = useState("sheet");
  const [cells, setCells] = useState<Map<string, Cell> | null>(null);
  const [at, setAt] = useState(0);
  const area = part === "selection" && selection ? { ...selection, r1: Math.min(selection.r1, Math.max(selection.r0, layout.rows)), c1: Math.min(selection.c1, Math.max(selection.c0, layout.cols)) }
    : { sheet, r0: 1, c0: 1, r1: Math.max(1, layout.rows), c1: Math.max(1, layout.cols) };
  const key = JSON.stringify(area);
  const { x, y } = useMemo(() => axes(layout), [layout]);

  useEffect(() => { if (open) { setPart("sheet"); setAt(0); } }, [open]);

  const page = PAPER[paper], W = wide ? page.h : page.w, H = wide ? page.w : page.h;
  const roomW = W - 2 * MARGIN, roomH = H - 2 * MARGIN - FOOT;
  const plan = useMemo(() => {
    if (!open) return { scale: 1, sheets: [] as { rows: [number, number]; cols: [number, number] }[], head: 0, total: 0 };
    const total = x.start(area.c1 + 1) - x.start(area.c0);
    const scale = fit ? Math.max(0.35, Math.min(1, roomW / Math.max(1, total))) : 1;
    // Frozen rows are headings, so every page starts with them.
    const head = area.r0 === 1 && layout.frozenRows > 0 && layout.frozenRows < area.r1 && y.start(layout.frozenRows + 1) * scale < roomH / 3 ? layout.frozenRows : 0;
    const cols = runs(area.c0, area.c1, i => x.sizeOf(i), roomW / scale + 0.5), rows = runs(area.r0 + head, area.r1, i => y.sizeOf(i), roomH / scale - y.start(head + 1));
    const sheets = cols.flatMap(c => rows.map(r => ({ rows: r, cols: c })));
    return { scale, sheets: sheets.slice(0, MAX_PAGES), head, total: sheets.length };
  }, [open, key, fit, paper, wide, layout]);

  // Only the rows that will be printed are read.
  const last = Math.max(0, ...plan.sheets.map(s => s.rows[1]));
  useEffect(() => {
    if (!open || !last) return;
    let live = true;
    setCells(null);
    (async () => {
      const found = new Map<string, Cell>();
      for (let r0 = area.r0; r0 <= last && live; r0 += 1000)
        for (const cell of await file.cells({ ...area, r0, r1: Math.min(last, r0 + 999) })) found.set(`${cell.r},${cell.c}`, cell);
      if (live) setCells(found);
    })().catch(onError);
    return () => { live = false; };
  }, [open, key, last]);

  const pages = useMemo(() => {
    if (!cells) return [];
    const merged = new Map(layout.merges.flatMap(m => (m[2] - m[0] > 5000 ? [] : Array.from({ length: (m[2] - m[0] + 1) * (m[3] - m[1] + 1) }, (_, i) => [`${m[0] + Math.floor(i / (m[3] - m[1] + 1))},${m[1] + (i % (m[3] - m[1] + 1))}`, m] as const))));
    return plan.sheets.map(({ rows, cols }) => {
      const out: Placed[] = [];
      const put = (from: number, to: number, down: number) => {
        for (let r = from; r <= to; r++) {
          if (!y.sizeOf(r)) continue;
          for (let c = cols[0]; c <= cols[1]; c++) {
            const m = merged.get(`${r},${c}`);
            if (m && (m[0] !== r || m[1] !== c)) continue;
            const cell = cells.get(`${r},${c}`) ?? (lines ? { r, c, t: "", k: "empty", s: { num_fmt: "", font: { sz: 12 }, fill: {}, border: {} } } as Cell : null);
            if (!cell || !x.sizeOf(c)) continue;
            const spill = !m && cell.k === "text" && !cell.s.alignment?.wrap_text && !cells.get(`${r},${c + 1}`)?.t;
            out.push({ key: `${r},${c}`, cell, spill, left: x.start(c) - x.start(cols[0]), top: down + y.start(r) - y.start(from), width: m ? x.start(m[3] + 1) - x.start(c) : x.sizeOf(c), height: m ? y.start(m[2] + 1) - y.start(r) : y.sizeOf(r) });
          }
        }
      };
      if (plan.head) put(1, plan.head, 0);
      put(rows[0], rows[1], y.start(plan.head + 1));
      return out;
    });
  }, [cells, plan, lines]);

  // Enter prints.
  const go = useRef<HTMLButtonElement>(null);
  const ready = open && pages.length > 0;
  // The dialog focuses its close button as it opens, so this comes just after.
  useEffect(() => {
    if (!ready) return;
    const timer = setTimeout(() => go.current?.focus(), 120);
    return () => clearTimeout(timer);
  }, [ready]);

  const sheetOf = (index: number) => (
    <div className="paper" style={{ width: W, height: H }}>
      <div className="paper-cells" style={{ left: MARGIN, top: MARGIN, width: roomW, height: roomH }}>
        <div style={{ transform: `scale(${plan.scale})`, transformOrigin: "0 0" }}>
          {pages[index]?.map(p => <div key={p.key} className="paper-cell" style={look(p, lines)}><span>{p.cell.t}</span></div>)}
        </div>
      </div>
      <div className="paper-foot" style={{ left: MARGIN, right: MARGIN, bottom: MARGIN - 12 }}><span>{name} · {sheetName}</span><span>{index + 1} of {plan.sheets.length}</span></div>
    </div>
  );
  const shown = Math.min(at, Math.max(0, plan.sheets.length - 1)), small = Math.min(380 / W, 430 / H);

  return (
    <Dialog open={open} onOpenChange={next => !next && onClose()}>
      {open && (
        <DialogContent title="Print" className="print-dialog" description={`${sheetName}, ${plan.sheets.length} ${plan.sheets.length === 1 ? "page" : "pages"}`}>
          <div className="print-layout">
            <div className="print-options">
              {selection && <Pick label="What to print" value={part} options={[{ value: "sheet", label: "Whole sheet" }, { value: "selection", label: "Selected cells" }]} onChange={v => { setPart(v); setAt(0); }} />}
              <Pick label="Paper" value={paper} options={Object.entries(PAPER).map(([value, p]) => ({ value, label: p.label }))} onChange={v => setPaper(v as Paper)} />
              <ToggleGroup label="Direction" size="sm" value={wide ? "wide" : "tall"} onValueChange={v => v && setWide(v === "wide")}>
                <ToggleGroupItem value="tall" label="Portrait">Portrait</ToggleGroupItem>
                <ToggleGroupItem value="wide" label="Landscape">Landscape</ToggleGroupItem>
              </ToggleGroup>
              <Checkbox label="Fit columns to the page" checked={fit} onCheckedChange={v => setFit(v === true)} />
              <Checkbox label="Grid lines" checked={lines} onCheckedChange={v => setLines(v === true)} />
              {plan.total > MAX_PAGES && <p className="hint">Only the first {MAX_PAGES} of {plan.total.toLocaleString()} pages print. Select fewer cells to print the rest.</p>}
              <p className="hint">To make a PDF, choose Save as PDF in the next window.</p>
            </div>
            <div className="print-preview">
              <div className="print-page" style={{ width: W * small, height: H * small }}>
                {pages.length ? <div style={{ transform: `scale(${small})`, transformOrigin: "0 0" }}>{sheetOf(shown)}</div> : <p className="hint">Preparing pages…</p>}
              </div>
              <div className="print-steps">
                <Button size="sm" variant="ghost" disabled={!shown} onClick={() => setAt(shown - 1)}>Previous</Button>
                <span>Page {shown + 1} of {plan.sheets.length}</span>
                <Button size="sm" variant="ghost" disabled={shown >= plan.sheets.length - 1} onClick={() => setAt(shown + 1)}>Next</Button>
              </div>
            </div>
          </div>
          <div className="actions">
            <Button variant="secondary" onClick={onClose}>Cancel</Button>
            <Button ref={go} disabled={!pages.length} onClick={() => void api.print().catch(onError)}>Print…</Button>
          </div>
          {createPortal(<div id="print-root"><style>{`@page { size: ${wide ? page.css.split(" ").reverse().join(" ") : page.css}; margin: 0; }`}</style>{pages.map((_, i) => <div key={i} className="print-sheet">{sheetOf(i)}</div>)}</div>, document.body)}
        </DialogContent>
      )}
    </Dialog>
  );
}
