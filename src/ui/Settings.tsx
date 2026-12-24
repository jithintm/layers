import { useEffect, useRef, useState } from "react";
import { Dialog, DialogContent } from "@/registry/components/dialog/dialog";
import Button from "@/registry/components/button/button";
import dusk from "../icons/layers-dusk.svg";
import night from "../icons/layers-night.svg";
import { api } from "../api";
import { look, shown, useLook } from "../look";
import { Autosave } from "../ui/VersionsPanel";
import { Appearance } from "../theme/Appearance";

const ICONS = [{ id: "dusk", name: "Dusk", image: dusk }, { id: "night", name: "Night", image: night }];

export function SettingsDialog({ open, onClose, onThemes }: { open: boolean; onClose(): void; onThemes(): void }) {
  const [icon, setIcon] = useState("");
  useLook();
  const leaving = useRef(false);
  const [error, setError] = useState("");
  useEffect(() => { if (open) { setError(""); leaving.current = false; api.appIcon().then(setIcon, e => setError(String(e))); } }, [open]);

  // The sheet stays undimmed behind this window, so the slider can be judged on it.
  useEffect(() => {
    document.documentElement.toggleAttribute("data-clear", open);
    return () => document.documentElement.removeAttribute("data-clear");
  }, [open]);

  async function pick(id: string) {
    setIcon(id);
    setError("");
    try { await api.setAppIcon(id); }
    catch (e) { setError(String(e)); setIcon(await api.appIcon()); }
  }

  return (
    <Dialog open={open} onOpenChange={next => !next && onClose()}>
      {open && (
        <DialogContent title="Settings" onCloseAutoFocus={e => { if (leaving.current) e.preventDefault(); }}>
          <div className="stack">
            <span>Appearance</span>
            <Appearance />
            <p className="hint">{shown() === "light" ? "Makes the background yellower, which is softer on the eyes." : "Makes the background and text lighter, without turning up your screen."}</p>
            <div className="setting">
              <span>Theme</span>
              <Button size="sm" variant="secondary" onClick={() => { leaving.current = true; onClose(); onThemes(); }}>{look().name}…</Button>
            </div>
            <Autosave />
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
