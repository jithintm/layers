import { visibleRow } from "./grid/geometry";
import { useEffect, useMemo, useRef, useState } from "react";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Button } from "@/registry/components/button/button";
import { ContextMenu, type ContextMenuItem } from "@/registry/components/context-menu/context-menu";
import { api, cellName, columnName, workbook, type Cell, type Edit, type Info, type Layout, type SaveResult, type Stats } from "./api";
import { bounds, Grid, type Editing, type GridHandle, type Selection } from "./grid/Grid";
import { MAX_COL, MAX_ROW } from "./grid/geometry";
import { ConfirmDialog, OneDriveDialog, PromptDialog, SortDialog, type Choice, type Question, type SortRequest } from "./ui/Dialogs";
import { Toolbar } from "./ui/Toolbar";

const HOME_CELL: Selection = { r: 1, c: 1, er: 1, ec: 1 };
const xlsxName = (name: string) => name.replace(/\.[^.]*$/, "") + ".xlsx";

// The formats files::open_bytes reads.
const SPREADSHEETS = [{ name: "Spreadsheets", extensions: ["xlsx", "xlsm", "xltx", "xls", "xlsb", "ods", "csv", "tsv", "txt"] }];

import { FilterDialog, type FilterRequest } from "./ui/FilterDialog";

export interface View { sheet: number; selection: Selection }
export interface WorkbookHandle { menu(id: string): Promise<void>; commit(): Promise<void>; save(): Promise<boolean>; openFile(path: string): Promise<void> }

interface Props {
  tab: number;
  view: View | undefined;
  onView(view: View): void;
  onInfo(info: Info): void;
  onReady(handle: WorkbookHandle): void;
}

export default function Workbook({ tab, view, onView, onInfo, onReady }: Props) {
  const file = useMemo(() => workbook(tab), [tab]);
  const [info, setInfo] = useState<Info | null>(null);
  const [sheetIndex, setSheet] = useState(view?.sheet ?? 0);
  const [layout, setLayout] = useState<{ sheet: number; value: Layout } | null>(null);
  const [selection, setSelection] = useState<Selection>(view?.selection ?? HOME_CELL);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [active, setActive] = useState<{ content: string; cell: Cell | null }>({ content: "", cell: null });
  const [stats, setStats] = useState<Stats | null>(null);
  const [message, setMessage] = useState("");
  const [question, setQuestion] = useState<Question | null>(null);
  const [prompt, setPrompt] = useState<{ title: string; value: string; submit(v: string): void } | null>(null);
  const [sortRequest, setSortRequest] = useState<SortRequest | null>(null);
  const [filterRequest, setFilterRequest] = useState<FilterRequest | null>(null);
  const excluded = useRef(new Map<string, string[]>());
  const [drive, setDrive] = useState<"open" | "save" | null>(null);
  const [findText, setFindText] = useState<string | null>(null);
  const [recent, setRecent] = useState<string[]>([]);
  const [showWarnings, setShowWarnings] = useState(true);
  const grid = useRef<GridHandle>(null);
  const editingRef = useRef<Editing | null>(null);
  const sheets = info?.sheets ?? [];
  const sheet = sheets[sheetIndex] && !sheets[sheetIndex].hidden ? sheetIndex : Math.max(0, sheets.findIndex(s => !s.hidden));
  const dataKey = `${info ? `${info.revision}.${info.view}` : "-"}:${sheet}`;
  const current = layout?.sheet === sheet ? layout.value : null;
  const box = bounds(selection, current?.merges ?? []);
  const range = { sheet, ...box };

  editingRef.current = editing;
  const fail = (e: unknown) => setMessage(String(e));
  const ask = (title: string, description: string, choices: Choice[]) =>
    new Promise<string | null>(resolve => setQuestion({ title, description, choices, answer: id => { setQuestion(null); resolve(id); } }));

  async function run(edit: Edit) {
    try {
      setMessage("");
      setInfo(await file.edit(edit));
      if (!document.activeElement?.closest('input, textarea, [role="dialog"]')) grid.current?.focus();
    } catch (e) { fail(e); }
  }

  function commit(move?: [number, number]) {
    const e = editingRef.current;
    if (!e) return Promise.resolve();
    editingRef.current = null;
    setEditing(null);
    if (move) {
      const next = Math.max(1, Math.min(MAX_ROW, e.r + move[0]));
      const r = current ? visibleRow(current, next, move[0]) : next, c = Math.max(1, Math.min(MAX_COL, e.c + move[1]));
      setSelection({ r, c, er: r, ec: c });
    }
    grid.current?.focus();
    return run({ type: "input", sheet, r: e.r, c: e.c, value: e.value });
  }

  useEffect(() => {
    file.info().then(setInfo, fail);
    api.recent().then(setRecent, fail);
  }, []);

  useEffect(() => { if (info) { onView({ sheet, selection }); } }, [sheet, selection, !!info]);
  useEffect(() => { if (info) onInfo(info); }, [info]);

  useEffect(() => {
    if (!info) return;
    let live = true;
    file.layout(sheet).then(value => live && setLayout({ sheet, value }), fail);
    return () => { live = false; };
  }, [dataKey]);

  useEffect(() => {
    if (!info) return;
    let live = true;
    Promise.all([file.content(sheet, selection.r, selection.c), file.cells({ sheet, r0: selection.r, c0: selection.c, r1: selection.r, c1: selection.c })])
      .then(([content, cells]) => live && setActive({ content, cell: cells[0] ?? null }), fail);
    return () => { live = false; };
  }, [dataKey, selection.r, selection.c]);

  useEffect(() => {
    if (!info || (box.r0 === box.r1 && box.c0 === box.c1)) { setStats(null); return; }
    let live = true;
    const timer = setTimeout(() => file.stats(range).then(s => live && setStats(s), fail), 80);
    return () => { live = false; clearTimeout(timer); };
  }, [dataKey, box.r0, box.r1, box.c0, box.c1]);

  // A row that a filter just hid cannot stay selected.
  useEffect(() => {
    if (current?.filter && current.heights[selection.r] === 0) {
      const r = current.filter.r0;
      setSelection({ r, c: selection.c, er: r, ec: selection.c });
    }
  }, [current]);

  async function openFilter(col: number) {
    await commit();
    if (!current?.filter) return;
    const [values, header] = await Promise.all([file.filterValues(sheet, col), file.content(sheet, current.filter.r0, col)]);
    setFilterRequest({ col, values, title: header || `Column ${columnName(col)}`, excluded: excluded.current.get(`${sheet}:${col}`) ?? [] });
  }

  async function toggleFilter() {
    await commit();
    excluded.current.clear();
    await run({ type: "filter", range });
  }

  function sortFiltered(col: number, ascending: boolean) {
    const f = current?.filter;
    if (f) void run({ type: "sort", range: { sheet, r0: f.r0, c0: f.c0, r1: f.r1, c1: f.c1 }, keys: [{ column: col, ascending }], header: true });
  }

  async function handleSaved(result: SaveResult) {
    if (result.info) setInfo(result.info);
    if (result.status === "exported") setMessage("Exported this sheet. The workbook itself is not saved yet; use .xlsx to keep every sheet.");
    else if (result.status === "saved") {
      setMessage(/\.(csv|tsv)$/i.test(result.info!.name) ? "Saved. CSV keeps values only, not formulas or formatting." : "Saved");
      api.recent().then(setRecent, fail);
    }
  }

  const lossText = () => `Sheaf can't keep these parts of the original: ${info?.warnings.join(", ")}. Saving over it would remove them.`;

  async function pickAndSave(name: string, directory?: string): Promise<boolean> {
    const base = directory ? `${directory}/${name}` : info?.path ? info.path.replace(/[^/]*$/, name) : name;
    const csv = /\.(csv|tsv)$/i.test(name);
    const xlsx = { name: "Excel workbook", extensions: ["xlsx"] };
    const delimited = [{ name: "CSV", extensions: ["csv"] }, { name: "Tab separated", extensions: ["tsv"] }];
    const path = await saveDialog({ defaultPath: base, filters: csv ? [...delimited, xlsx] : [xlsx, ...delimited] });
    if (!path) return false;
    let result = await file.save(path, sheet, false);
    if (result.status === "lossy") {
      if ((await ask("Replace the original?", lossText(), [{ id: "cancel", label: "Cancel" }, { id: "replace", label: "Replace anyway", variant: "danger" }])) !== "replace") return false;
      result = await file.save(path, sheet, true);
    }
    await handleSaved(result);
    return result.status === "saved";
  }

  const saveAsName = () => (info!.saveInPlace ? info!.name : xlsxName(info!.name).replace(/\.xlsx$/, info!.warnings.length ? " copy.xlsx" : ".xlsx"));

  async function saveDrive(folder: string | null, name: string | null, replace = false): Promise<boolean> {
    try {
      const result = await file.driveSave(folder, name, sheet, replace);
      if (result.status === "lossy") {
        const answer = await ask("Replace the OneDrive file?", lossText(), [
          { id: "copy", label: "Upload a copy", variant: "primary" }, { id: "replace", label: "Replace anyway", variant: "danger" }]);
        if (answer === "replace") return saveDrive(folder, name, true);
        if (answer === "copy") return saveDrive(folder, xlsxName(info!.name).replace(/\.xlsx$/, " copy.xlsx"));
        return false;
      }
      await handleSaved(result);
      return result.status === "saved";
    } catch (e) {
      if (!String(e).includes("onedrive-conflict")) throw e;
      const answer = await ask("The file changed on OneDrive", "Someone saved a newer version since you opened it. Upload yours as a separate copy?",
        [{ id: "cancel", label: "Cancel" }, { id: "copy", label: "Upload a copy", variant: "primary" }]);
      return answer === "copy" ? saveDrive(folder, info!.name) : false;
    }
  }

  async function save(as = false): Promise<boolean> {
    await commit();
    if (!info) return false;
    try {
      if (!as && info.onedrive) { setMessage("Uploading…"); return await saveDrive(null, null); }
      if (!as && info.path) {
        const result = await file.save(null, sheet, false);
        if (result.status === "lossy") return pickAndSave(saveAsName());
        await handleSaved(result);
        return result.status === "saved";
      }
      return await pickAndSave(saveAsName());
    } catch (e) { fail(e); return false; }
  }

  async function openFile(path?: string) {
    try {
      const chosen = path ?? (await openDialog({ multiple: false, filters: SPREADSHEETS }));
      if (chosen) { await commit(); await file.open(chosen); }
    } catch (e) { fail(e); }
  }

  const headerGuess = async (r: number, c0: number, c1: number) => {
    const cells = await file.cells({ sheet, r0: r, c0, r1: r + 1, c1: Math.min(c1, c0 + 199) });
    const top = cells.filter(c => c.r === r && c.t), below = cells.filter(c => c.r === r + 1 && c.t);
    const header = top.length > 0 && top.every(c => c.k === "text") && (below.some(c => c.k !== "text") || top.some(c => c.s.font.b));
    const names = Array.from({ length: Math.min(200, c1 - c0 + 1) }, (_, i) => top.find(c => c.c === c0 + i)?.t ?? "");
    return { header, names };
  };

  async function sortTarget() {
    if (!current) return null;
    const single = box.r0 === box.r1;
    const whole = box.r1 === MAX_ROW;
    let { r0, c0, r1, c1 } = box;
    if (single || whole || box.c1 === MAX_COL)
      [r0, c0, r1, c1] = await file.region(sheet, whole ? 1 : selection.r, box.c1 === MAX_COL ? 1 : selection.c);
    if (!single && box.c1 !== MAX_COL) {
      const table = await file.region(sheet, whole ? 1 : box.r0, box.c0);
      if (table[1] < box.c0 || table[3] > box.c1) {
        const answer = await ask("Sort the whole table?", "There is data next to your selection. Sorting only the selection would separate it from its rows.", [
          { id: "cancel", label: "Cancel" }, { id: "only", label: "Only this selection" }, { id: "all", label: "Whole table", variant: "primary" }]);
        if (answer === "all") [r0, c0, r1, c1] = table;
        else if (answer !== "only") return null;
      }
    }
    return { range: { sheet, r0, c0, r1, c1 }, key: Math.min(c1, Math.max(c0, selection.c)), ...(await headerGuess(r0, c0, c1)) };
  }

  async function quickSort(ascending: boolean) {
    await commit();
    const t = await sortTarget();
    if (t) await run({ type: "sort", range: t.range, keys: [{ column: t.key, ascending }], header: t.header });
  }

  async function customSort() {
    await commit();
    const t = await sortTarget();
    if (!t) return;
    setSortRequest({ c0: t.range.c0, c1: t.range.c1, initial: t.key, header: t.header, headerNames: t.names,
      apply: (keys: { column: number; ascending: boolean }[], header: boolean) => void run({ type: "sort", range: t.range, keys, header }) });
  }

  const style = (path: string, value: string) => void commit().then(() => run({ type: "style", range, path, value }));
  const structure = (op: string, at: number, count: number) => void commit().then(() => run({ type: "structure", sheet, op, at, count }));
  const toggle = (key: "b" | "i" | "u") => style(`font.${key}`, String(!active.cell?.s.font[key]));
  const rowCount = Math.min(1000, box.r1 - box.r0 + 1), colCount = Math.min(1000, box.c1 - box.c0 + 1);
  const plural = (n: number, word: string) => (n === 1 ? word : `${n} ${word}s`);

  async function addSheet(op: "add" | "duplicate") {
    await commit();
    await run({ type: "sheet", op, sheet, name: "" });
    setSheet(op === "add" ? sheets.length : sheet + 1);
    setSelection(HOME_CELL);
  }

  async function deleteSheet() {
    if (sheets.length < 2) return fail("A workbook needs at least one sheet.");
    const answer = await ask(`Delete “${sheets[sheet]!.name}”?`, "You can undo this.", [{ id: "cancel", label: "Cancel" }, { id: "delete", label: "Delete sheet", variant: "danger" }]);
    if (answer === "delete") { await run({ type: "sheet", op: "delete", sheet, name: "" }); setSheet(Math.max(0, sheet - 1)); }
  }

  const renameSheet = (index: number) => setPrompt({ title: "Rename sheet", value: sheets[index]!.name, submit: name => void run({ type: "sheet", op: "rename", sheet: index, name }) });

  async function findNext(query: string) {
    const hit = await file.find(sheet, query, [selection.r, selection.c]);
    if (hit) { setMessage(""); setSelection({ r: hit[0], c: hit[1], er: hit[0], ec: hit[1] }); }
    else setMessage(`“${query}” not found on this sheet`);
  }

  async function menu(id: string) {
    const field = document.activeElement instanceof HTMLInputElement || (document.activeElement instanceof HTMLTextAreaElement && !!editingRef.current);
    if (document.querySelector('[role="dialog"]') && !["undo", "redo", "selectAll"].includes(id)) return;
    switch (id) {
      case "open": return openFile();
      case "save": return void save();
      case "saveAs": return void save(true);
      case "exportCsv": await commit(); return void pickAndSave(info!.name.replace(/\.[^.]*$/, ".csv")).catch(fail);
      case "odOpen": return setDrive("open");
      case "odSave": await commit(); return setDrive("save");
      case "undo": if (field) document.execCommand("undo"); else await run({ type: "undo" }); return;
      case "redo": if (field) document.execCommand("redo"); else await run({ type: "redo" }); return;
      case "selectAll":
        if (field) (document.activeElement as HTMLInputElement).select();
        else setSelection({ r: 1, c: 1, er: MAX_ROW, ec: MAX_COL });
        return;
      case "find": return setFindText(t => t ?? "");
      case "bold": return toggle("b");
      case "italic": return toggle("i");
      case "underline": return toggle("u");
      case "sortAsc": return quickSort(true);
      case "sortDesc": return quickSort(false);
      case "sortCustom": return customSort();
      case "filter": return toggleFilter();
    }
  }

  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.key === "Tab" || e.key === "Enter" || e.key === " ") return;
      const focused = document.activeElement;
      if (focused === document.body || focused?.matches(".toolbar button, .toolbar select, .tab")) grid.current?.focus();
    };
    window.addEventListener("keydown", keys, true);
    return () => window.removeEventListener("keydown", keys, true);
  }, []);

  const handlers = useRef({ menu, commit, save, openFile });
  handlers.current = { menu, commit, save, openFile };

  useEffect(() => {
    if (!info) return;
    onReady({
      menu: id => handlers.current.menu(id),
      commit: () => handlers.current.commit(),
      save: () => handlers.current.save(),
      openFile: path => handlers.current.openFile(path),
    });
  }, [!!info]);

  if (!info || !current) return <div className="loading" data-tauri-drag-region>{message || "Loading…"}</div>;

  const fileItems = [
    { label: "Open…", onSelect: () => void openFile() },
    { label: "Open from OneDrive…", onSelect: () => setDrive("open") },
    { label: "Save", separatorBefore: true, onSelect: () => void save() },
    { label: "Save As…", onSelect: () => void save(true) },
    { label: "Upload to OneDrive…", onSelect: () => void menu("odSave") },
    ...recent.slice(0, 6).map((path, i) => ({ label: path.split("/").pop()!, separatorBefore: i === 0, onSelect: () => void openFile(path) })),
  ];
  const sheetItems = [
    { label: `Insert ${plural(rowCount, "row")} above`, onSelect: () => structure("insertRows", box.r0, rowCount) },
    { label: `Insert ${plural(colCount, "column")} left`, onSelect: () => structure("insertCols", box.c0, colCount) },
    { label: `Delete ${plural(rowCount, "row")}`, destructive: true, onSelect: () => structure("deleteRows", box.r0, rowCount) },
    { label: `Delete ${plural(colCount, "column")}`, destructive: true, onSelect: () => structure("deleteCols", box.c0, colCount) },
    { label: "Freeze above and left of cell", separatorBefore: true, onSelect: () => void (async () => {
      await run({ type: "structure", sheet, op: "freezeRows", at: 0, count: Math.min(20, selection.r - 1) });
      await run({ type: "structure", sheet, op: "freezeCols", at: 0, count: Math.min(10, selection.c - 1) });
    })() },
    { label: "Freeze top row", onSelect: () => structure("freezeRows", 0, 1) },
    { label: "Unfreeze", onSelect: () => { structure("freezeRows", 0, 0); structure("freezeCols", 0, 0); } },
    { label: "Duplicate sheet", separatorBefore: true, onSelect: () => void addSheet("duplicate") },
    { label: "Delete sheet", destructive: true, onSelect: () => void deleteSheet() },
  ];
  const contextItems: ContextMenuItem[] = [
    { id: "cut", label: "Cut", onSelect: () => void file.copy(range, true).catch(fail) },
    { id: "copy", label: "Copy", onSelect: () => void file.copy(range, false).catch(fail) },
    { id: "ir", label: `Insert ${plural(rowCount, "row")} above`, onSelect: () => structure("insertRows", box.r0, rowCount) },
    { id: "ic", label: `Insert ${plural(colCount, "column")} left`, onSelect: () => structure("insertCols", box.c0, colCount) },
    { id: "dr", label: `Delete ${plural(rowCount, "row")}`, destructive: true, onSelect: () => structure("deleteRows", box.r0, rowCount) },
    { id: "dc", label: `Delete ${plural(colCount, "column")}`, destructive: true, onSelect: () => structure("deleteCols", box.c0, colCount) },
    { id: "sa", label: "Sort A → Z", onSelect: () => void quickSort(true) },
    { id: "sz", label: "Sort Z → A", onSelect: () => void quickSort(false) },
    { id: "filter", label: current.filter ? "Remove filter" : "Filter", onSelect: () => void toggleFilter().catch(fail) },
    { id: "clear", label: "Clear contents",onSelect: () => void run({ type: "clear", range, what: "contents" }) },
    { id: "clearf", label: "Clear formatting", onSelect: () => void run({ type: "clear", range, what: "formats" }) },
  ];
  const address = box.r0 === box.r1 && box.c0 === box.c1 ? cellName(box.r0, box.c0)
    : box.r1 === MAX_ROW ? `${columnName(box.c0)}:${columnName(box.c1)}`
    : box.c1 === MAX_COL ? `${box.r0}:${box.r1}` : `${cellName(box.r0, box.c0)}:${cellName(box.r1, box.c1)}`;
  const number = (n: number) => n.toLocaleString(undefined, { maximumFractionDigits: 6 });

  return (
    <div className="book">
      <Toolbar
        style={active.cell?.s ?? null} canUndo={info.canUndo} canRedo={info.canRedo} fileItems={fileItems} sheetItems={sheetItems}
        onStyle={style}
        onBorder={kind => void run({ type: "border", range, kind })}
        onMerge={merge => void run({ type: "merge", range, merge })}
        onSort={a => void quickSort(a)} onCustomSort={() => void customSort()}
        filtering={!!current.filter} onFilter={() => void toggleFilter().catch(fail)}
        onUndo={() => void run({ type: "undo" })} onRedo={() => void run({ type: "redo" })}
      />
      <div className="formula-bar">
        <input
          className="name-box" aria-label="Cell address" key={address} defaultValue={address}
          onKeyDown={e => {
            if (e.key !== "Enter") return;
            const m = /^([A-Za-z]{1,3})(\d{1,7})$/.exec(e.currentTarget.value.trim());
            if (!m) return;
            const c = [...m[1]!.toUpperCase()].reduce((n, ch) => n * 26 + ch.charCodeAt(0) - 64, 0), r = +m[2]!;
            if (r >= 1 && r <= MAX_ROW && c <= MAX_COL) { setSelection({ r, c, er: r, ec: c }); grid.current?.focus(); }
          }}
        />
        <span className="fx">fx</span>
        <textarea
          className="formula" aria-label="Formula" spellCheck={false}
          rows={Math.min(5, (editing ? editing.value : active.content).split("\n").length)}
          value={editing ? editing.value : active.content}
          onFocus={() => { if (!editing) setEditing({ r: selection.r, c: selection.c, value: active.content, mode: "edit", from: "bar" }); }}
          onChange={e => setEditing({ r: editing?.r ?? selection.r, c: editing?.c ?? selection.c, value: e.target.value, mode: "edit", from: "bar" })}
          onKeyDown={e => {
            if (e.key === "Enter" && (e.shiftKey || e.altKey)) {
              e.preventDefault();
              const node = e.currentTarget;
              node.setRangeText("\n", node.selectionStart, node.selectionEnd, "end");
              setEditing({ r: editing?.r ?? selection.r, c: editing?.c ?? selection.c, value: node.value, mode: "edit", from: "bar" });
            } else if (e.key === "Enter") { e.preventDefault(); void commit([1, 0]); }
            else if (e.key === "Tab") { e.preventDefault(); void commit([0, 1]); }
            else if (e.key === "Escape") { setEditing(null); grid.current?.focus(); }
          }}
        />
      </div>
      {info.warnings.length > 0 && showWarnings && (
        <div className="banner" role="status">
          <span>This file has parts Sheaf can't keep: <b>{info.warnings.join(", ")}</b>. The original won't be overwritten unless you confirm.</span>
          <Button variant="ghost" size="sm" onClick={() => setShowWarnings(false)}>Dismiss</Button>
        </div>
      )}
      {findText !== null && (
        <form className="find" onSubmit={e => { e.preventDefault(); void findNext(findText).catch(fail); }}>
          <input autoFocus aria-label="Find" placeholder="Find on this sheet" value={findText} onChange={e => setFindText(e.target.value)}
            onKeyDown={e => { if (e.key === "Escape") { setFindText(null); grid.current?.focus(); } }} />
          <Button type="submit" size="sm">Next</Button>
          <Button type="button" variant="ghost" size="sm" aria-label="Close find" onClick={() => { setFindText(null); grid.current?.focus(); }}>✕</Button>
        </form>
      )}
      <div className="grid-area">
        <ContextMenu contextOnly label="Cell actions" items={contextItems.map(item => ({ ...item, onSelect: () => { item.onSelect?.(); setTimeout(() => grid.current?.focus(), 30); } }))}>
          <Grid
            ref={grid} api={file} sheet={sheet} layout={current} dataKey={dataKey} selection={selection} editing={editing}
            onSelect={setSelection} onEditing={setEditing} onCommit={move => void commit(move)} onEdit={e => void run(e)} onError={fail}
            onFilter={col => void openFilter(col).catch(fail)}
          />
        </ContextMenu>
      </div>
      <footer className="status">
        <div className="tabs" role="tablist" aria-label="Sheets">
          {sheets.filter(s => !s.hidden).map(s => (
            <button key={s.index} role="tab" aria-selected={s.index === sheet} className="tab"
              onClick={() => void commit().then(() => { setSheet(s.index); setSelection(HOME_CELL); grid.current?.focus(); })}
              onDoubleClick={() => renameSheet(s.index)}>{s.name}</button>
          ))}
          <button className="tab" aria-label="Add sheet" onClick={() => void addSheet("add")}>+</button>
        </div>
        <span className="message" role="status">{message}</span>
        {current.filter && current.filter.shown < current.filter.total && <span className="stats">{current.filter.shown} of {current.filter.total} rows</span>}
        {stats && stats.count > 0 && (
          <span className="stats">
            {stats.numbers > 0 && <>Sum {number(stats.sum)} · Average {number(stats.sum / stats.numbers)} · Min {number(stats.min!)} · Max {number(stats.max!)} · </>}
            Count {stats.count}
          </span>
        )}
      </footer>
      <ConfirmDialog question={question} />
      <PromptDialog prompt={prompt} onClose={() => setPrompt(null)} />
      <SortDialog request={sortRequest} onClose={() => setSortRequest(null)} />
      <FilterDialog
        request={filterRequest} onClose={() => setFilterRequest(null)} onSort={sortFiltered}
        onApply={(col, values) => {
          excluded.current.set(`${sheet}:${col}`, values);
          void run({ type: "filterColumn", sheet, col, excluded: values });
        }}
      />
      <OneDriveDialog
        mode={drive} defaultName={info.name} onClose={() => setDrive(null)}
        onOpenItem={item => file.driveOpen(item)}
        onSaveHere={async (folder, name) => { if (await saveDrive(folder, name)) setDrive(null); }}
        onLocalFolder={folder => {
          const mode = drive;
          setDrive(null);
          if (mode === "save") void pickAndSave(saveAsName(), folder).catch(fail);
          else void openDialog({ multiple: false, defaultPath: folder, filters: SPREADSHEETS }).then(p => { if (p) void openFile(p); });
        }}
      />
    </div>
  );
}
