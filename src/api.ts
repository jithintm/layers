import { invoke } from "@tauri-apps/api/core";

export interface Range { sheet: number; r0: number; c0: number; r1: number; c1: number }
export interface SheetInfo { index: number; name: string; hidden: boolean; color: string }
export interface Info {
  name: string; path: string | null; onedrive: boolean; dirty: boolean; revision: number; view: number;
  canUndo: boolean; canRedo: boolean; sheets: SheetInfo[]; warnings: string[]; notes: string[]; saveInPlace: boolean; recovered: boolean;
}
export interface Layout {
  rows: number; cols: number; defaultWidth: number; defaultHeight: number;
  widths: Record<string, number>; heights: Record<string, number>;
  frozenRows: number; frozenCols: number; merges: [number, number, number, number][];
  filter: FilterView | null;
  comments: { r: number; c: number; text: string; body: string; talk: boolean }[];
  /** Cells with a dropdown list: top, left, bottom, right. */
  lists: [number, number, number, number][];
  /** Cells with any rule about what may be typed. */
  checked: [number, number, number, number][];
  /** How deep each grouped row is. */
  levels: Record<string, number>;
  sparks: Spark[];
  figures: Figure[];
  pivot: Pivot | null;
  links: CellLink[];
}
export interface Spark { r: number; c: number; kind: "line" | "column" | "winLoss"; color: string | null; values: (number | null)[]; source: string }
export interface CellLink { r: number; c: number; to: string; inside: boolean; fixed: boolean }
export interface FigureSeries { name: string; categories: (string | number | null)[]; values: (number | null)[]; color: string; kind: string }
export interface Figure {
  /** Made in Excel: shown where it is, never moved. */
  kept: boolean;
  chart: {
    id: string; title: string; kind: string; unsupported: string | null; series: FigureSeries[]; barDir: string; barGrouping: string;
    anchor: { from: { row: number; col: number; dx: number; dy: number }; width: number; height: number };
  };
}
export interface PivotField { name: string; period: string | null }
export interface Pivot { source: string; rows: PivotField[]; cols: PivotField[]; values: { op: string; name: string }[]; filters: { name: string; values: string[] }[]; plain: boolean; area: string }
export interface PivotSource { range: Range; name: string; rows: number; columns: { name: string; kind: "number" | "date" | "text" }[] }
export interface Check { kind: string; operator: string; a: string; b: string; strict: boolean; message: string; on?: string; colors?: Tint[] }
/** The colours a cell has while it holds a choice. */
export interface Tint { choice: string; fill: string; ink: string }
export interface Choice { text: string; input: string; fill: string | null; ink: string | null }
export interface ChoiceList { items: Choice[]; strict: boolean }
export interface Name { name: string; scope: number | null; refers: string; range: Range | null; sheet: string | null }
export interface Version { id: string; when: number; size: number }
export interface FilterView { r0: number; c0: number; r1: number; c1: number; active: number[]; excluded: Record<string, string[]>; total: number; shown: number; chips: { col: number; title: string; values: string[]; shown: number; of: number }[] }
export interface FilterValue { value: string; count: number; shown: boolean }
export interface Style {
  num_fmt: string;
  font: { b?: boolean; i?: boolean; u?: boolean; strike?: boolean; sz: number; color?: string };
  fill: { color?: string };
  border: Partial<Record<"left" | "right" | "top" | "bottom", { style: string; color?: string }>>;
  bar?: { color: string; value: number; axis: number };
  alignment?: { horizontal?: string; vertical?: string; wrap_text?: boolean };
}
export interface Cell { r: number; c: number; t: string; k: "empty" | "number" | "bool" | "error" | "text"; s: Style }
export interface Stats { count: number; numbers: number; sum: number; min: number | null; max: number | null }
export interface DriveItem { id: string; name: string; folder: boolean; size: number; etag: string; modified: string }
export interface SaveResult { status: "saved" | "exported" | "needsPath" | "lossy"; info?: Info; reason?: string; lost?: string[] }

export type Edit =
  | { type: "input"; sheet: number; r: number; c: number; value: string }
  | { type: "clear"; range: Range; what: "contents" | "formats" | "all" }
  | { type: "style"; range: Range; path: string; value: string }
  | { type: "border"; range: Range; kind: string }
  | { type: "structure"; sheet: number; op: string; at: number; count: number }
  | { type: "resize"; sheet: number; column: boolean; from: number; to: number; size: number }
  | { type: "merge"; range: Range; merge: boolean }
  | { type: "fill"; source: Range; toRow: number; toCol: number }
  | { type: "sheet"; op: string; sheet: number; name: string }
  | { type: "sort"; range: Range; keys: { column: number; ascending: boolean }[]; header: boolean }
  | { type: "paste"; sheet: number; r: number; c: number; text: string }
  | { type: "pasteSpecial"; range: Range; text: string; what: "values" | "formats" | "swapped" }
  | { type: "filter"; range: Range }
  | { type: "filterColumn"; sheet: number; col: number; excluded: string[] }
  | { type: "inputs"; cells: [number, number, number, string][] }
  | { type: "convert"; range: Range; order: string | null }
  | { type: "rule"; range: Range; rule: object }
  | { type: "deleteRule"; sheet: number; index: number }
  | { type: "note"; sheet: number; r: number; c: number; text: string }
  | { type: "check"; range: Range; check: Check | null }
  | { type: "sparks"; range: Range; source: Range; kind: string; color: string }
  | { type: "clearSparks"; range: Range }
  | { type: "group"; sheet: number; from: number; to: number; out: boolean }
  | { type: "fold"; sheet: number; rows: [number, number][]; hide: boolean }
  | { type: "subtotals"; range: Range; by: number; op: string; columns: number[] }
  | { type: "name"; old: [string, number | null] | null; name: string; refers: string }
  | { type: "link"; sheet: number; r: number; c: number; to: string; text: string | null }
  | { type: "unlink"; range: Range }
  | { type: "paint"; from: Range; to: Range }
  | { type: "pivot"; sheet: number | null; source: Range | null; pivot: Pivot }
  | { type: "addFigure"; sheet: number; r: number; c: number; kind: string; title: string; data: Range }
  | { type: "moveFigure"; sheet: number; id: string; r: number; c: number }
  | { type: "removeFigure"; sheet: number; id: string }
  | { type: "undo" }
  | { type: "redo" };

let chain: Promise<unknown> = Promise.resolve();
export function queued<T>(task: () => Promise<T>): Promise<T> {
  const next = chain.then(task, task);
  chain = next.catch(() => {});
  return next;
}

export interface ChartTable { range: Range; name: string; rows: number; columns: { name: string; kind: "number" | "date" | "text" }[] }
export interface ChartSpec { tables: [Range, string][]; groupBy: string | null; period: string | null; op: string; column: string | null }
export interface ChartData { rows: { label: string; value: number | null }[]; groups: number; matched: number; skipped: number; hidden: boolean }

export interface SavedChart {
  id: string; title: string | null; kind: string; op: string; groupBy: string | null; period: string | null; column: string | null;
  tables: { sheet: string; name: string; r0: number; c0: number }[];
}
export interface Summary {
  range: Range; name: string; table: boolean; kind: "number" | "date" | "text"; rows: number; filled: number; blanks: number; hidden: number;
  numbers: number; sum: number; average: number | null; min: string | null; max: string | null; distinct: number; repeated: number;
  top: { value: string; count: number }[];
}
export interface Convertible { header: number; range: Range; kind: "date" | "number" }
export interface Conversion { kind: "date" | "number"; order: "dmy" | "mdy" | "ymd" | null; ambiguous: boolean; text: number; found: number; samples: [string, string][]; left: number }
export interface Rule { index: number; range: string; cf_rule: { type: string; [key: string]: unknown }; priority: number }
export interface Matches { cells: [number, number, number][]; total: number }

export interface Tab { id: number; name: string; path: string | null; dirty: boolean; onedrive: boolean }
export interface QuickFile { path: string; name: string; folder: string; recent: boolean; sheet: boolean }
export interface TabList { tabs: Tab[]; active: number }

export const api = {
  tabs: () => queued(() => invoke<TabList>("tabs")),
  newTab: () => queued(() => invoke<number>("new_tab")),
  selectTab: (tab: number) => queued(() => invoke<void>("select_tab", { tab })),
  closeTab: (tab: number) => queued(() => invoke<TabList>("close_tab", { tab })),
  moveTab: (tab: number, to: number) => queued(() => invoke<TabList>("move_tab", { tab, to })),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  clipboardText: () => invoke<string>("clipboard_text"),
  theme: () => invoke<string>("theme"),
  setTheme: (name: string) => invoke<void>("set_theme", { name }),
  appIcon: () => invoke<string>("app_icon"),
  setAppIcon: (name: string) => invoke<void>("set_app_icon", { name }),
  updateInstalled: () => invoke<boolean>("update_installed"),
  checkUpdate: () => invoke<{ current: string; newer: string | null }>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  restart: () => invoke<void>("restart"),
  autosave: () => invoke<boolean>("autosave"),
  setAutosave: (on: boolean) => invoke<void>("set_autosave", { on }),
  openLink: (to: string) => invoke<void>("open_link", { to }),
  print: () => invoke<void>("print"),
  recent: () => invoke<string[]>("recent"),
  quickFiles: () => invoke<QuickFile[]>("quick_files"),
  searchFiles: (query: string) => invoke<QuickFile[]>("search_files", { query }),
  copyImage: (data: string) => invoke<void>("copy_image", { data }),
  saveImage: (path: string, data: string) => invoke<void>("save_image", { path, data }),
  pictureDone: (id: number, done: { data?: string; range?: Range; whole?: Range; error?: string }) => invoke<void>("picture_done", { id, ...done }),
  openExternal: (path: string) => invoke<void>("open_external", { path }),
  drive: {
    status: () => invoke<{ clientId: string; signedIn: boolean; folder: string | null }>("onedrive_status"),
    setClient: (clientId: string) => invoke<void>("onedrive_set_client", { clientId }),
    signIn: () => invoke<void>("onedrive_sign_in"),
    signOut: () => invoke<void>("onedrive_sign_out"),
    list: (folder: string | null) => invoke<DriveItem[]>("onedrive_list", { folder }),
  },
};

export function workbook(tab: number) {
  const call = <T>(command: string, args: object = {}) => queued(() => invoke<T>(command, { tab, ...args }));
  return {
    info: () => call<Info>("info"),
    setEditing: (editing: boolean) => call<void>("set_editing", { editing }),
    layout: (sheet: number) => call<Layout>("layout", { sheet }),
    cells: (range: Range) => invoke<Cell[]>("cells", { tab, range }),
    content: (sheet: number, r: number, c: number) => call<string>("content", { sheet, r, c }),
    choices: (sheet: number, r: number, c: number) => call<ChoiceList>("choices", { sheet, r, c }),
    listPreview: (sheet: number, text: string) => call<string[]>("list_preview", { sheet, text }),
    stats: (range: Range) => call<Stats>("stats", { range }),
    region: (sheet: number, r: number, c: number) => call<[number, number, number, number]>("region", { sheet, r, c }),
    filterValues: (sheet: number, col: number) => call<FilterValue[]>("filter_values", { sheet, col }),
    findAll: (query: string, sheet: number | null) => call<Matches>("find_all", { query, sheet }),
    replace: (query: string, text: string, sheet: number | null, cell: [number, number, number] | null) =>
      call<{ changed: number; info: Info }>("replace", { replacement: { query, with: text, sheet, cell } }),
    edge: (sheet: number, r: number, c: number, dr: number, dc: number) => call<[number, number]>("edge", { sheet, r, c, dr, dc }),
    place: (sheet: number, text: string) => call<Range>("place", { sheet, text }),
    autoSum: (range: Range, op: string) => call<[number, number, number, string][]>("auto_sum", { range, op }),
    tryInput: (sheet: number, r: number, c: number, value: string) => call<{ refused: { message: string; hard: boolean } | null; info: Info }>("try_input", { sheet, r, c, value }),
    checkAt: (sheet: number, r: number, c: number) => call<Check | null>("check_at", { sheet, r, c }),
    completions: (sheet: number, r: number, c: number, typed: string) => call<string[]>("completions", { sheet, r, c, typed }),
    names: () => call<Name[]>("names"),
    pivotSource: (sheet: number, r: number, c: number) => call<PivotSource>("pivot_source", { sheet, r, c }),
    pivotValues: (range: Range, name: string) => call<string[]>("pivot_values", { range, name }),
    pivotStale: (sheet: number) => call<boolean>("pivot_stale", { sheet }),
    versions: () => call<Version[]>("versions"),
    openVersion: (id: string) => call<void>("open_version", { id }),
    summary: (sheet: number, r: number, c: number) => call<Summary>("column_summary", { sheet, r, c }),
    convertible: (sheet: number) => call<Convertible[]>("convertible", { sheet }),
    conversion: (range: Range, order: string | null) => call<Conversion>("conversion", { range, order }),
    rules: (sheet: number) => call<Rule[]>("rules", { sheet }),
    charts: () => call<SavedChart[] | null>("charts"),
    setCharts: (charts: SavedChart[]) => call<void>("set_charts", { charts }),
    keepRecovered: () => call<Info>("keep_recovered"),
    discardRecovered: () => call<void>("discard_recovered"),
    chartTables: () => call<ChartTable[]>("chart_tables"),
    chartData: (chart: ChartSpec) => call<ChartData>("chart_data", { chart }),
    addSummary: (rows: (string | number | null)[][], figure: [string, string] | null = null) => call<string>("add_summary", { rows, figure }),
    edit: (edit: Edit) => call<Info>("edit", { edit }),
    copy: (range: Range, cut: boolean) => call<void>("copy", { range, cut }),
    save: (path: string | null, sheet: number, replace: boolean) => call<SaveResult>("save", { path, sheet, replace }),
    open: (path: string) => call<void>("open", { path }),
    driveOpen: (item: string) => call<void>("onedrive_open", { item }),
    driveSave: (folder: string | null, name: string | null, sheet: number, replace: boolean) =>
      call<SaveResult>("onedrive_save", { folder, name, sheet, replace }),
  };
}
export type WorkbookApi = ReturnType<typeof workbook>;

export function columnName(c: number): string {
  let name = "";
  for (; c > 0; c = Math.floor((c - 1) / 26)) name = String.fromCharCode(65 + ((c - 1) % 26)) + name;
  return name;
}
export const cellName = (r: number, c: number) => columnName(c) + r;
/** How a formula writes a range, with its sheet when that is not the one it is written on. */
export function rangeName(range: Range, sheets: SheetInfo[], from: number): string {
  const a = cellName(range.r0, range.c0), b = cellName(range.r1, range.c1), name = sheets[range.sheet]?.name ?? "";
  const cells = a === b ? a : `${a}:${b}`;
  return range.sheet === from ? cells : `${/^[A-Za-z_][\w.]*$/.test(name) && !/^[A-Za-z]{1,3}\d+$/.test(name) ? name : `'${name.replaceAll("'", "''")}'`}!${cells}`;
}
