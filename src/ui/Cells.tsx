import { Button } from "@/registry/components/button/button";
import { rangeName, type Range, type SheetInfo } from "../api";

/** Cells a panel works on. They stay put while the user looks around, until the button takes what is selected. */
export function Cells({ label, value, selected, sheets, onChange }: {
  label: string; value: Range | null; selected: Range; sheets: SheetInfo[]; onChange(range: Range): void;
}) {
  const same = value && JSON.stringify(value) === JSON.stringify(selected);
  return (
    <div className="cells">
      <span>{label}</span>
      <b>{value ? rangeName(value, sheets, selected.sheet) : "None yet"}</b>
      <Button variant="secondary" size="sm" disabled={!!same} onClick={() => onChange(selected)}>{same ? "Selected" : `Use ${rangeName(selected, sheets, selected.sheet)}`}</Button>
    </div>
  );
}
