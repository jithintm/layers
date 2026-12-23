import { useEffect, useRef, useState } from "react";
import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { Icon } from "@/registry/lib/icons";
import { Button } from "@/registry/components/button/button";
import { api } from "../api";

export type Update =
  | { kind: "ready" }
  | { kind: "available"; version: string }
  | { kind: "loading"; version: string }
  | { kind: "note"; text: string };

const DAY = 24 * 60 * 60 * 1000;

/** Looks for a newer Trellis: on this Mac all the time, on GitHub once a day and when asked. */
export function useUpdates(beforeRestart: () => Promise<unknown>) {
  const [update, setUpdate] = useState<Update | null>(null);
  const now = useRef(update);
  now.current = update;
  const later = useRef("");
  const note = (text: string) => setUpdate({ kind: "note", text });

  async function check(asked: boolean) {
    // Nothing is more useful than a version that is already here.
    if (now.current?.kind === "ready" || now.current?.kind === "loading") return;
    if (asked) note("Checking for updates…");
    try {
      if (asked) {
        later.current = "";
        if (await api.updateInstalled()) return setUpdate({ kind: "ready" });
      }
      const { current, newer } = await api.checkUpdate();
      localStorage.setItem("updateChecked", String(Date.now()));
      if ((now.current as Update | null)?.kind === "ready") return;
      if (newer && (asked || newer !== later.current)) setUpdate({ kind: "available", version: newer });
      else if (asked) note(`Trellis ${current} is the newest version.`);
    } catch (e) { if (asked) note(String(e)); }
  }

  useEffect(() => {
    const look = () => void api.updateInstalled().then(yes => {
      if (yes && now.current?.kind !== "loading" && later.current !== "ready") setUpdate(u => (u?.kind === "ready" ? u : { kind: "ready" }));
    }, () => {});
    const daily = () => { if (Date.now() - Number(localStorage.getItem("updateChecked")) > DAY) void check(false); };
    const first = setTimeout(daily, 8000), often = setInterval(look, 5000), hourly = setInterval(daily, DAY / 24);
    return () => { clearTimeout(first); clearInterval(often); clearInterval(hourly); };
  }, []);

  useEffect(() => {
    if (update?.kind !== "note" || update.text.endsWith("…")) return;
    const timer = setTimeout(() => setUpdate(null), 8000);
    return () => clearTimeout(timer);
  }, [update]);

  async function install(version: string) {
    setUpdate({ kind: "loading", version });
    try { await api.installUpdate(); later.current = ""; setUpdate({ kind: "ready" }); }
    catch (e) { note(String(e)); }
  }

  async function restart() {
    try { await beforeRestart(); await api.restart(); }
    catch (e) { note(String(e)); }
  }

  return {
    update, check: () => check(true), install, restart,
    dismiss: () => { later.current = update?.kind === "available" ? update.version : update?.kind ?? ""; setUpdate(null); },
  };
}

export function UpdateLine({ updates }: { updates: ReturnType<typeof useUpdates> }) {
  const { update, install, restart, dismiss } = updates;
  if (!update) return null;
  return (
    <div className="update" role="status">
      <span>{update.kind === "ready" ? "Update ready" : update.kind === "available" ? `${update.version} is out` : update.kind === "loading" ? `Downloading ${update.version}…` : update.text}</span>
      {update.kind === "ready" && <Button size="sm" title="Your tabs and unsaved changes come back. Filters and undo history do not." onClick={() => void restart()}>Restart</Button>}
      {update.kind === "available" && <Button size="sm" title="Download it from GitHub" onClick={() => void install(update.version)}>Update</Button>}
      {update.kind !== "loading" && <button type="button" className="update-later" aria-label="Not now" title="Not now" onClick={dismiss}><Icon icon={Cancel01Icon} size={14} /></button>}
    </div>
  );
}
