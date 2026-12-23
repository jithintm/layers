import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { Icon } from "@/registry/lib/icons";
import { columnName, type FilterView } from "../api";

interface Props {
  filter: FilterView;
  onOpen(col: number): void;
  /** One column, or all of them. */
  onClear(cols: number[]): void;
}

/** What is being filtered, above the sheet. */
export function FilterChips({ filter, onOpen, onClear }: Props) {
  return (
    <div className="chips" role="group" aria-label="Filters">
      {filter.chips.map(chip => {
        const title = chip.title || `Column ${columnName(chip.col)}`;
        const what = chip.shown === chip.values.length && chip.shown ? chip.values.map(v => v || "(Blanks)").join(", ") : `${chip.shown} of ${chip.of}`;
        return (
          <span key={chip.col} className="chip">
            <button type="button" title={`${title}: ${what}. Click to change.`} onClick={() => onOpen(chip.col)}>{title}: <b>{what}</b></button>
            <button type="button" aria-label={`Clear the filter on ${title}`} title="Clear" onClick={() => onClear([chip.col])}><Icon icon={Cancel01Icon} size={14} /></button>
          </span>
        );
      })}
      {filter.chips.length > 1 && <button type="button" className="chips-clear" onClick={() => onClear(filter.chips.map(c => c.col))}>Clear all</button>}
      <span className="chips-count" role="status">{filter.shown} of {filter.total} rows</span>
    </div>
  );
}
