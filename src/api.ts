import { invoke } from "@tauri-apps/api/core";

export interface Range { sheet: number; r0: number; c0: number; r1: number; c1: number }
export interface SheetInfo { index: number; name: string; hidden: boolean }
export interface Info {
  name: string; path: string | null; onedrive: boolean; dirty: boolean; revision: number; view: number;
  canUndo: boolean; canRedo: boolean; sheets: SheetInfo[]; warnings: string[]; saveInPlace: boolean;
}
export interface Layout {
  rows: number; cols: number; defaultWidth: number; defaultHeight: number;
  widths: Record<string, number>; heights: Record<string, number>;
  frozenRows: number; frozenCols: number; merges: [number, number, number, number][];
  filter: FilterView | null;
}
export interface FilterView { r0: number; c0: number; r1: number; c1: number; active: number[]; total: number; shown: number }
export interface FilterValue { value: string; count: number; shown: boolean }
export interface Style {
  num_fmt: string;
  font: { b?: boolean; i?: boolean; u?: boolean; strike?: boolean; sz: number; color?: string };
  fill: { color?: string };
  border: Partial<Record<"left" | "right" | "top" | "bottom", { style: string; color?: unknown }>>;
  alignment?: { horizontal?: string; vertical?: string; wrap_text?: boolean };
}
export interface Cell { r: number; c: number; t: string; k: "empty" | "number" | "bool" | "error" | "text"; s: Style }
export interface Stats { count: number; numbers: number; sum: number; min: number | null; max: number | null }
export interface DriveItem { id: string; name: string; folder: boolean; size: number; etag: string; modified: string }
export interface SaveResult { status: "saved" | "exported" | "needsPath" | "lossy"; info?: Info }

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
  | { type: "filter"; range: Range }
  | { type: "filterColumn"; sheet: number; col: number; excluded: string[] }
  | { type: "undo" }
  | { type: "redo" };

let chain: Promise<unknown> = Promise.resolve();
export function queued<T>(task: () => Promise<T>): Promise<T> {
  const next = chain.then(task, task);
  chain = next.catch(() => {});
  return next;
}

export interface Tab { id: number; name: string; path: string | null; dirty: boolean; onedrive: boolean }
export interface QuickFile { path: string; name: string; folder: string; recent: boolean; sheet: boolean }
export interface TabList { tabs: Tab[]; active: number }

export const api = {
  tabs: () => queued(() => invoke<TabList>("tabs")),
  newTab: () => queued(() => invoke<number>("new_tab")),
  selectTab: (tab: number) => queued(() => invoke<void>("select_tab", { tab })),
  closeTab: (tab: number) => queued(() => invoke<TabList>("close_tab", { tab })),
  recent: () => invoke<string[]>("recent"),
  quickFiles: () => invoke<QuickFile[]>("quick_files"),
  searchFiles: (query: string) => invoke<QuickFile[]>("search_files", { query }),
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
    layout: (sheet: number) => call<Layout>("layout", { sheet }),
    cells: (range: Range) => invoke<Cell[]>("cells", { tab, range }),
    content: (sheet: number, r: number, c: number) => call<string>("content", { sheet, r, c }),
    stats: (range: Range) => call<Stats>("stats", { range }),
    region: (sheet: number, r: number, c: number) => call<[number, number, number, number]>("region", { sheet, r, c }),
    filterValues: (sheet: number, col: number) => call<FilterValue[]>("filter_values", { sheet, col }),
    find: (sheet: number, query: string, after: [number, number]) => call<[number, number] | null>("find", { sheet, query, after }),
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
