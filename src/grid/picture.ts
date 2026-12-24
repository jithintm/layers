/** A picture of cells as they look on screen, for an agent that asked to see them. */
import { workbook, type Cell, type Range } from "../api";
import { drawFigure } from "../ui/figure";
import { draw } from "./draw";
import { Axis, HEAD_H, HEAD_W, MAX_COL, MAX_ROW, roomy } from "./geometry";

/** Larger pictures are only made smaller again by whoever looks at them. */
const LONGEST = 1500;

/** With `all`, charts beside or below the used cells count too. `whole` is what would have been shown with more room. */
export async function picture(tab: number, asked: Range, all: boolean): Promise<{ data: string; range: Range; whole: Range }> {
  const file = workbook(tab), { sheet, r0, c0 } = asked;
  asked = { ...asked };
  const layout = { ...roomy(await file.layout(sheet)), frozenRows: 0, frozenCols: 0 };
  const x = new Axis(layout.defaultWidth, layout.widths, MAX_COL), y = new Axis(layout.defaultHeight, layout.heights, MAX_ROW);
  if (all) for (const { chart: { anchor: { from, width, height } } } of layout.figures) {
    const right = x.start(from.col + 1) + from.dx + width, bottom = y.start(from.row + 1) + from.dy + height;
    let c = from.col + 1, r = from.row + 1;
    while (c < MAX_COL && x.start(c + 1) < right) c++;
    while (r < MAX_ROW && y.start(r + 1) < bottom) r++;
    asked.c1 = Math.max(asked.c1, c); asked.r1 = Math.max(asked.r1, r);
  }
  // As much as fits, and at least one cell.
  let c1 = c0, r1 = r0;
  while (c1 < asked.c1 && x.start(c1 + 2) - x.start(c0) <= LONGEST - HEAD_W) c1++;
  while (r1 < asked.r1 && y.start(r1 + 2) - y.start(r0) <= LONGEST - HEAD_H) r1++;
  const width = Math.min(LONGEST, HEAD_W + x.start(c1 + 1) - x.start(c0)), height = Math.min(LONGEST, HEAD_H + y.start(r1 + 1) - y.start(r0));

  const cells = new Map<string, Cell>(), add = (part: Cell[]) => { for (const k of part) cells.set(`${k.r},${k.c}`, k); };
  add(await file.cells({ sheet, r0, c0, r1, c1 }));
  for (const [a, b, c, d] of layout.merges) if ((a < r0 || b < c0) && c >= r0 && a <= r1 && d >= c0 && b <= c1) add(await file.cells({ sheet, r0: a, c0: b, r1: a, c1: b }));

  const scale = Math.min(2, LONGEST / Math.max(width, height)), scrollX = x.start(c0), scrollY = y.start(r0);
  const sheetCanvas = document.createElement("canvas"), nothing = { r0: 0, c0: 0, r1: 0, c1: 0 };
  draw(sheetCanvas, {
    width, height, scrollX, scrollY, layout, x, y, cells, zoom: scale / (window.devicePixelRatio || 1), bare: true,
    selection: nothing, active: { r: 0, c: 0 }, fillPreview: null, pointing: null, outlines: [], marks: new Set(), mark: null,
    notes: new Set(layout.comments.map(k => `${k.r},${k.c}`)), sparks: new Map(layout.sparks.map(k => [`${k.r},${k.c}`, k])), links: new Set(layout.links.map(k => `${k.r},${k.c}`)),
  });
  const canvas = document.createElement("canvas");
  canvas.width = sheetCanvas.width; canvas.height = sheetCanvas.height;
  const ctx = canvas.getContext("2d")!;
  // Themes can make cells see-through; a picture has nothing behind it.
  ctx.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--surface").trim() || "#ffffff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(sheetCanvas, 0, 0);
  ctx.beginPath(); ctx.rect(HEAD_W * scale, HEAD_H * scale, canvas.width, canvas.height); ctx.clip();
  for (const { chart } of layout.figures) {
    const { from, width: w, height: h } = chart.anchor;
    const left = HEAD_W + x.start(from.col + 1) - scrollX + from.dx, top = HEAD_H + y.start(from.row + 1) - scrollY + from.dy;
    if (left > width || top > height || left + w < HEAD_W || top + h < HEAD_H) continue;
    const figure = document.createElement("canvas");
    drawFigure(figure, w, h, scale, chart);
    ctx.drawImage(figure, left * scale, top * scale);
  }
  return { data: canvas.toDataURL("image/png"), range: { sheet, r0, c0, r1, c1 }, whole: asked };
}
