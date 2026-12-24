import type { ReactNode } from "react";
import { FilterIcon, PaintBrush01Icon, PaintBucketIcon, Redo02Icon, SigmaIcon, Sorting05Icon, TextAlignCenterIcon, TextAlignLeftIcon, TextAlignRightIcon, TextBoldIcon, TextColorIcon, TextItalicIcon, TextStrikethroughIcon, TextUnderlineIcon, TextWrapIcon, Undo02Icon } from "@hugeicons/core-free-icons";
import { Icon } from "@/registry/lib/icons";
import { Pick } from "./Pick";
import { Button } from "@/registry/components/button/button";
import { DropdownMenu, type DropdownItem } from "@/registry/components/dropdown-menu/dropdown-menu";
import { Popover, PopoverContent, PopoverTrigger, PopoverClose } from "@/registry/components/popover/popover";
import { ToggleGroup, ToggleGroupItem } from "@/registry/components/toggle-group/toggle-group";
import { Tooltip } from "@/registry/components/tooltip/tooltip";
import type { Style } from "../api";

export const NUMBER_FORMATS: [string, string][] = [
  ["General", "general"], ["Number 1,234.50", "#,##0.00"], ["Whole number", "#,##0"], ["Percent", "0.00%"],
  ["Rupee ₹", "₹#,##0.00"], ["Dollar $", "$#,##0.00"], ["Euro €", "€#,##0.00"], ["Date 2026-12-31", "yyyy-mm-dd"],
  ["Date 31/12/2026", "dd/mm/yyyy"], ["Time 14:30", "hh:mm"], ["Scientific", "0.00E+00"], ["Text", "@"],
];

const COLORS = ["#000000", "#5f6368", "#b7b7b7", "#ffffff", "#c5221f", "#e8710a", "#f9ab00", "#188038", "#0f62e6", "#8430ce",
  "#fce8e6", "#feefe3", "#fef7e0", "#e6f4ea", "#e8f0fe", "#f3e8fd"];

interface Props {
  style: Style | null;
  canUndo: boolean;
  canRedo: boolean;
  fileItems: DropdownItem[];
  sheetItems: DropdownItem[];
  onStyle(path: string, value: string): void;
  onBorder(kind: string): void;
  onMerge(merge: boolean): void;
  onSort(ascending: boolean): void;
  filtering: boolean;
  onFilter(): void;
  onCustomSort(): void;
  painting: boolean;
  /** Picks up the look of the selection; `keep` paints until it is turned off. */
  onPaint(keep: boolean): void;
  onSum(op: string): void;
  insertItems: DropdownItem[];
  onUndo(): void;
  onRedo(): void;
}

function decimals(format: string, delta: number) {
  const base = format === "general" || format === "@" ? "0" : format;
  return base.replace(/0(\.0+)?(?=[^0.]*$)/, (_, part: string | undefined) => {
    const n = Math.max(0, Math.min(10, (part ? part.length - 1 : 0) + delta));
    return n ? `0.${"0".repeat(n)}` : "0";
  });
}

function Tool({ tip, onClick, disabled, pressed, children }: { tip: string; onClick(): void; disabled?: boolean; pressed?: boolean; children: ReactNode }) {
  return (
    <Tooltip content={tip} side="bottom">
      <Button variant={pressed ? "secondary" : "ghost"} size="sm" aria-label={tip} aria-pressed={pressed} disabled={disabled} onClick={onClick}>{children}</Button>
    </Tooltip>
  );
}

function Swatches({ label, glyph, current, onPick }: { label: string; glyph: ReactNode; current?: string; onPick(color: string): void }) {
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button variant="ghost" size="sm" aria-label={label} title={label}>
          <span className="swatch-glyph">{glyph}<i style={{ background: current || "transparent" }} /></span>
        </Button>
      </PopoverTrigger>
      <PopoverContent className="swatches">
        <div className="swatch-grid">
          {COLORS.map(c => <PopoverClose key={c} className="swatch" style={{ background: c }} aria-label={c} onClick={() => onPick(c)} />)}
        </div>
        <label className="swatch-custom">Custom <input type="color" defaultValue={current || "#0f62e6"} onChange={e => onPick(e.target.value)} /></label>
        <PopoverClose asChild><Button variant="secondary" size="sm" onClick={() => onPick("")}>No color</Button></PopoverClose>
      </PopoverContent>
    </Popover>
  );
}

export function Toolbar(p: Props) {
  const s = p.style;
  const format = s?.num_fmt ?? "general";
  const marks = [s?.font.b && "b", s?.font.i && "i", s?.font.u && "u", s?.font.strike && "strike"].filter(Boolean) as string[];
  const align = s?.alignment?.horizontal ?? "";
  return (
    <div className="toolbar" role="toolbar" aria-label="Formatting" data-tauri-drag-region onMouseDown={e => { if ((e.target as HTMLElement).closest("button")) e.preventDefault(); }}>
      <DropdownMenu label="File" items={p.fileItems} />
      <Tool tip="Undo (⌘Z)" disabled={!p.canUndo} onClick={p.onUndo}><Icon icon={Undo02Icon} size={16} /></Tool>
      <Tool tip="Redo (⇧⌘Z)" disabled={!p.canRedo} onClick={p.onRedo}><Icon icon={Redo02Icon} size={16} /></Tool>
      <Tooltip content={p.painting ? "Stop painting (Esc)" : "Copy this look onto other cells. Double-click to paint many."} side="bottom">
        <Button variant={p.painting ? "secondary" : "ghost"} size="sm" aria-label="Copy the look" aria-pressed={p.painting} onClick={() => p.onPaint(false)} onDoubleClick={() => p.onPaint(true)}><Icon icon={PaintBrush01Icon} size={16} /></Button>
      </Tooltip>
      <span className="divider" />
      <Pick label="Number format" className="pick-format" value={NUMBER_FORMATS.some(([, v]) => v === format) ? format : ""} placeholder="Custom"
        options={NUMBER_FORMATS.map(([label, value]) => ({ label, value }))} onChange={v => p.onStyle("num_fmt", v)} />
      <Tool tip="Fewer decimals" onClick={() => p.onStyle("num_fmt", decimals(format, -1))}>.0←</Tool>
      <Tool tip="More decimals" onClick={() => p.onStyle("num_fmt", decimals(format, 1))}>.00→</Tool>
      <span className="divider" />
      <Pick label="Font size" className="pick-size" value={String(s?.font.sz ?? 12)}
        options={[...new Set([8, 9, 10, 11, 12, 13, 14, 16, 18, 20, 24, 28, 36, 48, s?.font.sz ?? 12])].sort((a, b) => a - b).map(n => ({ label: String(n), value: String(n) }))}
        onChange={v => p.onStyle("font.size", v)} />
      <ToggleGroup type="multiple" label="Text style" size="sm" value={marks} onValueChange={next => {
        for (const k of ["b", "i", "u", "strike"]) if (next.includes(k) !== marks.includes(k)) p.onStyle(`font.${k}`, String(next.includes(k)));
      }}>
        <ToggleGroupItem value="b" label="Bold"><Icon icon={TextBoldIcon} size={16} /></ToggleGroupItem>
        <ToggleGroupItem value="i" label="Italic"><Icon icon={TextItalicIcon} size={16} /></ToggleGroupItem>
        <ToggleGroupItem value="u" label="Underline"><Icon icon={TextUnderlineIcon} size={16} /></ToggleGroupItem>
        <ToggleGroupItem value="strike" label="Strikethrough"><Icon icon={TextStrikethroughIcon} size={16} /></ToggleGroupItem>
      </ToggleGroup>
      <Swatches label="Text color" glyph={<Icon icon={TextColorIcon} size={16} />} current={s?.font.color} onPick={c => p.onStyle("font.color", c)} />
      <Swatches label="Fill color" glyph={<Icon icon={PaintBucketIcon} size={16} />} current={s?.fill.color} onPick={c => p.onStyle("fill.color", c)} />
      <span className="divider" />
      <span className="icon-menu" title="Alignment and wrapping"><DropdownMenu label="Align" icon={<Icon icon={align === "center" ? TextAlignCenterIcon : align === "right" ? TextAlignRightIcon : TextAlignLeftIcon} size={16} />} items={[
        { label: "Left", icon: <Icon icon={TextAlignLeftIcon} size={16} />, onSelect: () => p.onStyle("alignment.horizontal", "left") },
        { label: "Center", icon: <Icon icon={TextAlignCenterIcon} size={16} />, onSelect: () => p.onStyle("alignment.horizontal", "center") },
        { label: "Right", icon: <Icon icon={TextAlignRightIcon} size={16} />, onSelect: () => p.onStyle("alignment.horizontal", "right") },
        { label: s?.alignment?.wrap_text ? "Stop wrapping text" : "Wrap text", separatorBefore: true, icon: <Icon icon={TextWrapIcon} size={16} />, onSelect: () => p.onStyle("alignment.wrap_text", String(!s?.alignment?.wrap_text)) },
      ]} /></span>
      <DropdownMenu label="Cells" items={[
        { label: "All borders", onSelect: () => p.onBorder("All") },
        { label: "Outer border", onSelect: () => p.onBorder("Outer") },
        { label: "Bottom border", onSelect: () => p.onBorder("Bottom") },
        { label: "No border", onSelect: () => p.onBorder("None") },
        { label: "Merge cells", separatorBefore: true, onSelect: () => p.onMerge(true) },
        { label: "Unmerge cells", onSelect: () => p.onMerge(false) },
        ...p.sheetItems.map((item, i) => (i === 0 ? { ...item, separatorBefore: true } : item)),
      ]} />
      <span className="divider" />
      <Tool tip={p.filtering ? "Remove filter (⇧⌘F)" : "Filter (⇧⌘F)"} pressed={p.filtering} onClick={p.onFilter}><Icon icon={FilterIcon} size={16} /></Tool>
      <span className="icon-menu" title="Sum, average and more"><DropdownMenu label="Sum" icon={<Icon icon={SigmaIcon} size={16} />} items={[
        { label: "Sum", onSelect: () => p.onSum("sum") }, { label: "Average", onSelect: () => p.onSum("average") }, { label: "Count numbers", onSelect: () => p.onSum("count") },
        { label: "Smallest", onSelect: () => p.onSum("min") }, { label: "Largest", onSelect: () => p.onSum("max") },
      ]} /></span>
      <DropdownMenu label="Insert" items={p.insertItems} />
      <span className="icon-menu" title="Sort"><DropdownMenu label="Sort" icon={<Icon icon={Sorting05Icon} size={16} />} items={[
        { label: "A → Z, smallest first", onSelect: () => p.onSort(true) },
        { label: "Z → A, largest first", onSelect: () => p.onSort(false) },
        { label: "Sort by columns…", separatorBefore: true, onSelect: p.onCustomSort },
      ]} /></span>
    </div>
  );
}
