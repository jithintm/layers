import { useSyncExternalStore } from "react";
import { PLAIN } from "./theme/looks";
import { isHex } from "./theme/color";
import { findLook, readLook, isDark as darkColor, sheetVars, tokens, type Look, type Mode } from "./theme/theme";

type Colour = [lightness: number, chroma: number, hue: number];

// The slider for the default theme. From the design's own colour to the one at the far end. Text moves too, so it stays as easy to read.
const RANGE: Record<Mode, Record<string, [Colour, Colour]>> = {
  light: {
    background: [[99.2, 0, 90], [93.5, .05, 90]], surface: [[100, 0, 90], [95.5, .05, 92]], "surface-raised": [[100, 0, 90], [96.5, .045, 92]],
    "surface-muted": [[97.2, 0, 90], [92, .053, 90]], lift: [[100, 0, 90], [98.5, .03, 92]],
    border: [[94.4, 0, 90], [87.5, .05, 88]], "border-subtle": [[96.8, 0, 90], [90.5, .05, 90]], "border-strong": [[88.5, 0, 90], [80, .05, 86]],
    foreground: [[20.5, 0, 70], [22, .02, 70]], "text-secondary": [[44, 0, 70], [40, .03, 70]], "text-muted": [[52, 0, 70], [46, .035, 70]],
    "control-track": [[91, 0, 90], [84, .05, 88]], "control-track-hover": [[88, 0, 90], [81, .05, 88]],
  },
  dark: {
    background: [[16.5, .002, 286], [31, .004, 286]], surface: [[19.5, .002, 286], [35, .004, 286]], "surface-raised": [[21.5, .002, 286], [38, .004, 286]],
    "surface-muted": [[23.5, .002, 286], [40, .004, 286]], lift: [[36, .002, 286], [54, .004, 286]],
    border: [[26.5, .002, 286], [43, .004, 286]], "border-subtle": [[23, .002, 286], [39.5, .004, 286]], "border-strong": [[33, .002, 286], [52, .004, 286]],
    foreground: [[94, 0, 0], [98.5, 0, 0]], "text-secondary": [[77, 0, 0], [89, 0, 0]], "text-muted": [[67, 0, 0], [81, 0, 0]],
    "control-track": [[31, 0, 0], [49, 0, 0]], "control-track-hover": [[35, 0, 0], [53, 0, 0]], accent: [[60, .19, 258], [66, .17, 257]],
  },
};

const system = window.matchMedia("(prefers-color-scheme: dark)");
const listeners = new Set<() => void>();
let version = 0;

export const mode = (): Mode => (system.matches ? "dark" : "light");
/** What is on screen: a theme of your own can be dark in light mode. */
export const shown = (): Mode => (document.documentElement.dataset.theme === "dark" ? "dark" : "light");
/** How far the background is moved, from 0 (as the theme has it) to 100: yellower when light, lighter when dark. */
export const amount = (of: Mode) => Math.min(100, Math.max(0, Number(localStorage.getItem(`look.${of}`)) || 0));

/** How far the window colours show through the cells, from 0 to 100, with any theme. */
export const seeThrough = () => Math.min(100, Math.max(0, Number(localStorage.getItem("look.cells")) || 0));
export function setSeeThrough(value: number) {
  localStorage.setItem("look.cells", String(value));
  applyLook();
}

/** The work area's own color in light or dark mode. Null: it follows the theme. */
export const sheetColor = (of: Mode) => { const v = localStorage.getItem(`look.sheet.${of}`); return isHex(v) ? v : null; };
export function setSheetColor(of: Mode, color: string | null) {
  if (color) localStorage.setItem(`look.sheet.${of}`, color); else localStorage.removeItem(`look.sheet.${of}`);
  applyLook();
}

/** A damaged theme must not stop the app from drawing. */
function saved(): Look[] {
  try {
    const list: unknown = JSON.parse(localStorage.getItem("themes") ?? "[]");
    return Array.isArray(list) ? list.flatMap(v => (typeof v?.id === "string" ? readLook(v, v.id) ?? [] : [])) : [];
  } catch { return []; }
}
let own = saved();
export const looks = () => own;
export const look = () => findLook(localStorage.getItem("theme") ?? "", own);
export function saveLooks(id: string, list = own) {
  own = list;
  localStorage.setItem("themes", JSON.stringify(list));
  localStorage.setItem("theme", id);
  applyLook();
}

let set: string[] = [];
export function applyLook() {
  const root = document.documentElement, now = mode(), picked = look(), sheet = sheetColor(now), vars: Record<string, string> = {};
  if (picked.id === PLAIN.id) {
    const t = amount(now) / 100;
    root.dataset.theme = now;
    delete root.dataset.look;
    delete root.dataset.accent;
    // At zero the stylesheet's own colours are left alone.
    if (t) for (const [name, ends] of Object.entries(RANGE[now])) {
      const [l, c, h] = ends[0].map((from, i) => +(from + (ends[1][i]! - from) * t).toFixed(4));
      vars[name] = `oklch(${l}% ${c} ${h})`;
    }
  } else {
    const dark = tokens(picked, now).dark ? "dark" : "light";
    root.dataset.theme = dark;
    root.dataset.look = "";
    // A name the stylesheet does not know switches its own accents off.
    root.dataset.accent = "look";
    Object.assign(vars, tokens(picked, now, amount(dark) / 100, sheet ? 0 : seeThrough() / 100).vars);
  }
  if (sheet) { root.dataset.sheet = darkColor(sheet) ? "dark" : "light"; Object.assign(vars, sheetVars(picked, sheet)); } else delete root.dataset.sheet;
  for (const name of set) if (!(name in vars)) root.style.removeProperty(`--${name}`);
  for (const [name, value] of Object.entries(vars)) root.style.setProperty(`--${name}`, value);
  set = Object.keys(vars);
  version++;
  listeners.forEach(f => f());
}

export function setAmount(of: Mode, value: number) {
  localStorage.setItem(`look.${of}`, String(value));
  applyLook();
}

system.addEventListener("change", applyLook);

const subscribe = (f: () => void) => { listeners.add(f); return () => { listeners.delete(f); }; };
/** Changes whenever the colours do, for whatever draws them on a canvas. */
export const useLook = () => useSyncExternalStore(subscribe, () => version);
