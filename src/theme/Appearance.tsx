import { useEffect, useState } from "react";
import SegmentedControl from "@/registry/components/segmented-control/segmented-control";
import Slider from "@/registry/components/slider/slider";
import { api } from "../api";
import { amount, setAmount, shown, useLook } from "../look";

const MODES = [{ value: "system", label: "System" }, { value: "light", label: "Light" }, { value: "dark", label: "Dark" }];

export function Appearance() {
  const [mode, setMode] = useState("system");
  const [error, setError] = useState("");
  useLook();
  const now = shown();
  useEffect(() => { api.theme().then(setMode, e => setError(String(e))); }, []);

  async function pick(name: string) {
    setMode(name);
    setError("");
    try { await api.setTheme(name); }
    catch (e) { setError(String(e)); setMode(await api.theme()); }
  }

  return (
    <>
      <SegmentedControl label="Appearance" fullWidth options={MODES} value={mode} onValueChange={name => void pick(name)} />
      <Slider key={now} label={now === "light" ? "Warmth" : "Lightness"} showValue={false} value={amount(now)} min={0} max={100} step={5} format={n => `${n}%`} onValueChange={(n: number) => setAmount(now, n)} />
      {error && <p className="error" role="alert">{error}</p>}
    </>
  );
}
