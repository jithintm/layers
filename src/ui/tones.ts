/** Fill and text colours that read well together, in both light and dark. The first four are Excel's own. */
export const COLORS: [name: string, fill: string, ink: string][] = [
  ["Green", "#C6EFCE", "#006100"], ["Yellow", "#FFEB9C", "#7F6000"], ["Red", "#FFC7CE", "#9C0006"], ["Blue", "#DCE9FB", "#1F4E8C"],
  ["Orange", "#FCE0C8", "#8A3F00"], ["Purple", "#E7DDFB", "#54309A"], ["Teal", "#CDEFEA", "#0B5B52"], ["Pink", "#FBD9EA", "#8E1C5A"], ["Gray", "#E3E5E8", "#3F4650"],
];

const USUAL: [words: RegExp, name: string][] = [
  [/^(done|complete|completed|finished|paid|yes|approved|active|delivered|passed|ok)$/i, "Green"],
  [/^(in progress|doing|started|ongoing|open|sent|shipped)$/i, "Blue"],
  [/^(in review|review|pending|waiting|on hold|maybe|medium)$/i, "Orange"],
  [/^(late|overdue|blocked|no|rejected|failed|cancell?ed|unpaid|urgent|high)$/i, "Red"],
  [/^(to do|todo|not started|new|draft|later|none|low|backlog)$/i, "Gray"],
];

/** A colour for each choice: the one people expect for common words, then the ones not used yet. */
export function suggested(texts: string[]) {
  const names = texts.map(t => USUAL.find(([words]) => words.test(t.trim()))?.[1] ?? "");
  const free = COLORS.filter(([name]) => !names.includes(name));
  let n = 0;
  return names.map(name => COLORS.find(c => c[0] === name) ?? (free.length ? free : COLORS)[n++ % (free.length || COLORS.length)]!);
}
