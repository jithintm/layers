/** Draws a chart on a canvas, so the preview and the exported picture are the same thing. */
export type Kind = "pie" | "bar" | "line";
export interface Slice { label: string; value: number }
export interface Hit { label: string; value: number; share: number | null; test(x: number, y: number): boolean; x: number; y: number }

// Fixed order, chosen so neighbours stay distinct with colour-blind vision.
const THEMES = {
  light: { surface: "#ffffff", text: "#191919", muted: "#666666", grid: "#e6e6e6", other: "#9a9a9a", series: ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17"] },
  dark: { surface: "#191919", text: "#efefef", muted: "#9c9c9c", grid: "#333333", other: "#777777", series: ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23"] },
};

/** The app's own colours as they are now; pictures that leave the app stay plain. */
function onScreen(): typeof THEMES.light {
  const css = getComputedStyle(document.documentElement);
  const color = (name: string) => css.getPropertyValue(name).trim();
  const base = THEMES[document.documentElement.dataset.theme === "dark" ? "dark" : "light"];
  return { ...base, surface: color("--surface"), text: color("--foreground"), muted: color("--text-secondary"), grid: color("--border") };
}

export const PIE_SLICES = 6;
export const BARS = 15;
const FONT = '-apple-system, "Inter Variable", sans-serif';

export const show = (n: number) => n.toLocaleString(undefined, { maximumFractionDigits: 2 });
const short = (n: number) => n.toLocaleString(undefined, { notation: "compact", maximumFractionDigits: 1 });
const percent = (n: number) => n.toLocaleString(undefined, { style: "percent", maximumFractionDigits: 1 });

function clip(ctx: CanvasRenderingContext2D, text: string, width: number): string {
  const line = text.replace(/\s+/g, " ") || "(Blank)";
  if (ctx.measureText(line).width <= width) return line;
  let end = line.length;
  while (end > 1 && ctx.measureText(`${line.slice(0, end)}…`).width > width) end--;
  return `${line.slice(0, end)}…`;
}

/** Round steps that cover the values and always include zero. */
export function ticks(low: number, high: number, count = 5): number[] {
  const min = Math.min(0, low), max = Math.max(0, high);
  if (min === max) return [0, 1];
  const rough = (max - min) / count, power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 2.5, 5, 10].map(m => m * power).find(s => s >= rough) ?? 10 * power;
  const out: number[] = [];
  for (let i = Math.floor(min / step); i <= Math.ceil(max / step); i++) out.push(i * step);
  return out;
}

/** How tall a chart must be to fit a narrow panel. */
export const tall = (kind: Kind, count: number) => (kind === "pie" ? 48 + 190 + 14 + count * 24 + 16 : kind === "bar" ? 64 + Math.max(2, count) * 26 : 230);

export function draw(ctx: CanvasRenderingContext2D, width: number, height: number, kind: Kind, title: string, data: Slice[], mode: "light" | "screen"): Hit[] {
  const t = mode === "light" ? THEMES.light : onScreen(), hits: Hit[] = [];
  const font = (size: number, weight = 400) => { ctx.font = `${weight} ${size}px ${FONT}`; };
  ctx.fillStyle = t.surface;
  ctx.fillRect(0, 0, width, height);
  ctx.textBaseline = "middle";
  ctx.textAlign = "left";
  font(15, 600);
  ctx.fillStyle = t.text;
  ctx.fillText(clip(ctx, title, width - 40), 20, 24);
  const top = 48, bottom = height - 16;
  if (!data.length) return hits;

  if (kind === "pie") {
    const total = data.reduce((sum, d) => sum + d.value, 0);
    // In a narrow space the names go under the pie.
    const narrow = width < 440, row = narrow ? 24 : Math.min(34, (bottom - top) / data.length);
    const radius = narrow ? Math.min(width * 0.32, (bottom - top - row * data.length - 14) / 2) : Math.min((bottom - top) / 2, width * 0.24);
    const cx = narrow ? width / 2 : 24 + radius, cy = narrow ? top + radius : (top + bottom) / 2;
    const keyX = narrow ? 20 : cx + radius + 32, keyY = narrow ? cy + radius + 14 + row / 2 : cy - ((data.length - 1) / 2) * row;
    let angle = -Math.PI / 2;
    data.forEach((d, i) => {
      const from = angle, to = angle + (d.value / total) * Math.PI * 2, colour = d.label === "Other" && i === data.length - 1 && i === PIE_SLICES ? t.other : t.series[i % PIE_SLICES]!;
      angle = to;
      ctx.beginPath();
      ctx.moveTo(cx, cy);
      ctx.arc(cx, cy, radius, from, to);
      ctx.closePath();
      ctx.fillStyle = colour;
      ctx.fill();
      if (data.length > 1) { ctx.strokeStyle = t.surface; ctx.lineWidth = 2; ctx.stroke(); }
      const y = keyY + i * row;
      ctx.fillStyle = colour;
      ctx.beginPath();
      ctx.roundRect(keyX, y - 6, 12, 12, 3);
      ctx.fill();
      const share = d.value / total, amount = `${show(d.value)}  ·  ${percent(share)}`;
      font(13);
      const room = width - 20 - ctx.measureText(amount).width;
      ctx.fillStyle = t.muted;
      ctx.fillText(amount, room, y);
      ctx.fillStyle = t.text;
      ctx.fillText(clip(ctx, d.label, room - keyX - 34), keyX + 20, y);
      const middle = (from + to) / 2;
      hits.push({
        ...d, share, x: cx + Math.cos(middle) * radius * 0.65, y: cy + Math.sin(middle) * radius * 0.65,
        test: (x, py) => {
          if (x >= keyX && Math.abs(py - y) <= row / 2 && (!narrow || py > cy + radius)) return true;
          const turn = (Math.atan2(py - cy, x - cx) + Math.PI * 2.5) % (Math.PI * 2);
          return Math.hypot(x - cx, py - cy) <= radius && turn >= from + Math.PI / 2 && turn < to + Math.PI / 2;
        },
      });
    });
    return hits;
  }

  const values = data.map(d => d.value);
  const steps = ticks(Math.min(...values), Math.max(...values), kind === "bar" ? 5 : 4);
  const low = steps[0]!, high = steps.at(-1)!;

  if (kind === "bar") {
    font(12);
    const names = Math.min(width * 0.32, Math.max(...data.map(d => ctx.measureText(d.label || "(Blank)").width)) + 4);
    const amounts = Math.max(...values.map(v => ctx.measureText(show(v)).width)) + 10;
    const left = 20 + names + 10 + (low < 0 ? amounts : 0), right = width - 20 - (high > 0 ? amounts : 0);
    const x = (v: number) => left + ((v - low) / (high - low)) * (right - left);
    const row = Math.min(44, (bottom - top) / data.length), thick = Math.min(22, row - Math.max(2, row * 0.3));
    ctx.fillStyle = t.muted;
    ctx.fillRect(Math.round(x(0)), top, 1, row * data.length);
    data.forEach((d, i) => {
      const y = top + row * (i + 0.5), length = Math.abs(x(d.value) - x(0)), r = Math.min(4, length);
      ctx.fillStyle = t.series[0]!;
      ctx.beginPath();
      if (d.value >= 0) ctx.roundRect(x(0), y - thick / 2, length, thick, [0, r, r, 0]);
      else ctx.roundRect(x(d.value), y - thick / 2, length, thick, [r, 0, 0, r]);
      ctx.fill();
      ctx.fillStyle = t.text;
      ctx.textAlign = "right";
      ctx.fillText(clip(ctx, d.label, names), 20 + names, y);
      ctx.fillStyle = t.muted;
      ctx.textAlign = d.value >= 0 ? "left" : "right";
      ctx.fillText(show(d.value), x(d.value) + (d.value >= 0 ? 6 : -6), y);
      hits.push({ ...d, share: null, x: x(d.value), y, test: (_, py) => Math.abs(py - y) <= row / 2 });
    });
    return hits;
  }

  font(12);
  const left = 28 + Math.max(...steps.map(s => ctx.measureText(short(s)).width)), right = width - 28, floor = bottom - 24;
  const x = (i: number) => (data.length === 1 ? (left + right) / 2 : left + 8 + (i / (data.length - 1)) * (right - left - 8));
  const y = (v: number) => floor - ((v - low) / (high - low)) * (floor - top - 8);
  ctx.textAlign = "right";
  for (const s of steps) {
    ctx.fillStyle = s === 0 ? t.muted : t.grid;
    ctx.fillRect(left, Math.round(y(s)), right - left, 1);
    ctx.fillStyle = t.muted;
    ctx.fillText(short(s), left - 8, y(s));
  }
  ctx.textAlign = "center";
  const widest = Math.max(...data.map(d => ctx.measureText(clip(ctx, d.label, 90)).width)) + 16;
  const every = Math.max(1, Math.ceil(widest / ((right - left) / Math.max(1, data.length - 1))));
  data.forEach((d, i) => { if (i % every === 0) ctx.fillText(clip(ctx, d.label, 90), x(i), floor + 16); });
  ctx.strokeStyle = t.series[0]!;
  ctx.lineWidth = 2;
  ctx.lineJoin = "round";
  ctx.beginPath();
  data.forEach((d, i) => (i ? ctx.lineTo(x(i), y(d.value)) : ctx.moveTo(x(i), y(d.value))));
  ctx.stroke();
  const gap = data.length > 1 ? (x(1) - x(0)) / 2 : width;
  data.forEach((d, i) => {
    if (data.length <= 40) {
      ctx.beginPath();
      ctx.arc(x(i), y(d.value), 4, 0, Math.PI * 2);
      ctx.fillStyle = t.series[0]!;
      ctx.fill();
      ctx.strokeStyle = t.surface;
      ctx.stroke();
    }
    hits.push({ ...d, share: null, x: x(i), y: y(d.value), test: px => Math.abs(px - x(i)) <= gap });
  });
  return hits;
}
