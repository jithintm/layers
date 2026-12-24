import { useLook } from "../look";
import { useEffect, useMemo, useRef, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Button } from "@/registry/components/button/button";
import { Checkbox } from "@/registry/components/checkbox/checkbox";
import { Dialog, DialogContent } from "@/registry/components/dialog/dialog";
import { ToggleGroup, ToggleGroupItem } from "@/registry/components/toggle-group/toggle-group";
import { api, cellName, type ChartData, type ChartTable, type SavedChart, type SheetInfo, type WorkbookApi } from "../api";
import { show, type Hit, type Kind } from "./chart";
import { Pick } from "./Pick";
import { paint, plan, same, SUMS } from "./plan";

const WIDTH = 620, HEIGHT = 330;
const TABLE = "\u0001table";
const PERIODS = [["day", "Day"], ["month", "Month"], ["year", "Year"]] as const;

interface Props {
  open: boolean;
  file: WorkbookApi;
  at: { sheet: number; r: number; c: number };
  name: string;
  sheets: SheetInfo[];
  /** A chart to change, or choices to start from. */
  start: Partial<SavedChart> | null;
  onKeep(chart: SavedChart): Promise<void>;
  onClose(): void;
  onSummary(sheet: string): Promise<void>;
}

const options = (pairs: readonly (readonly [string, string])[]) => pairs.map(([value, label]) => ({ value, label }));

export function ChartDialog({ open, file, at, name, sheets, start, onKeep, onClose, onSummary }: Props) {
  const [tables, setTables] = useState<ChartTable[] | null>(null);
  const [picked, setPicked] = useState<number[]>([]);
  const [group, setGroup] = useState("");
  const [period, setPeriod] = useState("month");
  const [op, setOp] = useState("sum");
  const [column, setColumn] = useState("");
  const [kind, setKind] = useState<Kind>("pie");
  const [title, setTitle] = useState<string | null>(null);
  const [data, setData] = useState<ChartData | null>(null);
  const [note, setNote] = useState("");
  const [hover, setHover] = useState<Hit | null>(null);
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const hits = useRef<Hit[]>([]);

  useEffect(() => {
    if (!open) return;
    let live = true;
    setTables(null); setData(null); setNote(""); setTitle(start?.title ?? null); setHover(null);
    setGroup(start?.tables && start.groupBy === null ? TABLE : start?.groupBy ?? ""); setColumn(start?.column ?? ""); setOp(start?.op ?? "sum"); setPeriod(start?.period ?? "month"); setKind((start?.kind as Kind) ?? "pie");
    file.chartTables().then(found => {
      if (!live) return;
      const here = found.findIndex(({ range: k }) => k.sheet === at.sheet && at.r >= k.r0 && at.r <= k.r1 + 1 && at.c >= k.c0 && at.c <= k.c1);
      const near = here >= 0 ? here : Math.max(0, found.findIndex(k => k.range.sheet === at.sheet));
      setTables(found);
      const again = (start?.tables ?? []).map(t => found.findIndex(k => sheets[k.range.sheet]?.name === t.sheet && k.name === t.name)).filter(i => i >= 0);
      setPicked(again.length ? [...new Set(again)] : found.length ? [near] : []);
    }, e => live && setNote(String(e)));
    return () => { live = false; };
  }, [open]);

  const chosen = useMemo(() => picked.map(i => tables?.[i]).filter(t => !!t), [tables, picked]);
  // Only headings that every ticked table has can be added together.
  const columns = useMemo(() => (chosen[0]?.columns ?? []).filter(c => chosen.every(t => t.columns.some(k => same(k.name, c.name)))), [chosen]);
  const numbers = columns.filter(c => c.kind === "number");
  const groups = [...columns.filter(c => c.kind !== "number"), ...numbers];
  const groupBy = group === TABLE && chosen.length > 1 ? TABLE : (columns.find(c => same(c.name, group)) ?? groups[0])?.name ?? (chosen.length > 1 ? TABLE : "");
  const measure = (columns.find(c => same(c.name, column)) ?? numbers.at(-1) ?? columns[0])?.name ?? "";
  const counting = op === "count" || !numbers.length;
  const dated = columns.find(c => c.name === groupBy)?.kind === "date";

  useEffect(() => {
    if (!open || !chosen.length || !groupBy) { setData(null); return; }
    let live = true;
    file.chartData({
      tables: chosen.map(t => [t.range, t.name]), groupBy: groupBy === TABLE ? null : groupBy, period: dated ? period : null,
      op: counting ? "count" : op, column: counting ? null : measure,
    }).then(d => { if (live) { setData(d); setNote(""); setHover(null); } }, e => { if (live) { setData(null); setNote(String(e)); } });
    return () => { live = false; };
  }, [open, chosen, groupBy, period, dated, op, measure, counting]);

  const look = { kind, title, op: counting ? "count" : op, column: counting ? null : measure, groupBy: groupBy === TABLE ? null : groupBy, period: dated ? period : null };
  const view = plan(data, look);
  const { drawn, shown, ranked, what, about, heading } = view;
  useLook();
  useEffect(() => {
    if (canvas.current && data) hits.current = paint(canvas.current, WIDTH, HEIGHT, window.devicePixelRatio || 1, "screen", view);
  });

  const image = () => {
    const target = document.createElement("canvas");
    paint(target, WIDTH, HEIGHT, 3, "light", view);
    return target.toDataURL("image/png");
  };
  const tell = (work: Promise<string>) => void work.then(setNote, e => setNote(String(e)));
  const copy = () => tell(api.copyImage(image()).then(() => "Copied. Paste it into a document or message."));
  const saveAs = () => tell((async () => {
    const path = await saveDialog({ defaultPath: `${heading.replace(/[/:\\]/g, "-")}.png`, filters: [{ name: "PNG image", extensions: ["png"] }] });
    if (!path) return "";
    await api.saveImage(path, image());
    return "Saved the picture.";
  })());
  const summarise = () => void file.addSummary([[groupBy === TABLE ? "Table" : groupBy, what], ...(drawn === "line" ? shown : ranked).map(s => [s.label, s.value])])
    .then(async sheet => { await onSummary(sheet); onClose(); }).catch(e => setNote(String(e)));

  const intoFile = () => void file.addSummary([[groupBy === TABLE ? "Table" : groupBy, what], ...(drawn === "line" ? shown : ranked).map(s => [s.label, s.value])], [drawn, heading])
    .then(async sheet => { await onSummary(sheet); onClose(); }).catch(e => setNote(String(e)));
  const keep = () => void onKeep({
    ...look, id: start?.id ?? crypto.randomUUID(),
    tables: chosen.map(t => ({ sheet: sheets[t.range.sheet]?.name ?? "", name: t.name, r0: t.range.r0, c0: t.range.c0 })),
  }).then(onClose, e => setNote(String(e)));

  function point(e: React.PointerEvent<HTMLCanvasElement>) {
    const box = e.currentTarget.getBoundingClientRect();
    const x = ((e.clientX - box.left) / box.width) * WIDTH, y = ((e.clientY - box.top) / box.height) * HEIGHT;
    setHover(y > 40 ? hits.current.find(h => h.test(x, y)) ?? null : null);
  }

  return (
    <Dialog open={open} onOpenChange={next => !next && onClose()}>
      <DialogContent title="Chart" className="chart-dialog" description={`From ${name}`}>
        {tables && !tables.length ? <p className="hint">No tables found. A table needs a row of headings with data right under it.</p> : (
          <div className="chart-layout">
            <div className="chart-options">
              <fieldset>
                <legend>Tables</legend>
                <div className="chart-tables">
                  {tables?.map((t, i) => (
                    <Checkbox key={i} checked={picked.includes(i)} onCheckedChange={on => setPicked(now => (on === true ? [...now, i].sort((a, b) => a - b) : now.filter(k => k !== i)))}
                      label={`${t.name}  ·  ${cellName(t.range.r0, t.range.c0)}, ${t.rows.toLocaleString()} rows`} />
                  )) ?? <p className="hint">Looking for tables…</p>}
                </div>
                {(tables?.length ?? 0) > 1 && <p className="hint">Tick several to add them together. Columns are matched by heading.</p>}
              </fieldset>
              <fieldset>
                <legend>Show</legend>
                <Pick label="Calculation" value={counting ? "count" : op} options={options(numbers.length ? SUMS : SUMS.slice(-1))} onChange={setOp} />
                {!counting && <Pick label="Number column" value={measure} options={(numbers.length ? numbers : columns).map(c => ({ value: c.name, label: c.name }))} onChange={setColumn} />}
              </fieldset>
              <fieldset>
                <legend>For each</legend>
                <Pick label="Group by" value={groupBy} onChange={setGroup}
                  options={[...(chosen.length > 1 ? [{ value: TABLE, label: "Table" }] : []), ...groups.map(c => ({ value: c.name, label: c.name }))]} />
                {dated && <Pick label="Period" value={period} options={options(PERIODS)} onChange={setPeriod} />}
              </fieldset>
              <fieldset>
                <legend>As</legend>
                <ToggleGroup label="Chart type" size="sm" value={drawn} onValueChange={v => v && setKind(v as Kind)}>
                  <ToggleGroupItem value="pie" label="Pie">Pie</ToggleGroupItem>
                  <ToggleGroupItem value="bar" label="Bars">Bars</ToggleGroupItem>
                  <ToggleGroupItem value="line" label="Line">Line</ToggleGroupItem>
                </ToggleGroup>
              </fieldset>
            </div>
            <div className="chart-result">
              <input className="filter-search" aria-label="Chart title" value={heading} onChange={e => setTitle(e.target.value)} />
              {chosen.length > 0 && !groupBy ? <p className="hint chart-empty">These tables have no heading in common.</p>
                : !chosen.length ? <p className="hint chart-empty">{tables ? "Tick a table to start." : ""}</p>
                : data && !shown.length ? <p className="hint chart-empty">There is nothing to show for this choice.</p> : (
                  <div className="chart-canvas">
                    <canvas ref={node => { canvas.current = node; }} role="img" aria-label={`${heading}. The numbers are in the table below.`} onPointerMove={point} onPointerLeave={() => setHover(null)} />
                    {hover && (
                      <div className="chart-tip" style={{ left: `${(hover.x / WIDTH) * 100}%`, top: `${(hover.y / HEIGHT) * 100}%` }}>
                        <strong>{show(hover.value)}</strong> {hover.label || "(Blank)"}{hover.share !== null && `, ${(hover.share * 100).toFixed(1)}%`}
                      </div>
                    )}
                  </div>
                )}
              <div className="chart-numbers">
                <table>
                  <thead><tr><th>{groupBy === TABLE ? "Table" : groupBy}</th><th>{what}</th></tr></thead>
                  <tbody>{(drawn === "line" ? shown : ranked).slice(0, 200).map(s => <tr key={s.label}><td>{s.label || "(Blank)"}</td><td>{show(s.value)}</td></tr>)}</tbody>
                </table>
              </div>
              <p className="hint" role="status">{note || about}</p>
              <div className="actions">
                <Button variant="secondary" size="sm" disabled={!shown.length} onClick={summarise}>Add numbers as a sheet</Button>
                <Button variant="secondary" size="sm" disabled={!shown.length} title="Adds a sheet with the numbers and this chart. Excel shows it too." onClick={intoFile}>Put in the file</Button>
                <Button variant="secondary" size="sm" disabled={!shown.length} onClick={saveAs}>Save picture…</Button>
                <Button variant="secondary" size="sm" disabled={!shown.length} onClick={copy}>Copy picture</Button>
                <Button size="sm" disabled={!shown.length} onClick={keep}>{start?.id ? "Update chart" : "Keep beside sheet"}</Button>
              </div>
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
