import { visibleRow } from "./grid/geometry";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Button } from "@/registry/components/button/button";
import { ContextMenu, type ContextMenuItem } from "@/registry/components/context-menu/context-menu";
import { api, cellName, columnName, workbook, type Cell, type Convertible, type Edit, type Info, type Layout, type Matches, type SavedChart, type SaveResult, type Stats } from "./api";
import { bounds, Colored, Grid, ZOOMS, type Editing, type GridHandle, type Selection } from "./grid/Grid";
import { MAX_COL, MAX_ROW } from "./grid/geometry";
import { ConfirmDialog, OneDriveDialog, PromptDialog, SortDialog, type Choice, type Question, type SortRequest } from "./ui/Dialogs";
import { Toolbar } from "./ui/Toolbar";

const HOME_CELL: Selection = { r: 1, c: 1, er: 1, ec: 1 };
const TAB_COLORS = ["", "#c5221f", "#e8710a", "#f9ab00", "#188038", "#0f62e6", "#8430ce", "#5f6368"];
const xlsxName = (name: string) => name.replace(/\.[^.]*$/, "") + ".xlsx";

// The formats files::open_bytes reads.
const SPREADSHEETS = [{ name: "Spreadsheets", extensions: ["xlsx", "xlsm", "xltx", "xls", "xlsb", "ods", "csv", "tsv", "txt"] }];

import { ChartDialog } from "./ui/ChartDialog";
import { FindBar, type FindHandle } from "./ui/FindBar";
import { FormulaHelp, type HelpHandle } from "./ui/FormulaHelp";
import { ChartsPanel, ColumnPanel, ConvertPanel, Panel, RulesPanel } from "./ui/Panel";
import { PrintDialog } from "./ui/PrintDialog";
import { Start } from "./ui/Start";
import { useReorder } from "./ui/useReorder";
import { FilterChips } from "./ui/FilterChips";
import { ListPopup, type Spot } from "./ui/ListPopup";
import { FilterDialog, type FilterRequest } from "./ui/FilterDialog";

export interface View { sheet: number; selection: Selection }
export interface WorkbookHandle { menu(id: string): Promise<void>; commit(): Promise<void>; save(): Promise<boolean>; openFile(path: string): Promise<void>; refresh(note: string): Promise<void> }

interface Props {
  tab: number;
  view: View | undefined;
  onView(view: View): void;
  onInfo(info: Info): void;
  onReady(handle: WorkbookHandle): void;
  /** Shown at the end of the bottom bar. */
  notice?: React.ReactNode;
}

export default function Workbook({ tab, view, onView, onInfo, onReady, notice }: Props) {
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
  const [charting, setCharting] = useState<{ start: Partial<SavedChart> | null } | null>(null);
  const [charts, setCharts] = useState<SavedChart[]>([]);
  const [panel, setPanel] = useState<"column" | "convert" | "rules" | "charts" | null>(null);
  const [hints, setHints] = useState<Convertible[]>([]);
  const [fixing, setFixing] = useState<Convertible["range"] | null>(null);
  const later = useRef(new Set<string>());
  const [printing, setPrinting] = useState(false);
  const [start, setStart] = useState(true);
  const [coloring, setColoring] = useState<{ sheet: number; x: number; y: number } | null>(null);
  const [tabMenu, setTabMenu] = useState(0);
  const [zoom, setZoomState] = useState(() => Math.max(ZOOMS[0]!, Math.min(ZOOMS.at(-1)!, Number(localStorage.getItem("zoom")) || 1)));
  const [filterRequest, setFilterRequest] = useState<FilterRequest | null>(null);
  const [drive, setDrive] = useState<"open" | "save" | null>(null);
  const [finding, setFinding] = useState(false);
  const [replacing, setReplacing] = useState(false);
  const [found, setFound] = useState<{ cells: Matches["cells"]; at: [number, number, number] | null }>({ cells: [], at: null });
  const findBar = useRef<FindHandle>(null);
  const help = useRef<HelpHandle>(null);
  const list = useRef<HelpHandle>(null);
  const [listing, setListing] = useState<{ sheet: number; r: number; c: number; at: Spot; items: [string, string][] } | null>(null);
  const settleRules = useRef<() => Promise<void>>(null);
  const bar = useRef<HTMLTextAreaElement>(null);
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
  const marks = useMemo(() => new Set(found.cells.filter(([s]) => s === sheet).map(([, r, c]) => `${r},${c}`)), [found.cells, sheet]);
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
    return run({ type: "input", sheet: e.sheet, r: e.r, c: e.c, value: e.value });
  }

  useEffect(() => {
    file.info().then(setInfo, fail);
    api.recent().then(setRecent, fail);
    file.charts().then(list => { if (list?.length) setCharts(list); }, fail);
  }, []);

  useEffect(() => { if (info) { onView({ sheet, selection }); } }, [sheet, selection, !!info]);
  useEffect(() => { if (info) onInfo(info); }, [info]);

  // Undo can put sheets back in another order; stay on the one being looked at.
  const seen = useRef({ index: sheet, name: "" });
  useLayoutEffect(() => {
    const was = seen.current, now = sheets.findIndex(s => s.name === was.name && !s.hidden);
    if (was.index === sheet && now >= 0 && now !== sheet) { seen.current = { index: now, name: was.name }; setSheet(now); }
    else seen.current = { index: sheet, name: sheets[sheet]?.name ?? "" };
  }, [info, sheet]);
  useEffect(() => localStorage.setItem("zoom", String(zoom)), [zoom]);

  // Looks for text that could be dates or numbers once editing pauses.
  useEffect(() => {
    if (!info) return;
    let live = true;
    const timer = setTimeout(() => file.convertible(sheet).then(list => live && setHints(list), () => {}), 500);
    return () => { live = false; clearTimeout(timer); };
  }, [info?.revision, sheet]);

  // Agents must not move cells while one is being typed in.
  useEffect(() => {
    if (!editing) return;
    void file.setEditing(true);
    return () => { void file.setEditing(false); };
  }, [!!editing]);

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
    setFilterRequest({ col, values, title: header || `Column ${columnName(col)}`, excluded: current.filter.excluded[col] ?? [] });
  }

  async function openList() {
    if (listing) return setListing(null);
    const [r, c] = current?.merges.find(m => selection.r >= m[0] && selection.r <= m[2] && selection.c >= m[1] && selection.c <= m[3]) ?? [selection.r, selection.c];
    const items = await file.choices(sheet, r, c);
    setListing({ sheet, r, c, at: grid.current!.spot(r, c), items });
    grid.current?.focus();
  }
  useEffect(() => setListing(null), [dataKey, selection.r, selection.c, !!editing]);

  async function clearFilter(cols: number[]) {
    await commit();
    for (const col of cols) await run({ type: "filterColumn", sheet, col, excluded: [] });
  }

  async function paste(what?: "values" | "formats" | "swapped") {
    await commit();
    const text = await api.clipboardText();
    if (what) await run({ type: "pasteSpecial", range, text, what });
    else if (text) await run({ type: "paste", sheet, r: box.r0, c: box.c0, text });
  }

  async function openChart(start: Partial<SavedChart> | null = null) {
    await commit();
    setCharting({ start });
  }

  const storeCharts = async (list: SavedChart[]) => { setCharts(list); await file.setCharts(list); };
  const setZoom = (next: number) => setZoomState(Math.max(ZOOMS[0]!, Math.min(ZOOMS.at(-1)!, next)));

  async function goTo([to, r, c]: [number, number, number]) {
    if (to !== sheet) setSheet(to);
    setSelection({ r, c, er: r, ec: c });
  }

  async function goToText(text: string) {
    await commit();
    const { sheet: to, ...b } = await file.place(sheet, text);
    if (to !== sheet) setSheet(to);
    setSelection({ r: b.r0, c: b.c0, er: b.r1, ec: b.c1 });
    setMessage("");
    grid.current?.focus();
    // A range shows from its start, not its last cell.
    requestAnimationFrame(() => requestAnimationFrame(() => grid.current?.reveal(b.r0, b.c0)));
  }

  async function autoSum() {
    await commit();
    const cells = await file.autoSum(range);
    const one = cells[0];
    if (!one) return setMessage("There are no numbers above or to the left to add up.");
    if (cells.length > 1) {
      await run({ type: "inputs", cells });
      return setMessage(`Added ${cells.length} totals. ⌘Z to undo.`);
    }
    const [on, r, c, value] = one;
    if (on === sheet) setSelection({ r, c, er: r, ec: c });
    // Typed but not entered: the outline shows what it adds, Enter accepts and Esc drops it.
    setEditing({ sheet: on, r, c, value, mode: "enter", from: "cell" });
    setMessage("Press Enter to add the total, or Esc to cancel.");
  }

  async function openConvert(range: Convertible["range"]) {
    await commit();
    setFixing(range);
    setPanel("convert");
  }

  function find(replace: boolean) {
    setFinding(true);
    setReplacing(replace);
    findBar.current?.focus(replace);
  }

  const closePanel = () => { setPanel(null); grid.current?.focus(); };

  async function toggleFilter() {
    await commit();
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
      setMessage(result.lost?.length ? `Saved without ${result.lost.join(", ")}.` :/\.(csv|tsv)$/i.test(result.info!.name) ? "Saved. CSV keeps values only, not formulas or formatting." : "Saved");
      api.recent().then(setRecent, fail);
    }
  }

  /** Everything typed is entered and nothing is only being tried out. */
  const settled = async () => { await commit(); await settleRules.current?.(); };

  const lossText = (result: SaveResult) => `Trellis can't keep these parts of the original: ${(result.info ?? info)?.warnings.join(", ")}. Saving over it would remove them.${result.reason ? ` Why: ${result.reason}.` : ""}`;

  async function pickAndSave(name: string, directory?: string): Promise<boolean> {
    const base = directory ? `${directory}/${name}` : info?.path ? info.path.replace(/[^/]*$/, name) : name;
    const csv = /\.(csv|tsv)$/i.test(name);
    const xlsx = { name: "Excel workbook", extensions: ["xlsx"] };
    const delimited = [{ name: "CSV", extensions: ["csv"] }, { name: "Tab separated", extensions: ["tsv"] }];
    const path = await saveDialog({ defaultPath: base, filters: csv ? [...delimited, xlsx] : [xlsx, ...delimited] });
    if (!path) return false;
    let result = await file.save(path, sheet, false);
    if (result.status === "lossy") {
      if ((await ask("Replace the original?", lossText(result), [{ id: "cancel", label: "Cancel" }, { id: "replace", label: "Replace anyway", variant: "danger" }])) !== "replace") return false;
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
        const answer = await ask("Replace the OneDrive file?", lossText(result), [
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
    await settled();
    if (!info) return false;
    try {
      if (!as && info.onedrive) { setMessage("Uploading…"); return await saveDrive(null, null); }
      if (!as && info.path) {
        const result = await file.save(null, sheet, false);
        if (result.status === "lossy") {
          if (result.info) setInfo(result.info);
          return pickAndSave(xlsxName(info.name).replace(/\.xlsx$/, " copy.xlsx"));
        }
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

  async function addSheet(op: "add" | "duplicate", from = sheet) {
    await commit();
    await run({ type: "sheet", op, sheet: from, name: "" });
    setSheet(op === "add" ? sheets.length : from + 1);
    setSelection(HOME_CELL);
  }

  async function deleteSheet(index = sheet) {
    if (sheets.length < 2) return fail("A workbook needs at least one sheet.");
    const answer = await ask(`Delete “${sheets[index]!.name}”?`, "You can undo this.", [{ id: "cancel", label: "Cancel" }, { id: "delete", label: "Delete sheet", variant: "danger" }]);
    if (answer === "delete") { await run({ type: "sheet", op: "delete", sheet: index, name: "" }); if (index <= sheet) setSheet(Math.max(0, sheet - 1)); }
  }

  const renameSheet = (index: number) => setPrompt({ title: "Rename sheet", value: sheets[index]!.name, submit: name => void run({ type: "sheet", op: "rename", sheet: index, name }) });

  const listed = sheets.filter(s => !s.hidden);
  const reorder = useReorder(false, (from, to) => void (async () => {
    await commit();
    const name = sheets[sheet]!.name;
    await run({ type: "sheet", op: "move", sheet: listed[from]!.index, name: String(listed[to]!.index) });
    const next = await file.info();
    setSheet(Math.max(0, next.sheets.findIndex(s => s.name === name)));
  })().catch(fail));

  async function menu(id: string) {
    const field = document.activeElement instanceof HTMLInputElement || (document.activeElement instanceof HTMLTextAreaElement && !!editingRef.current);
    if (document.querySelector('[role="dialog"]') && !["undo", "redo", "selectAll", "pasteValues"].includes(id)) return;
    switch (id) {
      case "open": return openFile();
      case "save": return void save();
      case "saveAs": return void save(true);
      case "exportCsv": await settled(); return void pickAndSave(info!.name.replace(/\.[^.]*$/, ".csv")).catch(fail);
      case "odOpen": return setDrive("open");
      case "odSave": await settled(); return setDrive("save");
      case "undo": if (field) document.execCommand("undo"); else await run({ type: "undo" }); return;
      case "redo": if (field) document.execCommand("redo"); else await run({ type: "redo" }); return;
      case "selectAll":
        if (field) (document.activeElement as HTMLInputElement).select();
        else setSelection({ r: 1, c: 1, er: MAX_ROW, ec: MAX_COL });
        return;
      case "pasteValues":
        if (field) document.execCommand("insertText", false, await api.clipboardText());
        else if (!document.querySelector('[role="dialog"]')) await paste("values");
        return;
      case "pasteFormats": if (!field) await paste("formats"); return;
      case "pasteSwapped": if (!field) await paste("swapped"); return;
      case "find": return find(replacing);
      case "replace": return find(true);
      case "findNext": case "findPrev": if (finding) findBar.current?.step(id === "findNext" ? 1 : -1); else find(false); return;
      case "autoSum": return autoSum();
      case "column": await commit(); return setPanel(p => (p === "column" ? null : "column"));
      case "rules": await commit(); return setPanel(p => (p === "rules" ? null : "rules"));
      case "charts": return setPanel(p => (p === "charts" ? null : "charts"));
      case "convert": return openConvert(range);
      case "print": await settled(); return setPrinting(true);
      case "zoomIn": return setZoom(ZOOMS.find(z => z > zoom + 0.01) ?? zoom);
      case "zoomOut": return setZoom(ZOOMS.findLast(z => z < zoom - 0.01) ?? zoom);
      case "zoomReset": return setZoom(1);
      case "bold": return toggle("b");
      case "italic": return toggle("i");
      case "underline": return toggle("u");
      case "sortAsc": return quickSort(true);
      case "sortDesc": return quickSort(false);
      case "sortCustom": return customSort();
      case "filter": return toggleFilter().catch(fail);
      case "chart": return openChart();
    }
  }

  useEffect(() => {
    if (!coloring) return;
    const close = (e: PointerEvent) => { if (!(e.target as HTMLElement).closest(".tab-colors")) setColoring(null); };
    window.addEventListener("pointerdown", close, true);
    return () => window.removeEventListener("pointerdown", close, true);
  }, [coloring]);

  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      // ⌘+ needs Shift on most keyboards, which the ⌘= menu key does not match.
      if (e.metaKey && e.key === "+") { e.preventDefault(); void handlers.current.menu("zoomIn"); return; }
      if (e.metaKey || e.ctrlKey || e.key === "Tab" || e.key === "Enter" || e.key === " ") return;
      const focused = document.activeElement;
      // Clicking a button leaves nothing focused on macOS, so Esc has to reach the find bar and panel from here.
      if (e.key === "Escape" && focused === document.body && handlers.current.dismiss()) { e.preventDefault(); return; }
      if (focused === document.body || focused?.matches(".toolbar button, .toolbar select, .tab")) grid.current?.focus();
    };
    window.addEventListener("keydown", keys, true);
    return () => window.removeEventListener("keydown", keys, true);
  }, []);

  function dismiss() {
    if (document.querySelector('[role="dialog"], [role="menu"]')) return false;
    if (finding) setFinding(false);
    else if (panel) setPanel(null);
    else return false;
    grid.current?.focus();
    return true;
  }

  const handlers = useRef({ menu, commit: settled, save, openFile, dismiss });
  handlers.current = { menu, commit: settled, save, openFile, dismiss };

  useEffect(() => {
    if (!info) return;
    onReady({
      menu: id => handlers.current.menu(id),
      commit: () => handlers.current.commit(),
      save: () => handlers.current.save(),
      openFile: path => handlers.current.openFile(path),
      refresh: async note => { setInfo(await file.info()); setMessage(note); },
    });
  }, [!!info]);

  // While another sheet loads, the last one stays in place instead of the window going blank.
  const shown = current ?? layout?.value;
  if (!info || !shown) return <div className="loading" data-tauri-drag-region>{message || "Loading…"}</div>;

  const fileItems = [
    { label: "Open…", onSelect: () => void openFile() },
    { label: "Open from OneDrive…", onSelect: () => setDrive("open") },
    { label: "Save", separatorBefore: true, onSelect: () => void save() },
    { label: "Save As…", onSelect: () => void save(true) },
    { label: "Upload to OneDrive…", onSelect: () => void menu("odSave") },
    { label: "Print…", onSelect: () => void menu("print").catch(fail) },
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
    { id: "paste", label: "Paste", onSelect: () => void paste().catch(fail) },
    { id: "pastev", label: "Paste values only", onSelect: () => void paste("values").catch(fail) },
    { id: "pastef", label: "Paste formatting only", onSelect: () => void paste("formats").catch(fail) },
    { id: "pastes", label: "Paste with rows and columns swapped", onSelect: () => void paste("swapped").catch(fail) },
    { id: "ir", label: `Insert ${plural(rowCount, "row")} above`, onSelect: () => structure("insertRows", box.r0, rowCount) },
    { id: "ic", label: `Insert ${plural(colCount, "column")} left`, onSelect: () => structure("insertCols", box.c0, colCount) },
    { id: "dr", label: `Delete ${plural(rowCount, "row")}`, destructive: true, onSelect: () => structure("deleteRows", box.r0, rowCount) },
    { id: "dc", label: `Delete ${plural(colCount, "column")}`, destructive: true, onSelect: () => structure("deleteCols", box.c0, colCount) },
    { id: "sa", label: "Sort A → Z", onSelect: () => void quickSort(true) },
    { id: "sz", label: "Sort Z → A", onSelect: () => void quickSort(false) },
    { id: "filter", label: shown.filter ? "Remove filter" : "Filter", onSelect: () => void toggleFilter().catch(fail) },
    { id: "chart", label: "Chart…", onSelect: () => void openChart().catch(fail) },
    { id: "sum", label: "AutoSum", onSelect: () => void autoSum().catch(fail) },
    { id: "column", label: "Column summary", onSelect: () => setPanel("column") },
    { id: "rules", label: "Colour rules…", onSelect: () => setPanel("rules") },
    { id: "clear", label: "Clear contents", onSelect: () => void run({ type: "clear", range, what: "contents" }) },
    { id: "clearf", label: "Clear formatting", onSelect: () => void run({ type: "clear", range, what: "formats" }) },
  ];
  const address = box.r0 === box.r1 && box.c0 === box.c1 ? cellName(box.r0, box.c0)
    : box.r1 === MAX_ROW ? `${columnName(box.c0)}:${columnName(box.c1)}`
    : box.c1 === MAX_COL ? `${box.r0}:${box.r1}` : `${cellName(box.r0, box.c0)}:${cellName(box.r1, box.c1)}`;
  const copyText = (text: string) => void api.copyText(text).then(() => setMessage(`Copied ${text}`), fail);
  const menuSheet = sheets[tabMenu];
  const hiddenSheets = sheets.filter(s => s.hidden);
  const tabItems: ContextMenuItem[] = !menuSheet ? [] : [
    { id: "rename", label: "Rename…", onSelect: () => renameSheet(tabMenu) },
    { id: "duplicate", label: "Duplicate", onSelect: () => void addSheet("duplicate", tabMenu) },
    { id: "color", label: "Tab colour…", onSelect: () => {
      const tab = document.querySelector(`.tab[data-sheet="${tabMenu}"]`)!.getBoundingClientRect();
      setColoring({ sheet: tabMenu, x: Math.max(8, tab.left), y: window.innerHeight - tab.top + 6 });
    } },
    { id: "hide", label: "Hide", disabled: listed.length < 2, onSelect: () => void run({ type: "sheet", op: "hide", sheet: tabMenu, name: "" }) },
    ...hiddenSheets.slice(0, 8).map(s => ({ id: `show${s.index}`, label: `Show “${s.name}”`, onSelect: () => void run({ type: "sheet", op: "show", sheet: s.index, name: "" }) })),
    { id: "delete", label: "Delete", destructive: true, disabled: listed.length < 2, onSelect: () => void deleteSheet(tabMenu) },
  ];
  const number = (n: number) => n.toLocaleString(undefined, { maximumFractionDigits: 6 });

  return (
    <div className="book">
      <Toolbar
        style={active.cell?.s ?? null} canUndo={info.canUndo} canRedo={info.canRedo} fileItems={fileItems} sheetItems={sheetItems}
        onStyle={style}
        onBorder={kind => void run({ type: "border", range, kind })}
        onMerge={merge => void run({ type: "merge", range, merge })}
        onSort={a => void quickSort(a)} onCustomSort={() => void customSort()} onChart={() => void openChart().catch(fail)}
        filtering={!!shown.filter} onFilter={() => void toggleFilter().catch(fail)}
        onUndo={() => void run({ type: "undo" })} onRedo={() => void run({ type: "redo" })}
      />
      <div className="formula-bar">
        <input
          className="name-box" aria-label="Cell address" key={address} defaultValue={address} title="Go to a cell, range, sheet or name" onFocus={e => e.currentTarget.select()}
          onKeyDown={e => {
            const node = e.currentTarget;
            if (e.key === "Escape") { node.value = address; grid.current?.focus(); }
            if (e.key === "Enter" && node.value.trim()) void goToText(node.value).then(() => { node.value = address; }, e => { fail(e); node.select(); });
          }}
        />
        <span className="fx">fx</span>
        <div className="formula-box">
        {editing && <Colored className="formula paint" text={editing.value} />}
        <textarea
          ref={bar} className={editing?.value.startsWith("=") ? "formula clear" : "formula"} aria-label="Formula" spellCheck={false}
          rows={Math.min(5, (editing ? editing.value : active.content).split("\n").length)}
          value={editing ? editing.value : active.content}
          onFocus={() => { if (!editing) setEditing({ sheet, r: selection.r, c: selection.c, value: active.content, mode: "edit", from: "bar" }); }}
          onChange={e => setEditing({ sheet, r: editing?.r ?? selection.r, c: editing?.c ?? selection.c, value: e.target.value, mode: "edit", from: "bar" })}
          onKeyDown={e => {
            if (help.current?.key(e)) return;
            if (e.key === "Enter" && (e.shiftKey || e.altKey)) {
              e.preventDefault();
              const node = e.currentTarget;
              node.setRangeText("\n", node.selectionStart, node.selectionEnd, "end");
              setEditing({ sheet, r: editing?.r ?? selection.r, c: editing?.c ?? selection.c, value: node.value, mode: "edit", from: "bar" });
            } else if (e.key === "Enter") { e.preventDefault(); void commit([1, 0]); }
            else if (e.key === "Tab") { e.preventDefault(); void commit([0, 1]); }
            else if (e.key === "Escape") { setEditing(null); grid.current?.focus(); }
          }}
        />
        </div>
      </div>
      {info.recovered && (
        <div className="recovered" role="status">
          <span>Recovered unsaved changes.</span>
          <Button variant="ghost" size="sm" onClick={() => void file.keepRecovered().then(setInfo, fail)}>Keep</Button>
          <Button variant="ghost" size="sm" onClick={() => void file.discardRecovered().catch(fail)}>Discard</Button>
        </div>
      )}
      {info.notes.length > 0 && showWarnings && !info.warnings.length && (
        <div className="recovered" role="status"><span>{info.notes.join(" ")}</span><Button variant="ghost" size="sm" onClick={() => setShowWarnings(false)}>Dismiss</Button></div>
      )}
      {info.warnings.length > 0 && showWarnings && (
        <div className="banner" role="status">
          <span>This file has parts Trellis can't keep: <b>{info.warnings.join(", ")}</b>. The original won't be overwritten unless you confirm.</span>
          <Button variant="ghost" size="sm" onClick={() => setShowWarnings(false)}>Dismiss</Button>
        </div>
      )}
      {!!shown.filter?.chips.length && <FilterChips filter={shown.filter} onOpen={col => void openFilter(col).catch(fail)} onClear={cols => void clearFilter(cols)} />}
      <div className="middle">
      <div className="grid-area">
        <ContextMenu contextOnly label="Cell actions" items={contextItems.map(item => ({ ...item, onSelect: () => { item.onSelect?.(); setTimeout(() => { if (!document.activeElement?.closest(".panel, .find")) grid.current?.focus(); }, 30); } }))}>
          <Grid
            ref={grid} api={file} sheet={layout!.sheet} sheetName={sheets[layout!.sheet]?.name ?? ""} layout={shown} dataKey={dataKey} selection={selection} editing={editing}
            zoom={zoom} onZoom={setZoom} marks={marks} mark={found.at && found.at[0] === sheet ? `${found.at[1]},${found.at[2]}` : null}
            hints={hints.filter(h => h.range.sheet === sheet && !later.current.has(`${sheets[sheet]?.name}:${h.range.c0}`))}
            onHint={h => void openConvert(h.range)} onKey={e => (list.current ?? help.current)?.key(e) ?? false} onList={() => void openList().catch(fail)}
            onColumn={c => void commit().then(() => { setSelection({ r: 1, c, er: MAX_ROW, ec: c }); setPanel("column"); })}
            onSelect={setSelection} onEditing={setEditing} onCommit={move => void commit(move)} onEdit={e => void run(e)} onError={fail}
            onFilter={col => void openFilter(col).catch(fail)}
          />
        </ContextMenu>
        {finding && (
          <FindBar
            ref={findBar} file={file} sheet={sheet} at={selection} version={dataKey} replacing={replacing} onReplacing={setReplacing} onInfo={setInfo} onMessage={setMessage}
            onGo={cell => void goTo(cell)} onMarks={(cells, at) => setFound({ cells, at })} onClose={() => { setFinding(false); grid.current?.focus(); }}
          />
        )}
        {start && !info.path && !info.onedrive && !info.canUndo && !info.dirty && shown.rows <= 1 && shown.cols <= 1 && !active.content && (
          <Start recent={recent} leaving={!!editing} onOpen={path => void openFile(path)} onPick={() => void openFile()} onClose={() => { setStart(false); grid.current?.focus(); }} />
        )}
      </div>
      {panel === "column" && (
        <Panel title="Column summary" onClose={closePanel}>
          <ColumnPanel file={file} sheet={sheet} r={selection.er === MAX_ROW ? 1 : selection.r} c={selection.c} version={dataKey} onChart={start => void openChart(start)} onCopied={copyText} />
        </Panel>
      )}
      {panel === "convert" && fixing && (
        <Panel title="Text to dates or numbers" onClose={closePanel}>
          <ConvertPanel file={file} range={fixing} version={dataKey}
            onLater={() => { later.current.add(`${sheets[fixing.sheet]?.name}:${fixing.c0}`); closePanel(); }}
            onConvert={order => void run({ type: "convert", range: fixing, order }).then(() => { closePanel(); setMessage("Converted. ⌘Z to undo."); })} />
        </Panel>
      )}
      {panel === "rules" && (
        <Panel title="Colour rules" onClose={closePanel}>
          <RulesPanel key={sheet} settle={settleRules} file={file} sheet={sheet} range={range} address={address} version={dataKey} onInfo={setInfo} onError={fail} />
        </Panel>
      )}
      {panel === "charts" && (
        <Panel title="Charts" onClose={closePanel}>
          <ChartsPanel file={file} charts={charts} sheets={sheets} version={`${info.revision}.${info.view}`} onChange={list => void storeCharts(list).catch(fail)}
            onEdit={chart => void openChart(chart)} onAdd={() => void openChart()} onNote={setMessage} />
        </Panel>
      )}
      </div>
      {editing && <FormulaHelp key={`${editing.r},${editing.c}`} ref={help} value={editing.value} field={() => (editing.from === "cell" ? grid.current?.field() ?? null : bar.current)}
        onValue={value => { if (editingRef.current) setEditing({ ...editingRef.current, value }); }} />}
      {listing && listing.sheet === sheet && (
        <ListPopup ref={list} at={listing.at} items={listing.items} value={active.cell?.t ?? ""} onClose={() => setListing(null)}
          onPick={value => { setListing(null); void run({ type: "input", sheet: listing.sheet, r: listing.r, c: listing.c, value }); }} />
      )}
      <footer className="status">
        <div className="tabs-menu" onContextMenuCapture={e => { const at = (e.target as HTMLElement).closest<HTMLElement>("[data-sheet]")?.dataset.sheet; if (at) setTabMenu(+at); }}>
        <ContextMenu contextOnly label="Sheet actions" items={tabItems}>
        <div className="tabs" role="tablist" aria-label="Sheets">
          {listed.map((s, i) => (
            <button key={s.index} role="tab" aria-selected={s.index === sheet} className="tab" data-sheet={s.index} {...reorder.handlers(i)}
              style={{ ...reorder.style(i), ...(s.color ? { boxShadow: `inset 0 -3px ${s.color}` } : {}) }}
              onClick={() => { if (!reorder.dragged()) void commit().then(() => { if (s.index !== sheet) { setSheet(s.index); setSelection(HOME_CELL); } grid.current?.focus(); }); }}
              onDoubleClick={() => renameSheet(s.index)}>{s.name}</button>
          ))}
          <button className="tab" aria-label="Add sheet" onClick={() => void addSheet("add")}>+</button>
        </div>
        </ContextMenu>
        </div>
        <span className="message" role="status">{message}</span>
        {stats && stats.count > 0 && (
          <span className="stats">
            {([["Sum", stats.numbers ? stats.sum : null], ["Average", stats.numbers ? stats.sum / stats.numbers : null], ["Min", stats.min], ["Max", stats.max], ["Count", stats.count]] as const)
              .map(([label, n]) => n !== null && <button key={label} type="button" title="Click to copy" onClick={() => copyText(String(n))}>{label} <b>{number(n)}</b></button>)}
          </span>
        )}
        {zoom !== 1 && <button type="button" className="zoom" title="Back to 100% (⌘0)" onClick={() => setZoom(1)}>{Math.round(zoom * 100)}%</button>}
        {notice}
      </footer>
      {coloring && (
        <div className="tab-colors" role="dialog" aria-label="Tab colour" style={{ left: coloring.x, bottom: coloring.y }} onKeyDown={e => { if (e.key === "Escape") setColoring(null); }}>
          {TAB_COLORS.map((c, i) => <button key={c || "none"} type="button" autoFocus={!i} className="swatch" style={{ background: c || undefined }} aria-label={c || "No colour"} title={c ? undefined : "No colour"}
            onClick={() => { void run({ type: "sheet", op: "color", sheet: coloring.sheet, name: c }); setColoring(null); }}>{c ? "" : "✕"}</button>)}
        </div>
      )}
      <PrintDialog open={printing} file={file} layout={shown} sheet={sheet} name={info.name} sheetName={sheets[sheet]?.name ?? ""} onError={fail}
        selection={box.r0 === box.r1 && box.c0 === box.c1 ? null : range} onClose={() => { setPrinting(false); grid.current?.focus(); }} />
      <ConfirmDialog question={question} />
      <PromptDialog prompt={prompt} onClose={() => setPrompt(null)} />
      <SortDialog request={sortRequest} onClose={() => setSortRequest(null)} />
      <ChartDialog
        open={!!charting} start={charting?.start ?? null} sheets={sheets} file={file} at={{ sheet, r: selection.r, c: selection.c }} name={info.name} onClose={() => { setCharting(null); grid.current?.focus(); }}
        onKeep={async chart => {
          await storeCharts(charts.some(c => c.id === chart.id) ? charts.map(c => (c.id === chart.id ? chart : c)) : [...charts, chart]);
          setPanel("charts");
        }}
        onSummary={async name => {
          const next = await file.info();
          setInfo(next);
          setSheet(next.sheets.findIndex(s => s.name === name));
          setSelection(HOME_CELL);
          setMessage(`Added the sheet ${name}. ⌘Z to undo.`);
        }}
      />
      <FilterDialog
        request={filterRequest} onClose={() => setFilterRequest(null)} onSort={sortFiltered}
        onApply={(col, values) => {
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
