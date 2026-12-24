import { useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Choice, ChoiceList } from "../api";
import type { HelpHandle } from "./FormulaHelp";

export interface Spot { left: number; top: number; right: number; bottom: number }

/** Beside a cell: below it, or above when there is no room. */
function place(at: Spot, width: number, height: number) {
  const left = Math.max(8, Math.min(at.left, window.innerWidth - width - 8));
  return at.bottom + height + 8 < window.innerHeight ? { left, top: at.bottom + 4 } : { left, top: Math.max(8, at.top - height - 4) };
}

interface ListProps {
  ref: React.Ref<HelpHandle>;
  at: Spot;
  items: Choice[];
  value: string;
  onPick(input: string): void;
  onClose(): void;
}

/** Choices with the text in them, the ones that start with it first. */
export function matching(items: Choice[], typed: string) {
  const want = typed.trim().toLowerCase();
  const rank = (k: Choice) => { const t = k.text.toLowerCase(); return t === want ? 0 : t.startsWith(want) ? 1 : t.split(/\s+/).some(w => w.startsWith(want)) ? 2 : t.includes(want) ? 3 : 4; };
  return items.map(k => ({ k, n: rank(k) })).filter(e => e.n < 4).sort((a, b) => a.n - b.n).map(e => e.k);
}

/** The choice an entry means, or nothing when it stays as typed. Where other values may be kept, only an exact or picked one counts. */
export function choiceFor(list: ChoiceList, typed: string, picked: string): Choice | undefined {
  if (picked) return list.items.find(k => k.text === picked);
  const best = matching(list.items, typed)[0];
  return best && (list.strict || best.text.toLowerCase() === typed.trim().toLowerCase()) ? best : undefined;
}

/** A choice, in its colour when it has one. */
export function ChoiceText({ text, fill, ink }: Pick<Choice, "text" | "fill" | "ink">) {
  return fill ? <span className="chip" style={{ background: fill, color: ink || "#111111" }}>{text}</span> : <>{text}</>;
}

/** The entries of a cell's list. The keyboard stays in the grid. */
export function ListPopup({ ref, at, items, value, onPick, onClose }: ListProps) {
  const [active, setActive] = useState(() => Math.max(0, items.findIndex(i => i.text === value)));
  const panel = useRef<HTMLDivElement>(null);
  const [spot, setSpot] = useState<React.CSSProperties>({ visibility: "hidden" });
  const width = Math.max(140, Math.min(320, at.right - at.left));

  useLayoutEffect(() => setSpot(place(at, panel.current!.offsetWidth, panel.current!.offsetHeight)), [at]);
  useEffect(() => { panel.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }); }, [active]);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    // The button beside the cell closes the list itself.
    const away = (e: Event) => { const on = e.target as Element; if (!panel.current?.contains(on) && !on.closest?.("[data-list]")) close.current(); };
    const leave = () => close.current();
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("scroll", away, true);
    window.addEventListener("resize", leave);
    window.addEventListener("blur", leave);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("scroll", away, true);
      window.removeEventListener("resize", leave);
      window.removeEventListener("blur", leave);
    };
  }, []);

  useImperativeHandle(ref, () => ({
    key: event => {
      const { key } = event, last = items.length - 1;
      const to = { ArrowDown: active === last ? 0 : active + 1, ArrowUp: active ? active - 1 : last, Home: 0, End: last }[key];
      if (["Shift", "Meta", "Alt", "Control"].includes(key)) return false;
      if (to !== undefined && items.length && !(key === "ArrowUp" && event.altKey)) setActive(to);
      else if ((key === "Enter" || key === "Tab") && items[active]) onPick(items[active].input);
      else {
        // Anything else is meant for the grid, except the keys that close the list.
        onClose();
        if (key !== "Escape" && key !== "Enter" && key !== "ArrowUp") return false;
      }
      event.preventDefault();
      return true;
    },
  }));

  return createPortal(
    <div ref={panel} className="help choices" style={{ minWidth: width, ...spot }} onMouseDown={e => e.preventDefault()}>
      {items.length ? (
        <ul role="listbox" aria-label="Choices">
          {items.map((k, i) => <li key={i} role="option" aria-selected={i === active} data-now={k.text === value || undefined} onPointerMove={() => setActive(i)} onClick={() => onPick(k.input)}><ChoiceText {...k} /></li>)}
        </ul>
      ) : <p className="help-keys">This list is empty.</p>}
    </div>,
    document.body,
  );
}

/** A comment made in Excel. Reading only. */
export function CommentCard({ at, text }: { at: Spot; text: string }) {
  const card = useRef<HTMLDivElement>(null);
  const [spot, setSpot] = useState<React.CSSProperties>({ visibility: "hidden" });
  useLayoutEffect(() => {
    const { offsetWidth: w, offsetHeight: h } = card.current!;
    setSpot(at.right + w + 34 < window.innerWidth
      // Clear of the button that opens a cell's list.
      ? { left: at.right + 26, top: Math.max(8, Math.min(at.top, window.innerHeight - h - 8)) }
      : place(at, w, h));
  }, [at, text]);
  return createPortal(<div ref={card} className="help comment" role="tooltip" style={spot}>{text}</div>, document.body);
}
