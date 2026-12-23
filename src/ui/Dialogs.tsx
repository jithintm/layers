import { useEffect, useState, type FormEvent } from "react";
import { Button } from "@/registry/components/button/button";
import { Checkbox } from "@/registry/components/checkbox/checkbox";
import { Pick } from "./Pick";
import { Dialog, DialogContent } from "@/registry/components/dialog/dialog";
import { Input } from "@/registry/components/input/input";
import { api, columnName, type DriveItem } from "../api";

export interface Choice { id: string; label: string; variant?: "primary" | "secondary" | "danger" }
export interface Question { title: string; description: string; choices: Choice[]; answer(id: string | null): void }

export function ConfirmDialog({ question }: { question: Question | null }) {
  return (
    <Dialog open={!!question} onOpenChange={open => !open && question?.answer(null)}>
      {question && (
        <DialogContent title={question.title} description={question.description}>
          <div className="actions">
            {question.choices.map(c => <Button key={c.id} variant={c.variant ?? "secondary"} onClick={() => question.answer(c.id)}>{c.label}</Button>)}
          </div>
        </DialogContent>
      )}
    </Dialog>
  );
}

export function PromptDialog({ prompt, onClose }: { prompt: { title: string; value: string; submit(v: string): void } | null; onClose(): void }) {
  const [value, setValue] = useState("");
  useEffect(() => setValue(prompt?.value ?? ""), [prompt]);
  return (
    <Dialog open={!!prompt} onOpenChange={open => !open && onClose()}>
      {prompt && (
        <DialogContent title={prompt.title}>
          <form className="stack" onSubmit={e => { e.preventDefault(); if (value.trim()) { prompt.submit(value.trim()); onClose(); } }}>
            <Input label="Name" value={value} autoFocus onChange={e => setValue(e.target.value)} />
            <div className="actions"><Button type="submit">OK</Button></div>
          </form>
        </DialogContent>
      )}
    </Dialog>
  );
}

export interface SortRequest {
  c0: number;
  c1: number;
  initial: number;
  header: boolean;
  headerNames: string[];
  apply(keys: { column: number; ascending: boolean }[], header: boolean): void;
}

export function SortDialog({ request, onClose }: { request: SortRequest | null; onClose(): void }) {
  const [keys, setKeys] = useState([{ column: 1, ascending: true }]);
  const [header, setHeader] = useState(false);
  useEffect(() => {
    if (!request) return;
    setKeys([{ column: request.initial, ascending: true }]);
    setHeader(request.header);
  }, [request]);
  const columns = request ? Array.from({ length: Math.min(200, request.c1 - request.c0 + 1) }, (_, i) => request.c0 + i) : [];
  const update = (i: number, patch: Partial<(typeof keys)[number]>) => setKeys(keys.map((k, j) => (j === i ? { ...k, ...patch } : k)));
  return (
    <Dialog open={!!request} onOpenChange={open => !open && onClose()}>
      {request && (
        <DialogContent title="Sort range">
          <form className="stack" onSubmit={(e: FormEvent) => { e.preventDefault(); request.apply(keys, header); onClose(); }}>
            <Checkbox label="First row is a header" checked={header} onCheckedChange={v => setHeader(v === true)} />
            {keys.map((key, i) => (
              <div className="sort-row" key={i}>
                <span>{i ? "then by" : "Sort by"}</span>
                <Pick label="Column" value={String(key.column)} onChange={v => update(i, { column: +v })}
                  options={columns.map(c => ({ value: String(c), label: (header && request.headerNames[c - request.c0]) || `Column ${columnName(c)}` }))} />
                <Pick label="Order" value={key.ascending ? "a" : "d"} onChange={v => update(i, { ascending: v === "a" })}
                  options={[{ value: "a", label: "A → Z, smallest first" }, { value: "d", label: "Z → A, largest first" }]} />
                {i > 0 && <Button type="button" variant="ghost" size="sm" aria-label="Remove level" onClick={() => setKeys(keys.filter((_, j) => j !== i))}>✕</Button>}
              </div>
            ))}
            <div className="actions">
              <Button type="button" variant="secondary" onClick={() => setKeys([...keys, { column: request.c0, ascending: true }])}>Add level</Button>
              <Button type="submit">Sort</Button>
            </div>
          </form>
        </DialogContent>
      )}
    </Dialog>
  );
}

interface DriveProps {
  mode: "open" | "save" | null;
  defaultName: string;
  onClose(): void;
  onOpenItem(item: string): Promise<void>;
  onSaveHere(folder: string | null, name: string): Promise<void>;
  onLocalFolder(folder: string): void;
}

export function OneDriveDialog({ mode, defaultName, onClose, onOpenItem, onSaveHere, onLocalFolder }: DriveProps) {
  const [status, setStatus] = useState<{ clientId: string; signedIn: boolean; folder: string | null } | null>(null);
  const [clientId, setClientId] = useState("");
  const [trail, setTrail] = useState<{ id: string; name: string }[]>([]);
  const [items, setItems] = useState<DriveItem[]>([]);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [name, setName] = useState(defaultName);
  const folder = trail.at(-1)?.id ?? null;

  const run = async (label: string, task: () => Promise<void>) => {
    setBusy(label);
    setError("");
    try { await task(); } catch (e) { setError(String(e)); } finally { setBusy(""); }
  };
  const refresh = () => api.drive.status().then(s => { setStatus(s); setClientId(s.clientId); });

  useEffect(() => {
    if (!mode) return;
    setError(""); setTrail([]); setItems([]); setStatus(null);
    setName(defaultName.replace(/\.(xlsm|xltx|xls|xlsb|ods|txt)$/i, ".xlsx"));
    void refresh();
  }, [mode]);

  useEffect(() => {
    if (mode && status?.signedIn) void run("Loading…", async () => { setItems([]); setItems(await api.drive.list(folder)); });
  }, [mode, status?.signedIn, folder]);

  const openable = items
    .filter(i => i.folder || /\.(xlsx|xlsm|xltx|xls|xlsb|ods|csv|tsv)$/i.test(i.name))
    .sort((a, b) => Number(b.folder) - Number(a.folder) || a.name.localeCompare(b.name));

  return (
    <Dialog open={!!mode} onOpenChange={open => !open && onClose()}>
      {mode && (
        <DialogContent title={mode === "open" ? "Open from OneDrive" : "Upload to OneDrive"}>
          <div className="stack">
            {status?.folder && (
              <>
                <p className="hint">The OneDrive app is set up on this Mac. Files in its folder sync to the cloud on their own.</p>
                <div className="actions">
                  <Button onClick={() => onLocalFolder(status.folder!)}>{mode === "open" ? "Choose a file" : "Save"} in OneDrive…</Button>
                </div>
              </>
            )}
            {status && !status.folder && !status.signedIn && (
              <>
                <p className="hint">
                  Install <b>OneDrive</b> from the Mac App Store and sign in with your Microsoft account. Trellis can then open and save
                  files in your OneDrive folder, and OneDrive syncs them.
                </p>
                <div className="actions"><Button variant="secondary" onClick={() => void refresh()}>Check again</Button></div>
              </>
            )}
            {status && !status.signedIn && (
              <details>
                <summary className="hint">Advanced: connect without the OneDrive app</summary>
                <form className="stack" onSubmit={e => {
                  e.preventDefault();
                  void run("Waiting for sign in in your browser…", async () => { await api.drive.setClient(clientId); await api.drive.signIn(); await refresh(); });
                }}>
                  <p className="hint">
                    Needs an app registration in Microsoft Entra: personal and work accounts, platform “Mobile and desktop applications”,
                    redirect URI <code>http://localhost</code>.
                  </p>
                  <Input label="Application (client) ID" value={clientId} spellCheck={false} onChange={e => setClientId(e.target.value)} />
                  <div className="actions"><Button type="submit" variant="secondary" loading={!!busy} disabled={!clientId.trim()}>Sign in</Button></div>
                </form>
              </details>
            )}
            {status?.signedIn && (
              <>
                <div className="crumbs">
                  <button type="button" onClick={() => setTrail([])}>My files</button>
                  {trail.map((t, i) => <button type="button" key={t.id} onClick={() => setTrail(trail.slice(0, i + 1))}>/ {t.name}</button>)}
                </div>
                <ul className="drive-list">
                  {openable.map(item => (
                    <li key={item.id}>
                      <button type="button" disabled={!!busy || (mode === "save" && !item.folder)} onClick={() => {
                        if (item.folder) setTrail([...trail, item]);
                        else void run(`Opening ${item.name}…`, async () => { await onOpenItem(item.id); onClose(); });
                      }}>
                        <span>{item.folder ? "📁" : "📄"} {item.name}</span>
                        <small>{item.modified.slice(0, 10)}</small>
                      </button>
                    </li>
                  ))}
                  {!busy && !openable.length && <li className="hint">No spreadsheets here.</li>}
                </ul>
                {mode === "save" && (
                  <form className="stack" onSubmit={e => { e.preventDefault(); void run("Uploading…", () => onSaveHere(folder, name)); }}>
                    <Input label="File name" value={name} onChange={e => setName(e.target.value)} />
                    <div className="actions"><Button type="submit" loading={!!busy} disabled={!/\.(xlsx|csv|tsv)$/i.test(name)}>Upload here</Button></div>
                  </form>
                )}
                <div className="actions">
                  <Button variant="ghost" size="sm" onClick={() => void run("Signing out…", async () => { await api.drive.signOut(); await refresh(); })}>Sign out</Button>
                </div>
              </>
            )}
            {busy && <p className="hint" role="status">{busy}</p>}
            {error && <p className="error" role="alert">{error}</p>}
          </div>
        </DialogContent>
      )}
    </Dialog>
  );
}
