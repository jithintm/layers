/** Reads a formula while it is being typed: the cells it mentions and the function around the caret. */
import catalogue from "./functions.json";
import type { Box } from "./grid/draw";
import { MAX_COL, MAX_ROW } from "./grid/geometry";

export const FUNCTIONS = Object.entries(catalogue as unknown as Record<string, [string, string]>)
  .map(([name, [args, about]]) => ({ name, args: args ? args.split(", ") : [], about }));

export interface Reference { start: number; end: number; sheet: string | null; box: Box; color: number }

// Told apart in both themes, and dark or light enough to read as text.
const COLORS = {
  light: ["#1f6fd1", "#c2410c", "#7c3aed", "#0f766e", "#be185d", "#4d7c0f"],
  dark: ["#6cabff", "#ff9a63", "#bd9dff", "#45cdbb", "#ff85bd", "#a9d356"],
};
/** The theme colours that stand in for the ones above, in the same order. */
export const TONES = ["sky", "amber", "violet", "teal", "rose", "green"] as const;
export const referenceColor = (index: number, bar = false) => {
  const root = document.documentElement, list = COLORS[root.dataset.theme === "dark" ? "dark" : "light"];
  // The canvas needs the colour itself, not the name of a variable.
  const css = getComputedStyle(root), tone = TONES[index % TONES.length], own = "sheet" in root.dataset;
  if (own && !bar) return css.getPropertyValue(`--cell-${tone}`).trim();
  if ("look" in root.dataset) {
    // Around a sheet with its own color, the formula bar is on the window colors.
    if (own) return css.getPropertyValue(`--side-${tone}`).trim();
    return (css.getPropertyValue(`--cell-${tone}`) || css.getPropertyValue(`--tone-${tone}`)).trim();
  }
  return list[index % list.length]!;
};

const TOKEN = /"(?:[^"]|"")*"?|(?:('(?:[^']|'')+'|[\p{L}_][\p{L}\p{N}_.]*)!)?(\$?[A-Za-z]{1,3}\$?\d{1,7}(?::\$?[A-Za-z]{1,3}\$?\d{1,7})?|\$?[A-Za-z]{1,3}:\$?[A-Za-z]{1,3}|\$?\d{1,7}:\$?\d{1,7})(?![\p{L}\p{N}_(.!])|[\p{L}_][\p{L}\p{N}_.]*|\d+(?:\.\d+)?|./gsu;

const column = (letters: string) => [...letters.toUpperCase()].reduce((n, ch) => n * 26 + ch.charCodeAt(0) - 64, 0);

function area(text: string): Box | null {
  const ends = text.replaceAll("$", "").split(":").map(part => {
    const m = /^([A-Za-z]*)(\d*)$/.exec(part)!;
    return { c: m[1] ? column(m[1]) : 0, r: +m[2]! };
  });
  const a = ends[0]!, b = ends.at(-1)!;
  if (Math.max(a.c, b.c) > MAX_COL || Math.max(a.r, b.r) > MAX_ROW || (!a.c && !a.r)) return null;
  if ((text.match(/\d/) && !a.r) || (!a.c && !b.c && !text.includes(":"))) return null;
  return {
    r0: a.r ? Math.min(a.r, b.r) : 1, r1: a.r ? Math.max(a.r, b.r) : MAX_ROW,
    c0: a.c ? Math.min(a.c, b.c) : 1, c1: a.c ? Math.max(a.c, b.c) : MAX_COL,
  };
}

export function references(text: string): Reference[] {
  if (!text.startsWith("=")) return [];
  const out: Reference[] = [], known = new Map<string, number>();
  for (const m of text.matchAll(TOKEN)) {
    const box = m[2] && area(m[2]);
    if (!box) continue;
    const sheet = m[1] ? m[1].replace(/^'|'$/g, "").replaceAll("''", "'") : null;
    const key = `${sheet?.toLowerCase()}!${box.r0},${box.c0},${box.r1},${box.c1}`;
    if (!known.has(key)) known.set(key, known.size);
    out.push({ start: m.index, end: m.index + m[0].length, sheet, box, color: known.get(key)! });
  }
  return out;
}

/** The function the caret is inside, and which of its arguments. */
export function around(text: string, caret: number): { name: string; argument: number } | null {
  if (!text.startsWith("=")) return null;
  const open: { name: string; argument: number }[] = [];
  let last = "";
  for (const m of text.slice(0, caret).matchAll(TOKEN)) {
    const t = m[0];
    if (t === "(") open.push({ name: last.toUpperCase(), argument: 0 });
    else if (t === "{") open.push({ name: "{", argument: 0 });
    else if (t === ")" || t === "}") open.pop();
    else if ((t === "," || t === ";") && open.length) open.at(-1)!.argument++;
    last = /^[\p{L}_]/u.test(t) ? t : "";
  }
  for (let i = open.length - 1; i >= 0; i--) if (open[i]!.name && open[i]!.name !== "{") return open[i]!;
  return null;
}

/** The start of a function name being typed at the caret. */
export function typing(text: string, caret: number): { start: number; word: string } | null {
  if (!text.startsWith("=") || /^[\p{L}\p{N}_.(!]/u.test(text.slice(caret))) return null;
  let word = "", start = 0;
  for (const m of text.slice(0, caret).matchAll(TOKEN)) { word = m[0]; start = m.index; }
  return /^[\p{L}_][\p{L}\p{N}_.]*$/u.test(word) ? { start, word: word.toUpperCase() } : null;
}

export function suggestions(word: string) {
  const starts = FUNCTIONS.filter(f => f.name.startsWith(word));
  return [...starts, ...(word.length > 2 ? FUNCTIONS.filter(f => !f.name.startsWith(word) && f.name.includes(word)) : [])];
}

/** Which described argument is number `index`, counting on through repeated ones. */
export function argumentAt(args: string[], index: number) {
  const more = args.indexOf("…");
  if (more < 0 || index < more) return Math.min(index, args.length - 1);
  // Repeats the numbered arguments before the dots: value1, or range1 and condition1.
  let first = more;
  while (first > 0 && /\d\]?$/.test(args[first - 1]!)) first--;
  const numbers = new Set(args.slice(first, more).map(a => /(\d)\]?$/.exec(a)?.[1]));
  const each = Math.max(1, Math.round((more - first) / Math.max(1, numbers.size)));
  return more - each + ((index - more) % each);
}
