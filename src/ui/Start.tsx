import { Cancel01Icon, File01Icon, Table01Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/registry/components/button/button";
import { Icon } from "@/registry/lib/icons";

/** Shown over an empty workbook until something is typed. */
export function Start({ recent, leaving, onOpen, onPick, onClose }: { recent: string[]; leaving: boolean; onOpen(path: string): void; onPick(): void; onClose(): void }) {
  return (
    <section className={leaving ? "start leaving" : "start"} aria-label="Start" aria-hidden={leaving}>
      <button type="button" className="panel-close" aria-label="Close start screen" onClick={onClose}><Icon icon={Cancel01Icon} size={14} /></button>
      <div className="start-drop">
        <Icon icon={File01Icon} size={20} />
        <strong>Drop a file here</strong>
        <span>or just start typing for a new workbook</span>
        <Button size="sm" variant="secondary" onClick={onPick}>Open a file…</Button>
      </div>
      {recent.length > 0 && (
        <>
          <h2>Recent</h2>
          <ul>
            {recent.slice(0, 6).map(path => {
              const parts = path.split("/"), name = parts.pop()!;
              return <li key={path}><button type="button" title={path} onClick={() => onOpen(path)}><Icon icon={Table01Icon} size={16} /><span>{name}</span><small>{parts.at(-1)}</small></button></li>;
            })}
          </ul>
        </>
      )}
    </section>
  );
}
