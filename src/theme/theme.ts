import { contrast, faded, fromLch, isHex, mix, over, readable, toLch } from "./color";
import { LOOKS } from "./looks";

export type Mode = "light" | "dark";
export const CODE = ["green", "sky", "amber", "violet", "rose", "teal"] as const;
export interface Palette extends Record<(typeof CODE)[number], string> { surface: string; text: string; accent: string; lines: string }
/** Anything left out is worked out from `colors`. `chrome` fixes the window colours for one mode. */
export type Side = Partial<Palette> & { chrome?: string[] };
export interface Look {
  id: string; name: string;
  /** One to three gradient colours. */
  colors: string[];
  angle: number; /** 0 to 100: how vivid the window is. */ strength: number; /** 0 to 100 */ grain: number;
  light: Side; dark: Side;
}

const DEFAULTS: Record<Mode, Record<(typeof CODE)[number], string>> = {
  light: { green: "#15803d", sky: "#0369a1", amber: "#a65b00", violet: "#6d3fd1", rose: "#c2254f", teal: "#0f766e" },
  dark: { green: "#7ee0a1", sky: "#86c9f7", amber: "#f9c270", violet: "#bba6ff", rose: "#ff8ba3", teal: "#6fe0d0" },
};
const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

export function chromeOf(look: Look, mode: Mode): string[] {
  const own = look[mode].chrome;
  if (own?.length) return own;
  const t = look.strength / 100;
  return look.colors.map((color) => {
    const { l, c, h } = toLch(color), shift = (l - 0.65) * 0.12;
    return mode === "dark" ? fromLch({ l: lerp(0.2, 0.36, t) + shift * t, c: c * lerp(0.08, 0.8, t), h }) : fromLch({ l: lerp(0.965, 0.83, t) + shift * t, c: c * lerp(0.06, 0.72, t), h });
  });
}
export function paletteOf(look: Look, mode: Mode): Palette {
  const { h, c } = toLch(look.colors[0]), tint = Math.min(1, c / 0.12) * lerp(0.4, 1, look.strength / 100);
  const made = mode === "dark"
    ? { surface: fromLch({ l: 0.195, c: 0.016 * tint, h }), text: fromLch({ l: 0.94, c: 0.01 * tint, h }) }
    : { surface: fromLch({ l: 0.992, c: 0.005 * tint, h }), text: fromLch({ l: 0.24, c: 0.025 * tint, h }) };
  const { chrome: _, ...own } = look[mode];
  const all = { ...DEFAULTS[mode], ...made, accent: fromLch({ l: mode === "dark" ? 0.74 : 0.56, c: Math.min(c, 0.2), h }), ...own };
  return { ...all, lines: own.lines ?? mix(all.surface, all.text, 0.07) };
}

/** Mixed here, not in CSS: browsers blend through grey, and older ones cannot be told otherwise. */
export function gradient(stops: string[], angle: number): string {
  if (stops.length === 1) return `linear-gradient(${stops[0]}, ${stops[0]})`;
  const out = stops.slice(0, -1).flatMap((a, i) => [0, 0.25, 0.5, 0.75].map((t) => mix(a, stops[i + 1], t)));
  return `linear-gradient(${angle}deg, ${[...out, stops.at(-1)].join(", ")})`;
}
function grainImage(amount: number) {
  if (amount <= 0) return "none";
  const svg = `<svg xmlns='http://www.w3.org/2000/svg' width='180' height='180'><filter id='n'><feTurbulence type='fractalNoise' baseFrequency='.9' numOctaves='2' stitchTiles='stitch'/><feColorMatrix values='0 0 0 0 .5 0 0 0 0 .5 0 0 0 0 .5 0 0 0 ${(amount / 100) * 1.1} 0'/></filter><rect width='180' height='180' filter='url(#n)'/></svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}

export const isDark = (color: string) => toLch(color).l < 0.6;
/** The slider in Settings, from 0 to 1: light colours get yellower, dark ones lighter. It never turns dark into light. */
export function ease(color: string, by: number): string {
  if (!by) return color;
  const { l, c, h } = toLch(color);
  return isDark(color) ? fromLch({ l: Math.max(l, Math.min(0.5, l + 0.155 * by)), c, h }) : mix(color, "#fdeec9", 0.9 * by);
}

/** Every colour the app uses. Text is adjusted until it reads, whatever was picked. */
export function tokens(look: Look, mode: Mode, by = 0, see = 0): { dark: boolean; vars: Record<string, string> } {
  const p = paletteOf(look, mode), stops = chromeOf(look, mode).map((c) => ease(c, by)), surface = ease(p.surface, by);
  const dark = isDark(surface), on = (t: number) => mix(surface, p.text, t);
  const text = readable(p.text, [surface], 7), muted = on(dark ? 0.055 : 0.04), selected = on(0.1), backs = [surface, muted, selected];
  const raised = mix(surface, "#ffffff", dark ? 0.045 : 0.6), ink = (c: string) => readable(c, backs, 4.5);
  const glyph = contrast("#ffffff", p.accent) >= 4.5 || contrast("#ffffff", p.accent) > contrast("#000000", p.accent) ? "#ffffff" : "#000000";
  const vars: Record<string, string> = {
    background: muted, surface, "surface-raised": raised, "surface-muted": muted, foreground: text,
    "text-secondary": readable(mix(text, surface, 0.24), backs, 5.5), "text-muted": readable(mix(text, surface, 0.4), backs, 4.5),
    border: on(dark ? 0.13 : 0.11), "border-subtle": on(0.07), "grid-line": look[mode].lines ?? on(0.07), lift: dark ? on(0.18) : raised, "border-strong": on(dark ? 0.24 : 0.2),
    accent: p.accent, "accent-foreground": glyph, "accent-strong": ink(p.accent), "link-accent": ink(p.accent), "accent-subtle": `${p.accent}26`,
    "control-on": p.accent, "control-fill": p.accent, "control-glyph": glyph, "control-thumb-on": glyph, "control-track": on(0.2), "control-track-hover": on(0.26),
    "tone-orchid": ink(mix(p.violet, p.rose, 0.5)), success: ink(p.green), warning: ink(p.amber), danger: ink(p.rose), info: ink(p.sky), "v2-green": ink(p.green), "v2-amber": ink(p.amber), "v2-red": ink(p.rose),
    chrome: gradient(stops, look.angle), grain: grainImage(look.grain),
  };
  for (const name of CODE) vars[`tone-${name}`] = ink(p[name]);
  // The sidebar sits on the gradient, so its text is checked against every part of it.
  const lit = toLch(stops[0]).l < 0.6, base = readable(p.text, stops, 7), veil = (t: number) => stops.map((c) => mix(c, base, t));
  const under = [...stops, ...veil(0.12)], ink2 = (c: string, ratio = 4.5) => readable(c, under, ratio);
  Object.assign(vars, {
    "side-foreground": readable(base, under, 7), "side-text-secondary": ink2(mix(base, stops[0], 0.18), 5.5), "side-text-muted": ink2(mix(base, stops[0], 0.32)),
    "side-surface": lit ? "rgb(255 255 255 / .08)" : "rgb(255 255 255 / .5)", "side-accent": ink2(p.accent), "side-danger": ink2(p.rose),
  });
  for (const name of CODE) vars[`side-${name}`] = ink2(p[name]);
  if (see > 0) {
    // The window colours show through the cells, so what is written there is checked against the blend.
    const alpha = 1 - see, behind = [surface, ...stops.map((c) => over(surface, c, alpha))], on2 = (c: string, ratio = 4.5) => readable(c, behind, ratio);
    const written = on2(p.text, 7);
    Object.assign(vars, {
      cells: faded(surface, alpha), "cell-fill": "transparent", "cell-foreground": written, "cell-secondary": on2(mix(written, surface, 0.24), 5.5),
      "cell-line": look[mode].lines ?? faded(written, 0.12), "cell-strong": faded(written, 0.3), "cell-danger": on2(p.rose),
    });
    for (const name of CODE) vars[`cell-${name}`] = on2(p[name]);
  }
  return { dark, vars };
}

/** The cells in a color of their own, whatever the window looks like. What is written there is checked against it. */
export function sheetVars(look: Look, color: string): Record<string, string> {
  const p = paletteOf(look, isDark(color) ? "dark" : "light"), on = (c: string, ratio = 4.5) => readable(c, [color], ratio), written = on(p.text, 7);
  const vars: Record<string, string> = {
    cells: color, "cell-fill": color, "cell-foreground": written, "cell-secondary": on(mix(written, color, 0.24), 5.5),
    "cell-line": faded(written, 0.12), "cell-strong": faded(written, 0.3), "cell-danger": on(p.rose), "cell-accent": on(p.accent),
  };
  for (const name of CODE) vars[`cell-${name}`] = on(p[name]);
  return vars;
}

export const findLook = (id: string, own: Look[]): Look => own.find((l) => l.id === id) ?? LOOKS.find((l) => l.id === id) ?? LOOKS[0];

const num = (v: unknown, or: number, max: number) => (typeof v === "number" && Number.isFinite(v) ? Math.min(max, Math.max(0, v)) : or);
function side(v: unknown): Side {
  const o = (v && typeof v === "object" ? v : {}) as Record<string, unknown>, out: Side = {};
  for (const k of ["surface", "text", "accent", "lines", ...CODE] as const) if (isHex(o[k])) out[k] = o[k];
  if (Array.isArray(o.chrome) && o.chrome.length && o.chrome.every(isHex)) out.chrome = o.chrome.slice(0, 3);
  return out;
}
/** Reads a pasted or saved theme. Null when it is not one; odd values fall back. */
export function readLook(v: unknown, id: string): Look | null {
  const o = (v && typeof v === "object" ? v : {}) as Record<string, unknown>, colors = Array.isArray(o.colors) ? o.colors.filter(isHex).slice(0, 3) : [];
  if (!colors.length) return null;
  return { id, name: typeof o.name === "string" && o.name.trim() ? o.name.trim().slice(0, 40) : "My theme", colors, angle: num(o.angle, 160, 360), strength: num(o.strength, 50, 100), grain: num(o.grain, 0, 100), light: side(o.light), dark: side(o.dark) };
}
