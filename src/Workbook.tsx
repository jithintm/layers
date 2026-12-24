import { visibleRow } from "./grid/geometry";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Button } from "@/registry/components/button/button";
import { ContextMenu, type ContextMenuItem } from "@/registry/components/context-menu/context-menu";
import { api, cellName, columnName, rangeName, workbook, type Cell, type CellLink, type Choice as ListChoice, type ChoiceList, type Name, type Range, type Convertible, type Edit, type Info, type Layout, type Matches, type SavedChart, type SaveResult, type Stats } from "./api";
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
import { choiceFor, ListPopup, matching, type Spot } from "./ui/ListPopup";
import { ChecksPanel, FigurePanel, NamesPanel, SubtotalsPanel, TrendsPanel } from "./ui/AddPanels";
import { LinkCard, NoteCard, Refusal, SuggestList } from "./ui/CellEditors";
import { PivotPanel } from "./ui/PivotPanel";
import { VersionsPanel } from "./ui/VersionsPanel";
import { groupsOf } from "./grid/draw";
import { FilterDialog, type FilterRequest } from "./ui/FilterDialog";

export interface View { sheet: number; selection: Selection }
export interface WorkbookHandle { menu(id: string): Promise<void>; commit(): Promise<boolean>; save(): Promise<boolean>; openFile(path: string): Promise<void>; refresh(note?: string): Promise<void> }
type PanelName = "column" | "convert" | "rules" | "charts" | "checks" | "names" | "trends" | "subtotals" | "figure" | "pivot" | "versions";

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
  const [panel, setPanel] = useState<PanelName | null>(null);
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
  const [listing, setListing] = useState<{ sheet: number; r: number; c: number; at: Spot; data: string; items: ListChoice[] } | null>(null);
  /** The list of the cell being typed in, or nothing when it has none. */
  const [choosing, setChoosing] = useState<(ChoiceList & { key: string }) | null>(null);
  /** Set by Esc: what is typed then goes in as it is. */
  const literal = useRef("");
  /** What was in the cell when typing began. */
  const began = useRef({ key: "", value: "" });
  const shut = useRef({ at: "", when: 0 });
  const [card, setCard] = useState<{ kind: "note" | "link"; r: number; c: number; at: Spot } | null>(null);
  const [painting, setPainting] = useState<{ from: Range; keep: boolean } | null>(null);
  /** Entries of the column that start with what is typed so far. */
  const [suggest, setSuggest] = useState<{ for: string; items: string[]; at: number; picked?: boolean } | null>(null);
  const typedBefore = useRef("");
  const [refusal, setRefusal] = useState<{ message: string; at: Spot } | null>(null);
  const entering = useRef<Promise<boolean>>(Promise.resolve(true));
  const [names, setNames] = useState<Name[]>([]);
  const [stale, setStale] = useState(false);
  const [trying, setTrying] = useState(false);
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
  const sheetRef = useRef(sheet);
  sheetRef.current = sheet;
  const marks = useMemo(() => new Set(found.cells.filter(([s]) => s === sheet).map(([, r, c]) => `${r},${c}`)), [found.cells, sheet]);
  const fail = (e: unknown) => setMessage(String(e));
  const ask = (title: string, description: string, choices: Choice[]) =>
    new Promise<string | null>(resolve => setQuestion({ title, description, choices, answer: id => { setQuestion(null); resolve(id); } }));

  async function run(edit: Edit): Promise<boolean> {
    try {
      setMessage("");
      setInfo(await file.edit(edit));
      if (!document.activeElement?.closest('input, textarea, [role="dialog"]')) grid.current?.focus();
      return true;
    } catch (e) { fail(e); return false; }
  }

  const offered = suggest && editing?.from === "cell" && suggest.for === editing.value ? suggest : null;
  /** What the entry becomes if the user stops typing here: the only match, or the one picked from the list. */
  const listKey = editing ? `${dataKey}:${editing.r},${editing.c}` : "";
  const choices = choosing?.key === listKey ? choosing : null;
  const sure = !!offered && (offered.at >= 0 ? !choices || choices.strict || !!offered.picked : offered.items.length === 1);
  const whole = sure ? offered!.items[Math.max(0, offered!.at)]! : "";
  const wholeRef = useRef({ for: "", text: "" });
  wholeRef.current = { for: offered?.for ?? "", text: whole };

  function suggestKey(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (!offered) return false;
    const to = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (to && (offered.items.length > 1 || choices)) { const n = offered.items.length; setSuggest({ ...offered, picked: true, at: choices && !choices.strict && !offered.picked ? (to > 0 ? 0 : n - 1) : offered.at < 0 && to < 0 ? n - 1 : (offered.at + to + n) % n }); }
    else if (e.key === "Escape" || (e.key === "Backspace" && whole && !choices)) { literal.current = editing!.value; setSuggest(null); }
    else if (e.key === "ArrowRight" && whole) { setEditing({ ...editingRef.current!, value: whole }); setSuggest(null); }
    else return false;
    e.preventDefault();
    return true;
  }

  /**
   * Enters what is being typed. False when it was not entered, and is open again.
   * The field closes at once, so what is typed next goes to the next cell; entries are checked one after another.
   */
  function commit(move?: [number, number]): Promise<boolean> {
    let e = editingRef.current;
    if (!e) return entering.current;
    const picked = wholeRef.current.text && wholeRef.current.for === e.value ? wholeRef.current.text : "";
    const hasList = e.sheet === sheet && !!current?.lists.some(b => e!.r >= b[0] && e!.r <= b[2] && e!.c >= b[1] && e!.c <= b[3]);
    const fits = hasList && !(literal.current && literal.current === e.value) ? { picked } : null;
    literal.current = "";
    if (picked && !hasList) e = { ...e, value: picked };
    const entry = e, { r, c } = e;
    const checked = !!e.value.trim() && (e.sheet !== sheet || !!current?.checked.some(b => r >= b[0] && r <= b[2] && c >= b[1] && c <= b[3]));
    closeEditor(e, move);
    const done = entering.current.then(() => enter(entry, checked, fits));
    entering.current = done;
    // Asked again later, there is nothing left that was refused.
    void done.then(() => { if (entering.current === done) entering.current = Promise.resolve(true); });
    return done;
  }

  async function enter(e: Editing, checked: boolean, fits: { picked: string } | null): Promise<boolean> {
    const { r, c } = e;
    // Looked up here, so typing faster than the list shows still finds the choice.
    if (fits && e.value.trim() && !e.value.startsWith("=")) {
      const found = await file.choices(e.sheet, r, c).catch(() => null);
      const choice = found && choiceFor(found, e.value, fits.picked);
      if (choice) e = { ...e, value: choice.input };
    }
    const again = () => {
      if (e.sheet !== sheetRef.current) setSheet(e.sheet);
      setSelection({ r, c, er: r, ec: c });
      editingRef.current = { ...e, mode: "edit" };
      setEditing(editingRef.current);
      setSuggest(null);
    };
    if (checked) {
      try {
        const { refused, info } = await file.tryInput(e.sheet, r, c, e.value);
        if (!refused) { setMessage(""); setInfo(info); return true; }
        const kept = !refused.hard && (await ask("Keep it anyway?", refused.message, [{ id: "edit", label: "Change it" }, { id: "keep", label: "Keep it", variant: "primary" }])) === "keep";
        if (!kept) {
          again();
          if (refused.hard) setTimeout(() => { if (grid.current) setRefusal({ message: refused.message, at: grid.current.spot(r, c) }); }, 60);
          return false;
        }
      } catch (x) { fail(x); again(); return false; }
    }
    return run({ type: "input", sheet: e.sheet, r, c, value: e.value });
  }

  function closeEditor(e: Editing, move?: [number, number]) {
    editingRef.current = null;
    setEditing(null);
    if (move) {
      const next = Math.max(1, Math.min(MAX_ROW, e.r + move[0]));
      const r = current ? visibleRow(current, next, move[0]) : next, c = Math.max(1, Math.min(MAX_COL, e.c + move[1]));
      setSelection({ r, c, er: r, ec: c });
    }
    grid.current?.focus();
  }

  // Looks for earlier entries that start the same. Only while text is being added at the end.
  useEffect(() => {
    const v = editing?.from === "cell" && editing.mode === "enter" ? editing.value : "";
    const grew = v.length > typedBefore.current.length;
    typedBefore.current = v;
    if (began.current.key !== listKey) began.current = { key: listKey, value: editing?.value ?? "" };
    if (choices && editing?.from === "cell") {
      const items = editing.value.startsWith("=") || (literal.current && literal.current === editing.value) ? [] : matching(choices.items, editing.value).map(k => k.text);
      if ((editing.mode === "enter" || editing.value !== began.current.value) && editing.value && items.length) setSuggest({ for: editing.value, items, at: choices.strict ? 0 : items.findIndex(t => t.toLowerCase() === editing.value.trim().toLowerCase()) });
      else setSuggest(null);
      return;
    }
    if (!v || !grew || v.startsWith("=") || v.includes("\n")) { setSuggest(null); return; }
    const starts = (t: string) => t.length > v.length && t.toLowerCase().startsWith(v.toLowerCase());
    setSuggest(s => { const items = s?.items.filter(starts) ?? []; return items.length ? { for: v, items, at: -1 } : null; });
    let live = true;
    file.completions(editing!.sheet, editing!.r, editing!.c, v).then(items => {
      const node = grid.current?.field();
      if (live && node && node.selectionStart === v.length) setSuggest(items.length ? { for: v, items: items.slice(0, 8), at: -1 } : null);
    }, () => {});
    return () => { live = false; };
  }, [editing?.value, !!editing, choices]);
  useEffect(() => { setRefusal(null); }, [editing?.value, !editing]);
  useEffect(() => { if (info) file.names().then(setNames, () => {}); }, [info?.revision]);
  useEffect(() => {
    setStale(false);
    if (!current?.pivot) return;
    let live = true;
    const timer = setTimeout(() => file.pivotStale(sheet).then(s => live && setStale(s), () => {}), 300);
    return () => { live = false; clearTimeout(timer); };
  }, [current]);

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

  // Agents must not move cells while one is being typed in, and nothing is saved by itself while it is or while colours are only tried out.
  useEffect(() => {
    if (!editing && !trying) return;
    void file.setEditing(true);
    return () => { void file.setEditing(false); };
  }, [!!editing || trying]);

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

  // A row that a filter or a group just hid cannot stay selected.
  useEffect(() => {
    if (current && current.heights[selection.r] === 0) {
      const r = current.filter?.r0 ?? visibleRow(current, selection.r, 1);
      setSelection({ r, c: selection.c, er: r, ec: selection.c });
    }
  }, [current]);

  async function openFilter(col: number) {
    if (!(await commit())) return;
    if (!current?.filter) return;
    const [values, header] = await Promise.all([file.filterValues(sheet, col), file.content(sheet, current.filter.r0, col)]);
    setFilterRequest({ col, values, title: header || `Column ${columnName(col)}`, excluded: current.filter.excluded[col] ?? [] });
  }

  async function openList(r0 = selection.r, c0 = selection.c) {
    const [r, c] = current?.merges.find(m => r0 >= m[0] && r0 <= m[2] && c0 >= m[1] && c0 <= m[3]) ?? [r0, c0];
    // The press on the arrow has already closed it.
    const again = shut.current.at === `${sheet}:${r},${c}` && Date.now() - shut.current.when < 250;
    shut.current.at = "";
    if (again) return;
    if (listing && listing.r === r && listing.c === c) return setListing(null);
    if (!(await commit())) return;
    if (selection.r !== r || selection.c !== c) setSelection({ r, c, er: r, ec: c });
    const { items } = await file.choices(sheet, r, c);
    setListing({ sheet, r, c, data: dataKey, at: grid.current!.spot(r, c), items });
    grid.current?.focus();
  }
  useEffect(() => setListing(l => (l && l.r === selection.r && l.c === selection.c && !editing && l.sheet === sheet && l.data === dataKey ? l : null)), [dataKey, selection.r, selection.c, !!editing]);
  useEffect(() => {
    if (!editing || editing.sheet !== sheet || !current?.lists.some(b => editing.r >= b[0] && editing.r <= b[2] && editing.c >= b[1] && editing.c <= b[3])) return;
    let live = true;
    file.choices(sheet, editing.r, editing.c).then(list => live && setChoosing({ ...list, key: listKey }), () => {});
    return () => { live = false; };
  }, [listKey]);

  async function clearFilter(cols: number[]) {
    if (!(await commit())) return;
    for (const col of cols) await run({ type: "filterColumn", sheet, col, excluded: [] });
  }

  async function paste(what?: "values" | "formats" | "swapped") {
    if (!(await commit())) return;
    const text = await api.clipboardText();
    if (what) await run({ type: "pasteSpecial", range, text, what });
    else if (text) await run({ type: "paste", sheet, r: box.r0, c: box.c0, text });
  }

  async function openChart(start: Partial<SavedChart> | null = null) {
    if (!(await commit())) return;
    setCharting({ start });
  }

  const storeCharts = async (list: SavedChart[]) => { setCharts(list); await file.setCharts(list); };
  const setZoom = (next: number) => setZoomState(Math.max(ZOOMS[0]!, Math.min(ZOOMS.at(-1)!, next)));

  async function goTo([to, r, c]: [number, number, number]) {
    if (to !== sheet) setSheet(to);
    setSelection({ r, c, er: r, ec: c });
  }

  async function goToText(text: string) {
    if (!(await commit())) return;
    const { sheet: to, ...b } = await file.place(sheet, text);
    if (to !== sheet) setSheet(to);
    setSelection({ r: b.r0, c: b.c0, er: b.r1, ec: b.c1 });
    setMessage("");
    grid.current?.focus();
    // A range shows from its start, not its last cell.
    requestAnimationFrame(() => requestAnimationFrame(() => grid.current?.reveal(b.r0, b.c0)));
  }

  async function autoSum(op = "sum") {
    if (!(await commit())) return;
    const cells = await file.autoSum(range, op);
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
    setMessage("Press Enter to add it, or Esc to cancel.");
  }

  async function openConvert(range: Convertible["range"]) {
    if (!(await commit())) return;
    setFixing(range);
    setPanel("convert");
  }

  /** An edit from a panel or card, and what to say once it worked. */
  async function edit(e: Edit, note?: string) {
    if (!(await commit()) || !(await run(e))) return false;
    if (note) setMessage(`${note} ⌘Z to undo.`);
    return true;
  }

  async function openCard(kind: "note" | "link", r0 = selection.r, c0 = selection.c) {
    if (!(await commit()) || !current) return;
    const [r, c] = current.merges.find(m => r0 >= m[0] && r0 <= m[2] && c0 >= m[1] && c0 <= m[3]) ?? [r0, c0];
    if (kind === "note" && current.comments.some(k => k.talk && k.r === r && k.c === c)) return setMessage("This conversation was made in Excel. Layers shows it but can't change it.");
    setCard({ kind, r, c, at: grid.current!.spot(r, c) });
  }

  const openLink = (link: CellLink) => void (link.inside ? goToText(link.to) : api.openLink(link.to)).catch(fail);

  async function openPanel(name: PanelName) {
    if (await commit()) setPanel(p => (p === name ? null : name));
  }

  function groupRows(out: boolean) {
    if (box.r1 === MAX_ROW) return setMessage("Select the rows to group first.");
    void edit({ type: "group", sheet, from: box.r0, to: box.r1, out }, out ? "Taken out of the group." : "Grouped. Use the arrow beside the row numbers to fold it.");
  }
  function foldAll(hide: boolean) {
    const rows = groupsOf(current?.levels ?? {}).filter(g => g.level === 1).map(g => [g.from, g.to] as [number, number]);
    if (!rows.length) return setMessage("There are no groups on this sheet.");
    void edit({ type: "fold", sheet, rows, hide });
  }

  async function startPaint(keep: boolean) {
    if (!(await commit())) return;
    if (painting && !keep) { setPainting(null); setMessage(""); return; }
    setPainting({ from: range, keep });
    setMessage(keep ? "Click or drag over cells to paint them. Esc to stop." : "Click or drag over the cells to give them this look.");
    grid.current?.focus();
  }
  function painted(onto: { r0: number; c0: number; r1: number; c1: number }) {
    if (!painting) return;
    const { from, keep } = painting;
    const one = onto.r0 === onto.r1 && onto.c0 === onto.c1;
    const to = one ? { r0: onto.r0, c0: onto.c0, r1: Math.min(MAX_ROW, onto.r0 + from.r1 - from.r0), c1: Math.min(MAX_COL, onto.c0 + from.c1 - from.c0) } : onto;
    if (!keep) { setPainting(null); setMessage(""); }
    void run({ type: "paint", from, to: { sheet, ...to } });
  }

  function find(replace: boolean) {
    setFinding(true);
    setReplacing(replace);
    findBar.current?.focus(replace);
  }

  const closePanel = () => { setPanel(null); grid.current?.focus(); };

  async function toggleFilter() {
    if (!(await commit())) return;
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
  const settled = async () => { const entered = await commit(); await settleRules.current?.(); return entered; };

  const lossText = (result: SaveResult) => `Layers can't keep these parts of the original: ${(result.info ?? info)?.warnings.join(", ")}. Saving over it would remove them.${result.reason ? ` Why: ${result.reason}.` : ""}`;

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
    if (!(await settled()) || !info) return false;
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
      if (chosen && (await commit())) await file.open(chosen);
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
    if (!(await commit())) return;
    const t = await sortTarget();
    if (t) await run({ type: "sort", range: t.range, keys: [{ column: t.key, ascending }], header: t.header });
  }

  async function customSort() {
    if (!(await commit())) return;
    const t = await sortTarget();
    if (!t) return;
    setSortRequest({ c0: t.range.c0, c1: t.range.c1, initial: t.key, header: t.header, headerNames: t.names,
      apply: (keys: { column: number; ascending: boolean }[], header: boolean) => void run({ type: "sort", range: t.range, keys, header }) });
  }

  const style = (path: string, value: string) => void commit().then(ok => ok && run({ type: "style", range, path, value }));
  const structure = (op: string, at: number, count: number) => void commit().then(ok => ok && run({ type: "structure", sheet, op, at, count }));
  const toggle = (key: "b" | "i" | "u") => style(`font.${key}`, String(!active.cell?.s.font[key]));
  const rowCount = Math.min(1000, box.r1 - box.r0 + 1), colCount = Math.min(1000, box.c1 - box.c0 + 1);
  const plural = (n: number, word: string) => (n === 1 ? word : `${n} ${word}s`);

  async function addSheet(op: "add" | "duplicate", from = sheet) {
    if (!(await commit())) return;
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
    if (!(await commit())) return;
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
      case "exportCsv": if (!(await settled())) return; return void pickAndSave(info!.name.replace(/\.[^.]*$/, ".csv")).catch(fail);
      case "odOpen": return setDrive("open");
      case "odSave": if (!(await settled())) return; return setDrive("save");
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
      case "average": case "count": case "min": case "max": return autoSum(id);
      case "comment": return openCard("note");
      case "link": return openCard("link");
      case "painter": return startPaint(false);
      case "checks": case "names": case "trends": case "subtotals": case "figure": case "pivot": case "versions": return openPanel(id);
      case "group": return groupRows(false);
      case "ungroup": return groupRows(true);
      case "foldAll": return foldAll(true);
      case "openAll": return foldAll(false);
      case "column": if (!(await commit())) return; return setPanel(p => (p === "column" ? null : "column"));
      case "rules": if (!(await commit())) return; return setPanel(p => (p === "rules" ? null : "rules"));
      case "charts": return setPanel(p => (p === "charts" ? null : "charts"));
      case "convert": return openConvert(range);
      case "print": if (!(await settled())) return; return setPrinting(true);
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
    if (painting) { setPainting(null); setMessage(""); }
    else if (finding) setFinding(false);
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
      refresh: async note => { setInfo(await file.info()); if (note !== undefined) setMessage(note); },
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
    { id: "note", label: shown.comments.some(k => k.r === selection.r && k.c === selection.c) ? "Edit comment…" : "Add comment…", onSelect: () => void openCard("note") },
    { id: "link", label: shown.links.some(k => k.r === selection.r && k.c === selection.c) ? "Edit link…" : "Add link…", onSelect: () => void openCard("link") },
    { id: "checks", label: "Dropdown list…", onSelect: () => void openPanel("checks") },
    { id: "group", label: `Group ${plural(rowCount, "row")}`, onSelect: () => groupRows(false) },
    { id: "clear", label: "Clear contents", onSelect: () => void run({ type: "clear", range, what: "contents" }) },
    { id: "clearf", label: "Clear formatting", onSelect: () => void run({ type: "clear", range, what: "formats" }) },
  ];
  const insertItems = [
    { label: "Summary table…", onSelect: () => void openPanel("pivot") },
    { label: "Subtotals…", onSelect: () => void openPanel("subtotals") },
    { label: "Chart from a table…", separatorBefore: true, onSelect: () => void openChart().catch(fail) },
    { label: "Chart on the sheet…", onSelect: () => void openPanel("figure") },
    { label: "Trend lines in cells…", onSelect: () => void openPanel("trends") },
    { label: "Dropdown list…", separatorBefore: true, onSelect: () => void openPanel("checks") },
    { label: "Comment…", onSelect: () => void openCard("note") },
    { label: "Link…", onSelect: () => void openCard("link") },
    { label: "Names…", onSelect: () => void openPanel("names") },
    { label: "Group rows", separatorBefore: true, onSelect: () => groupRows(false) },
    { label: "Ungroup rows", onSelect: () => groupRows(true) },
  ];
  const others = [
    ...names.filter(n => n.scope === null || n.scope === editing?.sheet).map(n => ({ label: n.name, insert: n.name, about: n.refers.replaceAll("$", "") })),
    ...sheets.filter(s => s.index !== editing?.sheet).map(s => ({ label: s.name, insert: rangeName({ sheet: s.index, r0: 1, c0: 1, r1: 1, c1: 1 }, sheets, -1).replace(/A1$/, ""), about: "Another sheet" })),
  ];
  const panelProps = { file, range, sheets, version: dataKey, onEdit: edit };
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
        onSort={a => void quickSort(a)} onCustomSort={() => void customSort()}
        filtering={!!shown.filter} onFilter={() => void toggleFilter().catch(fail)}
        painting={!!painting} onPaint={keep => void startPaint(keep)} onSum={op => void autoSum(op).catch(fail)} insertItems={insertItems}
        onUndo={() => void run({ type: "undo" })} onRedo={() => void run({ type: "redo" })}
      />
      <div className="formula-bar">
        <input
          className="name-box" aria-label="Cell address" key={address} defaultValue={address} title="Go to a cell, range, sheet or name" onFocus={e => e.currentTarget.select()}
          onKeyDown={e => {
            const node = e.currentTarget;
            if (e.key === "Escape") { node.value = address; grid.current?.focus(); }
            if (e.key === "Enter" && node.value.trim()) {
              const text = node.value.trim();
              void goToText(text).catch(async e => {
                // A word that is nowhere yet names the selected cells, as in Excel.
                if (!/^[\p{L}_][\p{L}\p{N}_.]*$/u.test(text)) throw e;
                if (!(await edit({ type: "name", old: null, name: text, refers: rangeName(range, sheets, -1) }, `Named ${address} “${text}”.`))) node.select();
              }).then(() => { node.value = address; }, e => { fail(e); node.select(); });
            }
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
          <span>This file has parts Layers can't keep: <b>{info.warnings.join(", ")}</b>. The original won't be overwritten unless you confirm.</span>
          <Button variant="ghost" size="sm" onClick={() => setShowWarnings(false)}>Dismiss</Button>
        </div>
      )}
      {stale && shown.pivot && (
        <div className="recovered" role="status"><span>The table behind this summary changed.</span>
          <Button variant="ghost" size="sm" onClick={() => void edit({ type: "pivot", sheet, source: null, pivot: shown.pivot! }, "Refreshed.")}>Refresh</Button></div>
      )}
      {!!shown.filter?.chips.length && <FilterChips filter={shown.filter} onOpen={col => void openFilter(col).catch(fail)} onClear={cols => void clearFilter(cols)} />}
      <div className="middle">
      <div className="grid-area">
        <ContextMenu contextOnly label="Cell actions" items={contextItems.map(item => ({ ...item, onSelect: () => { item.onSelect?.(); setTimeout(() => { if (!document.activeElement?.closest(".panel, .find")) grid.current?.focus(); }, 30); } }))}>
          <Grid
            ref={grid} api={file} sheet={layout!.sheet} sheetName={sheets[layout!.sheet]?.name ?? ""} layout={shown} dataKey={dataKey} selection={selection} editing={editing}
            zoom={zoom} onZoom={setZoom} marks={marks} mark={found.at && found.at[0] === sheet ? `${found.at[1]},${found.at[2]}` : null}
            hints={hints.filter(h => h.range.sheet === sheet && !later.current.has(`${sheets[sheet]?.name}:${h.range.c0}`))}
            onHint={h => void openConvert(h.range)} ghost={editing && whole.toLowerCase().startsWith(editing.value.toLowerCase()) ? whole : ""} painting={!!painting} onPainted={painted} onNote={(r, c) => void openCard("note", r, c)} onLink={openLink}
            onKey={e => {
              if (!editing && painting && e.key === "Escape") { e.preventDefault(); setPainting(null); setMessage(""); return true; }
              return suggestKey(e) || ((list.current ?? help.current)?.key(e) ?? false);
            }} onList={(r, c) => void openList(r, c).catch(fail)}
            onColumn={c => void commit().then(ok => { if (!ok) return; setSelection({ r: 1, c, er: MAX_ROW, ec: c }); setPanel("column"); })}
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
          <RulesPanel key={sheet} onTrying={setTrying} settle={settleRules} file={file} sheet={sheet} range={range} address={address} version={dataKey} onInfo={setInfo} onError={fail} />
        </Panel>
      )}
      {panel === "charts" && (
        <Panel title="Charts" onClose={closePanel}>
          <ChartsPanel file={file} charts={charts} sheets={sheets} version={`${info.revision}.${info.view}`} onChange={list => void storeCharts(list).catch(fail)}
            onEdit={chart => void openChart(chart)} onAdd={() => void openChart()} onNote={setMessage} />
        </Panel>
      )}
      {panel === "checks" && <Panel title="Dropdown list and rules" onClose={closePanel}><ChecksPanel key={sheet} {...panelProps} /></Panel>}
      {panel === "names" && <Panel title="Names" onClose={closePanel}><NamesPanel {...panelProps} onGo={r => { if (r.sheet !== sheet) setSheet(r.sheet); setSelection({ r: r.r0, c: r.c0, er: r.r1, ec: r.c1 }); }} /></Panel>}
      {panel === "trends" && <Panel title="Trend lines in cells" onClose={closePanel}><TrendsPanel key={sheet} {...panelProps} layout={shown} /></Panel>}
      {panel === "subtotals" && <Panel title="Subtotals" onClose={closePanel}><SubtotalsPanel key={sheet} {...panelProps} onClose={closePanel} /></Panel>}
      {panel === "figure" && <Panel title="Chart on the sheet" onClose={closePanel}><FigurePanel key={sheet} {...panelProps} onEdit={async (asked, note) => {
        // Clear of everything else on the sheet.
        const e = asked.type === "addFigure" ? { ...asked, c: Math.max(asked.c, shown.cols + 2) } : asked;
        if (!(await edit(e, note))) return false;
        // Beside a wide table it would be out of sight.
        if (e.type === "addFigure") setTimeout(() => grid.current?.reveal(e.r + 10, e.c + 5), 300);
        return true;
      }} onClose={closePanel} /></Panel>}
      {panel === "pivot" && (
        <Panel title="Summary table" onClose={closePanel}>
          <PivotPanel key={sheet} file={file} sheet={sheet} at={selection} pivot={current?.pivot ?? null} version={String(info.revision)}
            onEdit={async e => {
              const made = e.type === "pivot" && e.sheet === null, at = sheets.length;
              if (!(await edit(e))) return false;
              if (made) { setSheet(at); setSelection(HOME_CELL); setMessage("Added a sheet with the summary. ⌘Z to undo."); }
              return true;
            }} />
        </Panel>
      )}
      {panel === "versions" && <Panel title="Earlier versions" onClose={closePanel}><VersionsPanel file={file} path={info.path} version={`${info.dirty}${info.revision}`} onError={fail} /></Panel>}
      </div>
      {card?.kind === "note" && <NoteCard key={`${card.r},${card.c}`} at={card.at} text={shown.comments.find(k => k.r === card.r && k.c === card.c)?.body ?? ""}
        onSave={text => void edit({ type: "note", sheet, r: card.r, c: card.c, text })} onClose={() => { setCard(null); grid.current?.focus(); }} />}
      {card?.kind === "link" && (() => {
        const link = shown.links.find(k => k.r === card.r && k.c === card.c);
        return <LinkCard key={`${card.r},${card.c}`} at={card.at} to={link ? (link.inside ? `#${link.to}` : link.to) : ""} text={active.cell?.t ?? ""} onClose={() => { setCard(null); grid.current?.focus(); }}
          onSave={(to, text) => edit({ type: "link", sheet, r: card.r, c: card.c, to, text: text !== (active.cell?.t ?? "") ? text : null }, "⌘-click the cell to open the link.")}
          onRemove={link ? () => void edit({ type: "unlink", range: { sheet, r0: card.r, c0: card.c, r1: card.r, c1: card.c } }, "Link removed.") : undefined} />;
      })()}
      {offered && editing && (choices || offered.items.length > 1) && <SuggestList at={grid.current!.spot(editing.r, editing.c)} items={offered.items} active={offered.at} choices={choices?.items}
        onPick={value => { wholeRef.current = { for: value, text: value }; setSuggest(null); const e = { ...editing, value }; editingRef.current = e; setEditing(e); void commit([1, 0]); }} />}
      {refusal && editing && <Refusal at={refusal.at} text={refusal.message} />}
      {editing && <FormulaHelp others={others} key={`${editing.r},${editing.c}`} ref={help} value={editing.value} field={() => (editing.from === "cell" ? grid.current?.field() ?? null : bar.current)}
        onValue={value => { if (editingRef.current) setEditing({ ...editingRef.current, value }); }} />}
      {listing && listing.sheet === sheet && (
        <ListPopup ref={list} at={listing.at} items={listing.items} value={active.cell?.t ?? ""} onClose={() => { shut.current = { at: `${listing.sheet}:${listing.r},${listing.c}`, when: Date.now() }; setListing(null); }}
          onPick={value => { setListing(null); void run({ type: "input", sheet: listing.sheet, r: listing.r, c: listing.c, value }); }} />
      )}
      <footer className="status">
        <div className="tabs-menu" onContextMenuCapture={e => { const at = (e.target as HTMLElement).closest<HTMLElement>("[data-sheet]")?.dataset.sheet; if (at) setTabMenu(+at); }}>
        <ContextMenu contextOnly label="Sheet actions" items={tabItems}>
        <div className="tabs" role="tablist" aria-label="Sheets">
          {listed.map((s, i) => (
            <button key={s.index} role="tab" aria-selected={s.index === sheet} className="tab" data-sheet={s.index} {...reorder.handlers(i)}
              style={{ ...reorder.style(i), ...(s.color ? { boxShadow: `inset 0 -3px ${s.color}` } : {}) }}
              onClick={() => { if (!reorder.dragged()) void commit().then(ok => { if (!ok) return; if (s.index !== sheet) { setSheet(s.index); setSelection(HOME_CELL); } grid.current?.focus(); }); }}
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
