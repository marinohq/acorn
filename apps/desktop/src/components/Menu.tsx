import { type ReactNode, useEffect, useRef, useState } from "react";
import { IconButton } from "./ui";

export interface MenuItem {
  id: string;
  label: string;
  icon?: ReactNode;
  current?: boolean;
  run: () => void;
}

/** A button that opens a list of actions. Arrows, Home, End and Escape work as in any menu. */
export function Menu({
  label,
  icon,
  items,
}: {
  label: string;
  icon: ReactNode;
  items: MenuItem[];
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const buttons = () =>
    Array.from(root.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);

  useEffect(() => {
    if (!open) return;
    root.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    const outside = (e: Event) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside, true);
    return () => document.removeEventListener("pointerdown", outside, true);
  }, [open]);

  function close() {
    setOpen(false);
    root.current?.querySelector<HTMLElement>("[aria-haspopup]")?.focus();
  }

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: keys bubble up from the items
    <div
      ref={root}
      className="menu"
      onKeyDown={(e) => {
        if (!open) return;
        const all = buttons();
        const at = all.indexOf(document.activeElement as HTMLElement);
        const to: Record<string, number> = {
          ArrowDown: (at + 1) % all.length,
          ArrowUp: (at - 1 + all.length) % all.length,
          Home: 0,
          End: all.length - 1,
        };
        if (e.key === "Escape") close();
        else if (e.key === "Tab") setOpen(false);
        else if (e.key in to) all[to[e.key] ?? 0]?.focus();
        else return;
        if (e.key !== "Tab") e.preventDefault();
        e.stopPropagation();
      }}
    >
      <IconButton
        label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        active={open}
        onClick={() => setOpen((o) => !o)}
      >
        {icon}
      </IconButton>
      {open && (
        <div className="menu-pop" role="menu" aria-label={label}>
          {items.map((i) => (
            <button
              key={i.id}
              type="button"
              role="menuitem"
              tabIndex={-1}
              aria-current={i.current ? "page" : undefined}
              onClick={(e) => {
                // This button is about to go, and the keyboard with it.
                e.currentTarget
                  .closest(".menu")
                  ?.querySelector<HTMLElement>("[aria-haspopup]")
                  ?.focus();
                setOpen(false);
                i.run();
              }}
            >
              {i.icon} {i.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
