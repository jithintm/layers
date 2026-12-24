/** Draws a chart that is in the file, on top of the cells. */
import type { Figure } from "../api";
import { show, ticks } from "./chart";

export interface Point { x: number; y: number; r: number; text: string }

const FONT = '-apple-system, "Inter Variable", sans-serif';
const short = (n: number) => n.toLocaleString(undefined, { notation: "compact", maximumFractionDigits: 1 });
const SLICES = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17"];
const DARK = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23"];

export function drawFigure(canvas: HTMLCanvasElement, width: number, height: number, scale: number, chart: Figure["chart"]): Point[] {
  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(height * scale);
  const ctx = canvas.getContext("2d")!;
  ctx.scale(scale, scale);
  const css = getComputedStyle(document.documentElement);
  const color = (name: string, other: string) => css.getPropertyValue(name).trim() || other;
  // A chart lies on the work area, so it follows that area's own color.
  const { sheet, theme } = document.documentElement.dataset, pick = (cell: string, name: string, other: string) => color(sheet ? cell : name, other);
  const ink = pick("--cell-foreground", "--foreground", "#191919"), muted = pick("--cell-secondary", "--text-secondary", "#666"), grid = pick("--cell-line", "--border", "#e6e6e6"), surface = pick("--cell-fill", "--surface", "#fff");
  const own = (sheet ?? theme) === "dark" ? DARK : SLICES;
  const points: Point[] = [];
  const clip = (text: string, room: number) => {
    let t = text || "(Blank)";
    if (ctx.measureText(t).width <= room) return t;
    while (t.length > 1 && ctx.measureText(`${t}…`).width > room) t = t.slice(0, -1);
    return `${t}…`;
  };
  ctx.fillStyle = surface;
  ctx.fillRect(0, 0, width, height);
  ctx.textBaseline = "middle";
  let top = 14;
  if (chart.title) {
    ctx.font = `600 13px ${FONT}`; ctx.fillStyle = ink; ctx.textAlign = "left";
    ctx.fillText(clip(chart.title, width - 48), 14, 18);
    top = 36;
  }
  ctx.font = `11px ${FONT}`;
  const pie = chart.series.some(s => s.kind === "pie");
  const series = (pie ? chart.series.slice(0, 1) : chart.series).filter(s => s.values.some(v => v !== null));
  if (!series.length) {
    ctx.fillStyle = muted; ctx.textAlign = "center";
    ctx.fillText(chart.unsupported ? "Layers can't draw this kind of chart yet. It stays in the file." : "No numbers to show", width / 2, height / 2, width - 24);
    return points;
  }
  const names = series[0]!.categories.map((c, i) => (c === null || c === "" ? String(i + 1) : String(c)));
  const paintOf = (i: number) => own[i % own.length]!;

  if (pie) {
    const all = series[0]!.values.map((v, i) => ({ name: names[i] ?? String(i + 1), value: Math.max(0, v ?? 0), at: i })).filter(s => s.value > 0);
    const total = all.reduce((sum, s) => sum + s.value, 0);
    if (!total) return points;
    // The rest share one slice, so colours never repeat.
    const slices = all.length > 6 ? [...all.slice(0, 5), { name: "Other", value: all.slice(5).reduce((sum, s) => sum + s.value, 0), at: 5 }] : all;
    const radius = Math.min((height - top - 14) / 2, width * 0.24), cx = 18 + radius, cy = top + radius;
    const row = Math.min(20, (height - top - 8) / slices.length);
    let angle = -Math.PI / 2;
    slices.forEach((s, i) => {
      const to = angle + (s.value / total) * Math.PI * 2, middle = (angle + to) / 2;
      ctx.beginPath(); ctx.moveTo(cx, cy); ctx.arc(cx, cy, radius, angle, to); ctx.closePath();
      ctx.fillStyle = paintOf(i); ctx.fill();
      ctx.strokeStyle = surface; ctx.lineWidth = 2; ctx.stroke();
      const y = cy - ((slices.length - 1) / 2) * row + i * row, x = cx + radius + 20;
      ctx.beginPath(); ctx.roundRect(x, y - 5, 10, 10, 3); ctx.fillStyle = paintOf(i); ctx.fill();
      const share = (s.value / total).toLocaleString(undefined, { style: "percent", maximumFractionDigits: 0 });
      ctx.textAlign = "right"; ctx.fillStyle = muted; ctx.fillText(share, width - 14, y);
      ctx.textAlign = "left"; ctx.fillStyle = ink; ctx.fillText(clip(s.name, width - x - 60), x + 16, y);
      points.push({ x: cx + Math.cos(middle) * radius * 0.6, y: cy + Math.sin(middle) * radius * 0.6, r: radius * 0.45, text: `${s.name}: ${show(s.value)} (${share})` });
      angle = to;
    });
    return points;
  }

  const stacked = /tacked/.test(chart.barGrouping) && series.every(s => s.kind === "bar");
  const count = Math.max(...series.map(s => s.values.length), 1);
  const across = chart.barDir === "bar" && series.every(s => s.kind === "bar");
  // A name for each colour when there is more than one.
  if (series.length > 1) {
    let x = 14;
    ctx.textAlign = "left";
    series.forEach((s, i) => {
      const name = clip(s.name || `Series ${i + 1}`, 110), w = ctx.measureText(name).width + 28;
      if (x + w > width - 10) return;
      ctx.beginPath(); ctx.roundRect(x, top + 1, 10, 10, 3); ctx.fillStyle = paintOf(i); ctx.fill();
      ctx.fillStyle = muted; ctx.fillText(name, x + 15, top + 6.5);
      x += w;
    });
    top += 22;
  }
  const sums = Array.from({ length: count }, (_, i) => {
    const v = series.map(s => s.values[i] ?? 0);
    return [v.filter(n => n < 0).reduce((a, b) => a + b, 0), v.filter(n => n > 0).reduce((a, b) => a + b, 0)] as const;
  });
  const full = chart.barGrouping === "percentStacked" && stacked;
  const of = (i: number) => (full ? sums[i]![1] - sums[i]![0] || 1 : 1);
  const every = stacked ? sums.flatMap((s, i) => [s[0] / of(i), s[1] / of(i)]) : series.flatMap(s => s.values.filter((v): v is number => v !== null));
  const steps = ticks(Math.min(...every), Math.max(...every), 4), low = steps[0]!, high = steps.at(-1)!;
  const mark = (n: number) => (full ? n.toLocaleString(undefined, { style: "percent" }) : short(n));

  const labels = Math.max(...steps.map(s => ctx.measureText(mark(s)).width));
  const left = across ? 18 + Math.min(width * 0.3, Math.max(...names.slice(0, count).map(n => ctx.measureText(n).width))) : 20 + labels;
  const right = width - 16, bottom = height - 26;
  const value = (n: number) => (across ? left + ((n - low) / (high - low)) * (right - left) : bottom - ((n - low) / (high - low)) * (bottom - top - 4));
  const slot = (across ? bottom - top : right - left) / count, middle = (i: number) => (across ? top : left) + slot * (i + 0.5);
  for (const s of steps) {
    ctx.fillStyle = s === 0 ? muted : grid;
    const at = Math.round(value(s));
    if (across) ctx.fillRect(at, top, 1, bottom - top); else ctx.fillRect(left, at, right - left, 1);
    ctx.fillStyle = muted; ctx.textAlign = across ? "center" : "right";
    ctx.fillText(mark(s), across ? at : left - 6, across ? bottom + 12 : at);
  }
  ctx.fillStyle = muted;
  const widest = across ? 14 : Math.min(90, Math.max(...names.slice(0, count).map(n => ctx.measureText(n).width))) + 10;
  const skip = Math.max(1, Math.ceil(widest / slot));
  for (let i = 0; i < count; i += skip) {
    ctx.textAlign = across ? "right" : "center";
    ctx.fillText(clip(names[i] ?? "", across ? left - 12 : 90), across ? left - 6 : middle(i), across ? middle(i) : bottom + 13);
  }

  const bars = series.filter(s => s.kind === "bar"), base = value(Math.max(low, Math.min(high, 0)));
  const group = Math.min(slot * 0.72, (stacked ? 1 : bars.length) * 34), thick = Math.max(1, group / (stacked ? 1 : bars.length || 1) - (bars.length > 1 && !stacked ? 2 : 0));
  const piled = sums.map(() => [0, 0] as [number, number]);
  series.forEach((s, n) => {
    const tint = paintOf(n);
    if (s.kind === "bar") {
      const k = bars.indexOf(s);
      s.values.forEach((v, i) => {
        if (v === null) return;
        let from = base, to = value(v);
        if (stacked) { const side = v < 0 ? 0 : 1, was = piled[i]![side]; piled[i]![side] = was + v / of(i); from = value(was); to = value(was + v / of(i)); }
        const start = middle(i) - group / 2 + (stacked ? 0 : k * (group / bars.length));
        const long = Math.abs(to - from), first = Math.min(from, to), round = Math.min(3, long, thick / 2);
        const corners = stacked ? 0 : across ? (v < 0 ? [round, 0, 0, round] : [0, round, round, 0]) : v < 0 ? [0, 0, round, round] : [round, round, 0, 0];
        ctx.beginPath();
        if (across) ctx.roundRect(first, start, long, thick, corners); else ctx.roundRect(start, first, thick, long, corners);
        ctx.fillStyle = tint; ctx.fill();
        if (stacked) { ctx.strokeStyle = surface; ctx.lineWidth = 1; ctx.stroke(); }
        points.push({ x: across ? (from + to) / 2 : start + thick / 2, y: across ? start + thick / 2 : (from + to) / 2, r: Math.max(thick, long) / 2 + 2, text: `${names[i] ?? i + 1}${series.length > 1 ? `, ${s.name}` : ""}: ${show(v)}` });
      });
      return;
    }
    ctx.beginPath();
    let pen = false, first = 0, last = 0;
    s.values.forEach((v, i) => {
      if (v === null) { pen = false; return; }
      const x = middle(i), y = value(v);
      if (pen) ctx.lineTo(x, y); else { ctx.moveTo(x, y); if (!last) first = x; }
      pen = true; last = x;
      points.push({ x, y, r: Math.max(8, slot / 2), text: `${names[i] ?? i + 1}${series.length > 1 ? `, ${s.name}` : ""}: ${show(v)}` });
    });
    ctx.strokeStyle = tint; ctx.lineWidth = 2; ctx.lineJoin = "round"; ctx.stroke();
    if (s.kind === "area" && !s.values.includes(null)) {
      ctx.lineTo(last, base); ctx.lineTo(first, base); ctx.closePath(); ctx.globalAlpha = 0.18; ctx.fillStyle = tint; ctx.fill(); ctx.globalAlpha = 1;
    }
  });
  return points;
}
