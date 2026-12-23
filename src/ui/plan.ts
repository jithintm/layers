/** Turns grouped rows into what a chart shows. The chart screen and the charts beside the sheet share it. */
import type { ChartData, ChartSpec, ChartTable, SavedChart, SheetInfo } from "../api";
import { BARS, draw, PIE_SLICES, type Kind, type Slice } from "./chart";

export const SUMS = [["sum", "Total of"], ["average", "Average of"], ["min", "Smallest"], ["max", "Largest"], ["count", "Number of rows"]] as const;
export const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

export interface Look { kind: Kind; title: string | null; op: string; column: string | null; groupBy: string | null; period: string | null }

export function plan(data: ChartData | null, look: Look) {
  const { kind, op, column, groupBy, period } = look;
  const slices: Slice[] = (data?.rows ?? []).flatMap(r => (r.value === null ? [] : [{ label: r.label, value: r.value }]));
  const addable = op === "count" || op === "sum";
  const noPie = !addable ? "A pie needs totals or counts, because its slices must add up."
    : slices.some(s => s.value < 0) ? "A pie can't show negative numbers." : slices.length && slices.every(s => s.value === 0) ? "Everything adds up to zero." : "";
  const drawn: Kind = kind === "pie" && noPie ? "bar" : kind;
  const ranked = [...slices].sort((a, b) => b.value - a.value);
  const limit = drawn === "pie" ? PIE_SLICES : BARS;
  let shown = drawn === "line" ? [...slices].sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true })) : ranked.slice(0, limit);
  const rest = drawn === "line" ? [] : ranked.slice(limit);
  if (rest.length && addable) shown = [...shown, { label: "Other", value: rest.reduce((sum, s) => sum + s.value, 0) }];
  if (drawn === "pie") shown = shown.filter(s => s.value > 0);
  const what = op === "count" ? "Number of rows" : `${SUMS.find(([id]) => id === op)?.[1] ?? "Total of"} ${column}`;
  const about = [
    data?.hidden && "Rows hidden by the filter are left out.",
    data?.skipped && `${data.skipped.toLocaleString()} cells without a number were skipped.`,
    kind === "pie" && noPie && `${noPie} Showing bars instead.`,
    rest.length > 0 && (addable ? `“Other” is ${rest.length} smaller groups.` : `Showing the top ${limit} of ${slices.length} groups.`),
    data && data.groups > data.rows.length && `Only the first ${data.rows.length.toLocaleString()} groups are used.`,
  ].filter(Boolean).join(" ");
  return { drawn, shown, ranked, what, about, heading: look.title ?? `${what} by ${groupBy ?? "table"}${period ? ` (${period})` : ""}` };
}

export function paint(target: HTMLCanvasElement, width: number, height: number, scale: number, mode: "light" | "dark", p: ReturnType<typeof plan>) {
  target.width = Math.round(width * scale);
  target.height = Math.round(height * scale);
  const ctx = target.getContext("2d")!;
  ctx.scale(scale, scale);
  return draw(ctx, width, height, p.drawn, p.heading, p.shown, mode);
}
export const theme = () => (document.documentElement.dataset.theme === "dark" ? "dark" as const : "light" as const);

/** Finds a chart's tables again after rows, columns or sheets moved. */
export function locate(chart: SavedChart, tables: ChartTable[], sheets: SheetInfo[]): ChartSpec | null {
  const needed = [chart.groupBy, chart.column].filter(c => c !== null);
  const used = new Set<ChartTable>();
  for (const t of chart.tables) {
    const fits = tables.filter(k => !used.has(k) && needed.every(n => k.columns.some(c => same(c.name, n))));
    const score = (k: ChartTable) => (sheets[k.range.sheet]?.name === t.sheet ? 0 : 1e9) + (same(k.name, t.name) ? 0 : 1e8) + Math.abs(k.range.r0 - t.r0) + Math.abs(k.range.c0 - t.c0);
    const best = fits.sort((a, b) => score(a) - score(b))[0];
    if (!best || score(best) >= 1e9 + 1e8) return null;
    used.add(best);
  }
  return { tables: [...used].map(k => [k.range, k.name]), groupBy: chart.groupBy, period: chart.period, op: chart.op, column: chart.column };
}
