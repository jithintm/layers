import { test } from "node:test";
import assert from "node:assert/strict";
import { TONES } from "../src/formula";
import { contrast, fromLch, mix, over, readable, toLch, worst } from "../src/theme/color";
import { LOOKS, PLAIN } from "../src/theme/looks";
import { chromeOf, CODE, ease, findLook, readLook, sheetVars, tokens, type Look, type Mode } from "../src/theme/theme";

const reads = (color: string | undefined, on: string[], name: string, ratio = 4.5) => assert.ok(worst(color!, on) >= ratio, `${name}: ${color} on ${on} is ${worst(color!, on).toFixed(2)}`);

test("colour maths", () => {
  for (const c of ["#ff0000", "#1e1e2e", "#89b4fa", "#ffffff", "#000000", "#7f7f7f"]) assert.equal(fromLch(toLch(c)), c);
  assert.ok(Math.abs(contrast("#ffffff", "#000000") - 21) < 0.01);
  assert.equal(mix("#000000", "#ffffff", 1), "#ffffff");
  assert.equal(over("#ffffff", "#000000", 0.5), "#808080");
  for (const bg of ["#ffffff", "#ffff00", "#1a1b26", "#767676"]) reads(readable("#888888", [bg], 4.5), [bg], "grey");
});

const wild: Look[] = [["#ffff00"], ["#000000"], ["#ffffff"], ["#ff0000", "#00ff00", "#0000ff"]].flatMap((colors, i) => [0, 100].map(strength => ({ id: `w${i}`, name: "w", colors, angle: 0, strength, grain: 50, light: { accent: "#ffff00" }, dark: { accent: "#000033" } })));

test("text reads in every theme, however the sliders are set", () => {
  assert.deepEqual([...TONES].sort(), [...CODE].sort());
  for (const look of [...LOOKS, ...wild]) for (const mode of ["light", "dark"] as Mode[]) for (const by of [0, 0.5, 1]) for (const see of [0, 0.5, 1]) {
    const { vars, dark } = tokens(look, mode, by, see), name = `${look.name} ${look.colors} ${mode} ${by} ${see}`;
    assert.equal(dark, mode === "dark", name);
    const stops = chromeOf(look, mode).map(c => ease(c, by)), back = [vars.surface!, vars["surface-muted"]!];
    for (const k of ["foreground", "text-secondary", "text-muted", "link-accent", "danger", ...CODE.map(c => `tone-${c}`)]) reads(vars[k], back, `${name} ${k}`);
    for (const k of ["side-foreground", "side-text-secondary", "side-text-muted", "side-accent"]) reads(vars[k], stops, `${name} ${k}`);
    assert.ok(contrast(vars.accent!, vars["accent-foreground"]!) >= 4.5, name);
    assert.equal("cells" in vars, see > 0);
    if (!see) continue;
    const cells = stops.map(c => over(vars.surface!, c, 1 - see));
    for (const k of ["cell-foreground", "cell-secondary", "cell-danger", ...CODE.map(c => `cell-${c}`)]) reads(vars[k], cells, `${name} ${k}`);
  }
});

test("text reads on a work area of any color", () => {
  for (const look of [...LOOKS, ...wild]) for (const color of ["#ffffff", "#fbf4e4", "#e4e4e6", "#232a36", "#2a2a2d", "#19191b", "#000000", "#ff0000", "#777777", "#ffff00", "#0000ff"]) {
    const vars = sheetVars(look, color);
    assert.equal(vars["cell-fill"], color);
    for (const k of ["cell-foreground", "cell-secondary", "cell-danger", "cell-accent", ...CODE.map(c => `cell-${c}`)]) reads(vars[k], [color], `${look.name} ${color} ${k}`);
  }
});

test("saved themes survive copy and paste, and nonsense is refused", () => {
  assert.equal(LOOKS[0], PLAIN);
  assert.equal(new Set(LOOKS.map(l => l.id)).size, LOOKS.length);
  assert.equal(findLook("gone", []), PLAIN);
  for (const l of LOOKS) assert.deepEqual(readLook(JSON.parse(JSON.stringify(l)), l.id), l);
  assert.equal(readLook({ colors: ["#123456"], light: { lines: "#abcdef" } }, "x")!.light.lines, "#abcdef");
  assert.equal(readLook({ colors: ["red; }"] }, "x"), null);
  assert.equal(readLook(null, "x"), null);
  const odd = readLook({ colors: ["#123456"], angle: "x", grain: 9e9, dark: { text: "url(x)", chrome: [1] } }, "x")!;
  assert.deepEqual([odd.angle, odd.grain, odd.dark], [160, 100, {}]);
});
