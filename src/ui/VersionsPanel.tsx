import { useEffect, useState } from "react";
import { Button } from "@/registry/components/button/button";
import { Checkbox } from "@/registry/components/checkbox/checkbox";
import { api, type Version, type WorkbookApi } from "../api";

/** Whether files save themselves. The same switch is in Settings. */
export function Autosave() {
  const [on, setOn] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => { api.autosave().then(setOn, e => setError(String(e))); }, []);
  const change = (next: boolean) => { setOn(next); api.setAutosave(next).catch(e => { setOn(!next); setError(String(e)); }); };
  return (
    <>
      <Checkbox label="Save by itself" description="A few seconds after each change. Only .xlsx files on this Mac that already have a name, and only when nothing would be lost." checked={on} onCheckedChange={v => change(v === true)} />
      {error && <p className="error" role="alert">{error}</p>}
    </>
  );
}

const day = (when: number) => new Date(when).toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });
const time = (when: number) => new Date(when).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
const size = (n: number) => (n < 1e6 ? `${Math.max(1, Math.round(n / 1e3))} KB` : `${(n / 1e6).toFixed(1)} MB`);

/** What the file was before each save. */
export function VersionsPanel({ file, path, version, onError }: { file: WorkbookApi; path: string | null; version: string; onError(e: unknown): void }) {
  const [list, setList] = useState<Version[] | null>(null);
  useEffect(() => {
    let live = true;
    file.versions().then(v => live && setList(v), onError);
    return () => { live = false; };
  }, [version, path]);
  const days = [...new Set((list ?? []).map(v => day(v.when)))];
  return (
    <>
      <Autosave />
      {!path ? <p className="hint">Save this workbook first. After that, each save keeps the version before it.</p>
        : list && !list.length ? <p className="hint">No earlier versions yet. Each save keeps the version before it, up to 30, on this Mac only.</p> : null}
      {days.map(d => (
        <section key={d}>
          <h4>{d}</h4>
          <ul className="named">
            {list!.filter(v => day(v.when) === d).map(v => (
              <li key={v.id}><span className="fact"><b>Until {time(v.when)}</b><span>{size(v.size)}</span></span>
                <Button variant="secondary" size="sm" onClick={() => void file.openVersion(v.id).catch(onError)}>Open</Button></li>
            ))}
          </ul>
        </section>
      ))}
      {!!list?.length && <p className="hint">Opens as a copy in a new tab. To go back to it, close this tab, then save the copy over your file.</p>}
    </>
  );
}
