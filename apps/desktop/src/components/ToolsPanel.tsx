import { RefreshCw, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import type { BackendClient } from "../api/client";
import { percentOf, statusOf } from "../lib/extensions";
import { search } from "../lib/search";
import { shownName } from "../lib/shownName";
import type { Extension, ExtensionAction, ExtensionOutput } from "../types";
import { Form } from "./Form";
import { Select } from "./Select";
import type { Notify } from "./Toasts";
import {
  ConfirmDialog,
  errorText,
  Found,
  IconButton,
  Modal,
  SEARCH_FROM,
  SearchField,
  Spinner,
} from "./ui";

interface Props {
  client: BackendClient;
  extensions: Extension[];
  session: { sessionId: string; title: string; protected: boolean };
  /** `extension id/view index`, or null for the first one. */
  selected: string | null;
  onSelect: (key: string) => void;
  /** Put a command on the terminal's prompt without running it. */
  onType: (command: string) => void;
  onAddExtensions: () => void;
  onClose: () => void;
  notify: Notify;
}

type Values = Record<string, string>;
const label = (column: string) =>
  column.charAt(0).toUpperCase() + column.slice(1).replace(/_/g, " ");

/** What the added extensions show about the server in the focused terminal. */
export function ToolsPanel({
  client,
  extensions,
  session,
  selected,
  onSelect,
  onType,
  onAddExtensions,
  onClose,
  notify,
}: Props) {
  const [output, setOutput] = useState<ExtensionOutput | null>(null);
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const [running, setRunning] = useState<string | null>(null);
  const [typed, setTyped] = useState(false);
  const [confirming, setConfirming] = useState<{
    action: ExtensionAction;
    command: string;
    values: Values;
  } | null>(null);
  const [asking, setAsking] = useState<{ action: ExtensionAction; values: Values } | null>(null);
  const latest = useRef(0);

  const [id, at] = (selected ?? "").split("/");
  const ext = extensions.find((e) => e.id === id) ?? extensions[0];
  const viewIndex = ext && ext.id === id ? Number(at) || 0 : 0;
  const view = ext?.views?.[viewIndex];
  const columns = view?.columns ?? [];
  const command = view?.command;
  const json = view?.json;
  const { sessionId } = session;

  const rows = output?.rows ?? [];
  // Rows keep their number, which is what is open and what React goes by.
  const found = search(
    rows.map((row, i) => ({ row, i })),
    query,
    ({ row }) => row,
  );

  const load = useCallback(async () => {
    const mine = ++latest.current;
    setError(null);
    if (!command || !client.runExtension) return;
    setLoading(true);
    try {
      const r = await client.runExtension(sessionId, command, {}, columns.length, json);
      // A slower answer from another server or list must not replace this one.
      if (mine !== latest.current) return;
      setOutput(r);
      setError(r.error);
    } catch (err) {
      if (mine === latest.current) setError(errorText(err));
    } finally {
      if (mine === latest.current) setLoading(false);
    }
  }, [client, sessionId, command, columns.length, json]);

  useEffect(() => {
    setOutput(null);
    setQuery("");
    setOpen(null);
    setTyped(false);
    setConfirming(null);
    setAsking(null);
    void load();
    return () => {
      latest.current++;
    };
  }, [load]);

  // Not while someone is choosing from the list, not for a window nobody sees, and not after a
  // failure: repeating a broken command helps nobody.
  const refresh = view?.refresh ?? 0;
  const idle = !loading && !error && open === null && !running && !confirming && !asking;
  useEffect(() => {
    if (!refresh || !idle) return;
    const id = setTimeout(tick, refresh * 1000);
    function tick() {
      if (document.visibilityState === "visible") void load();
    }
    document.addEventListener("visibilitychange", tick);
    return () => {
      clearTimeout(id);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [refresh, idle, load]);

  async function start(action: ExtensionAction, values: Values) {
    setError(null);
    setTyped(false);
    try {
      const text = await client.extensionCommand?.(action.command, values);
      if (!text) return;
      if (action.run === "terminal") {
        onType(text);
        setTyped(true);
      } else if (action.confirm || session.protected) {
        setConfirming({ action, command: text, values });
      } else {
        await run(action, values);
      }
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function run(action: ExtensionAction, values: Values) {
    setConfirming(null);
    setRunning(action.title);
    try {
      const r = await client.runExtension?.(sessionId, action.command, values, 0);
      if (r?.error) {
        setError(`${action.title}: ${r.error}`);
        return;
      }
      notify(`${action.title}: done`, "success");
      setOpen(null);
      await load();
    } catch (err) {
      setError(`${action.title}: ${errorText(err)}`);
    } finally {
      setRunning(null);
    }
  }

  const buttons = (actions: ExtensionAction[], values: Values) => (
    <div className="tool-actions">
      {actions.map((a) => (
        <button
          key={a.title}
          type="button"
          className="btn btn-sm"
          disabled={running !== null}
          onClick={() =>
            a.inputs?.length ? setAsking({ action: a, values }) : void start(a, values)
          }
        >
          {running === a.title && <Spinner size={12} />} {a.title}
        </button>
      ))}
    </div>
  );

  return (
    <aside className="tools" aria-label={`Server tools for ${session.title}`}>
      <header className="tools-head">
        <div className="tools-pick">
          {extensions.length > 0 ? (
            <Select
              label="Extension"
              labelHidden
              value={ext?.id ?? ""}
              options={extensions.map((e) => ({ value: e.id, label: e.name }))}
              onChange={(id) => onSelect(`${id}/0`)}
            />
          ) : (
            <h2>Server tools</h2>
          )}
        </div>
        {view && (
          <IconButton label="Refresh" disabled={loading} onClick={() => void load()}>
            {loading ? <Spinner size={15} /> : <RefreshCw size={15} />}
          </IconButton>
        )}
        <IconButton label="Close server tools" onClick={onClose}>
          <X size={16} />
        </IconButton>
      </header>

      {ext && (ext.views?.length ?? 0) > 1 && (
        <div className="tabs-line" role="tablist" aria-label={ext.name}>
          {ext.views?.map((v, i) => (
            <button
              key={v.title}
              type="button"
              role="tab"
              aria-selected={i === viewIndex}
              onClick={() => onSelect(`${ext.id}/${i}`)}
            >
              {v.title}
            </button>
          ))}
        </div>
      )}

      <div className="tools-body">
        {!ext && (
          <div className="tools-note">
            <p>
              Add an extension to see this server's containers, services, disks and more next to the
              terminal.
            </p>
            <button type="button" className="btn btn-primary" onClick={onAddExtensions}>
              Choose extensions
            </button>
          </div>
        )}
        {typed && (
          <p className="tools-note" role="status">
            The command is in the terminal. Press Enter there to run it.
          </p>
        )}
        {error && (
          <div className="alert alert-error" role="alert">
            {error}
          </div>
        )}
        {ext?.actions && ext.actions.length > 0 && buttons(ext.actions, {})}
        {output?.text && <pre className="tools-text">{output.text}</pre>}
        {output && !error && columns.length > 0 && output.rows.length === 0 && (
          <p className="tools-note muted">Nothing to show on {session.title}.</p>
        )}
        {rows.length >= SEARCH_FROM && (
          <SearchField
            label={`Search ${view?.title ?? "the list"}`}
            placeholder={`Find in ${rows.length} rows`}
            value={query}
            onChange={(q) => {
              setQuery(q);
              setOpen(null);
            }}
          />
        )}
        {rows.length > 0 && found.length === 0 && (
          <p className="tools-note muted">Nothing matches “{query}”.</p>
        )}
        {found.length > 0 && (
          <ul className="tool-rows">
            {found.map(({ row, i }) => {
              const values = Object.fromEntries(columns.map((c, n) => [c, row[n] ?? ""]));
              const actions = view?.actions ?? [];
              const state = statusOf(view, values[view?.status?.column ?? ""] ?? "");
              const share = view?.meter ? percentOf(values[view.meter] ?? "") : null;
              const cells = (
                <>
                  <span className="tool-main">
                    {state && <span className={`tool-state is-${state}`} aria-hidden="true" />}
                    <Found text={shownName(row[0] ?? "")} query={query} />
                  </span>
                  <span className="tool-rest">
                    {columns.slice(1).map((c, n) =>
                      row[n + 1] ? (
                        <span key={c} title={label(c)}>
                          <span className="tool-key">{label(c)}</span> {shownName(row[n + 1] ?? "")}
                        </span>
                      ) : null,
                    )}
                  </span>
                  {share !== null && (
                    <span className="tool-meter" aria-hidden="true">
                      <span
                        className={share >= 90 ? "is-bad" : share >= 75 ? "is-warn" : ""}
                        style={{ width: `${share}%` }}
                      />
                    </span>
                  )}
                </>
              );
              return (
                <li key={`${i}-${row[0]}`} className={open === i ? "is-open" : ""}>
                  {actions.length > 0 ? (
                    <button
                      type="button"
                      className="tool-row"
                      aria-expanded={open === i}
                      onClick={() => setOpen(open === i ? null : i)}
                    >
                      {cells}
                    </button>
                  ) : (
                    <div className="tool-row">{cells}</div>
                  )}
                  {open === i && buttons(actions, values)}
                </li>
              );
            })}
          </ul>
        )}
      </div>

      {asking && (
        <InputsDialog
          action={asking.action}
          onClose={() => setAsking(null)}
          onDone={(typed) => {
            const { action, values } = asking;
            setAsking(null);
            void start(action, { ...values, ...typed });
          }}
        />
      )}

      {confirming && (
        <ConfirmDialog
          title={`${confirming.action.title} on ${session.title}?`}
          body={
            <>
              This runs on {session.protected ? "a production server" : "the server"} now:
              <code className="command-block">{confirming.command}</code>
            </>
          }
          confirmLabel={confirming.action.title}
          onCancel={() => setConfirming(null)}
          onConfirm={() => void run(confirming.action, confirming.values)}
        />
      )}
    </aside>
  );
}

function InputsDialog({
  action,
  onDone,
  onClose,
}: {
  action: ExtensionAction;
  onDone: (values: Values) => void;
  onClose: () => void;
}) {
  const inputs = action.inputs ?? [];
  const [values, setValues] = useState<Values>(() =>
    Object.fromEntries(inputs.map((i) => [i.name, i.default ?? ""])),
  );
  const ready = inputs.every((i) => values[i.name]?.trim());
  return (
    <Modal
      title={action.title}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" form="tool-inputs" className="btn btn-primary" disabled={!ready}>
            Continue
          </button>
        </>
      }
    >
      <Form
        id="tool-inputs"
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          if (ready) onDone(values);
        }}
      >
        {inputs.map((i) => (
          <label key={i.name} className="field">
            <span>{i.label}</span>
            <input
              value={values[i.name]}
              spellCheck={false}
              onChange={(e) => setValues({ ...values, [i.name]: e.target.value })}
            />
          </label>
        ))}
      </Form>
    </Modal>
  );
}
