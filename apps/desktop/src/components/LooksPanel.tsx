import { Check, Globe, Plus, RotateCcw, Save, Share, Trash2, Undo2 } from "lucide-react";
import { type CSSProperties, memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import index from "../../../../community/looks/index.json";
import type { BackendClient } from "../api/client";
import {
  applyLook,
  BACKDROPS,
  DEFAULT_STYLE,
  DENSITIES,
  type Look,
  lookFromSettings,
  lookToCode,
  PANELS,
  parseLook,
  readLook,
  SIDEBARS,
  TAB_STYLES,
  UI_FONTS,
} from "../lib/look";
import { DEFAULT_FONT_STACK, DEFAULT_SETTINGS } from "../lib/settings";
import { inTurn } from "../lib/turns";
import { rgbToHex, type TerminalSettings, type UiStyle } from "../types";
import { InTurn } from "./later";
import { toXtermTheme } from "./TerminalTab";
import type { Notify } from "./Toasts";
import { errorText, IconButton, Modal, Segmented, Spinner } from "./ui";

interface Props {
  client: BackendClient;
  settings: TerminalSettings;
  onUpdate: (updater: (prev: TerminalSettings) => TerminalSettings) => void;
  notify: Notify;
  saved: Look[];
  onSavedChange: (looks: Look[]) => void;
}

const BUNDLED = index.looks.map((l) => parseLook(l, DEFAULT_FONT_STACK));
type Show = "all" | Look["mode"];
const SHOW: { value: Show; label: string }[] = [
  { value: "all", label: "All" },
  { value: "dark", label: "Dark" },
  { value: "light", label: "Light" },
];
const key = (l: Look) => `${l.author}/${l.name}`;
const LABELS: Record<string, string> = {
  none: "Plain",
  plex: "Plex",
  mono: "Mono",
  system: "System",
};
const options = <T extends string>(values: readonly T[]) =>
  values.map((value) => ({
    value,
    label: LABELS[value] ?? value.charAt(0).toUpperCase() + value.slice(1),
  }));
const FONT_KEYS = Object.keys(UI_FONTS) as (keyof typeof UI_FONTS)[];

export function LooksPanel({ client, settings, onUpdate, notify, saved, onSavedChange }: Props) {
  const [before, setBefore] = useState<TerminalSettings | null>(null);
  const [sharing, setSharing] = useState(false);
  const [adding, setAdding] = useState(false);
  const [show, setShow] = useState<Show>("all");
  const style = settings.style ?? DEFAULT_STYLE;
  const shown = (l: Look) => show === "all" || l.mode === show;
  const mine = saved.filter(shown);
  const bundled = BUNDLED.filter(shown);
  const looks = [...mine, ...bundled];
  const setStyle = (patch: Partial<UiStyle>) =>
    onUpdate((s) => ({ ...s, style: { ...DEFAULT_STYLE, ...s.style, ...patch } }));

  const worn = useRef(settings);
  worn.current = settings;
  const wear = useCallback(
    (look: Look) => {
      setBefore((b) => b ?? worn.current);
      onUpdate((s) => applyLook(s, look));
    },
    [onUpdate],
  );
  function add(looks: Look[]) {
    const fresh = new Map([...saved, ...looks].map((l) => [key(l), l]));
    onSavedChange([...fresh.values()]);
    setAdding(false);
    setShow("all"); // or a new look could be hidden by the filter
    if (looks.length === 1 && looks[0]) wear(looks[0]);
    notify(
      looks.length === 1 ? `Added “${looks[0]?.name}”` : `Added ${looks.length} looks`,
      "success",
    );
  }

  return (
    <>
      <div className="looks-bar">
        <p className="muted">
          A look sets colours, shape, spacing and type together. Fine-tune it below, then share it.
        </p>
        <div className="row">
          {before && (
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => {
                const back = before;
                setBefore(null);
                onUpdate(() => back);
              }}
            >
              <Undo2 size={15} aria-hidden="true" /> Undo
            </button>
          )}
          <button type="button" className="btn" onClick={() => setAdding(true)}>
            <Plus size={15} aria-hidden="true" /> Add a look
          </button>
          <button type="button" className="btn btn-primary" onClick={() => setSharing(true)}>
            <Share size={15} aria-hidden="true" /> Share mine
          </button>
        </div>
      </div>

      <div className="looks-filter">
        <Segmented label="Show looks" value={show} options={SHOW} onChange={setShow} />
        <span className="muted small" role="status">
          {looks.length === 1 ? "1 look" : `${looks.length} looks`}
        </span>
      </div>

      <InTurn>
        <LookGrid
          mine={mine}
          bundled={bundled}
          settings={settings}
          onPick={wear}
          onRemove={(l) => onSavedChange(saved.filter((x) => x !== l))}
        />
      </InTurn>

      <InTurn>
        {" "}
        <section className="panel tuner" aria-labelledby="tuner-title">
          <div className="tuner-head">
            <h2 id="tuner-title" className="panel-title">
              Fine-tune
            </h2>
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              onClick={() => setStyle(DEFAULT_STYLE)}
            >
              <RotateCcw size={13} aria-hidden="true" /> Reset
            </button>
          </div>
          <div className="tuner-grid">
            <div className="field">
              <span>Accent</span>
              <div className="row">
                <input
                  type="color"
                  aria-label="Accent colour"
                  value={
                    style.accent ??
                    (settings.uiTheme ? rgbToHex(settings.uiTheme.accent) : "#dda58a")
                  }
                  onChange={(e) => setStyle({ accent: e.target.value })}
                />
                {style.accent && (
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm"
                    onClick={() => setStyle({ accent: null })}
                  >
                    Use the theme's
                  </button>
                )}
              </div>
            </div>
            <label className="field">
              <span>Corners ({style.radius}px)</span>
              <input
                type="range"
                min={0}
                max={16}
                value={style.radius}
                onChange={(e) => setStyle({ radius: Number(e.target.value) })}
              />
            </label>
            <Choice
              label="Spacing"
              value={style.density}
              values={DENSITIES}
              onChange={(density) => setStyle({ density })}
            />
            <Choice
              label="Backdrop"
              value={style.backdrop}
              values={BACKDROPS}
              onChange={(backdrop) => setStyle({ backdrop })}
            />
            <Choice
              label="Panels"
              value={style.panels ?? "solid"}
              values={PANELS}
              onChange={(panels) => setStyle({ panels })}
            />
            <Choice
              label="Tabs"
              value={style.tabs}
              values={TAB_STYLES}
              onChange={(tabs) => setStyle({ tabs })}
            />
            <Choice
              label="Sidebar"
              value={style.sidebar}
              values={SIDEBARS}
              onChange={(sidebar) => setStyle({ sidebar })}
            />
            <Choice
              label="Interface font"
              value={style.uiFont}
              values={FONT_KEYS}
              onChange={(uiFont) => setStyle({ uiFont })}
            />
          </div>
        </section>
      </InTurn>

      {sharing && (
        <ShareDialog
          settings={settings}
          notify={notify}
          onSave={(l) => onSavedChange([...saved.filter((x) => key(x) !== key(l)), l])}
          onClose={() => setSharing(false)}
        />
      )}
      {adding && <AddDialog client={client} onAdd={add} onClose={() => setAdding(false)} />}
    </>
  );
}

function Choice<T extends string>({
  label,
  value,
  values,
  onChange,
}: {
  label: string;
  value: T;
  values: readonly T[];
  onChange: (v: T) => void;
}) {
  return (
    <div className="field">
      <span>{label}</span>
      <Segmented label={label} value={value} options={options(values)} onChange={onChange} />
    </div>
  );
}

/**
 * The cards, one after the other: all at once held the page up for 70 ms. Apart from the page, which stays still
 * meanwhile.
 */
function LookGrid({
  mine,
  bundled,
  settings,
  onPick,
  onRemove,
}: {
  mine: readonly Look[];
  bundled: readonly Look[];
  settings: TerminalSettings;
  onPick: (look: Look) => void;
  onRemove: (look: Look) => void;
}) {
  const [drawn, setDrawn] = useState(0);
  const looks = [...mine, ...bundled];
  const more = drawn < looks.length;
  useEffect(() => {
    if (!more) return;
    return inTurn(() => setDrawn(drawn + 1));
  }, [drawn, more]);
  const isCurrent = useMemo(() => {
    const worn = (s: TerminalSettings) => JSON.stringify(lookFromSettings(s, "x", "x"));
    const now = worn(settings);
    const known = new Map<Look, boolean>();
    // Putting it on would change nothing.
    return (l: Look) => {
      const same = known.get(l) ?? worn(applyLook(settings, l)) === now;
      known.set(l, same);
      return same;
    };
  }, [settings]);
  return (
    <ul className="look-grid">
      {looks.map((l, i) => (
        <li key={`${i < mine.length ? "mine" : "bundled"}:${key(l)}`}>
          {i < drawn && <LookCard look={l} selected={isCurrent(l)} onPick={onPick} />}
          {i < mine.length && (
            <IconButton
              label={`Remove ${l.name}`}
              className="look-remove"
              onClick={() => onRemove(l)}
            >
              <Trash2 size={14} />
            </IconButton>
          )}
        </li>
      ))}
    </ul>
  );
}

/** A tiny Acorn window drawn with the look's own colours and shapes. */
const LookCard = memo(function LookCard({
  look,
  selected,
  onPick,
}: {
  look: Look;
  selected: boolean;
  onPick: (look: Look) => void;
}) {
  const t = toXtermTheme(look.terminal, look.mode);
  const ui = look.ui;
  const dark = look.mode === "dark";
  const vars = {
    "--l-bg": ui ? rgbToHex(ui.background) : dark ? "#211916" : "#f9f2ed",
    "--l-side": ui ? rgbToHex(ui.surface) : dark ? "#2a201c" : "#ffffff",
    "--l-line": ui ? rgbToHex(ui.border) : dark ? "#46372f" : "#e6d7cc",
    "--l-text": ui ? rgbToHex(ui.text) : dark ? "#f5ebe4" : "#2c1a12",
    "--l-muted": ui ? rgbToHex(ui.text_muted) : dark ? "#c3aea1" : "#6d574b",
    "--l-accent": look.style.accent ?? (ui ? rgbToHex(ui.accent) : dark ? "#dda58a" : "#9c5d3f"),
    "--l-second": t.blue,
    "--l-term": t.background,
    "--l-radius": `${look.style.radius * 0.55}px`,
  } as CSSProperties;
  return (
    <button
      type="button"
      className={`look-card${selected ? " is-selected" : ""}`}
      aria-pressed={selected}
      onClick={() => onPick(look)}
    >
      <span
        className="look-window"
        style={vars}
        data-side={look.style.sidebar}
        data-tab={look.style.tabs}
        data-back={look.style.backdrop}
        data-panels={look.style.panels}
        aria-hidden="true"
      >
        <span className="look-side">
          <i className="on" />
          <i />
          <i />
          <i />
        </span>
        <span className="look-main">
          <span className="look-tabs">
            <i className="on" />
            <i />
          </span>
          <span className="look-term" style={{ color: t.foreground }}>
            <span>
              <b style={{ color: t.green }}>~</b> uptime
            </span>
            <span style={{ color: t.cyan }}>up 212 days</span>
            <span>
              <b style={{ color: t.green }}>~</b> <em style={{ background: t.cursor }} />
            </span>
            <span className="look-swatches">
              {[t.red, t.yellow, t.green, t.cyan, t.blue, t.magenta].map((c, i) => (
                <i key={i} style={{ background: c }} />
              ))}
            </span>
          </span>
        </span>
      </span>
      <span className="look-name">
        <span>
          {look.name} <span className="muted small">by {look.author}</span>
        </span>
        {selected && <Check size={14} aria-hidden="true" />}
      </span>
    </button>
  );
});

function ShareDialog({
  settings,
  notify,
  onSave,
  onClose,
}: {
  settings: TerminalSettings;
  notify: Notify;
  onSave: (l: Look) => void;
  onClose: () => void;
}) {
  const [name, setName] = useState("My look");
  const [author, setAuthor] = useState("");
  const look = lookFromSettings(settings, name, author || "Anonymous");
  const copy = (text: string, what: string) => {
    void navigator.clipboard?.writeText(text);
    notify(`Copied ${what}`, "success");
  };
  return (
    <Modal
      title="Share this look"
      description="Colours, shape, spacing and font settings. Nothing else leaves your settings: no hosts, no custom CSS, no font files."
      onClose={onClose}
      footer={
        <>
          <button
            type="button"
            className="btn"
            onClick={() => {
              onSave(look);
              onClose();
              notify(`Saved “${look.name}” to your looks`, "success");
            }}
          >
            <Save size={14} aria-hidden="true" /> Keep in my looks
          </button>
          <span className="spacer" />
          <button
            type="button"
            className="btn"
            onClick={() => copy(`${JSON.stringify(look, null, 2)}\n`, "the JSON")}
          >
            Copy JSON
          </button>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => copy(lookToCode(look), "the code")}
          >
            Copy code
          </button>
        </>
      }
    >
      <div className="grid-2">
        <label className="field">
          <span>Look name</span>
          <input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="field">
          <span>Made by</span>
          <input
            value={author}
            maxLength={40}
            placeholder="Anonymous"
            onChange={(e) => setAuthor(e.target.value)}
          />
        </label>
      </div>
      <LookCard look={look} selected={false} onPick={() => {}} />
      <p className="muted small">
        Send the code in a chat, or publish the JSON on any website. To add it to the gallery for
        everyone, see <code>community/README.md</code> in the project.
      </p>
    </Modal>
  );
}

function AddDialog({
  client,
  onAdd,
  onClose,
}: {
  client: BackendClient;
  onAdd: (looks: Look[]) => void;
  onClose: () => void;
}) {
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const isUrl = /^https?:\/\//i.test(input.trim());

  async function submit() {
    setBusy(true);
    setError(null);
    try {
      if (!isUrl) onAdd([readLook(input, DEFAULT_FONT_STACK)]);
      else if (client.fetchLooks) {
        const text = await client.fetchLooks(input.trim());
        onAdd(readLooks(text));
      }
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal
      title="Add a look"
      description="Paste a code or JSON someone shared, or the https address of a look or a list of looks."
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy || !input.trim()}
            onClick={() => void submit()}
          >
            {busy ? <Spinner /> : isUrl && <Globe size={14} aria-hidden="true" />}{" "}
            {isUrl ? "Download" : "Add look"}
          </button>
        </>
      }
    >
      <label className="field">
        <span>Code, JSON or address</span>
        <textarea
          className="mono"
          rows={5}
          spellCheck={false}
          value={input}
          placeholder="acorn-look:… or https://…"
          onChange={(e) => setInput(e.target.value)}
        />
      </label>
      {isUrl && (
        <p className="muted small">
          Acorn contacts this address once, now. It never checks for updates by itself.
        </p>
      )}
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
    </Modal>
  );
}

/** One look, `[look, …]` or `{ "looks": [look, …] }`. Bad entries in a list are left out. */
function readLooks(text: string): Look[] {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return [readLook(text, DEFAULT_SETTINGS.fontFamily)];
  }
  const list = Array.isArray(raw) ? raw : (raw as { looks?: unknown } | null)?.looks;
  if (!Array.isArray(list)) return [parseLook(raw, DEFAULT_FONT_STACK)];
  const looks = list.slice(0, 200).flatMap((l) => {
    try {
      return [parseLook(l, DEFAULT_FONT_STACK)];
    } catch {
      return [];
    }
  });
  if (looks.length === 0) throw new Error("There are no usable looks at that address.");
  return looks;
}
