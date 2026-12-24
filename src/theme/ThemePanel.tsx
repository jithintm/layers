import { memo, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { Add01Icon, Cancel01Icon, Delete02Icon, DiceIcon, Remove01Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/registry/components/button/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/registry/components/popover/popover";
import SegmentedControl from "@/registry/components/segmented-control/segmented-control";
import Slider from "@/registry/components/slider/slider";
import { Icon } from "@/registry/lib/icons";
import { api } from "../api";
import { TONES } from "../formula";
import { look as current, looks, mode as system, saveLooks, seeThrough, setSeeThrough, setSheetColor, sheetColor, useLook } from "../look";
import { Appearance } from "./Appearance";
import { fromLch, toLch } from "./color";
import { LOOKS, PLAIN } from "./looks";
import { Picker } from "./Picker";
import { CODE, paletteOf, readLook, tokens, type Look, type Mode, type Palette } from "./theme";
import { Wheel } from "./Wheel";
import s from "./theme.module.css";

const uid = () => crypto.randomUUID();
const SHEET: [keyof Palette, string][] = [["surface", "Background"], ["text", "Text"], ["lines", "Grid lines"], ["accent", "Accent"], ["rose", "Errors"]];

/** For the work area. Light ones first; either can be used in both modes. */
const PAPERS: [name: string, color: string][] = [["White", "#ffffff"], ["Paper", "#fbf4e4"], ["Mist", "#eef2f6"], ["Soft gray", "#e4e4e6"], ["Slate", "#232a36"], ["Graphite", "#2a2a2d"], ["Charcoal", "#19191b"], ["Black", "#000000"]];

const Card = memo(function Card({ look, mode, active }: { look: Look; mode: Mode; active: boolean }) {
  const vars = useMemo(() => tokens(look, mode).vars, [look, mode]);
  const style = { "--c": vars.chrome, "--g": vars.grain, "--s": vars.surface, "--a": vars.accent, "--t": vars["text-secondary"], "--1": vars["tone-sky"], "--2": vars["tone-green"], "--3": vars["tone-amber"], "--l": vars["side-text-secondary"] } as CSSProperties;
  return (
    <button type="button" role="radio" aria-checked={active} className={s.card} onClick={() => saveLooks(look.id)}>
      <span className={s.mini} style={style} aria-hidden="true"><i /><i /><i /><span><b /><u /><u /><u /></span></span>
      <span className={s.name}>{look.name}</span>
    </button>
  );
});

function Swatch({ label, color, ideas, onChange, reset }: { label: string; color: string; ideas: string[]; onChange: (hex: string) => void; reset?: () => void }) {
  return (
    <Popover>
      <PopoverTrigger className={s.swatch} aria-label={`${label}, ${color}`}><span style={{ background: color }} />{label}</PopoverTrigger>
      <PopoverContent side="left" className={s.picker} aria-label={label}>
        <Picker value={color} onChange={onChange} ideas={ideas} />
        {reset && <Button size="sm" variant="ghost" onClick={reset}>Use the automatic color</Button>}
      </PopoverContent>
    </Popover>
  );
}

/** Floats beside the work instead of covering it, so every change is seen on the real app. */
export function ThemePanel({ onClose }: { onClose(): void }) {
  useLook();
  const mine = looks(), look = current(), own = mine.includes(look), mode = system(), sheet = sheetColor(mode);
  const panel = useRef<HTMLDivElement>(null), [opener] = useState(() => document.activeElement as HTMLElement | null);
  const [view, setView] = useState<"browse" | "customize">("browse");
  const [note, setNote] = useState<{ text: string; undo?(): void } | null>(null);
  useEffect(() => {
    panel.current?.focus();
    return () => { if (opener?.isConnected) opener.focus(); };
  }, [opener]);

  /** A built-in theme is never changed: the first edit makes your own copy. */
  const edit = (patch: Partial<Look>) => {
    // Read now, not at render: a fast drag sends several edits before the next one.
    const all = looks(), from = current();
    if (all.includes(from)) return saveLooks(from.id, all.map(l => (l === from ? { ...l, ...patch } : l)));
    const copy = { ...from, ...patch, id: uid(), name: patch.name ?? `My ${from.name}` };
    saveLooks(copy.id, [...all, copy]);
  };
  const add = (made: Look) => saveLooks(made.id, [...looks(), made]);
  // Picking gradient colours takes over from the fixed window colours a classic theme has.
  const setColors = (colors: string[]) => { const { chrome: _, ...light } = look.light, { chrome: __, ...dark } = look.dark; edit({ colors, light, dark }); };
  const setPart = (part: keyof Palette, color?: string) => { const { [part]: _, ...rest } = look[mode]; edit({ [mode]: color ? { ...rest, [part]: color } : rest }); };
  const shuffle = () => {
    const h = Math.random() * 360, by = 35 + Math.random() * 70, count = 2 + Math.round(Math.random());
    const made: Look = { id: uid(), name: "Surprise", colors: Array.from({ length: count }, (_, i) => fromLch({ l: 0.62 + Math.random() * 0.14, c: 0.12 + Math.random() * 0.1, h: (h + by * i) % 360 })), angle: Math.round(Math.random() * 36) * 10, strength: 45 + Math.round(Math.random() * 35), grain: 15, light: {}, dark: {} };
    // One surprise at a time, unless it was renamed to keep it.
    saveLooks(made.id, [...looks().filter(l => l !== look || l.name !== "Surprise"), made]);
  };
  const remove = () => {
    const at = mine.indexOf(look);
    saveLooks(PLAIN.id, mine.filter(l => l !== look));
    setView("browse");
    setNote({ text: `Deleted ${look.name}`, undo: () => { const now = looks(); saveLooks(look.id, [...now.slice(0, at), look, ...now.slice(at)]); setNote(null); } });
  };
  const paste = async () => {
    try {
      const made = readLook(JSON.parse(await api.clipboardText()), uid());
      if (made) { add(made); setNote({ text: `Added ${made.name}` }); return; }
    } catch { /* not a theme either */ }
    setNote({ text: "There is no theme on the clipboard. Use Copy theme first." });
  };
  const share = () => { const { id: _, ...rest } = look; navigator.clipboard.writeText(JSON.stringify(rest, null, 2)).then(() => setNote({ text: "Theme copied. Paste it here on another Mac to use it." }), e => setNote({ text: String(e) })); };
  const palette = paletteOf(look, mode), ideas = [...new Set([...look.colors, palette.accent, ...CODE.map((c) => palette[c])])].slice(0, 6);
  const swatch = (part: keyof Palette, label: string) => <Swatch key={part} label={label} color={palette[part]} ideas={ideas} onChange={hex => setPart(part, hex)} reset={look[mode][part] ? () => setPart(part) : undefined} />;
  const cards = (looks: Look[], label: string) => <div className={s.cards} role="radiogroup" aria-label={label}>{looks.map((l) => <Card key={l.id} look={l} mode={mode} active={l.id === look.id} />)}</div>;

  return (
    <div ref={panel} className={s.panel} role="dialog" aria-label="Themes" tabIndex={-1} onKeyDown={(e) => { if (e.key === "Escape" && !e.defaultPrevented) { e.preventDefault(); onClose(); } }}>
      <header className={s.head}>
        <h2>Themes</h2>
        <Button iconOnly size="sm" variant="ghost" aria-label="Close" onClick={onClose}><Icon icon={Cancel01Icon} size={16} /></Button>
      </header>
      <div className={s.modes}>
        <Appearance />
        <div className={s.sheet}>
          <span>Work area</span>
          <SegmentedControl label="Work area" value={sheet ? "own" : "theme"} onValueChange={v => setSheetColor(mode, v === "own" ? sheet ?? (mode === "dark" ? "#19191b" : "#ffffff") : null)} options={[{ value: "theme", label: "From theme" }, { value: "own", label: "Own color" }]} />
        </div>
        {sheet && <div className={s.papers} role="group" aria-label={`Work area color in ${mode} mode`}>
          {PAPERS.map(([name, color]) => <button key={name} type="button" aria-label={name} title={name} aria-pressed={sheet === color} style={{ background: color }} onClick={() => setSheetColor(mode, color)} />)}
          <Popover>
            <PopoverTrigger className={s.any} aria-label="Another color" title="Another color" aria-pressed={!PAPERS.some(k => k[1] === sheet)}><Icon icon={Add01Icon} size={14} /></PopoverTrigger>
            <PopoverContent side="left" className={s.picker} aria-label="Work area color"><Picker value={sheet} onChange={color => setSheetColor(mode, color)} ideas={look.colors} /></PopoverContent>
          </Popover>
        </div>}
        {!sheet && look !== PLAIN && <Slider label="See-through cells" showValue={false} value={seeThrough()} min={0} max={100} step={5} format={n => `${n}%`} onValueChange={(n: number) => setSeeThrough(n)} />}
      </div>
      <div className={s.views}><SegmentedControl label="View" value={view} onValueChange={(v) => setView(v as typeof view)} options={[{ value: "browse", label: "Browse" }, { value: "customize", label: "Customize" }]} />
        <Button size="sm" variant="ghost" onClick={shuffle}><Icon icon={DiceIcon} size={14} />Surprise me</Button></div>
      {note && <p className={s.note} role="status">{note.text}{note.undo && <Button size="sm" variant="ghost" onClick={note.undo}>Undo</Button>}</p>}
      {view === "browse" ? <div className={s.body}>
        <h3>Default</h3>{cards([PLAIN], "Default theme")}
        {mine.length > 0 && <><h3>Yours</h3>{cards(mine, "Your themes")}</>}
        <h3>Gradients</h3>{cards(LOOKS.filter((l) => !l.dark.chrome), "Gradient themes")}
        <h3>Classics</h3>{cards(LOOKS.filter((l) => l.dark.chrome && l !== PLAIN), "Classic themes")}
      </div>
      : <div className={s.editor}>
        <div className={s.title}>
          <input className={s.rename} value={look.name} aria-label="Theme name" maxLength={40} spellCheck={false} onChange={(e) => edit({ name: e.target.value })} />
          {own && <Button iconOnly size="sm" variant="ghost" aria-label="Delete theme" title="Delete theme" onClick={remove}><Icon icon={Delete02Icon} size={16} /></Button>}
        </div>
        <h3>{sheet ? "Panels and menus" : "Sheet"} in {mode} mode</h3>
        <div className={s.parts}>{SHEET.map(([part, label]) => swatch(part, label))}</div>
        <h3>Cells named in a formula</h3>
        <div className={s.parts}>{TONES.filter(t => t !== "rose").map((part, i) => swatch(part, `Color ${i + 1}`))}</div>
        <h3>Window and sidebar</h3>
        <div className={s.mixer}>
          <Wheel colors={look.colors} onChange={setColors} />
          <div className={s.stops}>
            {look.colors.map((c, i) => (
              <div key={i} className={s.stop}>
                <Swatch label={`Color ${i + 1}`} color={c} ideas={ideas} onChange={(hex) => setColors(look.colors.map((x, k) => (k === i ? hex : x)))} />
                {look.colors.length > 1 && <Button iconOnly size="sm" variant="ghost" aria-label={`Remove color ${i + 1}`} onClick={() => setColors(look.colors.filter((_, k) => k !== i))}><Icon icon={Remove01Icon} size={14} /></Button>}
              </div>
            ))}
            {look.colors.length < 3 && <Button size="sm" variant="ghost" onClick={() => { const last = toLch(look.colors.at(-1)!); setColors([...look.colors, fromLch({ ...last, c: Math.max(0.1, last.c), h: (last.h + 60) % 360 })]); }}><Icon icon={Add01Icon} size={14} />Add color</Button>}
          </div>
        </div>
        <Slider label="Vividness" value={look.strength} onValueChange={(strength) => { const { chrome: _, ...light } = look.light, { chrome: __, ...dark } = look.dark; edit({ strength, light, dark }); }} format={(n) => `${n}%`} />
        <Slider label="Grain" value={look.grain} onValueChange={(grain) => edit({ grain })} format={(n) => `${n}%`} />
        <Slider label="Direction" value={look.angle} max={360} step={5} onValueChange={(angle) => edit({ angle })} format={(n) => `${n}°`} />
        <div className={s.actions}><Button size="sm" variant="secondary" onClick={share}>Copy theme</Button><Button size="sm" variant="secondary" onClick={() => void paste()}>Paste theme</Button></div>
      </div>}
    </div>
  );
}
