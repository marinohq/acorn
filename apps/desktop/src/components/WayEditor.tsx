import { ArrowDown, ArrowUp, Laptop, Server, X } from "lucide-react";
import { useLayoutEffect, useRef } from "react";
import type { HostSummary } from "../types";
import { Select } from "./Select";
import { ServerIcon } from "./ServerIcon";
import { IconButton } from "./ui";

/** As many as the vault accepts (core-domain, `MAX_JUMP_HOSTS`). */
const MAX_HOPS = 8;

/** The way to a server, to edit: the jump hosts between this computer and it, in order. */
export function WayEditor({
  hops,
  hosts,
  self,
  end = "This server",
  onChange,
}: {
  hops: readonly string[];
  hosts: readonly HostSummary[];
  /** The host being edited, which can't lead to itself. */
  self?: string;
  /** What the way leads to. */
  end?: string;
  onChange: (hops: string[]) => void;
}) {
  const listRef = useRef<HTMLOListElement>(null);
  const moved = useRef<{ id: string; by: -1 | 1 } | null>(null);
  // The buttons travel with their host, and the keyboard with them. At an end only one works.
  useLayoutEffect(() => {
    const m = moved.current;
    moved.current = null;
    if (!m) return;
    const row = listRef.current?.querySelector(`[data-hop="${CSS.escape(m.id)}"]`);
    const [up, down] = row?.querySelectorAll("button") ?? [];
    const same = m.by < 0 ? up : down;
    (same?.disabled ? (m.by < 0 ? down : up) : same)?.focus();
  });

  function move(at: number, by: -1 | 1) {
    const next = [...hops];
    const [id] = next.splice(at, 1);
    if (id === undefined) return;
    next.splice(at + by, 0, id);
    moved.current = { id, by };
    onChange(next);
  }

  return (
    <div className="way-hops">
      <span className="way-end">
        <Laptop size={14} aria-hidden="true" /> This computer
      </span>
      <ol ref={listRef} aria-label="Jump hosts, in order">
        {hops.map((id, i) => {
          const h = hosts.find((x) => x.id === id);
          const name = h?.label ?? "Deleted host";
          return (
            <li key={id} data-hop={id}>
              {h ? <ServerIcon host={h} size="sm" /> : <Server size={14} aria-hidden="true" />}
              <span className="part-name">{name}</span>
              <IconButton label={`Move ${name} up`} disabled={i === 0} onClick={() => move(i, -1)}>
                <ArrowUp size={14} />
              </IconButton>
              <IconButton
                label={`Move ${name} down`}
                disabled={i === hops.length - 1}
                onClick={() => move(i, 1)}
              >
                <ArrowDown size={14} />
              </IconButton>
              <IconButton
                label={`Remove ${name}`}
                onClick={() => onChange(hops.filter((x) => x !== id))}
              >
                <X size={14} />
              </IconButton>
            </li>
          );
        })}
      </ol>
      <span className="way-add">
        <Select
          label="Add a jump host"
          labelHidden
          value=""
          placeholder="Add a jump host"
          disabled={hops.length >= MAX_HOPS}
          onChange={(id) => onChange([...hops, id])}
          options={hosts
            .filter((h) => h.id !== self && !hops.includes(h.id))
            .map((h) => ({ value: h.id, label: h.label, note: h.hostname }))}
        />
      </span>
      <span className="way-end">
        <Server size={14} aria-hidden="true" /> {end}
      </span>
    </div>
  );
}
