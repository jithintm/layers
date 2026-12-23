import { useEffect, useState } from "react";
import { Dialog, DialogContent } from "@/registry/components/dialog/dialog";
import dusk from "../icons/trellis-dusk.svg";
import night from "../icons/trellis-night.svg";
import { api } from "../api";

const ICONS = [{ id: "dusk", name: "Dusk", image: dusk }, { id: "night", name: "Night", image: night }];

export function SettingsDialog({ open, onClose }: { open: boolean; onClose(): void }) {
  const [icon, setIcon] = useState("");
  const [error, setError] = useState("");
  useEffect(() => { if (open) { setError(""); api.appIcon().then(setIcon, e => setError(String(e))); } }, [open]);

  async function pick(id: string) {
    setIcon(id);
    setError("");
    try { await api.setAppIcon(id); }
    catch (e) { setError(String(e)); setIcon(await api.appIcon()); }
  }

  return (
    <Dialog open={open} onOpenChange={next => !next && onClose()}>
      {open && (
        <DialogContent title="Settings">
          <div className="stack">
            <span id="app-icon">App icon</span>
            <div className="icons" role="radiogroup" aria-labelledby="app-icon">
              {ICONS.map((i, at) => (
                <button key={i.id} type="button" role="radio" aria-checked={icon === i.id} tabIndex={icon === i.id || (!icon && !at) ? 0 : -1} onClick={() => void pick(i.id)}
                  onKeyDown={e => {
                    if (!e.key.startsWith("Arrow")) return;
                    e.preventDefault();
                    const other = (e.currentTarget.nextElementSibling ?? e.currentTarget.previousElementSibling) as HTMLElement | null;
                    other?.focus();
                    other?.click();
                  }}>
                  <img src={i.image} alt="" />{i.name}
                </button>
              ))}
            </div>
            {error && <p className="error" role="alert">{error}</p>}
          </div>
        </DialogContent>
      )}
    </Dialog>
  );
}
