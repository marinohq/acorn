import index from "../../../../community/extensions/index.json";
import type { Extension, ExtensionAction, ExtensionView } from "../types";

/** The ones that come with the app. Checked by a test in `src-tauri/src/extensions.rs`. */
export const BUNDLED_EXTENSIONS = index.extensions as Extension[];

export const EXAMPLE_EXTENSION = JSON.stringify(
  {
    format: "acorn-extension/1",
    id: "backups",
    name: "Backups",
    author: "You",
    description: "Check the newest backups and start one.",
    views: [
      {
        title: "Newest",
        command: "ls -t /var/backups | head -20",
        columns: ["file"],
        actions: [{ title: "Show size", command: "du -h /var/backups/{{file}}", run: "terminal" }],
      },
    ],
    actions: [{ title: "Back up now", command: "sudo /usr/local/bin/backup", run: "terminal" }],
  },
  null,
  2,
);

/** Everything an extension can run, in the order it appears. */
export function commandsOf(ext: Extension) {
  const action = (a: ExtensionAction) => ({ title: a.title, command: a.command });
  return [
    ...(ext.views ?? []).flatMap((v: ExtensionView) => [
      { title: `List ${v.title.toLowerCase()}`, command: v.command },
      ...(v.actions ?? []).map(action),
    ]),
    ...(ext.actions ?? []).map(action),
  ];
}

const str = (v: unknown): v is string => typeof v === "string";
const listOf = (v: unknown, ok: (x: never) => boolean) =>
  v === undefined || (Array.isArray(v) && (v as never[]).every(ok));

const actionOk = (a: Partial<ExtensionAction> | null) =>
  str(a?.title) &&
  str(a?.command) &&
  listOf(
    a?.inputs,
    (i: { name?: unknown; label?: unknown } | null) => str(i?.name) && str(i?.label),
  );
const statusOk = (s: ExtensionView["status"]) =>
  s === undefined ||
  (str(s?.column) && listOf(s.good, str) && listOf(s.warn, str) && listOf(s.bad, str));
const refreshOk = (n: unknown) => n === undefined || (typeof n === "number" && n >= 5);

/** Which of a list's status words the cell starts with, if any. */
export function statusOf(view: ExtensionView | undefined, cell: string) {
  const text = cell.toLowerCase();
  const starts = (words?: string[]) => words?.some((w) => text.startsWith(w.toLowerCase()));
  // The worst first: when two lists match, the warning is the one to show.
  for (const kind of ["bad", "warn", "good"] as const)
    if (starts(view?.status?.[kind])) return kind;
  return null;
}

/** "73%" or "73.4" as a share, or null when it isn't a percentage. */
export function percentOf(cell: string): number | null {
  const n = Number.parseFloat(cell);
  return Number.isFinite(n) && n >= 0 ? Math.min(100, n) : null;
}

/** A shape check for stored extensions. The core checks every command again before it runs. */
export function isExtension(v: unknown): v is Extension {
  const e = v as Partial<Extension> | null;
  return (
    !!e &&
    [e.id, e.name, e.author, e.description].every(str) &&
    listOf(e.actions, actionOk) &&
    listOf(
      e.views,
      (x: Partial<ExtensionView> | null) =>
        str(x?.title) &&
        str(x?.command) &&
        listOf(x?.columns, str) &&
        listOf(x?.actions, actionOk) &&
        statusOk(x?.status) &&
        refreshOk(x?.refresh) &&
        (x?.meter === undefined || str(x.meter)),
    )
  );
}
