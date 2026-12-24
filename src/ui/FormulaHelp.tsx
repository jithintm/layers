import { useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import { argumentAt, around, FUNCTIONS, suggestions, typing } from "../formula";

export interface HelpHandle { key(event: React.KeyboardEvent<HTMLTextAreaElement>): boolean }

interface Props {
  ref: Ref<HelpHandle>;
  value: string;
  /** The text field the formula is typed in. */
  field(): HTMLTextAreaElement | null;
  onValue(value: string): void;
  /** Names and other sheets, and what to type for each. */
  others: Other[];
}
export interface Other { label: string; insert: string; about: string }

const WIDTH = 340;

/** Under the cell: functions that match what is typed, then what the current one needs. */
export function FormulaHelp({ ref, value, field, onValue, others }: Props) {
  const [caret, setCaret] = useState(value.length);
  const [at, setAt] = useState(0);
  const [hidden, setHidden] = useState("");
  const [spot, setSpot] = useState<React.CSSProperties | null>(null);
  const panel = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const read = () => { const node = field(); if (node && document.activeElement === node) setCaret(node.selectionStart); };
    read();
    document.addEventListener("selectionchange", read);
    return () => document.removeEventListener("selectionchange", read);
  }, [value]);

  const word = typing(value, caret);
  const list = word && hidden !== `${word.start}` ? [
    ...others.filter(o => o.label.toUpperCase().startsWith(word.word) && o.label.toUpperCase() !== word.word),
    ...suggestions(word.word).map(f => ({ label: f.name, insert: `${f.name}(`, about: f.about })),
  ] : [];
  const inside = around(value, caret);
  const now = inside && hidden !== "help" ? FUNCTIONS.find(f => f.name === inside.name) : undefined;
  const open = list.length > 0 || !!now;
  const active = Math.min(at, list.length - 1);
  useEffect(() => setAt(0), [word?.word]);
  useEffect(() => { panel.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }); }, [active]);

  useLayoutEffect(() => {
    const node = field();
    if (!node || !open) { setSpot(null); return; }
    const box = node.getBoundingClientRect(), tall = panel.current?.offsetHeight ?? 60;
    const left = Math.max(8, Math.min(box.left, window.innerWidth - WIDTH - 8));
    setSpot(box.bottom + tall + 12 < window.innerHeight ? { left, top: box.bottom + 4 } : { left, bottom: window.innerHeight - box.top + 4 });
  }, [value, caret, open, list.length]);

  function accept(insert: string) {
    const node = field();
    if (!node || !word) return;
    const after = value.slice(caret), next = `${value.slice(0, word.start)}${insert}${after}`;
    const to = word.start + insert.length;
    // Set before the state so neither React nor the grid moves the caret.
    node.value = next;
    node.setSelectionRange(to, to);
    setCaret(to);
    onValue(next);
  }

  useImperativeHandle(ref, () => ({
    key: event => {
      if (!open || event.nativeEvent.isComposing) return false;
      if (event.key === "Escape") { setHidden(list.length ? `${word!.start}` : "help"); event.preventDefault(); return true; }
      if (!list.length) return false;
      if (event.key === "Tab" && !event.shiftKey) { accept(list[active]!.insert); event.preventDefault(); return true; }
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        setAt((active + (event.key === "ArrowDown" ? 1 : -1) + list.length) % list.length);
        event.preventDefault();
        return true;
      }
      return false;
    },
  }));

  if (!open) return null;
  const which = now ? argumentAt(now.args, inside!.argument) : -1;
  return (
    <div ref={panel} className="help" style={{ width: WIDTH, ...(spot ?? { visibility: "hidden" }) }} onPointerDown={e => e.preventDefault()} onMouseDown={e => e.preventDefault()}>
      {list.length > 0 ? (
        <>
          <ul role="listbox" aria-label="Functions">
            {list.slice(0, 40).map((f, i) => (
              <li key={f.insert} role="option" aria-selected={i === active} onPointerMove={() => setAt(i)} onClick={() => accept(f.insert)}><b>{f.label}</b><span>{f.about}</span></li>
            ))}
          </ul>
          <p className="help-keys">Tab to use it · Esc to close</p>
        </>
      ) : (
        <div className="help-now" role="status">
          <code>{now!.name}({now!.args.map((a, i) => <span key={i}>{i > 0 && ", "}{i === which ? <b>{a}</b> : a}</span>)})</code>
          <p>{now!.about}</p>
        </div>
      )}
    </div>
  );
}
