import { useEffect, useRef, useState } from "react";
import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/registry/components/button/button";
import { Checkbox } from "@/registry/components/checkbox/checkbox";
import { Icon } from "@/registry/lib/icons";
import type { Edit, Pivot, PivotSource, WorkbookApi } from "../api";
import { Pick } from "./Pick";

type Zone = "rows" | "cols" | "values" | "filters";
const ZONES: [Zone, string, string][] = [["rows", "Down the side", "One line for each…"], ["cols", "Across the top", "One column for each…"], ["values", "In the middle", "What to add up"], ["filters", "Only include", "Leave out some rows"]];
const SUMS = [["sum", "Total"], ["average", "Average"], ["count", "Count"], ["distinct", "Different ones"], ["min", "Smallest"], ["max", "Largest"]];
const PERIODS = [["", "Each value"], ["day", "By day"], ["month", "By month"], ["quarter", "By quarter"], ["year", "By year"]];
const EMPTY: Pivot = { source: "", rows: [], cols: [], values: [], filters: [], plain: false, area: "" };

/** Groups and totals a table by dragging its column names. */
export function PivotPanel({ file, sheet, at, pivot, version, onEdit }: {
  file: WorkbookApi; sheet: number; at: { r: number; c: number };
  /** The summary on this sheet, or none yet. */
  pivot: Pivot | null; version: string;
  onEdit(edit: Edit): Promise<boolean>;
}) {
  const [source, setSource] = useState<PivotSource | null>(null);
  const [error, setError] = useState("");
  const [draft, setDraft] = useState<Pivot>(pivot ?? EMPTY);
  const [drag, setDrag] = useState<{ name: string; from: Zone | null; index: number; x: number; y: number; over: Zone | "out" | null } | null>(null);
  const [choices, setChoices] = useState<Record<string, string[]>>({});
  const start = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => { file.pivotSource(sheet, at.r, at.c).then(s => { setSource(s); setError(""); }, e => setError(String(e))); }, [version]);
  useEffect(() => { if (pivot) setDraft(pivot); }, [pivot]);

  const kind = (name: string) => source?.columns.find(c => c.name.toLowerCase() === name.toLowerCase())?.kind ?? "text";
  async function change(next: Pivot) {
    const before = draft;
    setDraft(next);
    if (!next.values.length || !source) return;
    if (!(await onEdit({ type: "pivot", sheet: pivot ? sheet : null, source: pivot ? null : source.range, pivot: next }))) setDraft(before);
  }
  const without = (p: Pivot, zone: Zone, index: number): Pivot => ({ ...p, [zone]: p[zone].filter((_, i) => i !== index) });

  async function put(name: string, zone: Zone, from: Zone | null = null, index = 0) {
    let next = from ? without(draft, from, index) : draft;
    if (zone === from) return;
    if (zone === "values") next = { ...next, values: [...next.values, { op: name && kind(name) === "number" ? "sum" : "count", name }] };
    else if (zone === "filters") {
      if (next.filters.some(f => f.name === name)) return;
      next = { ...next, filters: [...next.filters, { name, values: await valuesOf(name) }] };
    } else {
      next = { ...next, rows: next.rows.filter(f => f.name !== name), cols: next.cols.filter(f => f.name !== name) };
      next = { ...next, [zone]: [...next[zone], { name, period: kind(name) === "date" ? "month" : null }] };
      // Something to look at straight away.
      if (!next.values.length) {
        const number = source?.columns.filter(c => c.kind === "number").at(-1);
        next.values = [number ? { op: "sum", name: number.name } : { op: "count", name: "" }];
      }
    }
    await change(next);
  }
  async function valuesOf(name: string) {
    if (choices[name]) return choices[name];
    const list = await file.pivotValues(source!.range, name);
    setChoices(c => ({ ...c, [name]: list }));
    return list;
  }
  useEffect(() => { if (source) for (const f of draft.filters) void valuesOf(f.name).catch(e => setError(String(e))); }, [source, draft.filters.length]);

  const used = (name: string) => [...draft.rows, ...draft.cols, ...draft.values].some(f => f.name === name);
  const grab = (name: string, from: Zone | null, index: number) => ({
    onPointerDown: (e: React.PointerEvent) => { if (e.button || (e.target as HTMLElement).closest("[data-stay]")) return; start.current = { x: e.clientX, y: e.clientY }; e.currentTarget.setPointerCapture(e.pointerId); },
    onPointerMove: (e: React.PointerEvent) => {
      const s = start.current;
      if (!s || (!drag && Math.hypot(e.clientX - s.x, e.clientY - s.y) < 5)) return;
      const zone = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-zone]")?.dataset.zone as Zone | undefined;
      setDrag({ name, from, index, x: e.clientX, y: e.clientY, over: zone ?? "out" });
    },
    onPointerUp: () => {
      const d = drag;
      start.current = null;
      setDrag(null);
      if (d && d.over && d.over !== "out") void put(name, d.over, from, index).catch(e => setError(String(e)));
      else if (d && from) void change(without(draft, from, index));
      else if (!d && !from) void put(name, kind(name) === "number" ? "values" : "rows").catch(e => setError(String(e)));
    },
    onPointerCancel: () => { start.current = null; setDrag(null); },
  });
  const chip = (name: string, zone: Zone, index: number, extra: React.ReactNode) => (
    <div key={`${name}${index}`} className="pivot-chip" {...grab(name, zone, index)}>
      <span>{name || "Rows"}</span>
      <div data-stay>{extra}</div>
      <button type="button" data-stay className="panel-close" aria-label={`Take out ${name || "Rows"}`} onClick={() => void change(without(draft, zone, index))}><Icon icon={Cancel01Icon} size={14} /></button>
    </div>
  );
  const set = <Z extends Zone>(zone: Z, index: number, value: Pivot[Z][number]) => void change({ ...draft, [zone]: draft[zone].map((f, i) => (i === index ? value : f)) });

  if (!source) return <p className="hint">{error || "Looking at the table…"}</p>;
  return (
    <>
      <p className="hint">{pivot ? `From ${source.name}, ${source.rows.toLocaleString()} rows.` : `Drag a column from ${source.name} into a box, or click it. The result goes on a new sheet.`}</p>
      <div className="pivot-fields" aria-label="Columns">
        {source.columns.map(c => <button key={c.name} type="button" className="pivot-field" data-used={used(c.name) || undefined} {...grab(c.name, null, 0)}
          onKeyDown={e => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); void put(c.name, c.kind === "number" ? "values" : "rows").catch(x => setError(String(x))); } }}>{c.name}</button>)}
      </div>
      {ZONES.map(([zone, label, empty]) => (
        <section key={zone} className="pivot-zone" data-zone={zone} data-over={drag?.over === zone || undefined} data-open={!!drag || undefined}>
          <h4>{label}</h4>
          {(zone === "rows" || zone === "cols") && draft[zone].map((f, i) => chip(f.name, zone, i, kind(f.name) === "date" &&
            <Pick label={`Group ${f.name}`} value={f.period ?? ""} options={PERIODS.map(([value, label]) => ({ value: value!, label: label! }))} onChange={v => set(zone, i, { ...f, period: v || null })} />))}
          {zone === "values" && draft.values.map((v, i) => chip(v.name, zone, i, v.name ?
            <Pick label={`Work out ${v.name}`} value={v.op} options={SUMS.filter(([op]) => kind(v.name) === "number" || op === "count" || op === "distinct").map(([value, label]) => ({ value: value!, label: label! }))} onChange={op => set("values", i, { ...v, op })} /> : null))}
          {zone === "filters" && draft.filters.map((f, i) => (
            <div key={f.name}>
              {chip(f.name, zone, i, null)}
              <div className="pivot-values">
                {(choices[f.name] ?? []).slice(0, 200).map(v => <Checkbox key={v} label={v} checked={f.values.includes(v)} onCheckedChange={on => set("filters", i, { ...f, values: on === true ? [...f.values, v] : f.values.filter(k => k !== v) })} />)}
              </div>
            </div>
          ))}
          {!draft[zone].length && <p className="hint">{empty}</p>}
        </section>
      ))}
      {!draft.values.some(v => !v.name) && <Button variant="ghost" size="sm" onClick={() => void put("", "values")}>Count rows</Button>}
      <Checkbox label="Show totals" checked={!draft.plain} onCheckedChange={v => void change({ ...draft, plain: v !== true })} />
      {pivot && <Button variant="secondary" size="sm" onClick={() => void change(draft)}>Refresh from the table</Button>}
      {error && <p className="error" role="alert">{error}</p>}
      <p className="hint">Layers can change this summary later. Excel shows it as plain numbers, not as a PivotTable.</p>
      {drag && <div className="pivot-drag" style={{ left: drag.x + 8, top: drag.y + 8 }}>{drag.name || "Rows"}</div>}
    </>
  );
}
