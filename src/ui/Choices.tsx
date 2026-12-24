import { useRef, useState } from "react";
import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { Icon } from "@/registry/lib/icons";
import { Button } from "@/registry/components/button/button";
import { COLORS, suggested } from "./tones";

export interface ChoiceRow { text: string; fill: string; ink: string }
export const plainRow = (text = ""): ChoiceRow => ({ text, fill: "", ink: "" });

/** The choices of a dropdown list and the colour each gives its cell. With `fixed`, the text comes from cells. */
export function Choices({ rows, fixed, onChange }: { rows: ChoiceRow[]; fixed?: boolean; onChange(rows: ChoiceRow[]): void }) {
  const [picking, setPicking] = useState(-1);
  const box = useRef<HTMLUListElement>(null);
  const set = (i: number, next: Partial<ChoiceRow>) => onChange(rows.map((r, n) => (n === i ? { ...r, ...next } : r)));
  const focus = (i: number) => requestAnimationFrame(() => box.current?.querySelectorAll<HTMLInputElement>("input")[i]?.focus());
  /** Several at once: Excel keeps typed choices apart with commas, so a comma starts the next one too. */
  const split = (i: number, text: string) => {
    const parts = text.split(/[\n\r,]+/).map(t => t.trim());
    const last = parts.length - 1;
    onChange([...rows.slice(0, i), { ...rows[i]!, text: parts[0]! }, ...parts.slice(1).filter((t, n) => t || n === last - 1).map(plainRow), ...rows.slice(i + 1)]);
    focus(i + last);
  };
  const add = (i: number) => { onChange([...rows.slice(0, i), plainRow(), ...rows.slice(i)]); setPicking(-1); focus(i); };
  const remove = (i: number) => { onChange(rows.length > 1 ? rows.filter((_, n) => n !== i) : [plainRow()]); setPicking(-1); focus(Math.max(0, i - 1)); };
  const named = rows.filter(r => r.text.trim()), colored = named.some(r => r.fill);
  const colorAll = () => { const picks = suggested(rows.map(r => r.text)); onChange(rows.map((r, i) => (r.text.trim() ? { ...r, fill: picks[i]![1], ink: picks[i]![2] } : r))); };

  return (
    <div className="choice-rows">
      <ul ref={box}>
        {rows.map((row, i) => (
          <li key={i}>
            <div className="choice-row">
              <button type="button" className="tint" data-none={!row.fill || undefined} style={row.fill ? { background: row.fill, borderColor: row.ink } : undefined} aria-expanded={picking === i}
                aria-label={`Color for ${row.text || "this choice"}`} title="Color" onClick={() => setPicking(p => (p === i ? -1 : i))} />
              {fixed ? <span>{row.text}</span> : (
                <>
                  <input aria-label={`Choice ${i + 1}`} placeholder={i ? "Another choice" : "To do"} value={row.text}
                    onChange={e => (e.target.value.includes(",") ? split(i, e.target.value) : set(i, { text: e.target.value }))}
                    onPaste={e => { const text = e.clipboardData.getData("text").trim(); if (/[\n,]/.test(text)) { e.preventDefault(); split(i, row.text + text); } }}
                    onKeyDown={e => {
                      if (e.nativeEvent.isComposing) return;
                      if (e.key === "Enter") { e.preventDefault(); add(i + 1); }
                      else if (e.key === "Backspace" && !row.text && rows.length > 1) { e.preventDefault(); remove(i); }
                    }} />
                  <button type="button" className="panel-close" aria-label={`Remove ${row.text || "this choice"}`} title="Remove" onClick={() => remove(i)}><Icon icon={Cancel01Icon} size={14} /></button>
                </>
              )}
            </div>
            {picking === i && (
              <div className="tints" role="group" aria-label="Colors">
                <button type="button" className="tint" data-none aria-label="No color" title="No color" onClick={() => { set(i, { fill: "", ink: "" }); setPicking(-1); }} />
                {COLORS.map(([name, fill, ink]) => <button key={name} type="button" className="tint" style={{ background: fill, borderColor: ink }} aria-pressed={row.fill.toUpperCase() === fill} aria-label={name} title={name} onClick={() => { set(i, { fill, ink }); setPicking(-1); }} />)}
              </div>
            )}
          </li>
        ))}
      </ul>
      <div className="choice-actions">
        {!fixed && <Button variant="ghost" size="sm" onClick={() => add(rows.length)}>Add choice</Button>}
        {!!named.length && (colored ? <Button variant="ghost" size="sm" onClick={() => onChange(rows.map(r => plainRow(r.text)))}>Clear colors</Button> : <Button variant="ghost" size="sm" onClick={colorAll}>Color them all</Button>)}
      </div>
    </div>
  );
}
