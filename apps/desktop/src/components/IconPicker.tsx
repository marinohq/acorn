import { ChevronDown, Search, Upload } from "lucide-react";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { ALL_MARKS, type HostMark, inferHostVisual } from "../lib/hostIcon";
import { type CustomIcon, IMAGE_TYPES, readIcon } from "../lib/images";
import { search } from "../lib/search";
import type { HostSummary } from "../types";
import { MarkTile, ServerIcon } from "./ServerIcon";
import { errorText, Found } from "./ui";

interface Props {
  /** The host as typed so far, for the automatic icon. */
  host: Pick<HostSummary, "tags" | "label" | "hostname" | "username" | "os">;
  icons: readonly CustomIcon[];
  /** One of the app's icons, one of the user's, or null for the automatic one. */
  value: string | null;
  onChange: (id: string | null) => void;
  /** Returns false when there was no room to store it. */
  onAdd: (icon: CustomIcon) => boolean;
  onDelete: (id: string) => void;
}

interface Choice {
  id: string | null;
  name: string;
  tile: ReactNode;
}

const YOURS = "Yours";

function sections(
  icons: readonly CustomIcon[],
  query: string,
  automatic: Choice,
): Array<{ title: string; choices: Choice[] }> {
  const groups = new Map<string, Choice[]>();
  const put = (title: string, choice: Choice) => {
    const list = groups.get(title);
    if (list) list.push(choice);
    else groups.set(title, [choice]);
  };
  if (!query.trim()) put(YOURS, automatic);
  for (const i of search(icons, query, (i) => [i.name]))
    put(YOURS, { id: i.id, name: i.name, tile: <OwnTile url={i.url} /> });
  for (const m of search(ALL_MARKS, query, (m: HostMark) => [m.name, m.words, m.group]))
    put(m.group, { id: m.id, name: m.name, tile: <MarkTile mark={m} /> });
  return [...groups].map(([title, choices]) => ({ title, choices }));
}

function OwnTile({ url }: { url: string }) {
  return (
    <span className="server-icon server-icon-md is-custom" aria-hidden="true">
      <img src={url} alt="" />
    </span>
  );
}

/** Which option an arrow key leads to. Rows differ in length, so it goes by where things are. */
function nextTo(options: HTMLElement[], from: number, key: string): number {
  if (key === "ArrowRight") return Math.min(from + 1, options.length - 1);
  if (key === "ArrowLeft") return Math.max(from - 1, 0);
  const here = options[from]?.getBoundingClientRect();
  if (!here) return 0;
  const down = key === "ArrowDown";
  let best = from;
  let bestCost = Number.POSITIVE_INFINITY;
  options.forEach((o, i) => {
    const r = o.getBoundingClientRect();
    const dy = down ? r.top - here.top : here.top - r.top;
    if (dy < here.height / 2) return;
    const cost = dy * 100 + Math.abs(r.left - here.left);
    if (cost < bestCost) [best, bestCost] = [i, cost];
  });
  return best;
}

/** Every icon to scroll through or search, the user's own images, and the automatic one. */
export function IconPicker({ host, icons, value, onChange, onAdd, onDelete }: Props) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const own = icons.find((i) => i.id === value);
  const mark = ALL_MARKS.find((m) => m.id === value);
  const automatic: Choice = {
    id: null,
    name: "Automatic",
    tile: <ServerIcon host={host} iconUrl={null} size="md" />,
  };
  const shown = open ? sections(icons, query, automatic) : [];
  const choices = shown.flatMap((s) => s.choices);
  const found = inferHostVisual(host).primary.name;
  const name = own?.name ?? mark?.name ?? "Automatic";

  function show() {
    setQuery("");
    const all = sections(icons, "", automatic).flatMap((s) => s.choices);
    setActive(
      Math.max(
        0,
        all.findIndex((c) => c.id === value),
      ),
    );
    setOpen(true);
  }
  function close() {
    setOpen(false);
    button.current?.focus();
  }
  function pick(choice: Choice | undefined) {
    if (!choice) return;
    onChange(choice.id);
    close();
  }

  // On the element itself: the dialog around it listens too, and Escape is only for this.
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      close();
    } else if (e.target instanceof HTMLInputElement && e.target.type === "search") {
      const typing = query !== "" && (e.key === "ArrowLeft" || e.key === "ArrowRight");
      if (e.key.startsWith("Arrow") && !typing && !e.shiftKey && !e.ctrlKey && !e.altKey) {
        e.preventDefault();
        const options = [...(list.current?.querySelectorAll<HTMLElement>('[role="option"]') ?? [])];
        setActive(nextTo(options, active, e.key));
      } else if (e.key === "Enter") {
        e.preventDefault();
        pick(choices[active]);
      }
    }
  }
  const onKeyRef = useRef(onKey);
  onKeyRef.current = onKey;
  useEffect(() => {
    if (!open) return;
    const el = panel.current;
    const listen = (e: KeyboardEvent) => onKeyRef.current(e);
    el?.addEventListener("keydown", listen);
    return () => el?.removeEventListener("keydown", listen);
  }, [open]);

  const activeId = open && choices[active] ? `${id}-${active}` : undefined;
  useEffect(() => {
    if (activeId) document.getElementById(activeId)?.scrollIntoView?.({ block: "nearest" });
  }, [activeId]);

  async function add(file: File) {
    setError(null);
    try {
      const icon = await readIcon(file);
      if (!onAdd(icon)) {
        setError("There's no room to store another icon. Delete one you don't use.");
        return;
      }
      onChange(icon.id);
      setQuery("");
    } catch (err) {
      setError(errorText(err));
    }
  }

  let at = 0;
  return (
    <div className="field">
      <span id={`${id}-label`}>Icon</span>
      <div className="icon-picker">
        <button
          ref={button}
          type="button"
          className="icon-current"
          aria-labelledby={`${id}-label ${id}-name`}
          aria-expanded={open}
          aria-controls={open ? `${id}-panel` : undefined}
          onClick={() => (open ? setOpen(false) : show())}
        >
          {own ? <OwnTile url={own.url} /> : mark ? <MarkTile mark={mark} /> : automatic.tile}
          <span className="icon-current-name" id={`${id}-name`}>
            {name}
            {name === "Automatic" && <span className="muted">{found}, from name and tags</span>}
          </span>
          <ChevronDown size={14} aria-hidden="true" />
        </button>
        {value && (
          <button type="button" className="btn btn-ghost btn-sm" onClick={() => onChange(null)}>
            Use automatic
          </button>
        )}
      </div>

      {open && (
        <div className="icon-panel" id={`${id}-panel`} ref={panel}>
          <label className="search-field">
            <Search size={15} aria-hidden="true" />
            <input
              // biome-ignore lint/a11y/noAutofocus: it opened to be searched
              autoFocus
              type="search"
              role="combobox"
              aria-label="Search icons"
              aria-expanded="true"
              aria-autocomplete="list"
              aria-controls={`${id}-list`}
              aria-activedescendant={activeId}
              placeholder={`Search ${ALL_MARKS.length} icons: switch, ubuntu, nas…`}
              spellCheck={false}
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setActive(0);
                list.current?.scrollTo?.(0, 0);
              }}
            />
          </label>
          <div className="icon-list" ref={list} id={`${id}-list`} role="listbox" aria-label="Icons">
            {shown.map(({ title, choices }) => (
              // biome-ignore lint/a11y/useSemanticElements: a group inside a listbox can't be a fieldset
              <div key={title} role="group" aria-label={title} className="icon-group">
                <div className="icon-group-title" aria-hidden="true">
                  {title}
                </div>
                <div className="icon-grid">
                  {choices.map((c) => {
                    const n = at++;
                    return (
                      // biome-ignore lint/a11y/useKeyWithClickEvents: the search field keeps the focus and handles the keys
                      // biome-ignore lint/a11y/useFocusableInteractive: options are pointed at with aria-activedescendant
                      <div
                        key={c.id ?? ""}
                        id={`${id}-${n}`}
                        role="option"
                        aria-selected={(own || mark ? value : null) === c.id}
                        title={c.name}
                        className={`icon-choice${n === active ? " is-active" : ""}`}
                        onMouseDown={(e) => e.preventDefault()}
                        onClick={() => pick(c)}
                      >
                        {c.tile}
                        <span className="icon-choice-name">
                          <Found text={c.name} query={query} />
                        </span>
                      </div>
                    );
                  })}
                </div>
              </div>
            ))}
          </div>
          {choices.length === 0 && (
            <p className="muted small">No icon is called “{query}”. You can add your own.</p>
          )}
          <div className="icon-foot">
            <label className="btn btn-sm file-btn">
              <Upload size={13} aria-hidden="true" /> Add SVG or PNG
              <input
                type="file"
                accept={IMAGE_TYPES}
                className="sr-only"
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  e.target.value = "";
                  if (f) void add(f);
                }}
              />
            </label>
            {own && (
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                title="Hosts that use it go back to their automatic icon"
                onClick={() => {
                  onDelete(own.id);
                  onChange(null);
                }}
              >
                Delete “{own.name}”
              </button>
            )}
          </div>
          {error && (
            <p className="alert alert-error small" role="alert">
              {error}
            </p>
          )}
        </div>
      )}
    </div>
  );
}
