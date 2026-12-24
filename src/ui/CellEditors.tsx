/** Small cards beside a cell: its comment, its link, and why something typed does not fit. */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Button } from "@/registry/components/button/button";
import { Input } from "@/registry/components/input/input";
import type { Choice } from "../api";
import { ChoiceText, type Spot } from "./ListPopup";

function Card({ at, label, children, onClose }: { at: Spot; label: string; children: React.ReactNode; onClose(save: boolean): void }) {
  const card = useRef<HTMLDivElement>(null);
  const [spot, setSpot] = useState<React.CSSProperties>({ opacity: 0 });
  useLayoutEffect(() => {
    const { offsetWidth: w, offsetHeight: h } = card.current!;
    const beside = at.right + w + 16 < window.innerWidth;
    setSpot({ left: beside ? at.right + 8 : Math.max(8, Math.min(at.left, window.innerWidth - w - 8)), top: Math.max(8, Math.min(beside ? at.top : at.bottom + 6, window.innerHeight - h - 8)) });
  }, [at]);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const away = (e: PointerEvent) => { if (!card.current?.contains(e.target as Node)) close.current(true); };
    window.addEventListener("pointerdown", away, true);
    return () => window.removeEventListener("pointerdown", away, true);
  }, []);
  return createPortal(
    <div ref={card} className="help cell-card" role="dialog" aria-label={label} style={spot} onKeyDown={e => {
      e.stopPropagation();
      if (e.key === "Escape") { e.preventDefault(); onClose(false); }
    }}>{children}</div>, document.body);
}

export function NoteCard({ at, text, onSave, onClose }: { at: Spot; text: string; onSave(text: string): void; onClose(): void }) {
  const [value, setValue] = useState(text);
  const field = useRef<HTMLTextAreaElement>(null);
  useEffect(() => { const n = field.current!; n.focus(); n.setSelectionRange(n.value.length, n.value.length); }, []);
  const done = (save: boolean) => { if (save && value.trim() !== text.trim()) onSave(value.trim()); onClose(); };
  return (
    <Card at={at} label="Comment" onClose={done}>
      <textarea ref={field} className="field" rows={4} aria-label="Comment" placeholder="Write a comment" value={value} onChange={e => setValue(e.target.value)}
        onKeyDown={e => { if (e.key === "Enter" && e.metaKey) { e.preventDefault(); done(true); } }} />
      <div className="panel-actions">
        {text && <Button variant="ghost" size="sm" onClick={() => { onSave(""); onClose(); }}>Remove</Button>}
        <Button size="sm" onClick={() => done(true)}>Save</Button>
      </div>
    </Card>
  );
}

export function LinkCard({ at, to, text, onSave, onRemove, onClose }: {
  at: Spot; to: string; text: string; onSave(to: string, text: string): Promise<boolean>; onRemove?(): void; onClose(): void;
}) {
  const [address, setAddress] = useState(to), [words, setWords] = useState(text);
  return (
    <Card at={at} label="Link" onClose={() => onClose()}>
      <form className="stack" onSubmit={e => { e.preventDefault(); if (address.trim()) void onSave(address, words).then(ok => { if (ok) onClose(); }); }}>
        <Input label="Link to" autoFocus placeholder="example.com, a mail address or #Sheet2!A1" value={address} onChange={e => setAddress(e.target.value)} />
        <Input label="Text to show" value={words} onChange={e => setWords(e.target.value)} />
        <div className="panel-actions">
          {onRemove && <Button type="button" variant="ghost" size="sm" onClick={() => { onRemove(); onClose(); }}>Remove</Button>}
          <Button size="sm" type="submit" disabled={!address.trim()}>Save</Button>
        </div>
      </form>
    </Card>
  );
}

/** Other entries of the column that start with what is typed. The keyboard stays in the cell. */
export function SuggestList({ at, items, active, choices, onPick }: { at: Spot; items: string[]; active: number; choices?: Choice[]; onPick(value: string): void }) {
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => { list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }); }, [active, items]);
  const tall = Math.min(items.length, 8) * 30 + 40;
  const place = at.bottom + tall + 8 < window.innerHeight ? { top: at.bottom + 4 } : { bottom: window.innerHeight - at.top + 4 };
  return createPortal(
    <div className="help choices" style={{ left: Math.min(at.left, window.innerWidth - 220), minWidth: Math.max(160, at.right - at.left), ...place }} onMouseDown={e => e.preventDefault()} onPointerDown={e => e.stopPropagation()}>
      <ul ref={list} role="listbox" aria-label={choices ? "Choices" : "Suggestions"}>{items.map((t, i) => <li key={t} role="option" aria-selected={i === active} onClick={() => onPick(t)}>{choices ? <ChoiceText {...(choices.find(k => k.text === t) ?? { text: t, fill: null, ink: null })} /> : t}</li>)}</ul>
      <p className="help-keys">↓ to choose · Enter to use it</p>
    </div>, document.body);
}

/** Why something typed can't stay, beside the cell it is still being typed in. */
export function Refusal({ at, text }: { at: Spot; text: string }) {
  const above = at.top > 90;
  return createPortal(<div className="help comment refusal" role="alert" style={{ left: Math.max(8, Math.min(at.left, window.innerWidth - 300)), ...(above ? { bottom: window.innerHeight - at.top + 6 } : { top: at.bottom + 6 }) }}>{text}</div>, document.body);
}
