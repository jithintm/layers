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
}

export function QuickOpen({ files, onClose, onOpen }: Props) {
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
            autoFocus label="Quick Open" placeholder="Search any file on this Mac" onClose={onClose} onQueryChange={setQuery}
            items={all.map(f => ({
              id: f.path, label: f.name, description: f.folder, keywords: [f.path],
              group: f.recent ? "Recent" : f.sheet ? "Spreadsheets" : "Other files, open in their own app",
              icon: <Icon icon={f.sheet ? Table01Icon : File01Icon} size={16} />,
            }))}
            onSelect={item => { const file = all.find(f => f.path === item.id); onClose(); if (file) onOpen(file); }}
          />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
