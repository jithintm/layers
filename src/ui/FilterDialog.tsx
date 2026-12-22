import { useEffect, useState } from "react";
import { Button } from "@/registry/components/button/button";
import { Checkbox } from "@/registry/components/checkbox/checkbox";
import { Dialog, DialogContent } from "@/registry/components/dialog/dialog";
import type { FilterValue } from "../api";

const SHOWN = 300;

export interface FilterRequest { col: number; title: string; values: FilterValue[]; excluded: string[] }

interface Props {
  request: FilterRequest | null;
  onClose(): void;
  onApply(col: number, excluded: string[]): void;
  onSort(col: number, ascending: boolean): void;
}

export function FilterDialog({ request, onClose, onApply, onSort }: Props) {
  const [query, setQuery] = useState("");
  const [off, setOff] = useState(new Set<string>());

  useEffect(() => {
    setQuery("");
    setOff(new Set(request?.values.filter(v => !v.shown).map(v => v.value)));
  }, [request]);

  const needle = query.toLowerCase();
  const matches = (request?.values ?? []).filter(v => (v.value || "(Blanks)").toLowerCase().includes(needle));
  const all = matches.every(v => !off.has(v.value));
  const toggle = (values: string[], on: boolean) => setOff(before => {
    const next = new Set(before);
    for (const v of values) if (on) next.delete(v); else next.add(v);
    return next;
  });

  function apply() {
    if (!request) return;
    // With a search typed, only the matches that are ticked stay, as in Excel.
    const hidden = request.values.filter(v => off.has(v.value) || (needle && !matches.includes(v))).map(v => v.value);
    // Values not listed, because other columns hide them, keep their setting.
    const listed = new Set(request.values.map(v => v.value));
    onApply(request.col, [...request.excluded.filter(v => !listed.has(v)), ...hidden]);
    onClose();
  }

  return (
    <Dialog open={!!request} onOpenChange={open => !open && onClose()}>
      {request && (
        <DialogContent title={`Filter “${request.title}”`}>
          <form className="filter-form" onSubmit={e => { e.preventDefault(); apply(); }}>
            <div className="filter-row">
              <Button type="button" variant="secondary" size="sm" onClick={() => { onSort(request.col, true); onClose(); }}>Sort A → Z</Button>
              <Button type="button" variant="secondary" size="sm" onClick={() => { onSort(request.col, false); onClose(); }}>Sort Z → A</Button>
            </div>
            <input className="filter-search" autoFocus aria-label="Search values" placeholder="Search values" value={query} onChange={e => setQuery(e.target.value)} />
            <div className="filter-values">
              <Checkbox label={needle ? "Select all results" : "Select all"} checked={all} onCheckedChange={v => toggle(matches.map(m => m.value), v === true)} />
              {matches.slice(0, SHOWN).map(v => (
                <Checkbox key={v.value} label={`${v.value || "(Blanks)"}  ·  ${v.count}`} checked={!off.has(v.value)} onCheckedChange={on => toggle([v.value], on === true)} />
              ))}
              {matches.length > SHOWN && <p>{matches.length - SHOWN} more. Search to find them.</p>}
            </div>
            <div className="filter-row end">
              <Button type="button" variant="ghost" size="sm" onClick={() => { onApply(request.col, []); onClose(); }}>Clear</Button>
              <Button type="button" variant="ghost" size="sm" onClick={onClose}>Cancel</Button>
              <Button type="submit" size="sm">Apply</Button>
            </div>
          </form>
        </DialogContent>
      )}
    </Dialog>
  );
}
