import { Trash2, Upload } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import type { BackendClient } from "../api/client";
import {
  addFontFile,
  type CustomFamily,
  customFamilies,
  FONT_TYPES,
  familiesOf,
  removeFamily,
  stackFor,
} from "../lib/fonts";
import type { SystemFont } from "../types";
import { Select, type SelectOption } from "./Select";
import type { Notify } from "./Toasts";
import { errorText, IconButton } from "./ui";

/** Fonts that come with Acorn. */
const INCLUDED = { mono: "JetBrains Mono", ui: "IBM Plex Sans" };
const DEFAULT = "";

export interface Fonts {
  /** Null until the computer has answered. */
  installed: readonly SystemFont[] | null;
  mine: readonly CustomFamily[];
  refresh: () => Promise<void>;
}

/** Listing them reads every font file, close to a thousand on some computers. */
const LIST_AGE_MS = 60_000;
const lists = new WeakMap<BackendClient, { at: number; fonts: Promise<readonly SystemFont[]> }>();

function installedFonts(client: BackendClient): Promise<readonly SystemFont[]> {
  const known = lists.get(client);
  if (known && Date.now() - known.at < LIST_AGE_MS) return known.fonts;
  const fonts: Promise<readonly SystemFont[]> = (
    client.systemFonts?.() ?? Promise.resolve([])
  ).catch(() => {
    lists.delete(client);
    return [];
  });
  lists.set(client, { at: Date.now(), fonts });
  return fonts;
}

/** Fonts on this computer and the ones the user added. */
export function useFonts(client: BackendClient): Fonts {
  const [installed, setInstalled] = useState<readonly SystemFont[] | null>(null);
  const [mine, setMine] = useState<readonly CustomFamily[]>([]);
  const refresh = useCallback(async () => setMine(await customFamilies()), []);
  useEffect(() => {
    let gone = false;
    void installedFonts(client).then((f) => !gone && setInstalled(f));
    void refresh();
    return () => {
      gone = true;
    };
  }, [client, refresh]);
  return { installed, mine, refresh };
}

/** Every font there is, each written in itself. */
export function FontSelect({
  label,
  kind,
  stack,
  fallback,
  fonts,
  onChange,
}: {
  label: string;
  kind: "mono" | "ui";
  stack: string;
  /** What the first entry stands for. */
  fallback: { stack: string; label: string };
  fonts: Fonts;
  onChange: (stack: string) => void;
}) {
  const [everything, setEverything] = useState(false);
  const isDefault = !stack.trim() || stack === fallback.stack;
  const current = isDefault ? DEFAULT : (familiesOf(stack)[0] ?? DEFAULT);
  const options = useMemo(() => {
    const seen = new Set<string>();
    const list: SelectOption[] = [{ value: DEFAULT, label: fallback.label }];
    const add = (family: string, note?: string) => {
      if (seen.has(family)) return;
      seen.add(family);
      list.push({ value: family, label: family, note, style: { fontFamily: `"${family}"` } });
    };
    for (const f of fonts.mine) add(f.family, "yours");
    add(INCLUDED[kind], "included");
    for (const f of fonts.installed ?? [])
      if (kind === "ui" || everything || f.monospace) add(f.family);
    return list;
  }, [fonts, kind, everything, fallback.label]);
  const missing =
    fonts.installed !== null &&
    fonts.installed.length > 0 &&
    current !== DEFAULT &&
    !options.some((o) => o.value === current) &&
    !fonts.installed.some((f) => f.family === current);

  return (
    <>
      <Select
        label={label}
        labelHidden
        value={current}
        options={options}
        placeholder={current}
        onChange={(family) =>
          onChange(family === DEFAULT ? fallback.stack : stackFor(family, kind))
        }
      />
      {missing && (
        <p className="field-error" role="status">
          {current} isn't on this computer, so the next font in the list is used.
        </p>
      )}
      {kind === "mono" && (
        <label className="check small">
          <input
            type="checkbox"
            checked={everything}
            onChange={(e) => setEverything(e.target.checked)}
          />
          <span className="muted">Also list fonts that aren't monospaced</span>
        </label>
      )}
    </>
  );
}

/** Font files the user added: they work without being installed. */
export function MyFonts({
  fonts,
  notify,
  onAdded,
  onRemoved,
}: {
  fonts: Fonts;
  notify: Notify;
  onAdded: (family: string) => void;
  onRemoved: (family: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const add = async (files: File[]) => {
    setBusy(true);
    const added = new Set<string>();
    for (const f of files) {
      try {
        added.add((await addFontFile(f)).family);
      } catch (err) {
        notify(files.length > 1 ? `${f.name}: ${errorText(err)}` : errorText(err), "error");
      }
    }
    await fonts.refresh();
    setBusy(false);
    const first = [...added][0];
    if (!first) return;
    onAdded(first);
    notify(added.size > 1 ? `Added ${added.size} fonts` : `Using ${first}`, "success");
  };
  return (
    <>
      <label className={`btn file-btn${busy ? " is-busy" : ""}`}>
        <Upload size={14} aria-hidden="true" /> {busy ? "Adding…" : "Add font files"}
        <input
          type="file"
          multiple
          accept={FONT_TYPES}
          className="sr-only"
          disabled={busy}
          onChange={(e) => {
            const files = [...(e.target.files ?? [])];
            e.target.value = "";
            if (files.length) void add(files);
          }}
        />
      </label>
      {fonts.mine.length > 0 && (
        <ul className="my-fonts" aria-label="Your fonts">
          {fonts.mine.map((f) => (
            <li key={f.family}>
              <span style={{ fontFamily: `"${f.family}"` }}>{f.family}</span>
              <span className="muted small">
                {f.files === 1 ? "1 file" : `${f.files} files`},{" "}
                {(f.bytes / 1024 / 1024).toFixed(1)} MB
              </span>
              <IconButton
                label={`Remove ${f.family}`}
                onClick={() =>
                  void removeFamily(f.family)
                    .then(fonts.refresh)
                    .then(() => onRemoved(f.family))
                    .catch((err) => notify(errorText(err), "error"))
                }
              >
                <Trash2 size={14} />
              </IconButton>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
