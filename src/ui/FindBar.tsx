import { useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from "react";
import { ArrowDown01Icon, ArrowRight01Icon, ArrowUp01Icon, Cancel01Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/registry/components/button/button";
import { Checkbox } from "@/registry/components/checkbox/checkbox";
import { Icon } from "@/registry/lib/icons";
import type { Info, Matches, WorkbookApi } from "../api";

export interface FindHandle { step(by: number): void; focus(replace: boolean): void }

interface Props {
  ref: Ref<FindHandle>;
  file: WorkbookApi;
  sheet: number;
  at: { r: number; c: number };
  /** Changes when the cells may have. */
  version: string;
  replacing: boolean;
  onReplacing(on: boolean): void;
  onGo(cell: [number, number, number]): void;
  onMarks(cells: Matches["cells"], current: [number, number, number] | null): void;
  onInfo(info: Info): void;
  onMessage(text: string): void;
  onClose(): void;
}

const plural = (n: number, word: string) => `${n.toLocaleString()} ${word}${n === 1 ? "" : "s"}`;

export function FindBar({ ref, file, sheet, at, version, replacing, onReplacing, onGo, onMarks, onInfo, onMessage, onClose }: Props) {
  const [query, setQuery] = useState("");
  const [text, setText] = useState("");
  const [whole, setWhole] = useState(false);
  const [found, setFound] = useState<Matches & { query: string }>({ cells: [], total: 0, query: "" });
  const [index, setIndex] = useState(-1);
  const field = useRef<HTMLInputElement>(null), other = useRef<HTMLInputElement>(null);
  const state = useRef({ found, index, query, at, sheet, moved: false });
  Object.assign(state.current, { found, index, query, at, sheet });
  const scope = whole ? null : sheet;

  /** The first match from the selected cell on. */
  const nearest = (cells: Matches["cells"]) => {
    const { sheet, at } = state.current;
    const i = cells.findIndex(([s, r, c]) => s > sheet || (s === sheet && (r > at.r || (r === at.r && c >= at.c))));
    return cells.length ? Math.max(0, i) : -1;
  };

  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => file.findAll(query, scope).then(next => {
      if (!live) return;
      const typed = state.current.found.query !== query;
      const i = nearest(next.cells);
      setFound({ ...next, query });
      setIndex(i);
      if (typed && i >= 0) onGo(next.cells[i]!);
    }, e => onMessage(String(e))), 120);
    return () => { live = false; clearTimeout(timer); };
  }, [query, scope, version]);

  const current = found.cells[index] ?? null;
  useEffect(() => { onMarks(found.cells, current); }, [found, current]);
  useEffect(() => () => onMarks([], null), []);
  useEffect(() => { (replacing && query ? other : field).current?.focus(); }, [replacing]);

  function step(by: number) {
    const { found, index } = state.current;
    if (!found.cells.length) return;
    const next = (index + by + found.cells.length) % found.cells.length;
    setIndex(next);
    onGo(found.cells[next]!);
  }
  useImperativeHandle(ref, () => ({ step, focus: replace => { onReplacing(replace); field.current?.focus(); field.current?.select(); } }));

  async function replace(all: boolean) {
    if (!query || (!all && !current)) return;
    try {
      const { changed, info } = await file.replace(query, text, all ? scope : null, all ? null : current);
      onInfo(info);
      const left = found.total - changed;
      if (!all) { if (!changed) onMessage("That cell is a formula or is hidden, so it was left alone."); }
      else onMessage(`Replaced in ${plural(changed, "cell")}.${left > 0 ? ` ${plural(left, "cell")} left alone: formulas or hidden rows.` : ""}`);
    } catch (e) { onMessage(String(e)); }
  }

  const count = useMemo(() => (!query ? "" : found.query !== query ? "…" : !found.total ? "None" : `${(index + 1).toLocaleString()} of ${found.total.toLocaleString()}`), [query, found, index]);
  const escape = (e: React.KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); onClose(); } };

  return (
    <div className="find" role="search" onKeyDown={escape}>
      <button type="button" className="find-more" aria-label="Replace" title="Replace" aria-expanded={replacing} onClick={() => onReplacing(!replacing)}>
        <Icon icon={replacing ? ArrowDown01Icon : ArrowRight01Icon} size={14} />
      </button>
      <div className="find-rows">
        <div className="find-row">
          <div className="find-field">
            <input ref={field} aria-label="Find" placeholder="Find" value={query} onChange={e => setQuery(e.target.value)}
              onKeyDown={e => { if (e.key === "Enter") { e.preventDefault(); step(e.shiftKey ? -1 : 1); } }} />
            <span role="status">{count}</span>
          </div>
          <Button type="button" variant="ghost" size="sm" aria-label="Previous match" title="Previous (⇧⌘G)" disabled={!found.cells.length} onClick={() => step(-1)}><Icon icon={ArrowUp01Icon} size={16} /></Button>
          <Button type="button" variant="ghost" size="sm" aria-label="Next match" title="Next (⌘G)" disabled={!found.cells.length} onClick={() => step(1)}><Icon icon={ArrowDown01Icon} size={16} /></Button>
          <Button type="button" variant="ghost" size="sm" aria-label="Close find" title="Close (Esc)" onClick={onClose}><Icon icon={Cancel01Icon} size={16} /></Button>
        </div>
        {replacing && (
          <div className="find-row">
            <div className="find-field">
              <input ref={other} aria-label="Replace with" placeholder="Replace with" value={text} onChange={e => setText(e.target.value)}
                onKeyDown={e => { if (e.key === "Enter") { e.preventDefault(); void replace(false); } }} />
            </div>
            <Button type="button" variant="secondary" size="sm" disabled={!current} onClick={() => void replace(false)}>Replace</Button>
            <Button type="button" variant="secondary" size="sm" disabled={!found.total} onClick={() => void replace(true)}>All</Button>
          </div>
        )}
        <Checkbox label="Every sheet" checked={whole} onCheckedChange={on => setWhole(on === true)} />
      </div>
    </div>
  );
}
