import {
  ArrowDown,
  ArrowUp,
  File,
  FilePen,
  Folder,
  FolderPlus,
  Pencil,
  RefreshCw,
  SquareArrowOutUpRight,
  SquareTerminal,
  Trash2,
} from "lucide-react";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { search } from "../lib/search";
import { honestName, shownName } from "../lib/shownName";
import type { RemoteEntry } from "../types";
import { Form } from "./Form";
import { errorText, Found, formatBytes, IconButton, SearchField, Spinner } from "./ui";

export interface Listing {
  path: string;
  parent: string | null;
  entries: RemoteEntry[];
}

export type Side = "local" | "remote";
const DRAG_TYPE = "application/x-acorn-files";

type SortKey = "name" | "size" | "changed";
interface Sort {
  by: SortKey;
  down: boolean;
}
const SORTS: Array<[SortKey, string]> = [
  ["name", "Name"],
  ["size", "Size"],
  ["changed", "Changed"],
];
/** A folder can have a hundred thousand files, and each row costs memory. The search finds all. */
const AT_ONCE = 500;
/** Kept while the app runs, so another folder or server is shown in the same order. */
const lastSort: Record<Side, Sort> = {
  local: { by: "name", down: false },
  remote: { by: "name", down: false },
};

/** Made once: `localeCompare` takes ten times as long in WebKit, seconds for a huge folder. */
const NAMES = new Intl.Collator(undefined, { numeric: true });

/** Folders first. What is equal goes by name, with file10 behind file9. */
export function sortEntries(entries: readonly RemoteEntry[], { by, down }: Sort): RemoteEntry[] {
  const value = (e: RemoteEntry) =>
    by === "size" ? (e.is_dir ? 0 : e.size) : by === "changed" ? (e.modified_at ?? 0) : 0;
  const byName = (a: RemoteEntry, b: RemoteEntry) => NAMES.compare(a.name, b.name);
  const way = down ? -1 : 1;
  return [...entries].sort(
    (a, b) =>
      Number(b.is_dir) - Number(a.is_dir) ||
      (by === "name" ? way * byName(a, b) : way * (value(a) - value(b)) || byName(a, b)),
  );
}

/** Seconds since 1970, as servers give it, in the time of this computer. */
const changedAt = (seconds: number) =>
  new Date(seconds * 1000).toLocaleString(undefined, { dateStyle: "short", timeStyle: "short" });

interface Props {
  side: Side;
  title: ReactNode;
  /** What this pane shows, when it isn't the usual one for its side. */
  name?: string;
  verb?: string;
  /** `null` lists the starting folder. Must be stable, or the pane reloads. */
  list: (path: string | null) => Promise<Listing>;
  /** Bump to reload after a transfer or a change. */
  refresh: number;
  /** Go here, and select it if it is a file. A new object goes again. */
  goTo?: { path: string } | null;
  /** The folder the terminal is in. The pane goes along, unless that is turned off. */
  shellFolder?: string;
  follow?: boolean;
  onFollow?: (on: boolean) => void;
  onListing: (l: Listing) => void;
  onCopy: (entries: RemoteEntry[]) => void;
  /** Files were dragged here from the other pane. */
  onDropFromOther: () => void;
  onDragEntries: (entries: RemoteEntry[]) => void;
  onNewFolder?: () => void;
  onRename?: (e: RemoteEntry) => void;
  onDelete?: (e: RemoteEntry) => void;
  /** Open a file in the text editor of this computer. */
  onEdit?: (e: RemoteEntry) => void;
}

export function FilePane({
  side,
  title,
  name = side === "local" ? "This computer" : "Server",
  verb = side === "local" ? "Upload" : "Download",
  list,
  refresh,
  goTo,
  shellFolder,
  follow = false,
  onFollow,
  onListing,
  onCopy,
  onDropFromOther,
  onDragEntries,
  onNewFolder,
  onRename,
  onDelete,
  onEdit,
}: Props) {
  const [listing, setListing] = useState<Listing | null>(null);
  const [input, setInput] = useState("");
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [query, setQuery] = useState("");
  const [most, setMost] = useState(AT_ONCE);
  const findRef = useRef<HTMLInputElement>(null);
  const [showHidden, setShowHidden] = useState(false);
  const [sort, setSort] = useState(lastSort[side]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [dropping, setDropping] = useState(false);
  const request = useRef(0);
  const onListingRef = useRef(onListing);
  onListingRef.current = onListing;
  const here = useRef<string | null>(null);
  const shown = useRef<Listing | null>(null);
  const following = useRef<string | undefined>(undefined);

  const go = useCallback(
    async (path: string | null, asked = true) => {
      const mine = ++request.current;
      setLoading(true);
      setError(null);
      try {
        const next = await list(path);
        if (mine !== request.current) return; // a later click won
        if (next.path !== here.current) {
          setSelected(new Set());
          setQuery("");
          setMost(AT_ONCE);
        }
        here.current = next.path;
        shown.current = next;
        setListing(next);
        setInput(next.path);
        onListingRef.current(next);
      } catch (err) {
        // Where the shell may go, SFTP may not. Nobody asked for that folder here.
        if (mine === request.current && asked) setError(errorText(err));
      } finally {
        if (mine === request.current) setLoading(false);
      }
    },
    [list],
  );

  useEffect(() => {
    here.current = null;
    setListing(null);
    if (!goTo) {
      const at = following.current;
      // Not all shells say where they are, and what a title says can be wrong.
      return void go(at ?? null, at === undefined).then(() => {
        if (here.current === null) return go(null);
      });
    }
    const path = goTo.path.replace(/(.)\/+$/, "$1");
    const cut = path.lastIndexOf("/");
    const name = path.slice(cut + 1);
    void go(path.slice(0, cut) || "/").then(() => {
      const found = shown.current?.entries.find((e) => e.name === name);
      if (found?.is_dir) return go(found.path);
      if (!found) return;
      if (name.startsWith(".")) setShowHidden(true);
      setSelected(new Set([found.path]));
      // It may come after the rows that are drawn.
      if ((shown.current?.entries.length ?? 0) > AT_ONCE) setQuery(honestName(name));
    });
  }, [go, goTo]);

  const target = follow ? shellFolder : undefined;
  following.current = target;
  useEffect(() => {
    // The first folder comes from the effect above.
    if (target !== undefined && here.current !== null) void go(target, false);
  }, [go, target]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `refresh` is the trigger
  useEffect(() => {
    if (here.current !== null) void go(here.current);
  }, [refresh]);

  const all = useMemo(() => sortEntries(listing?.entries ?? [], sort), [listing, sort]);
  const visible = showHidden ? all : all.filter((e) => !e.name.startsWith("."));
  const hiddenCount = all.length - visible.length;
  // A search narrows what is shown, not what is ticked.
  const chosen = visible.filter((e) => selected.has(e.path));
  const entries = search(visible, query, (e) => [honestName(e.name), shownName(e.name)]);
  const toggle = (path: string) =>
    setSelected((prev) => {
      const next = new Set(prev);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  const parent = listing?.parent ?? null;

  return (
    <section
      className={`file-pane${dropping ? " is-drop-target" : ""}`}
      aria-label={name}
      onDragOver={(e) => {
        if (!e.dataTransfer.types.includes(`${DRAG_TYPE}-${side === "local" ? "remote" : "local"}`))
          return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
        setDropping(true);
      }}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropping(false);
      }}
      onDrop={(e) => {
        e.preventDefault();
        if (dropping) onDropFromOther();
        setDropping(false);
      }}
    >
      <div className="file-pane-head">
        <div className="file-pane-title">{title}</div>
        <button
          type="button"
          className="btn btn-sm btn-primary"
          disabled={chosen.length === 0}
          onClick={() => {
            onCopy(chosen);
            setSelected(new Set());
          }}
        >
          {verb}
          {chosen.length > 0 ? ` ${chosen.length}` : ""}
        </button>
      </div>
      <Form
        className="file-pane-path"
        onSubmit={(e) => {
          e.preventDefault();
          void go(input.trim() || null);
        }}
      >
        <IconButton
          label="Parent folder"
          disabled={parent === null}
          onClick={() => parent !== null && void go(parent)}
        >
          <ArrowUp size={15} />
        </IconButton>
        <input
          className="mono"
          aria-label={side === "local" ? "Local path" : "Remote path"}
          value={input}
          spellCheck={false}
          onChange={(e) => setInput(e.target.value)}
        />
        {shellFolder !== undefined && onFollow && (
          <IconButton
            label="Follow the terminal"
            aria-pressed={follow}
            active={follow}
            onClick={() => onFollow(!follow)}
          >
            <SquareTerminal size={15} />
          </IconButton>
        )}
        {onNewFolder && (
          <IconButton label="New folder" onClick={onNewFolder}>
            <FolderPlus size={15} />
          </IconButton>
        )}
        <IconButton label="Refresh" onClick={() => void go(listing?.path ?? null)}>
          {loading ? <Spinner size={15} /> : <RefreshCw size={15} />}
        </IconButton>
      </Form>
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
      {all.length > 1 && (
        // biome-ignore lint/a11y/useSemanticElements: a row of buttons, not part of a form
        <div className="file-sort" role="group" aria-label="Sort by">
          {SORTS.map(([by, label]) => {
            const on = sort.by === by;
            return (
              <button
                key={by}
                type="button"
                className="btn btn-ghost btn-sm"
                aria-pressed={on}
                title={on ? "Turn the order around" : undefined}
                onClick={() => {
                  // Big and new files are what one looks for, names begin at A.
                  const next = { by, down: on ? !sort.down : by !== "name" };
                  lastSort[side] = next;
                  setSort(next);
                }}
              >
                {label}
                {on &&
                  (sort.down ? (
                    <ArrowDown size={12} aria-label="descending" />
                  ) : (
                    <ArrowUp size={12} aria-label="ascending" />
                  ))}
              </button>
            );
          })}
        </div>
      )}
      <div className="file-list">
        <ul key={listing?.path}>
          {entries.slice(0, most).map((e) => (
            <li
              key={e.path}
              className={`file-row${selected.has(e.path) ? " is-selected" : ""}`}
              draggable
              onDragStart={(ev) => {
                const items = selected.has(e.path) ? chosen : [e];
                ev.dataTransfer.effectAllowed = "copy";
                ev.dataTransfer.setData(`${DRAG_TYPE}-${side}`, "1");
                onDragEntries(items);
              }}
              onDoubleClick={() => {
                if (!e.is_dir) onCopy([e]);
              }}
            >
              <input
                type="checkbox"
                aria-label={`Select ${shownName(e.name)}`}
                checked={selected.has(e.path)}
                onChange={() => toggle(e.path)}
              />
              <button
                type="button"
                className="file-name"
                aria-pressed={e.is_dir ? undefined : selected.has(e.path)}
                title={
                  e.is_dir
                    ? `Open ${shownName(e.name)}`
                    : `${shownName(e.name)}: Enter or double-click to ${verb.toLowerCase()}`
                }
                onClick={(ev) => {
                  if (e.is_dir && !ev.ctrlKey && !ev.metaKey) void go(e.path);
                  else toggle(e.path);
                }}
                onKeyDown={(ev) => {
                  if (ev.key === "Enter" && !e.is_dir) {
                    ev.preventDefault();
                    onCopy([e]);
                  } else if (ev.key === "Backspace" && parent !== null) void go(parent);
                  // Typing on a row looks for a name, as file managers do.
                  else if (
                    /^[\p{L}\p{N}._-]$/u.test(ev.key) &&
                    !ev.ctrlKey &&
                    !ev.metaKey &&
                    !ev.altKey
                  )
                    findRef.current?.focus();
                }}
              >
                {e.is_dir ? (
                  <Folder size={16} className="ic-folder" aria-hidden="true" />
                ) : e.kind === "symlink" ? (
                  <SquareArrowOutUpRight size={16} className="ic-file" aria-hidden="true" />
                ) : (
                  <File size={16} className="ic-file" aria-hidden="true" />
                )}
                <span>
                  <Found text={shownName(e.name)} query={query} />
                </span>
              </button>
              <span
                className="mono muted small file-size"
                title={e.modified_at ? `Changed ${changedAt(e.modified_at)}` : undefined}
              >
                {sort.by === "changed" && e.modified_at
                  ? changedAt(e.modified_at)
                  : e.is_dir
                    ? ""
                    : formatBytes(e.size)}
              </span>
              {(onRename || onDelete) && (
                <span className="file-row-actions">
                  {onEdit && !e.is_dir && (
                    <IconButton label={`Edit ${shownName(e.name)}`} onClick={() => onEdit(e)}>
                      <FilePen size={14} />
                    </IconButton>
                  )}
                  {onRename && (
                    <IconButton label={`Rename ${shownName(e.name)}`} onClick={() => onRename(e)}>
                      <Pencil size={14} />
                    </IconButton>
                  )}
                  {onDelete && (
                    <IconButton label={`Delete ${shownName(e.name)}`} onClick={() => onDelete(e)}>
                      <Trash2 size={14} />
                    </IconButton>
                  )}
                </span>
              )}
            </li>
          ))}
        </ul>
        {listing && entries.length === 0 && (
          <p className="muted empty-row">
            {query.trim()
              ? `Nothing here matches “${query}”.`
              : hiddenCount
                ? "Only hidden files here."
                : "This folder is empty."}
          </p>
        )}
        {entries.length > most && (
          <button
            type="button"
            className="btn btn-sm file-more"
            onClick={(ev) => {
              const list = ev.currentTarget.parentElement;
              setMost(most + AT_ONCE);
              // The button may be gone. Go on at the first of the new ones.
              requestAnimationFrame(() =>
                list?.querySelectorAll<HTMLElement>(".file-name")[most]?.focus(),
              );
            }}
          >
            Show {Math.min(AT_ONCE, entries.length - most).toLocaleString()} more of{" "}
            {(entries.length - most).toLocaleString()}
          </button>
        )}
      </div>
      <div className="file-pane-foot muted small">
        <SearchField
          ref={findRef}
          label={`Find in ${side === "local" ? "this" : "the remote"} folder`}
          placeholder="Find here"
          value={query}
          onChange={setQuery}
          onKeyDown={(e) => {
            const first = entries[0];
            if (e.key === "Escape" && query) {
              e.stopPropagation();
              setQuery("");
            } else if (e.key === "Enter" && query.trim() && first) {
              if (first.is_dir) void go(first.path);
              else toggle(first.path);
            }
          }}
        />
        <span className="nowrap">
          {entries.length} {entries.length === 1 ? "item" : "items"}
        </span>
        {(hiddenCount > 0 || showHidden) && (
          <button
            type="button"
            className="btn btn-ghost btn-sm"
            onClick={() => setShowHidden((v) => !v)}
          >
            {showHidden ? "Hide dotfiles" : `Show ${hiddenCount} hidden`}
          </button>
        )}
      </div>
      <div className="drop-hint" aria-hidden="true">
        Drop to {side === "local" ? "download" : "upload"} here
      </div>
    </section>
  );
}
