import { CornerDownLeft, Plug, Search, Server } from "lucide-react";
import { type ReactNode, useEffect, useId, useMemo, useRef, useState } from "react";
import { isProtected } from "../lib/environment";
import { address, rankHosts, whyFound } from "../lib/findHost";
import { because, rank } from "../lib/search";
import type { HostSummary } from "../types";
import { EnvPill } from "./EnvironmentPicker";
import { Marker } from "./Marker";
import { ServerIcon } from "./ServerIcon";
import { Found, Kbd, useDialogFocus, Why } from "./ui";

export interface PaletteCommand {
  id: string;
  label: string;
  group: "Commands" | "Navigate" | "Snippets" | "Sessions" | "Typed on this server";
  icon: ReactNode;
  keywords?: string;
  hint?: string;
  shortcut?: string;
  disabled?: boolean;
  run: () => void;
}

interface Props {
  open: boolean;
  hosts: HostSummary[];
  recentHostIds: string[];
  commands: PaletteCommand[];
  onClose: () => void;
  onConnectHost: (host: HostSummary) => void;
  onQuickConnect: (target: string) => void;
  /** What else can be done with a server by name, such as "edit nas". */
  hostVerbs?: ReadonlyArray<{ word: string; label: string; run: (host: HostSummary) => void }>;
}

const QUICK_CONNECT_RE = /^(?:ssh:\/\/)?(?:\S+@)?[a-zA-Z0-9._\-[\]:]+(?::\d{1,5})?$/;

export function looksLikeQuickConnect(q: string): boolean {
  const t = q.trim();
  return t.length > 2 && /[@:.]/.test(t) && !/\s/.test(t) && QUICK_CONNECT_RE.test(t);
}

type Item =
  | { kind: "quick"; key: string; target: string }
  | { kind: "host"; key: string; host: HostSummary }
  | { kind: "cmd"; key: string; cmd: PaletteCommand };

export function CommandPalette(props: Props) {
  if (!props.open) return null;
  return <PaletteDialog {...props} />;
}

function PaletteDialog({
  hosts,
  recentHostIds,
  commands,
  onClose,
  onConnectHost,
  onQuickConnect,
  hostVerbs,
}: Props) {
  const [query, setQuery] = useState("");
  const [cursor, setCursor] = useState(0);
  const ref = useRef<HTMLElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const listId = useId();
  useDialogFocus(ref, onClose, inputRef);

  const items = useMemo<Item[]>(() => {
    const q = query.trim();
    const out: Item[] = [];
    if (looksLikeQuickConnect(q)) out.push({ kind: "quick", key: "quick", target: q });
    const [first = "", ...rest] = q.split(/\s+/);
    const verb = rest.length > 0 && hostVerbs?.find((v) => v.word === first.toLowerCase());
    if (verb)
      for (const { item: host } of rankHosts(hosts, rest.join(" ")).slice(0, 4)) {
        const key = `${verb.word}-${host.id}`;
        const cmd: PaletteCommand = {
          id: key,
          group: "Commands",
          label: `${verb.label} ${host.label}`,
          icon: <Server size={16} />,
          run: () => verb.run(host),
        };
        out.push({ kind: "cmd", key, cmd });
      }
    const recent = (id: string) => (recentHostIds.indexOf(id) + 1 || Number.POSITIVE_INFINITY) - 1;
    const hostHits = q
      ? rankHosts(hosts, q).slice(0, 8)
      : hosts
          .map((item) => ({ item, score: 0 }))
          .sort((a, b) => (recent(a.item.id) < recent(b.item.id) ? -1 : 1))
          .slice(0, 6);
    const hostItems = hostHits.map<Item>(({ item: h }) => ({
      kind: "host",
      key: `host-${h.id}`,
      host: h,
    }));
    const cmdHits = rank(
      commands.filter((c) => !c.disabled),
      q,
      (c) => [c.label, c.keywords],
    );
    const cmdItems = cmdHits
      .slice(0, q ? 12 : 40)
      .map<Item>(({ item: c }) => ({ kind: "cmd", key: c.id, cmd: c }));
    // Enter runs the first one, so the closest match leads, whichever kind it is.
    const commandsFirst = q && (cmdHits[0]?.score ?? 0) > (hostHits[0]?.score ?? 0);
    out.push(...(commandsFirst ? [...cmdItems, ...hostItems] : [...hostItems, ...cmdItems]));
    return out;
  }, [query, hosts, commands, recentHostIds, hostVerbs]);

  const active = Math.min(cursor, Math.max(0, items.length - 1));

  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`);
    el?.scrollIntoView?.({ block: "nearest" });
  }, [active]);

  function run(item: Item | undefined) {
    if (!item) return;
    onClose();
    if (item.kind === "quick") onQuickConnect(item.target);
    else if (item.kind === "host") onConnectHost(item.host);
    else item.cmd.run();
  }

  return (
    <div className="overlay overlay-palette">
      <button
        type="button"
        className="overlay-scrim"
        tabIndex={-1}
        aria-hidden="true"
        onClick={onClose}
      />
      <section
        ref={ref}
        className="palette"
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
      >
        <div className="palette-input">
          <Search size={17} aria-hidden="true" />
          <input
            ref={inputRef}
            type="text"
            role="combobox"
            aria-expanded="true"
            aria-controls={listId}
            aria-autocomplete="list"
            aria-label="Search hosts and commands"
            aria-activedescendant={items[active] ? `${listId}-${active}` : undefined}
            value={query}
            placeholder="Search hosts, commands, snippets, or type user@host:port"
            spellCheck={false}
            autoComplete="off"
            onChange={(e) => {
              setQuery(e.target.value);
              setCursor(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setCursor((c) => (items.length ? (c + 1) % items.length : 0));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setCursor((c) => (items.length ? (c - 1 + items.length) % items.length : 0));
              } else if (e.key === "Enter") {
                e.preventDefault();
                run(items[active]);
              }
            }}
          />
          <Kbd>Esc</Kbd>
        </div>
        <div ref={listRef} id={listId} role="listbox" aria-label="Results" className="palette-list">
          {items.length === 0 && <p className="palette-empty muted">No matches for “{query}”.</p>}
          {groupItems(items).map(({ group, entries }, sectionIdx) => (
            // biome-ignore lint/a11y/useSemanticElements: listbox option groups must be role=group, not fieldset
            <div
              key={`${group}-${sectionIdx}`}
              role="group"
              aria-label={group}
              className="palette-section"
            >
              <div className="palette-group" aria-hidden="true">
                {group}
              </div>
              {entries.map(({ item, i }) => (
                <div
                  key={item.key}
                  id={`${listId}-${i}`}
                  data-index={i}
                  role="option"
                  tabIndex={-1}
                  aria-selected={i === active}
                  className={`palette-item${i === active ? " is-active" : ""}`}
                  onMouseMove={() => setCursor(i)}
                  onClick={() => run(item)}
                  onKeyDown={() => {}}
                >
                  {i === active && <Marker className="palette-highlight" />}
                  <PaletteRow item={item} query={query} />
                  {i === active && (
                    <CornerDownLeft size={14} className="palette-enter" aria-hidden="true" />
                  )}
                </div>
              ))}
            </div>
          ))}
        </div>
        <footer className="palette-foot muted">
          <span>
            <Kbd>↑</Kbd> <Kbd>↓</Kbd> navigate
          </span>
          <span>
            <Kbd>⏎</Kbd> run
          </span>
          <span>
            <Kbd>Esc</Kbd> close
          </span>
        </footer>
      </section>
    </div>
  );
}

function groupOf(item: Item): string {
  return item.kind === "quick" ? "Quick connect" : item.kind === "host" ? "Hosts" : item.cmd.group;
}

function groupItems(
  items: Item[],
): Array<{ group: string; entries: Array<{ item: Item; i: number }> }> {
  const out: Array<{ group: string; entries: Array<{ item: Item; i: number }> }> = [];
  items.forEach((item, i) => {
    const group = groupOf(item);
    const last = out[out.length - 1];
    if (last && last.group === group) last.entries.push({ item, i });
    else out.push({ group, entries: [{ item, i }] });
  });
  return out;
}

function PaletteRow({ item, query }: { item: Item; query: string }) {
  if (item.kind === "quick") {
    return (
      <>
        <span className="palette-icon">
          <Plug size={16} />
        </span>
        <span className="palette-label">Quick connect {item.target}</span>
        <span className="palette-hint mono">ssh {item.target}</span>
      </>
    );
  }
  if (item.kind === "host") {
    const h = item.host;
    return (
      <>
        <ServerIcon host={h} size="sm" />
        <span className="palette-label">
          <Found text={h.label} query={query} />
          {(isProtected(h.environment) || query.trim()) && (
            <EnvPill env={h.environment} withIcon={isProtected(h.environment)} query={query} />
          )}
          <Why texts={whyFound(h, query)} query={query} />
        </span>
        <span className="palette-hint mono">
          <Found text={address(h)} query={query} />
        </span>
      </>
    );
  }
  return (
    <>
      <span className="palette-icon">{item.cmd.icon}</span>
      <span className="palette-label">
        <Found text={item.cmd.label} query={query} />
        <Why
          texts={because(query, [item.cmd.label], item.cmd.keywords?.split(" ") ?? [])}
          query={query}
        />
      </span>
      {item.cmd.hint && <span className="palette-hint">{item.cmd.hint}</span>}
      {item.cmd.shortcut && <Kbd>{item.cmd.shortcut}</Kbd>}
    </>
  );
}
