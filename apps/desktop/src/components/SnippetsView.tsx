import { Copy, Pencil, Play, Plus, Trash2 } from "lucide-react";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import type { BackendClient } from "../api/client";
import { search } from "../lib/search";
import type { SnippetInput, SnippetSummary } from "../types";
import { Form } from "./Form";
import { RunManyDialog, type RunSession } from "./RunManyDialog";
import type { Notify } from "./Toasts";
import {
  ConfirmDialog,
  DetailPane,
  EmptyState,
  errorText,
  Found,
  IconButton,
  NotRead,
  PickRow,
  SaveError,
  SearchField,
  Sheet,
  ViewHeader,
} from "./ui";

interface Props {
  client: BackendClient;
  /** Title of the terminal snippets are sent to, or null when none is open. */
  targetTitle: string | null;
  /** Every connected terminal, to run a snippet on several at once. */
  sessions?: RunSession[];
  /** Says whether it went out: a dangerous one can be called off. */
  onSend: (text: string, title: string) => Promise<boolean>;
  /** To run this snippet in it. */
  onOpenTerminal: (snippetId: string) => void;
  onSnippetsChanged?: (s: SnippetSummary[]) => void;
  notify: Notify;
  /** Snippet the palette asked to run. */
  runRequest?: { id: string; nonce: number; showOnly?: boolean } | null;
}

const PLACEHOLDER_RE = /\{\{\s*([a-zA-Z0-9_.-]+)\s*\}\}/g;

function placeholdersOf(command: string): string[] {
  return Array.from(new Set(Array.from(command.matchAll(PLACEHOLDER_RE), (m) => m[1] ?? "")));
}

export function SnippetsView({
  client,
  targetTitle,
  sessions = [],
  onSend,
  onOpenTerminal,
  onSnippetsChanged,
  notify,
  runRequest,
}: Props) {
  const [snippets, setSnippets] = useState<SnippetSummary[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [editing, setEditing] = useState<SnippetSummary | null | undefined>(undefined);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  /** The snippet the palette asked for, whose first field takes the focus. */
  const [focusId, setFocusId] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<SnippetSummary | null>(null);
  const [many, setMany] = useState<{ title: string; command: string } | null>(null);
  const load = useCallback(async () => {
    if (!client.listSnippets) {
      setLoaded(true);
      return;
    }
    try {
      const list = await client.listSnippets();
      setSnippets(list);
      setFailed(null);
      onSnippetsChanged?.(list);
    } catch (err) {
      setFailed(errorText(err));
    } finally {
      setLoaded(true);
    }
  }, [client, onSnippetsChanged]);

  useEffect(() => {
    void load();
  }, [load]);

  // With a list on screen nothing else would say that it is an old one.
  const some = snippets.length > 0;
  useEffect(() => {
    if (failed !== null && some) notify(failed, "error");
  }, [failed, some, notify]);

  const run = useCallback(
    async (s: SnippetSummary, values: Record<string, string>) => {
      if (!targetTitle) {
        notify("Open a terminal first. Snippets are sent to the focused session.", "error");
        return;
      }
      try {
        const text = await render(client, s, values);
        if (await onSend(s.autoExecute ? `${text}\n` : text, s.label))
          notify(`Sent “${s.label}” to ${targetTitle}`, "success");
      } catch (err) {
        notify(errorText(err), "error");
      }
    },
    [client, targetTitle, onSend, notify],
  );

  async function runMany(s: SnippetSummary, values: Record<string, string>) {
    try {
      setMany({ title: `${s.label} on several servers`, command: await render(client, s, values) });
    } catch (err) {
      notify(errorText(err), "error");
    }
  }

  // Run each palette request exactly once, after the list has loaded.
  const handledRun = useRef<number | null>(null);
  useEffect(() => {
    if (!runRequest || !loaded || handledRun.current === runRequest.nonce) return;
    handledRun.current = runRequest.nonce;
    const s = snippets.find((x) => x.id === runRequest.id);
    if (!s) return;
    setSelectedId(s.id);
    if (s.placeholders.length > 0) setFocusId(s.id);
    else if (!runRequest.showOnly) void run(s, {});
  }, [runRequest, loaded, snippets, run]);

  const filtered = search(snippets, query, (s) => [s.label, s.command, s.tags.join(" ")]);

  const current = filtered.find((s) => s.id === selectedId) ?? filtered[0];
  const supported = Boolean(client.listSnippets);
  const canEdit = Boolean(client.saveSnippet);

  return (
    <div className="view with-detail">
      <div className="view-main">
        <ViewHeader
          title="Snippets"
          subtitle={
            targetTitle ? (
              <>
                Sending to <strong>{targetTitle}</strong>
              </>
            ) : (
              "Commands you use often. Open a terminal to run them."
            )
          }
          actions={
            canEdit && (
              <button type="button" className="btn btn-primary" onClick={() => setEditing(null)}>
                <Plus size={15} aria-hidden="true" /> New snippet
              </button>
            )
          }
        >
          {snippets.length > 0 && (
            <div className="hosts-toolbar">
              <SearchField
                label="Search snippets"
                placeholder="Find a snippet"
                value={query}
                onChange={setQuery}
              />
            </div>
          )}
        </ViewHeader>
        <div className="view-body">
          {!supported ? (
            <EmptyState
              title="Snippets unavailable"
              body="This backend does not support snippets."
            />
          ) : failed !== null && snippets.length === 0 ? (
            <NotRead what="snippets" error={failed} onRetry={() => void load()} />
          ) : loaded && snippets.length === 0 ? (
            <EmptyState
              title="No snippets yet"
              body="Save commands you type often. Use {{name}} for values you fill in at run time."
              actions={
                canEdit && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={() => setEditing(null)}
                  >
                    <Plus size={15} aria-hidden="true" /> New snippet
                  </button>
                )
              }
            />
          ) : (
            <ul className="pick-list" aria-label="Snippets">
              {filtered.map((s) => (
                <PickRow
                  key={s.id}
                  selected={s.id === current?.id}
                  onSelect={() => setSelectedId(s.id)}
                  title={<Found text={s.label} query={query} />}
                  note={
                    <code>
                      <Found text={s.command} query={query} />
                    </code>
                  }
                />
              ))}
              {loaded && filtered.length === 0 && <li className="muted">No snippet matches.</li>}
            </ul>
          )}
        </div>
      </div>

      {current && (
        <SnippetDetail
          key={current.id}
          client={client}
          snippet={current}
          targetTitle={targetTitle}
          focusField={focusId === current.id}
          notify={notify}
          onRun={(values) => void run(current, values)}
          onRunMany={
            client.runCommand && sessions.length > 1
              ? (values) => void runMany(current, values)
              : undefined
          }
          onOpenTerminal={() => onOpenTerminal(current.id)}
          onEdit={canEdit ? () => setEditing(current) : undefined}
          onDelete={client.deleteSnippet ? () => setDeleting(current) : undefined}
        />
      )}

      {editing !== undefined && (
        <SnippetEditor
          key={`${editing?.id}:${editing?.revision}`}
          snippet={editing}
          newer={snippets.find((s) => s.id === editing?.id && s.revision !== editing.revision)}
          onLoadNewer={setEditing}
          onClose={() => setEditing(undefined)}
          onSave={async (input) => {
            try {
              await client.saveSnippet?.(input);
              setEditing(undefined);
              notify("Snippet saved", "success");
            } finally {
              await load();
            }
          }}
        />
      )}

      {many && (
        <RunManyDialog
          client={client}
          title={many.title}
          command={many.command}
          sessions={sessions}
          onClose={() => setMany(null)}
        />
      )}

      {deleting && (
        <ConfirmDialog
          title={`Delete ${deleting.label}?`}
          body="This removes the snippet from your vault."
          confirmLabel="Delete"
          onCancel={() => setDeleting(null)}
          onConfirm={async () => {
            try {
              await client.deleteSnippet?.(deleting.id);
              notify("Snippet deleted");
            } catch (err) {
              notify(errorText(err), "error");
            }
            setDeleting(null);
            await load();
          }}
        />
      )}
    </div>
  );
}

async function render(client: BackendClient, s: SnippetSummary, values: Record<string, string>) {
  if (s.placeholders.length === 0) return s.command;
  return client.renderSnippet
    ? client.renderSnippet(s.id, values)
    : s.command.replace(PLACEHOLDER_RE, (_, k: string) => values[k] ?? "");
}

/** The command with its fields marked, showing values as they are typed. */
function highlight(cmd: string, values: Record<string, string>) {
  return cmd.split(/(\{\{\s*[a-zA-Z0-9_.-]+\s*\}\})/g).map((p, i) => {
    if (!p.startsWith("{{")) return <span key={i}>{p}</span>;
    const value = values[p.slice(2, -2).trim()];
    return <mark key={i}>{value || p}</mark>;
  });
}

function SnippetEditor({
  snippet,
  newer,
  onLoadNewer,
  onClose,
  onSave,
}: {
  snippet: SnippetSummary | null;
  /** The same snippet, if it was changed since the form was opened. */
  newer?: SnippetSummary;
  onLoadNewer: (snippet: SnippetSummary) => void;
  onClose: () => void;
  onSave: (input: SnippetInput) => Promise<void>;
}) {
  const [label, setLabel] = useState(snippet?.label ?? "");
  const [command, setCommand] = useState(snippet?.command ?? "");
  const [description, setDescription] = useState(snippet?.description ?? "");
  const [tags, setTags] = useState(snippet?.tags.join(", ") ?? "");
  const [autoExecute, setAutoExecute] = useState(snippet?.autoExecute ?? false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const vars = placeholdersOf(command);

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await onSave({
        id: snippet?.id,
        revision: snippet?.revision,
        label: label.trim(),
        command,
        description: description.trim() || null,
        tags: tags
          .split(",")
          .map((t) => t.trim())
          .filter(Boolean),
        autoExecute,
      });
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Sheet
      label={snippet ? "Edit snippet" : "New snippet"}
      title={snippet ? "Edit snippet" : "New snippet"}
      onClose={onClose}
      footer={
        <>
          <span className="spacer" />
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" form="snippet-form" className="btn btn-primary" disabled={busy}>
            Save snippet
          </button>
        </>
      }
    >
      {error && (
        <SaveError error={error} onLoadNewer={newer ? () => onLoadNewer(newer) : undefined} />
      )}
      <Form id="snippet-form" className="form-stack" onSubmit={submit}>
        <label className="field">
          <span>Snippet label</span>
          <input
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            placeholder="Tail nginx logs"
            required
            // biome-ignore lint/a11y/noAutofocus: explicitly opened editor
            autoFocus
          />
        </label>
        <label className="field">
          <span>Snippet command</span>
          <textarea
            className="mono"
            rows={4}
            value={command}
            spellCheck={false}
            placeholder="journalctl -u {{service}} -f"
            onChange={(e) => setCommand(e.target.value)}
            required
          />
        </label>
        {vars.length > 0 && (
          <p className="muted small">
            Asks for:{" "}
            {vars.map((v, i) => (
              <span key={v}>
                {i > 0 && ", "}
                <code>{v}</code>
              </span>
            ))}
          </p>
        )}
        <label className="field">
          <span>Description</span>
          <input value={description} onChange={(e) => setDescription(e.target.value)} />
        </label>
        <label className="field">
          <span>Tags (comma-separated)</span>
          <input value={tags} onChange={(e) => setTags(e.target.value)} />
        </label>
        <label className="check">
          <input
            type="checkbox"
            checked={autoExecute}
            onChange={(e) => setAutoExecute(e.target.checked)}
          />
          <span>
            Run immediately <span className="muted">(presses Enter after sending)</span>
          </span>
        </label>
      </Form>
    </Sheet>
  );
}

function SnippetDetail({
  client,
  snippet,
  targetTitle,
  focusField,
  notify,
  onRun,
  onRunMany,
  onOpenTerminal,
  onEdit,
  onDelete,
}: {
  client: BackendClient;
  snippet: SnippetSummary;
  targetTitle: string | null;
  focusField: boolean;
  notify: Notify;
  onRun: (values: Record<string, string>) => void;
  onRunMany?: (values: Record<string, string>) => void;
  onOpenTerminal: () => void;
  onEdit?: () => void;
  onDelete?: () => void;
}) {
  const [values, setValues] = useState<Record<string, string>>({});
  const filled = snippet.placeholders.every((p) => values[p]);

  async function copy() {
    try {
      await navigator.clipboard?.writeText(
        filled ? await render(client, snippet, values) : snippet.command,
      );
      notify("Copied command", "success");
    } catch (err) {
      notify(errorText(err), "error");
    }
  }

  return (
    <DetailPane
      label={snippet.label}
      title={snippet.label}
      subtitle={snippet.description}
      actions={
        <>
          {targetTitle ? (
            <button type="submit" form="snippet-run" className="btn">
              <Play size={14} aria-hidden="true" /> Run in {targetTitle}
            </button>
          ) : (
            <button type="button" className="btn" onClick={onOpenTerminal}>
              Open a terminal to run this
            </button>
          )}
          {onRunMany && (
            <button
              type="button"
              className="btn btn-ghost"
              disabled={!filled}
              title={filled ? undefined : "Fill in the fields first"}
              onClick={() => onRunMany(values)}
            >
              Run on several
            </button>
          )}
          <span className="spacer" />
          <IconButton label={`Copy ${snippet.label}`} onClick={() => void copy()}>
            <Copy size={15} />
          </IconButton>
          {onEdit && (
            <IconButton label={`Edit ${snippet.label}`} onClick={onEdit}>
              <Pencil size={15} />
            </IconButton>
          )}
          {onDelete && (
            <IconButton label={`Delete ${snippet.label}`} onClick={onDelete}>
              <Trash2 size={15} />
            </IconButton>
          )}
        </>
      }
    >
      <pre className="command-view">{highlight(snippet.command, values)}</pre>
      <Form
        id="snippet-run"
        className="form-stack"
        onSubmit={(e) => {
          e.preventDefault();
          onRun(values);
        }}
      >
        {snippet.placeholders.map((p, i) => (
          <label key={p} className="field">
            <span>{p}</span>
            <input
              value={values[p] ?? ""}
              // biome-ignore lint/a11y/noAutofocus: the palette asked to fill this in
              autoFocus={focusField && i === 0}
              spellCheck={false}
              autoComplete="off"
              onChange={(e) => setValues((v) => ({ ...v, [p]: e.target.value }))}
              required
            />
          </label>
        ))}
      </Form>
      <p className="muted small">
        {snippet.autoExecute
          ? "Runs as soon as it's sent."
          : "Typed into the terminal without pressing Enter, so you can check it first."}
        {snippet.tags.length > 0 && ` Tagged ${snippet.tags.join(", ")}.`}
      </p>
    </DetailPane>
  );
}
