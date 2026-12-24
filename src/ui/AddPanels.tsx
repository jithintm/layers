/** Panels that add something to cells: rules for what may be typed, names, trend lines, subtotals and charts. */
import { useEffect, useRef, useState } from "react";
import { Delete02Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/registry/components/button/button";
import { Checkbox } from "@/registry/components/checkbox/checkbox";
import { Input } from "@/registry/components/input/input";
import { ToggleGroup, ToggleGroupItem } from "@/registry/components/toggle-group/toggle-group";
import { Icon } from "@/registry/lib/icons";
import { rangeName, type Check, type Edit, type Layout, type Name, type PivotSource, type Range, type SheetInfo, type Tint, type WorkbookApi } from "../api";
import { Cells } from "./Cells";
import { Choices, plainRow, type ChoiceRow } from "./Choices";
import { Pick } from "./Pick";

interface Common {
  file: WorkbookApi;
  range: Range;
  sheets: SheetInfo[];
  /** Changes when the workbook does. */
  version: string;
  /** Resolves to whether it worked. */
  onEdit(edit: Edit, note?: string): Promise<boolean>;
}

const KINDS = [["list", "A choice from a list"], ["whole", "A whole number"], ["decimal", "Any number"], ["date", "A date"], ["textLength", "Text of a certain length"]] as const;
const COMPARE = [["between", "between"], ["greaterThanOrEqual", "at least"], ["lessThanOrEqual", "at most"], ["greaterThan", "more than"], ["lessThan", "less than"], ["equal", "exactly"], ["notEqual", "anything but"], ["notBetween", "outside"]] as const;
const options = (list: readonly (readonly [string, string])[]) => list.map(([value, label]) => ({ value, label }));

/** What may be typed into cells. */
export function ChecksPanel({ file, range, sheets, version, onEdit }: Common) {
  const [on, setOn] = useState(range);
  const [check, setCheck] = useState<Check>({ kind: "list", operator: "between", a: "", b: "", strict: true, message: "" });
  const [had, setHad] = useState(false);
  const [from, setFrom] = useState<Range | null>(null);
  const [rows, setRows] = useState<ChoiceRow[]>([plainRow()]);
  const change = (next: Partial<Check>) => setCheck(c => ({ ...c, ...next }));

  useEffect(() => {
    let live = true;
    file.checkAt(on.sheet, on.r0, on.c0).then(found => {
      if (!live) return;
      setHad(!!found);
      if (!found) return;
      setCheck({ ...found, kind: KINDS.some(([k]) => k === found.kind) ? found.kind : "list" });
      tones.current = found.colors ?? [];
      if (found.kind === "list" && !found.a.startsWith("=")) setRows(dressed(found.a.split("\n")));
    }, () => {});
    return () => { live = false; };
  }, [on, version]);

  /** Choices with the colours that were chosen for them. */
  const tones = useRef<Tint[]>([]);
  const dressed = (texts: string[]) => texts.map(text => { const t = tones.current.find(k => k.choice === text); return { text, fill: t?.fill ?? "", ink: t?.ink ?? "" }; });
  useEffect(() => {
    if (check.kind !== "list" || check.a.length < 2 || !check.a.startsWith("=")) return;
    let live = true;
    file.listPreview(on.sheet, check.a).then(texts => live && setRows(dressed([...new Set(texts)].slice(0, 100))), () => live && setRows([]));
    return () => { live = false; };
  }, [check.kind, check.a, on.sheet, version]);
  const typed = rows.map(r => r.text.trim()).filter(Boolean).join("\n");
  const list = check.kind === "list";
  const recolor = (next: ChoiceRow[]) => { setRows(next); tones.current = next.filter(r => r.fill).map(r => ({ choice: r.text.trim(), fill: r.fill, ink: r.ink })); };

  const cells = check.kind === "list" && check.a.startsWith("=");
  const two = check.operator === "between" || check.operator === "notBetween";
  const noun = check.kind === "date" ? "2026-01-31" : "0";
  return (
    <>
      <Cells label="For" value={on} selected={range} sheets={sheets} onChange={setOn} />
      <Pick label="Allow" value={check.kind} options={options(KINDS)} onChange={kind => change({ kind, a: "", b: "" })} />
      {check.kind === "list" ? (
        <>
          <ToggleGroup label="Where the choices are" size="sm" value={cells ? "cells" : "typed"} onValueChange={v => { setFrom(null); change({ a: v === "cells" ? "=" : "" }); setRows(v === "cells" ? [] : [plainRow()]); tones.current = []; }}>
            <ToggleGroupItem value="typed">Type them</ToggleGroupItem>
            <ToggleGroupItem value="cells">From cells</ToggleGroupItem>
          </ToggleGroup>
          {cells ? (
            <>
              <Cells label="Choices" value={from} selected={range} sheets={sheets} onChange={r => { setFrom(r); change({ a: `=${rangeName(r, sheets, on.sheet)}` }); }} />
              <p className="hint">{check.a === "=" ? "Select the cells with the choices, then press the button." : `Choices come from ${check.a.slice(1)}. Changing those cells changes the list; a new or renamed choice has no color until you pick one here.`}</p>
              {!!rows.length && <Choices fixed rows={rows} onChange={recolor} />}
            </>
          ) : <Choices rows={rows} onChange={recolor} />}
        </>
      ) : (
        <>
          <Pick label="How it compares" value={check.operator} options={options(COMPARE)} onChange={operator => change({ operator })} />
          <div className="pair">
            <Input label={two ? "From" : "Value"} placeholder={noun} value={check.a} onChange={e => change({ a: e.target.value })} />
            {two && <Input label="To" placeholder={noun} value={check.b} onChange={e => change({ b: e.target.value })} />}
          </div>
        </>
      )}
      <Checkbox label="Refuse anything else" description="Off: Layers asks before keeping it." checked={check.strict} onCheckedChange={v => change({ strict: v === true })} />
      <Input label="Message when it doesn't fit (optional)" value={check.message} onChange={e => change({ message: e.target.value })} />
      <div className="panel-actions">
        {had && <Button variant="ghost" size="sm" onClick={() => void onEdit({ type: "check", range: on, check: null }, "Anything can be typed there again.")}>Remove</Button>}
        <Button size="sm" disabled={list && !cells ? !typed : !check.a.replace("=", "").trim()} onClick={() => void onEdit({ type: "check", range: on, check: { ...check, a: list && !cells ? typed : check.a, colors: list ? tones.current : [] } }, check.kind === "list" ? "List added. Click the arrow in a cell, or start typing, to choose." : "Rule added.")}>{had ? "Update" : "Add"}</Button>
      </div>
    </>
  );
}

/** Names for ranges, to use in formulas. */
export function NamesPanel({ file, range, sheets, version, onEdit, onGo }: Common & { onGo(range: Range): void }) {
  const [names, setNames] = useState<Name[]>([]);
  const [text, setText] = useState("");
  const [changing, setChanging] = useState<{ name: Name; text: string; range: Range | null } | null>(null);
  useEffect(() => {
    let live = true;
    file.names().then(list => live && setNames(list), () => {});
    return () => { live = false; };
  }, [version]);

  const add = async () => { if (await onEdit({ type: "name", old: null, name: text, refers: rangeName(range, sheets, -1) }, `Use ${text.trim()} in a formula, such as =SUM(${text.trim()}).`)) setText(""); };
  return (
    <>
      <form className="cells-form" onSubmit={e => { e.preventDefault(); void add(); }}>
        <Input label={`Name for ${rangeName(range, sheets, range.sheet)}`} placeholder="Sales" value={text} onChange={e => setText(e.target.value)} />
        <Button size="sm" type="submit" disabled={!text.trim()}>Add</Button>
      </form>
      {!names.length && <p className="hint">Give cells a name, then use it in formulas instead of the address.</p>}
      <ul className="named">
        {names.map(n => changing?.name.name === n.name && changing.name.scope === n.scope ? (
          <li key={`${n.scope}${n.name}`} className="editing">
            <Input label="Name" value={changing.text} onChange={e => setChanging({ ...changing, text: e.target.value })} />
            <Cells label="Cells" value={changing.range} selected={range} sheets={sheets} onChange={r => setChanging({ ...changing, range: r })} />
            <div className="panel-actions">
              <Button variant="ghost" size="sm" onClick={() => setChanging(null)}>Cancel</Button>
              <Button size="sm" onClick={() => void onEdit({ type: "name", old: [n.name, n.scope], name: changing.text, refers: changing.range ? rangeName(changing.range, sheets, -1) : n.refers }, "Formulas that use it were updated.").then(ok => ok && setChanging(null))}>Save</Button>
            </div>
          </li>
        ) : (
          <li key={`${n.scope}${n.name}`}>
            <button type="button" className="fact" title={n.range ? "Go to these cells" : undefined} onClick={() => n.range && onGo(n.range)}><b>{n.name}</b><span>{n.refers.replaceAll("$", "")}{n.sheet ? `, only on ${n.sheet}` : ""}</span></button>
            <Button variant="ghost" size="sm" onClick={() => setChanging({ name: n, text: n.name, range: n.range })}>Edit</Button>
            <button type="button" className="panel-close" aria-label={`Remove ${n.name}`} title="Remove" onClick={() => void onEdit({ type: "name", old: [n.name, n.scope], name: n.name, refers: "" }, "Removed. Formulas that use it show an error until you undo.")}><Icon icon={Delete02Icon} size={14} /></button>
          </li>
        ))}
      </ul>
    </>
  );
}

const INKS = ["#257de0", "#00a888", "#e76624", "#d28e05", "#e24d8b", "#777777"];

/** Small charts inside cells. */
export function TrendsPanel({ range, sheets, layout, onEdit }: Common & { layout: Layout }) {
  const beside = (r: Range): Range => ({ ...r, c0: r.c1 + 1, c1: r.c1 + 1 });
  const [source, setSource] = useState(range);
  const [target, setTarget] = useState(() => beside(range));
  const [kind, setKind] = useState("line");
  const [color, setColor] = useState(INKS[0]!);
  const here = layout.sparks.some(s => s.r >= range.r0 && s.r <= range.r1 && s.c >= range.c0 && s.c <= range.c1);
  return (
    <>
      <p className="hint">A small chart in a cell for each row of numbers.</p>
      <Cells label="Numbers" value={source} selected={range} sheets={sheets} onChange={r => { setSource(r); setTarget(beside(r)); }} />
      <Cells label="Put in" value={target} selected={range} sheets={sheets} onChange={setTarget} />
      <ToggleGroup label="Shape" size="sm" value={kind} onValueChange={v => v && setKind(v)}>
        <ToggleGroupItem value="line">Lines</ToggleGroupItem>
        <ToggleGroupItem value="column">Columns</ToggleGroupItem>
      </ToggleGroup>
      <div className="inks" role="radiogroup" aria-label="Colour">
        {INKS.map(c => <button key={c} type="button" role="radio" aria-checked={c === color} aria-label={c} style={{ background: c }} onClick={() => setColor(c)} />)}
      </div>
      <div className="panel-actions">
        {here && <Button variant="ghost" size="sm" onClick={() => void onEdit({ type: "clearSparks", range }, "Trend lines removed.")}>Remove from selection</Button>}
        <Button size="sm" onClick={() => void onEdit({ type: "sparks", range: target, source, kind, color }, "Trend lines added. They follow the numbers.")}>Add</Button>
      </div>
    </>
  );
}

const SUMS = [["sum", "Total"], ["average", "Average"], ["count", "Count"], ["min", "Smallest"], ["max", "Largest"]] as const;

/** A total under each group of rows. */
export function SubtotalsPanel({ file, range, sheets, onEdit, onClose }: Common & { onClose(): void }) {
  const [table, setTable] = useState<PivotSource | null>(null);
  const [error, setError] = useState("");
  const [by, setBy] = useState("");
  const [op, setOp] = useState("sum");
  const [columns, setColumns] = useState<string[]>([]);
  const [heads, setHeads] = useState<string[]>([]);
  useEffect(() => {
    file.pivotSource(range.sheet, range.r0, range.c0).then(async t => {
      const row = await file.cells({ ...t.range, r1: t.range.r0 });
      setTable(t);
      setHeads(Array.from({ length: t.range.c1 - t.range.c0 + 1 }, (_, i) => row.find(c => c.c === t.range.c0 + i)?.t.trim() ?? ""));
      setBy((t.columns.find(c => c.kind === "text") ?? t.columns[0])?.name ?? "");
      setColumns(t.columns.filter(c => c.kind === "number").slice(-1).map(c => c.name));
    }, e => setError(String(e)));
  }, []);
  if (!table) return <p className="hint">{error || "Looking at the table…"}</p>;
  const at = (name: string) => table.range.c0 + heads.indexOf(name);
  const add = () => void onEdit({ type: "subtotals", range: table.range, by: at(by), op, columns: columns.filter(c => c !== by).map(at) }, "Subtotals added. Use the arrows beside the row numbers to fold a group.").then(ok => { if (ok) onClose(); });
  return (
    <>
      <p className="hint">Sorts {rangeName(table.range, sheets, range.sheet)} and adds a row under each group.</p>
      <Pick label="For each" value={by} options={table.columns.map(c => ({ value: c.name, label: c.name }))} onChange={setBy} />
      <Pick label="Work out" value={op} options={options(SUMS)} onChange={setOp} />
      <h4>Of these columns</h4>
      <div className="stack tight">
        {table.columns.filter(c => c.name !== by && (op === "count" || c.kind === "number" || (c.kind === "date" && op !== "sum"))).map(c => (
          <Checkbox key={c.name} label={c.name} checked={columns.includes(c.name)} onCheckedChange={v => setColumns(list => (v === true ? [...list, c.name] : list.filter(n => n !== c.name)))} />
        ))}
      </div>
      <div className="panel-actions"><Button size="sm" disabled={!by || !columns.filter(c => c !== by).length} onClick={add}>Add subtotals</Button></div>
    </>
  );
}

const FIGURES = [["column", "Columns"], ["bar", "Bars"], ["line", "Line"], ["pie", "Pie"]] as const;

/** A chart that is saved in the file, so Excel shows it too. */
export function FigurePanel({ range, sheets, onEdit, onClose }: Common & { onClose(): void }) {
  const [data, setData] = useState(range);
  const [kind, setKind] = useState("column");
  const [title, setTitle] = useState("");
  const small = data.r1 <= data.r0 || data.c1 <= data.c0;
  return (
    <>
      <p className="hint">This chart is saved in the file and opens in Excel too. Names go in the first column, headings on top.</p>
      <Cells label="Cells" value={data} selected={range} sheets={sheets} onChange={setData} />
      <ToggleGroup label="Chart type" size="sm" value={kind} onValueChange={v => v && setKind(v)}>
        {FIGURES.map(([id, name]) => <ToggleGroupItem key={id} value={id}>{name}</ToggleGroupItem>)}
      </ToggleGroup>
      <Input label="Title (optional)" value={title} onChange={e => setTitle(e.target.value)} />
      <div className="panel-actions">
        <Button size="sm" disabled={small} onClick={() => void onEdit({ type: "addFigure", sheet: data.sheet, r: data.r0, c: data.c1 + 2, kind, title, data }, "Chart added. Drag it where you want it.").then(ok => { if (ok) onClose(); })}>Add chart</Button>
      </div>
      {small && <p className="hint">Select at least two rows and two columns.</p>}
    </>
  );
}
