import { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { Add01Icon, Cancel01Icon, SidebarLeftIcon, Table01Icon } from "@hugeicons/core-free-icons";
import { Icon } from "@/registry/lib/icons";
import { api, type Info, type QuickFile, type Range, type Tab, type TabList } from "./api";
import { picture } from "./grid/picture";
import { ConfirmDialog, type Question } from "./ui/Dialogs";
import { QuickOpen } from "./ui/QuickOpen";
import { SettingsDialog } from "./ui/Settings";
import { ThemePanel } from "./theme/ThemePanel";
import { UpdateLine, useUpdates } from "./ui/Updates";
import { useReorder } from "./ui/useReorder";
import Workbook, { type View, type WorkbookHandle } from "./Workbook";

const win = getCurrentWebviewWindow();

export default function App() {
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [active, setActive] = useState(0);
  const [generation, setGeneration] = useState(0);
  const [sidebar, setSidebar] = useState(() => localStorage.getItem("sidebar") !== "collapsed");
  const [peek, setPeek] = useState(false);
  const [question, setQuestion] = useState<Question | null>(null);
  const [error, setError] = useState("");
  const [quick, setQuick] = useState<QuickFile[] | null>(null);
  const views = useRef(new Map<number, View>());
  const handle = useRef<{ tab: number; book: WorkbookHandle } | null>(null);
  const waiting = useRef<{ tab: number; done(book: WorkbookHandle): void } | null>(null);
  const state = useRef({ tabs, active });
  state.current = { tabs, active };

  const fail = (e: unknown) => setError(String(e));
  const apply = (list: TabList) => {
    state.current = { tabs: list.tabs, active: list.active };
    setTabs(list.tabs);
    setActive(list.active);
  };
  const refresh = () => api.tabs().then(apply, fail);
  const book = () => (handle.current?.tab === state.current.active ? handle.current.book : null);

  /** False when what is being typed doesn't fit its cell. It stays open there, so nothing may close or cover it. */
  const entered = async () => (await book()?.commit()) ?? true;

  const [settings, setSettings] = useState(false);
  const [themes, setThemes] = useState(false);
  const updates = useUpdates(entered);

  /** Nothing when the tab on screen can't be left yet. */
  async function show(tab: number): Promise<WorkbookHandle | null> {
    const current = book();
    if (tab === state.current.active && current) return current;
    if (!(await entered())) return null;
    handle.current = null;
    const ready = new Promise<WorkbookHandle>(done => { waiting.current = { tab, done }; });
    state.current.active = tab;
    setActive(tab);
    await api.selectTab(tab);
    return ready;
  }

  async function newTab() {
    if (!(await entered())) return;
    await api.newTab();
    await refresh();
  }

  async function mayDiscard(tab: Tab): Promise<boolean> {
    const workbook = await show(tab.id);
    if (!workbook) return false;
    const answer = await new Promise<string | null>(resolve => setQuestion({
      title: `Save changes to “${tab.name}”?`,
      description: "Your changes will be lost if you don't save them.",
      choices: [{ id: "discard", label: "Don't Save", variant: "danger" }, { id: "cancel", label: "Cancel" }, { id: "save", label: "Save", variant: "primary" }],
      answer: id => { setQuestion(null); resolve(id); },
    }));
    return answer === "discard" || (answer === "save" && (await workbook.save()));
  }

  async function closeTab(id: number) {
    if (question) return;
    if (id === state.current.active && !(await entered())) return;
    const tab = (await api.tabs()).tabs.find(t => t.id === id);
    if (!tab || (tab.dirty && !(await mayDiscard(tab)))) return;
    const list = await api.closeTab(id);
    views.current.delete(id);
    if (!list.tabs.length) await win.destroy();
    else apply(list);
  }

  async function closeWindow() {
    if (!(await entered())) return;
    for (const tab of (await api.tabs()).tabs) if (tab.dirty && !(await mayDiscard(tab))) return;
    await win.destroy();
  }

  function toggleSidebar() {
    setPeek(false);
    setSidebar(open => {
      localStorage.setItem("sidebar", open ? "collapsed" : "open");
      return !open;
    });
  }

  async function menu(id: string) {
    if (question) return;
    if (id === "themes") { setQuick(null); setSettings(false); setThemes(true); return; }
    if (id === "settings") { setQuick(null); setSettings(true); return; }
    if (id === "checkUpdates" || id === "restart") { setQuick(null); return id === "restart" ? updates.restart() : updates.check(); }
    if (id === "quickOpen") {
      if (!(await entered())) return;
      setQuick(await api.quickFiles());
      return;
    }
    setQuick(null);
    const { tabs, active } = state.current;
    const at = tabs.findIndex(t => t.id === active);
    const step = (by: number) => show(tabs[(at + by + tabs.length) % tabs.length]!.id);
    if (id === "new" || id === "newTab") await newTab();
    else if (id === "closeTab") await closeTab(active);
    else if (id === "sidebar") toggleSidebar();
    else if (id === "nextTab") await step(1);
    else if (id === "prevTab") await step(-1);
    else if (/^tab[1-9]$/.test(id)) {
      const tab = id === "tab9" ? tabs.at(-1) : tabs[+id.slice(3) - 1];
      if (tab) await show(tab.id);
    } else await book()?.menu(id);
  }

  const reorder = useReorder(true, (from, to) => void api.moveTab(tabs[from]!.id, to).then(apply, fail));

  const handlers = useRef({ menu, closeWindow });
  handlers.current = { menu, closeWindow };

  useEffect(() => {
    void refresh();
    const listeners = [
      win.listen<string>("menu", e => void handlers.current.menu(e.payload).catch(fail)),
      win.listen<number>("activate", () => void (async () => {
        await handle.current?.book.commit();
        handle.current = null;
        setGeneration(g => g + 1);
        await refresh();
      })().catch(fail)),
      win.listen<{ tab: number; note: string }>("changed", e => void (async () => {
        const { tab, note } = e.payload;
        if (tab === state.current.active) await book()?.refresh(note);
        await refresh();
      })().catch(fail)),
      win.listen<{ id: number; tab: number; range: Range; all: boolean }>("picture", e => {
        const { id, tab, range, all } = e.payload;
        picture(tab, range, all).then(done => api.pictureDone(id, done), x => api.pictureDone(id, { error: String(x) })).catch(() => {});
      }),
      win.listen<number>("saved", e => void (async () => {
        if (e.payload === state.current.active) await book()?.refresh();
        await refresh();
      })().catch(fail)),
      getCurrentWebview().onDragDropEvent(e => {
        if (e.payload.type !== "drop") return;
        for (const path of e.payload.paths) void book()?.openFile(path);
      }),
      win.onCloseRequested(event => { event.preventDefault(); void handlers.current.closeWindow().catch(fail); }),
    ];
    return () => { listeners.forEach(l => void l.then(stop => stop())); };
  }, []);

  const onInfo = (id: number) => (info: Info) =>
    setTabs(list => list.map(t => (t.id === id ? { ...t, name: info.name, path: info.path, dirty: info.dirty, onedrive: info.onedrive } : t)));
  const current = tabs.find(t => t.id === active);

  useEffect(() => {
    if (current) win.setTitle(current.name).catch(fail);
  }, [current?.name]);

  return (
    <div className={sidebar ? "shell" : "shell no-sidebar"}>
      {!sidebar && (
        <>
          <button type="button" className="expand" aria-label="Show tabs" title={"Show tabs (⌘\\)"} onClick={toggleSidebar}>
            <Icon icon={SidebarLeftIcon} size={16} />
          </button>
          <div className="peek-edge" onMouseEnter={() => setPeek(true)} />
        </>
      )}
      {(sidebar || peek) && (
        <nav className={sidebar ? "sidebar" : "sidebar floating"} aria-label="Open workbooks" onMouseLeave={() => setPeek(false)}>
          <div className="lights" data-tauri-drag-region>
            <button type="button" className="collapse" aria-label={sidebar ? "Collapse tabs" : "Keep tabs open"} title={`${sidebar ? "Collapse" : "Keep open"} (⌘\\)`} onClick={toggleSidebar}>
              <Icon icon={SidebarLeftIcon} size={16} />
            </button>
          </div>
          <button type="button" className="new-tab" title="New tab (⌘T)" onClick={() => void newTab().catch(fail)}>
            <Icon icon={Add01Icon} size={16} /> New Tab
          </button>
          <ul role="tablist" aria-orientation="vertical">
            {tabs.map((t, i) => (
              <li key={t.id} {...reorder.handlers(i)} style={reorder.style(i)} className={t.id === active ? "doc-tab active" : "doc-tab"} onAuxClick={e => { if (e.button === 1) void closeTab(t.id).catch(fail); }}>
                <button type="button" role="tab" aria-selected={t.id === active} title={t.path ?? t.name} onClick={() => { if (!reorder.dragged()) void show(t.id).catch(fail); }}>
                  <Icon icon={Table01Icon} size={16} />
                  <span>{t.name}</span>
                  {t.dirty && <i aria-label="Edited" />}
                </button>
                <button type="button" className="close" aria-label={`Close ${t.name}`} title="Close tab (⌘W)" onClick={() => void closeTab(t.id).catch(fail)}>
                  <Icon icon={Cancel01Icon} size={14} />
                </button>
              </li>
            ))}
          </ul>
          <div className="drag-rest" data-tauri-drag-region />
          <UpdateLine updates={updates} />
          {error && <p className="error" role="alert">{error}</p>}
        </nav>
      )}
      {current && (
        <Workbook
          key={`${active}:${generation}`} notice={sidebar ? null : <UpdateLine updates={updates} />} tab={active} view={views.current.get(active)}
          onView={view => views.current.set(active, view)}
          onInfo={onInfo(active)}
          onReady={workbook => {
            handle.current = { tab: active, book: workbook };
            if (waiting.current?.tab === active) { waiting.current.done(workbook); waiting.current = null; }
          }}
        />
      )}
      <ConfirmDialog question={question} />
      <SettingsDialog open={settings} onClose={() => setSettings(false)} onThemes={() => setThemes(true)} />
      {themes && <ThemePanel onClose={() => setThemes(false)} />}
      <QuickOpen files={quick} onAction={id => void menu(id).catch(fail)} onClose={() => setQuick(null)} onOpen={file => void (file.sheet ? book()?.openFile(file.path) : api.openExternal(file.path).catch(fail))} />
    </div>
  );
}
