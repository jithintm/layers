import { useLook } from "../look";
import { useEffect, useImperativeHandle, useRef, useState, type ReactNode, type Ref } from "react";
import { Cancel01Icon, Delete02Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/registry/components/button/button";
import { DropdownMenu } from "@/registry/components/dropdown-menu/dropdown-menu";
import { ToggleGroup, ToggleGroupItem } from "@/registry/components/toggle-group/toggle-group";
import { Icon } from "@/registry/lib/icons";
import { api, columnName, type ChartTable, type Conversion, type Edit, type Info, type Range, type Rule, type SavedChart, type SheetInfo, type Summary, type WorkbookApi } from "../api";
import { show, tall, type Hit, type Kind } from "./chart";
import { Pick } from "./Pick";
import { locate, paint, plan } from "./plan";

/** The one panel to the right of the sheet. */
export function Panel({ title, onClose, children }: { title: string; onClose(): void; children: ReactNode }) {
  return (
    <aside className="panel" aria-label={title} onKeyDown={e => { if (e.key === "Escape") { e.preventDefault(); onClose(); } }}>
      <header>
        <h2>{title}</h2>
        <button type="button" className="panel-close" aria-label={`Close ${title}`} title="Close (Esc)" onClick={onClose}><Icon icon={Cancel01Icon} size={14} /></button>
      </header>
      <div className="panel-body">{children}</div>
    </aside>
  );
}

export function ColumnPanel({ file, sheet, r, c, version, onChart, onCopied }: {
  file: WorkbookApi; sheet: number; r: number; c: number; version: string; onChart(start: Partial<SavedChart>): void; onCopied(text: string): void;
}) {
  const [data, setData] = useState<Summary | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => file.summary(sheet, r, c).then(d => { if (live) { setData(d); setError(""); } }, e => { if (live) { setData(null); setError(String(e)); } }), 60);
    return () => { live = false; clearTimeout(timer); };
  }, [version, sheet, r, c]);
  if (!data) return <p className="hint">{error}</p>;
  const number = data.kind === "number" && data.numbers > 0;
  const fact = (label: string, value: string | number | null, extra = "") => value !== null && (
    <button type="button" className="fact" title="Click to copy" onClick={() => onCopied(typeof value === "number" ? String(value) : value)}>
      <span>{label}</span><b>{typeof value === "number" ? show(value) : value}{extra && <small>{extra}</small>}</b>
    </button>
  );
  const most = data.top[0]?.count ?? 1;
  return (
    <>
      <h3>{data.name || `Column ${columnName(c)}`}</h3>
      {number && <div className="headline"><span>Total</span><strong>{show(data.sum)}</strong></div>}
      <div className="facts">
        {number && fact("Average", data.average)}
        {data.kind !== "text" && fact(data.kind === "date" ? "Earliest" : "Smallest", data.min)}
        {data.kind !== "text" && fact(data.kind === "date" ? "Latest" : "Largest", data.max)}
        {fact("Filled", data.filled, ` of ${show(data.rows)}`)}
        {fact("Blank", data.blanks)}
        {fact("Different values", data.distinct)}
        {fact("Values used more than once", data.repeated)}
      </div>
      {data.hidden > 0 && <p className="hint">{show(data.hidden)} filtered rows are left out.</p>}
      {data.top.length > 0 && most > 1 && (
        <>
          <h4>Most common</h4>
          <ol className="top">
            {data.top.map(t => <li key={t.value}><i style={{ width: `${(t.count / most) * 100}%` }} /><span>{t.value}</span><b>{show(t.count)}</b></li>)}
          </ol>
        </>
      )}
      {data.table && <Button size="sm" variant="secondary" onClick={() => onChart(data.kind === "number" ? { column: data.name } : { groupBy: data.name })}>Chart this</Button>}
    </>
  );
}

const ORDERS = [{ value: "dmy", label: "Day first (31/12)" }, { value: "mdy", label: "Month first (12/31)" }];

export function ConvertPanel({ file, range, version, onConvert, onLater }: { file: WorkbookApi; range: Range; version: string; onConvert(order: string | null): void; onLater(): void }) {
  const [order, setOrder] = useState<string | null>(null);
  const [data, setData] = useState<Conversion | null>(null);
  const key = JSON.stringify(range);
  useEffect(() => setOrder(null), [key]);
  useEffect(() => {
    let live = true;
    file.conversion(range, order).then(d => live && setData(d), () => live && setData(null));
    return () => { live = false; };
  }, [key, order, version]);
  if (!data) return null;
  if (!data.found) return <p className="hint">There is no text here that reads as a date or a number.</p>;
  const things = data.kind === "date" ? "dates" : "numbers";
  return (
    <>
      <p>{show(data.found)} {things} here are stored as text, so they don't {data.kind === "date" ? "sort in order" : "add up"}.</p>
      {data.kind === "date" && data.order !== "ymd" && data.order !== null && (
        <>
          <Pick label="Which comes first" value={order ?? data.order} options={ORDERS} onChange={setOrder} />
          {data.ambiguous && <p className="hint">These dates read either way. Check that the order is right.</p>}
        </>
      )}
      <table className="before-after">
        <thead><tr><th>Now</th><th>After</th></tr></thead>
        <tbody>{data.samples.map(([a, b], i) => <tr key={i}><td>{a}</td><td>{b}</td></tr>)}</tbody>
      </table>
      {data.left > 0 && <p className="hint">{show(data.left)} other cells don't read as {things} and stay as they are.</p>}
      <div className="panel-actions">
        <Button size="sm" variant="ghost" onClick={onLater}>Not now</Button>
        <Button size="sm" onClick={() => onConvert(order ?? data.order)}>Turn into {things}</Button>
      </div>
    </>
  );
}

const TONES = {
  red: ["#FFC7CE", "#9C0006"], amber: ["#FFEB9C", "#7F6000"], green: ["#C6EFCE", "#006100"], blue: ["#DCE9FB", "#1F4E8C"],
} as const;
type Tone = keyof typeof TONES;
const KINDS = [
  { value: "more", label: "Greater than" }, { value: "less", label: "Less than" }, { value: "between", label: "Between" }, { value: "text", label: "Text contains" },
  { value: "repeat", label: "Used more than once" }, { value: "blank", label: "Blank" }, { value: "top", label: "Top 10" }, { value: "above", label: "Above average" }, { value: "below", label: "Below average" },
] as const;
type RuleKind = (typeof KINDS)[number]["value"] | "bars" | "heat";
const TAKES: Partial<Record<RuleKind, number>> = { more: 1, less: 1, between: 2, text: 1 };

function ruleOf(kind: RuleKind, a: string, b: string, tone: Tone): object | null {
  const [fill, ink] = TONES[tone];
  const base = { format: { fill: { color: fill }, font: { color: ink } }, stop_if_true: false };
  const value = (s: string) => (s.trim() !== "" && Number.isFinite(+s.replaceAll(",", "")) ? s.replaceAll(",", "") : `"${s.replaceAll('"', '""')}"`);
  if ((TAKES[kind] ?? 0) > 0 && !a.trim()) return null;
  if (kind === "between" && !b.trim()) return null;
  switch (kind) {
    case "more": case "less": case "between":
      return { type: "CellIs", operator: { more: "GreaterThan", less: "LessThan", between: "Between" }[kind], formula: value(a), formula2: kind === "between" ? value(b) : null, ...base };
    case "text": return { type: "Text", operator: "Contains", value: a, ...base };
    case "repeat": return { type: "DuplicateValues", ...base };
    case "blank": return { type: "Blanks", ...base };
    case "top": return { type: "Top10", rank: 10, percent: false, ...base };
    case "above": return { type: "AboveAverage", ...base };
    case "below": return { type: "BelowAverage", ...base };
    case "bars": return { type: "DataBar", min: null, max: null, positive_color: "#2D7FF9", negative_color: "#D03050", is_gradient: false, show_value: true };
    case "heat": return { type: "ColorScale", thresholds: [{ cfvo: "Min", color: "#FFFFFF" }, { cfvo: "Max", color: "#7DB2F5" }] };
  }
}

const TYPES: Record<string, string> = {
  DataBar: "Bars", ColorScale: "Shades", CellIs: "Compared with a value", Text: "Text", DuplicateValues: "Used more than once", UniqueValues: "Used once", Blanks: "Blank", NotBlanks: "Not blank",
  Top10: "Top", Bottom10: "Bottom", AboveAverage: "Above average", BelowAverage: "Below average", Formula: "Formula", IconSet: "Icons", IconRating: "Rating", TimePeriod: "Dates", Errors: "Errors", NoErrors: "No errors",
};
const COMPARES: Record<string, string> = { GreaterThan: ">", GreaterThanOrEqual: "≥", LessThan: "<", LessThanOrEqual: "≤", Equal: "=", NotEqual: "≠", Between: "between", NotBetween: "not between" };
function describe({ cf_rule: k }: Rule) {
  if (k.type === "CellIs") return `${COMPARES[String(k.operator)] ?? ""} ${k.formula}${k.formula2 ? ` and ${k.formula2}` : ""}`;
  if (k.type === "Text") return `Text “${k.value}”`;
  if (k.type === "Top10" || k.type === "Bottom10") return `${TYPES[k.type]} ${k.rank}${k.percent ? "%" : ""}`;
  return TYPES[k.type] ?? k.type;
}

/** Colours show on the sheet while they are chosen. Keep leaves them; anything else takes them back. */
export function RulesPanel({ settle, file, sheet, range, address, version, onTrying, onInfo, onError }: {
  /** Whether colours are on the sheet that may still be taken back. */
  onTrying(on: boolean): void;
  /** Takes back colours that were not kept, so they never reach a saved file. */
  settle: Ref<() => Promise<void>>;
  file: WorkbookApi; sheet: number; range: Range; address: string; version: string; onInfo(info: Info): void; onError(e: unknown): void;
}) {
  const [rules, setRules] = useState<Rule[]>([]);
  const [kind, setKind] = useState<RuleKind | "">("");
  const [a, setA] = useState(""), [b, setB] = useState("");
  const [tone, setTone] = useState<Tone>("red");
  /** The colours being tried out, and the workbook's revision with them on. */
  const trial = useRef<{ revision: number; rule: string; asked: string } | null>(null);
  const wanted = useRef(kind);
  wanted.current = kind;
  const turn = useRef(Promise.resolve());
  const area = useRef(range);
  const [trying, setTrying] = useState("");

  useEffect(() => {
    let live = true;
    file.rules(sheet).then(r => live && setRules(r), onError);
    return () => { live = false; };
  }, [version, sheet]);

  const edit = (e: Edit) => file.edit(e).then(info => { onInfo(info); return info; });
  async function takeBack() {
    if (trial.current === null) return;
    const { revision, rule } = trial.current;
    trial.current = null;
    if ((await file.info()).revision === revision) return void (await edit({ type: "undo" }));
    // Something else changed since, so undo would take back the wrong thing. Remove the rule itself.
    const mine = (await file.rules(sheet)).find(r => JSON.stringify(r.cf_rule) === rule);
    if (mine) await edit({ type: "deleteRule", sheet, index: mine.index });
  }
  async function tryOut(rule: object) {
    const { revision } = await edit({ type: "rule", range: area.current, rule });
    trial.current = { revision, rule: JSON.stringify((await file.rules(sheet))[0]?.cf_rule), asked: JSON.stringify(rule) };
  }
  const queue = (work: () => Promise<void>) => { turn.current = turn.current.then(work).catch(onError).then(() => { if (!wanted.current) onTrying(false); }); };

  useEffect(() => {
    if (!kind) return;
    const rule = ruleOf(kind, a, b, tone);
    const timer = setTimeout(() => queue(async () => {
      await takeBack();
      if (!rule || wanted.current !== kind) return;
      await tryOut(rule);
    }), 150);
    return () => clearTimeout(timer);
  }, [kind, a, b, tone]);
  useEffect(() => () => { wanted.current = ""; queue(takeBack); }, []);
  useImperativeHandle(settle, () => () => {
    if (!wanted.current) return turn.current;
    wanted.current = "";
    done(false);
    return turn.current;
  });

  const choose = (next: RuleKind) => { onTrying(true); if (!kind) { area.current = range; setTrying(address); } setKind(next); };
  const done = (keep: boolean) => {
    const rule = keep && kind ? ruleOf(kind, a, b, tone) : null;
    setKind(""); setA(""); setB("");
    queue(async () => {
      // Kept before the sheet caught up with the last thing typed.
      if (rule && trial.current?.asked !== JSON.stringify(rule)) { await takeBack(); await tryOut(rule); }
      if (rule) trial.current = null;
      else await takeBack();
    });
  };
  const preset = (value: RuleKind, label: string, look: ReactNode) => (
    <button type="button" className="preset" aria-pressed={kind === value} onClick={() => choose(value)}>{look}<span>{label}</span></button>
  );
  // The newest rule comes first, and while one is tried out that is the unsaved one.
  const listed = kind ? rules.slice(trial.current === null ? 0 : 1) : rules;

  return (
    <>
      <p className="hint">Colours cells in <b>{kind ? trying : address}</b> by what is in them.</p>
      <div className="presets">
        {preset("bars", "Bars", <span className="look bars"><i style={{ width: "85%" }} /><i style={{ width: "45%" }} /><i style={{ width: "65%" }} /></span>)}
        {preset("heat", "Shades", <span className="look heat"><i style={{ background: "#7DB2F5" }} /><i style={{ background: "#DCE9FB" }} /><i style={{ background: "#ABCDF8" }} /></span>)}
        {preset("top", "Top 10", <span className="look top3"><i style={{ background: TONES.green[0] }} /><i /><i style={{ background: TONES.green[0] }} /></span>)}
        {preset("repeat", "Repeats", <span className="look top3"><i style={{ background: TONES.red[0] }} /><i style={{ background: TONES.red[0] }} /><i /></span>)}
      </div>
      <Pick label="Colour cells that are" placeholder="Other rules…" value={KINDS.some(k => k.value === kind) ? kind : ""} options={[...KINDS]} onChange={v => choose(v as RuleKind)} />
      {!!TAKES[kind as RuleKind] && (
        <div className="rule-values">
          <input className="filter-search" autoFocus aria-label={kind === "text" ? "Text" : "Value"} placeholder={kind === "text" ? "Text" : "Value"} value={a} onChange={e => setA(e.target.value)} onKeyDown={e => { if (e.key === "Enter") done(true); }} />
          {kind === "between" && <input className="filter-search" aria-label="And" placeholder="And" value={b} onChange={e => setB(e.target.value)} onKeyDown={e => { if (e.key === "Enter") done(true); }} />}
        </div>
      )}
      {kind && kind !== "bars" && kind !== "heat" && (
        <ToggleGroup label="Colour" size="sm" value={tone} onValueChange={v => v && setTone(v as Tone)}>
          {(Object.keys(TONES) as Tone[]).map(t => <ToggleGroupItem key={t} value={t} label={t}><i className="tone" style={{ background: TONES[t][0], borderColor: TONES[t][1] }} /></ToggleGroupItem>)}
        </ToggleGroup>
      )}
      {kind && (
        <div className="panel-actions">
          <Button size="sm" variant="ghost" onClick={() => done(false)}>Cancel</Button>
          <Button size="sm" disabled={!ruleOf(kind, a, b, tone)} onClick={() => done(true)}>Keep</Button>
        </div>
      )}
      {listed.length > 0 && (
        <>
          <h4>On this sheet</h4>
          <ul className="rules">
            {listed.map(k => (
              <li key={k.index}><span>{describe(k)}</span><small>{k.range}</small>
                <button type="button" className="panel-close" disabled={!!kind} aria-label={`Remove ${describe(k)} on ${k.range}`} title="Remove" onClick={() => void edit({ type: "deleteRule", sheet, index: k.index }).catch(onError)}><Icon icon={Delete02Icon} size={14} /></button>
              </li>
            ))}
          </ul>
        </>
      )}
    </>
  );
}

function LiveChart({ file, chart, tables, sheets, version, onEdit, onRemove, onNote }: {
  file: WorkbookApi; chart: SavedChart; tables: ChartTable[] | null; sheets: SheetInfo[]; version: string; onEdit(): void; onRemove(): void; onNote(text: string): void;
}) {
  const [view, setView] = useState<ReturnType<typeof plan> | null>(null);
  const [problem, setProblem] = useState("");
  const [hover, setHover] = useState<Hit | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null), hits = useRef<Hit[]>([]);
  const [width, setWidth] = useState(296);
  const look = { ...chart, kind: chart.kind as Kind };

  useEffect(() => {
    if (!tables) return;
    const spec = locate(chart, tables, sheets);
    if (!spec) { setProblem("Its table is gone, or a heading it uses has changed."); return; }
    let live = true;
    file.chartData(spec).then(d => { if (live) { setView(plan(d, look)); setProblem(""); setHover(null); } }, e => live && setProblem(String(e)));
    return () => { live = false; };
  }, [tables, chart, version]);

  const height = view ? tall(view.drawn, view.shown.length) : 200;
  useLook();
  useEffect(() => {
    if (!canvas.current || !view) return;
    setWidth(canvas.current.clientWidth || 296);
    hits.current = paint(canvas.current, width, height, window.devicePixelRatio || 1, "screen", view);
  });
  const copy = () => {
    const target = document.createElement("canvas");
    paint(target, 620, 330, 3, "light", view!);
    void api.copyImage(target.toDataURL("image/png")).then(() => onNote("Copied the chart. Paste it into a document or message."), e => onNote(String(e)));
  };
  const heading = view?.heading ?? chart.title ?? "Chart";
  return (
    <figure className="live-chart">
      <DropdownMenu label="⋯" items={[
        { label: "Change…", onSelect: onEdit },
        { label: "Copy picture", onSelect: () => view && copy() },
        { label: "Remove", destructive: true, separatorBefore: true, onSelect: onRemove },
      ]} />
      {problem ? <figcaption><b>{heading}</b><p className="hint">{problem}</p></figcaption> : (
        <>
          <canvas ref={canvas} style={{ height }} role="img" aria-label={`${heading}: ${view?.shown.map(s => `${s.label || "blank"} ${show(s.value)}`).join(", ") ?? ""}`}
            onPointerLeave={() => setHover(null)} onPointerMove={e => {
              const box = e.currentTarget.getBoundingClientRect(), x = e.clientX - box.left, y = e.clientY - box.top;
              setHover(y > 40 ? hits.current.find(h => h.test(x, y)) ?? null : null);
            }} />
          {hover && <div className="chart-tip" style={{ left: Math.max(70, Math.min(width - 70, hover.x)), top: hover.y }}><strong>{show(hover.value)}</strong> {hover.label || "(Blank)"}{hover.share !== null && `, ${(hover.share * 100).toFixed(1)}%`}</div>}
          {view && !view.shown.length && <p className="hint">There is nothing to show yet.</p>}
          {view?.about && <p className="hint">{view.about}</p>}
        </>
      )}
    </figure>
  );
}

export function ChartsPanel({ file, charts, sheets, version, onChange, onEdit, onAdd, onNote }: {
  file: WorkbookApi; charts: SavedChart[]; sheets: SheetInfo[]; version: string; onChange(charts: SavedChart[]): void; onEdit(chart: SavedChart): void; onAdd(): void; onNote(text: string): void;
}) {
  const [found, setFound] = useState<{ tables: ChartTable[]; version: string } | null>(null);
  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => file.chartTables().then(tables => live && setFound({ tables, version }), () => {}), 150);
    return () => { live = false; clearTimeout(timer); };
  }, [version]);
  return (
    <>
      {charts.map(chart => (
        <LiveChart key={chart.id} file={file} chart={chart} tables={found?.tables ?? null} sheets={sheets} version={found?.version ?? ""} onNote={onNote}
          onEdit={() => onEdit(chart)} onRemove={() => onChange(charts.filter(c => c.id !== chart.id))} />
      ))}
      {!charts.length && <p className="hint">Charts you keep here stay up to date as cells change.</p>}
      <Button size="sm" variant="secondary" onClick={onAdd}>Add a chart…</Button>
      {charts.length > 0 && <p className="hint">Layers keeps these on this Mac. They are not part of the Excel file; use Copy picture to share one.</p>}
    </>
  );
}
