import { test } from "node:test";
import assert from "node:assert/strict";
import { argumentAt, around, references, suggestions, typing } from "../src/formula";

const names = (f: string) => references(f).map(r => `${r.sheet ?? ""}!${r.box.r0},${r.box.c0}:${r.box.r1},${r.box.c1}#${r.color}`);

test("finds cells, ranges and other sheets, not text or functions", () => {
  assert.deepEqual(names('=SUM(B2:$B$4)+A1*"C3"+a1'), ["!2,2:4,2#0", "!1,1:1,1#1", "!1,1:1,1#1"]);
  assert.deepEqual(names("='My ''x'' data'!C3+Sheet2!A:B"), ["My 'x' data!3,3:3,3#0", "Sheet2!1,1:1048576,2#1"]);
  assert.deepEqual(names("=LOG10(4)+TAXES2024+1:3"), ["!1,1:3,16384#0"]);
  assert.deepEqual(names('="A1'), []);
  assert.deepEqual(names("A1+B2"), []);
  assert.deepEqual(references("=B2").map(r => [r.start, r.end]), [[1, 3]]);
});

test("knows the function and argument at the caret", () => {
  const f = '=IF(SUM(A1,B1)>2,"a,b",3)';
  assert.deepEqual(around(f, 11), { name: "SUM", argument: 1 });
  assert.deepEqual(around(f, f.length - 1), { name: "IF", argument: 2 });
  assert.equal(around(f, f.length), null);
  assert.deepEqual(around("=SUM((1+2", 9), { name: "SUM", argument: 0 });
});

test("suggests while a name is typed", () => {
  assert.deepEqual(typing("=1+su", 5), { start: 3, word: "SU" });
  assert.equal(typing("=SUM(", 5), null);
  assert.equal(typing('="su', 4), null);
  assert.equal(suggestions("A1").length, 0);
  assert.equal(suggestions("SU")[0]!.name, "SUM");
  assert.ok(suggestions("LOOKUP").some(f => f.name === "XLOOKUP"));
});

test("repeated arguments keep counting", () => {
  assert.equal(argumentAt(["number1", "[number2]", "…"], 5), 1);
  const sumifs = ["sum_range", "range1", "condition1", "…"];
  assert.deepEqual([0, 1, 2, 3, 4].map(i => argumentAt(sumifs, i)), [0, 1, 2, 1, 2]);
  assert.equal(argumentAt(["value", "if_error"], 7), 1);
});
