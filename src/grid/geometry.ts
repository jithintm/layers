import type { Layout } from "../api";

export const MAX_ROW = 1_048_576;
export const MAX_COL = 16_384;
export const HEAD_H = 24;
export const HEAD_W = 52;

export class Axis {
  private keys: number[];
  private extra: number[];
  constructor(private size: number, private custom: Record<string, number>, private max: number) {
    this.keys = Object.keys(custom).map(Number).sort((a, b) => a - b);
    let total = 0;
    this.extra = this.keys.map(k => (total += custom[k]! - size));
  }
  sizeOf(i: number) { return this.custom[i] ?? this.size; }
  start(i: number) {
    let lo = 0, hi = this.keys.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (this.keys[mid]! < i) lo = mid + 1; else hi = mid;
    }
    return (i - 1) * this.size + (lo ? this.extra[lo - 1]! : 0);
  }
  at(px: number) {
    let lo = 1, hi = this.max;
    while (lo < hi) {
      const mid = Math.ceil((lo + hi) / 2);
      if (this.start(mid) <= px) lo = mid; else hi = mid - 1;
    }
    return lo;
  }
}

/** The first row at or after `row`, going in direction `step`, that is not hidden. */
export function visibleRow(l: Layout, row: number, step: number) {
  let r = row;
  while (l.heights[r] === 0 && r > 1 && r < MAX_ROW) r += step < 0 ? -1 : 1;
  // Ran into the sheet's edge while hidden: stay on the nearest visible row the other way.
  while (l.heights[r] === 0) r += step < 0 ? 1 : -1;
  return r;
}

/** How much taller an ordinary row is on screen than in the file. Printing and saving keep the real height. */
const AIR = 3;
export function roomy(l: Layout): Layout {
  const heights = { ...l.heights };
  for (const r in heights) if (heights[r]! > l.defaultHeight - 0.5 && heights[r]! < l.defaultHeight + AIR) heights[r] = l.defaultHeight + AIR;
  return { ...l, defaultHeight: l.defaultHeight + AIR, heights };
}

export const axes = (l: Layout) => ({
  x: new Axis(l.defaultWidth, l.widths, MAX_COL),
  y: new Axis(l.defaultHeight, l.heights, MAX_ROW),
});
