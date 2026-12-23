import { useEffect, useState } from "react";
import { Dialog, DialogContent } from "@/registry/components/dialog/dialog";
import SegmentedControl from "@/registry/components/segmented-control/segmented-control";
import dusk from "../icons/layers-dusk.svg";
import night from "../icons/layers-night.svg";
import Slider from "@/registry/components/slider/slider";
import { api } from "../api";
import { amount, mode, setAmount, useLook } from "../look";

const THEMES = [{ value: "system", label: "System" }, { value: "light", label: "Light" }, { value: "dark", label: "Dark" }];
const ICONS = [{ id: "dusk", name: "Dusk", image: dusk }, { id: "night", name: "Night", image: night }];

export function SettingsDialog({ open, onClose }: { open: boolean; onClose(): void }) {
  const [theme, setTheme] = useState("system");
  const [icon, setIcon] = useState("");
  useLook();
  const now = mode();
  const [error, setError] = useState("");
  useEffect(() => { if (open) { setError(""); api.theme().then(setTheme, e => setError(String(e))); api.appIcon().then(setIcon, e => setError(String(e))); } }, [open]);

  // The sheet stays undimmed behind this window, so the slider can be judged on it.
  useEffect(() => {
    document.documentElement.toggleAttribute("data-clear", open);
    return () => document.documentElement.removeAttribute("data-clear");
  }, [open]);

  async function pickTheme(name: string) {
    setTheme(name);
    setError("");
    try { await api.setTheme(name); }
    catch (e) { setError(String(e)); setTheme(await api.theme()); }
  }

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
            <span>Appearance</span>
            <SegmentedControl label="Appearance" fullWidth options={THEMES} value={theme} onValueChange={name => void pickTheme(name)} />
            <Slider key={now} label={now === "light" ? "Warmth" : "Lightness"} showValue={false} value={amount(now)} min={0} max={100} step={5} format={n => `${n}%`} onValueChange={(n: number) => setAmount(now, n)} />
            <p className="hint">{now === "light" ? "Makes the background yellower, which is softer on the eyes." : "Makes the background and text lighter, without turning up your screen."}</p>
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
