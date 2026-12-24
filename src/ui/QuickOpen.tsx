import { useEffect, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { File01Icon, Table01Icon } from "@hugeicons/core-free-icons";
import { CommandPalette } from "@/registry/components/command-palette/command-palette";
import { Icon } from "@/registry/lib/icons";
import { api, type QuickFile } from "../api";

interface Props {
  files: QuickFile[] | null;
  onClose(): void;
  onOpen(file: QuickFile): void;
  onAction(id: string): void;
}

const ACTIONS: [id: string, label: string, keys: string, also: string][] = [
  ["pivot", "Summary table", "", "pivot group totals crosstab"], ["subtotals", "Subtotals", "", "group outline"], ["figure", "Chart on the sheet", "", "graph excel file insert"], ["trends", "Trend lines in cells", "", "sparklines small charts"],
  ["checks", "Dropdown list and rules", "", "data validation choices allowed"], ["comment", "Comment", "⇧ F2", "note"], ["link", "Link", "⌘ K", "hyperlink web address"], ["names", "Names", "", "named ranges define"],
  ["painter", "Copy the look onto other cells", "", "format painter brush"], ["group", "Group rows", "", "outline fold"], ["ungroup", "Ungroup rows", "", "outline"], ["foldAll", "Fold all groups", "", "collapse"], ["openAll", "Open all groups", "", "expand"],
  ["versions", "Earlier versions and autosave", "", "history backup restore save itself"], ["average", "Average", "", "autosum mean"], ["max", "Largest", "", "autosum maximum"], ["min", "Smallest", "", "autosum minimum"],
  ["autoSum", "AutoSum", "⌥ ⌘ T", "total add sum"], ["chart", "Make a chart", "⇧ ⌘ C", "graph pie bar line"], ["charts", "Show charts beside the sheet", "", "graph live"],
  ["column", "Column summary", "⌥ ⌘ I", "average total duplicates blanks"], ["rules", "Colour rules", "", "conditional formatting color highlight bars"],
  ["convert", "Text to dates or numbers", "", "convert fix"], ["replace", "Find and replace", "⌥ ⌘ F", "search"], ["filter", "Filter", "⇧ ⌘ F", ""], ["sortCustom", "Sort by columns", "⇧ ⌘ R", "order"],
  ["pasteValues", "Paste values only", "⇧ ⌘ V", "special numbers plain"], ["pasteFormats", "Paste formatting only", "⌥ ⌘ V", "special style"], ["pasteSwapped", "Paste with rows and columns swapped", "", "special transpose flip"],
  ["themes", "Themes", "", "colors colours appearance gradient dark light background sheet text"], ["settings", "Settings", "⌘ ,", "app icon dusk night preferences theme light dark mode appearance"], ["checkUpdates", "Check for updates", "", "version github new"], ["restart", "Restart Layers", "", "update reopen reload"],
  ["print", "Print or save as PDF", "", "paper page"], ["exportCsv", "Export as CSV", "", "save"], ["zoomIn", "Zoom in", "⌘ +", "bigger"], ["zoomOut", "Zoom out", "⌘ −", "smaller"], ["zoomReset", "Actual size", "⌘ 0", "zoom 100%"],
];

export function QuickOpen({ files, onClose, onOpen, onAction }: Props) {
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<QuickFile[]>([]);
  const open = !!files;

  useEffect(() => { if (!open) { setQuery(""); setFound([]); } }, [open]);

  useEffect(() => {
    if (!open || query.trim().length < 2) { setFound([]); return; }
    let live = true;
    const timer = setTimeout(() => void api.searchFiles(query).then(r => { if (live) setFound(r); }), 150);
    return () => { live = false; clearTimeout(timer); };
  }, [open, query]);

  const known = new Set((files ?? []).map(f => f.path));
  const actions = query.trim() ? ACTIONS : [];
  const all = [...(files ?? []), ...found.filter(f => !known.has(f.path))];

  return (
    <Dialog.Root open={open} onOpenChange={next => !next && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="quick-shade" />
        <Dialog.Content className="quick" aria-describedby={undefined} onCloseAutoFocus={e => {
          // There is no trigger button to return to; keys should go back to the grid.
          e.preventDefault();
          document.querySelector<HTMLTextAreaElement>(".grid textarea")?.focus();
        }}>
          <Dialog.Title className="quick-title">Quick Open</Dialog.Title>
          <CommandPalette
            autoFocus label="Quick Open" placeholder="Search files on this Mac, or an action" onClose={onClose} onQueryChange={setQuery}
            items={[...actions.map(([id, label, keys, also]) => ({ id: `action:${id}`, label, keywords: also.split(" ").filter(Boolean), group: "Actions", shortcut: keys || undefined })), ...all.map(f => ({
              id: f.path, label: f.name, description: f.folder, keywords: [f.path],
              group: f.recent ? "Recent" : f.sheet ? "Spreadsheets" : "Other files, open in their own app",
              icon: <Icon icon={f.sheet ? Table01Icon : File01Icon} size={16} />,
            }))]}
            onSelect={item => {
              if (item.id.startsWith("action:")) { onClose(); setTimeout(() => onAction(item.id.slice(7)), 60); return; }
              const file = all.find(f => f.path === item.id); onClose(); if (file) onOpen(file); }}
          />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
