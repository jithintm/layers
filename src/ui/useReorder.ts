import { useRef, useState } from "react";

/** Dragging items of a row or list to a new place. Give each item `data-place` and these handlers. */
export function useReorder(vertical: boolean, onMove: (from: number, to: number) => void) {
  const [drag, setDrag] = useState<{ from: number; to: number; by: number; size: number } | null>(null);
  const start = useRef<{ from: number; at: number; middles: number[]; size: number } | null>(null);
  const moved = useRef(false);
  const along = (e: { clientX: number; clientY: number }) => (vertical ? e.clientY : e.clientX);

  return {
    /** True right after a drag, when the click that ends it should do nothing. */
    dragged: () => moved.current,
    handlers: (index: number) => ({
      "data-place": index,
      onPointerDown: (e: React.PointerEvent<HTMLElement>) => {
        moved.current = false;
        if (e.button !== 0 || e.ctrlKey || (e.target as HTMLElement).closest(".close")) return;
        const items = [...e.currentTarget.parentElement!.querySelectorAll<HTMLElement>(":scope > [data-place]")].map(n => n.getBoundingClientRect());
        start.current = { from: index, at: along(e), middles: items.map(b => (vertical ? b.top + b.height / 2 : b.left + b.width / 2)), size: vertical ? items[index]!.height : items[index]!.width };
      },
      onPointerMove: (e: React.PointerEvent<HTMLElement>) => {
        const s = start.current;
        if (!s) return;
        const by = along(e) - s.at;
        if (!moved.current && Math.abs(by) < 5) return;
        if (!moved.current) { moved.current = true; e.currentTarget.setPointerCapture(e.pointerId); }
        const middle = s.middles[s.from]! + by;
        const to = s.middles.filter((m, i) => i !== s.from && m < middle).length;
        setDrag({ from: s.from, to, by, size: s.size });
      },
      onPointerUp: () => {
        if (drag && start.current && drag.to !== drag.from) onMove(drag.from, drag.to);
        start.current = null;
        setDrag(null);
      },
      onPointerCancel: () => { start.current = null; setDrag(null); },
    }),
    style: (index: number): React.CSSProperties | undefined => {
      if (!drag) return undefined;
      const axis = vertical ? "translateY" : "translateX";
      if (index === drag.from) return { transform: `${axis}(${drag.by}px)`, zIndex: 3, position: "relative" };
      const shift = index > drag.from && index <= drag.to ? -drag.size : index < drag.from && index >= drag.to ? drag.size : 0;
      return { transform: `${axis}(${shift}px)`, transition: "transform 120ms" };
    },
  };
}
