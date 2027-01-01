import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { MenuItem } from "./Menu";

interface Shown {
  label: string;
  items: MenuItem[];
}

interface At extends Shown {
  x: number;
  y: number;
  /** Gets the keyboard back. */
  from: HTMLElement | null;
}

/**
 * The menu of a right click, or of Shift+F10. `find` says what the thing that was clicked can do.
 * Nothing means no menu.
 */
export function ContextMenu({ find }: { find: (target: Element, e: MouseEvent) => Shown | null }) {
  const [at, setAt] = useState<At | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const latest = useRef(find);
  latest.current = find;

  useEffect(() => {
    const open = (e: MouseEvent) => {
      const target = e.target instanceof Element ? e.target : null;
      if (!target || root.current?.contains(target)) return;
      const shown = latest.current(target, e);
      if (!shown?.items.length) return setAt(null);
      e.preventDefault();
      // The keyboard has no place, so the thing itself is one.
      const box = target.getBoundingClientRect();
      const byKey = e.button !== 2;
      setAt({
        ...shown,
        x: byKey ? box.left + 16 : e.clientX,
        y: byKey ? box.bottom : e.clientY,
        from: document.activeElement as HTMLElement | null,
      });
    };
    document.addEventListener("contextmenu", open);
    return () => document.removeEventListener("contextmenu", open);
  }, []);

  useEffect(() => {
    if (!at) return;
    const away = (e: Event) => {
      if (!root.current?.contains(e.target as Node)) setAt(null);
    };
    const gone = () => setAt(null);
    document.addEventListener("pointerdown", away, true);
    window.addEventListener("blur", gone);
    window.addEventListener("resize", gone);
    return () => {
      document.removeEventListener("pointerdown", away, true);
      window.removeEventListener("blur", gone);
      window.removeEventListener("resize", gone);
    };
  }, [at]);

  useLayoutEffect(() => {
    const el = root.current;
    if (!at || !el) return;
    // Never over the edge of the window.
    const x = Math.max(4, Math.min(at.x, window.innerWidth - el.offsetWidth - 4));
    const y = Math.max(4, Math.min(at.y, window.innerHeight - el.offsetHeight - 4));
    el.style.left = `${x}px`;
    el.style.top = `${y}px`;
    el.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
  }, [at]);

  if (!at) return null;
  const close = () => {
    at.from?.focus?.();
    setAt(null);
  };
  return (
    <div
      ref={root}
      className="menu-pop context-menu"
      role="menu"
      tabIndex={-1}
      aria-label={at.label}
      onKeyDown={(e) => {
        const all = [...e.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]')];
        const now = all.indexOf(document.activeElement as HTMLElement);
        const to: Record<string, number> = {
          ArrowDown: (now + 1) % all.length,
          ArrowUp: (now - 1 + all.length) % all.length,
          Home: 0,
          End: all.length - 1,
        };
        if (e.key === "Escape" || e.key === "Tab") close();
        else if (e.key in to) all[to[e.key] ?? 0]?.focus();
        else return;
        e.preventDefault();
        e.stopPropagation();
      }}
    >
      {at.items.map((i) => (
        <button
          key={i.id}
          type="button"
          role="menuitem"
          tabIndex={-1}
          onClick={() => {
            close();
            i.run();
          }}
        >
          {i.icon} {i.label}
        </button>
      ))}
    </div>
  );
}
