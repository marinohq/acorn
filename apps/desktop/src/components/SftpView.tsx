import { ArrowLeftRight, CircleCheck, Download, Laptop, Server, Upload, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { type BackendClient, normalizeRemoteEntry } from "../api/client";
import { honestName, shownName } from "../lib/shownName";
import { addSample, formatLeft, rateOf, type Sample } from "../lib/transferRate";
import type { HostSummary, RemoteEntry, TransferJob } from "../types";
import { FilePane, type Listing, type Side } from "./FilePane";
import { Form } from "./Form";
import { Select } from "./Select";
import { StartPage } from "./StartPage";
import type { Notify } from "./Toasts";
import { ConfirmDialog, errorText, formatBytes, IconButton, Modal, ViewHeader } from "./ui";

export interface SftpSession {
  sessionId: string;
  title: string;
}

interface Props {
  client: BackendClient;
  sessions: SftpSession[];
  sessionId: string | null;
  onSessionChange: (id: string) => void;
  /** Servers to offer while nothing is connected. */
  hosts: HostSummary[];
  onConnect: (h: HostSummary) => void;
  onGoHosts: () => void;
  onAddHost: () => void;
  notify: Notify;
  /** Narrow, next to the terminal: the server on top, this computer below. */
  onCloseBeside?: () => void;
  /** A path on a server to show, from its terminal. */
  goTo?: { sessionId: string; path: string } | null;
  /** Where the shell of this session is, if it says so. */
  shellFolder?: string;
  follow?: boolean;
  onFollow?: (on: boolean) => void;
}

const joinRemote = (dir: string, name: string) =>
  dir.endsWith("/") ? `${dir}${name}` : `${dir}/${name}`;

/** Windows folders use a backslash; the backend hands us native paths. */
function joinLocal(dir: string, name: string): string {
  const sep = /^[A-Za-z]:|^\\\\/.test(dir) ? "\\" : "/";
  return dir.endsWith(sep) ? `${dir}${name}` : `${dir}${sep}${name}`;
}

function parentOf(path: string): string | null {
  const p = path.replace(/\/+$/, "");
  if (!p.includes("/")) return null;
  return p.slice(0, p.lastIndexOf("/")) || "/";
}

/** Stands for this computer among the sessions of the left side. */
const HERE = "here";

type Dialog = { kind: "mkdir" } | { kind: "rename"; entry: RemoteEntry } | null;
async function listServer(
  client: BackendClient,
  sessionId: string,
  path: string | null,
): Promise<Listing> {
  if (!client.sftpListDir) return { path: "/", parent: null, entries: [] };
  const [canonical, entries] = await client.sftpListDir(sessionId, path ?? ".");
  return {
    path: canonical,
    parent: parentOf(canonical),
    entries: entries.map(normalizeRemoteEntry),
  };
}

interface Copy {
  to: Side;
  entries: RemoteEntry[];
  replacing: string[];
}

export function SftpView({
  client,
  sessions,
  sessionId,
  onSessionChange,
  hosts,
  onConnect,
  onGoHosts,
  onAddHost,
  notify,
  onCloseBeside,
  goTo,
  shellFolder,
  follow,
  onFollow,
}: Props) {
  const [transfers, setTransfers] = useState<TransferJob[]>([]);
  const [dialog, setDialog] = useState<Dialog>(null);
  const [deleting, setDeleting] = useState<RemoteEntry | null>(null);
  const [conflict, setConflict] = useState<Copy | null>(null);
  const [active, setActive] = useState(0);
  /** The left side shows another server instead of this computer. */
  const [leftId, setLeftId] = useState(HERE);
  const left = sessions.find((s) => s.sessionId === leftId && s.sessionId !== sessionId);
  const leftSid = left?.sessionId ?? null;
  const [refresh, setRefresh] = useState({ local: 0, remote: 0 });
  const where = useRef<Record<Side, Listing | null>>({ local: null, remote: null });
  const dragged = useRef<RemoteEntry[]>([]);

  const listRemote = useCallback(
    async (path: string | null): Promise<Listing> => {
      if (!sessionId) return { path: "/", parent: null, entries: [] };
      return listServer(client, sessionId, path);
    },
    [client, sessionId],
  );
  const listLocal = useCallback(
    async (path: string | null): Promise<Listing> => {
      if (leftSid) return listServer(client, leftSid, path);
      if (!client.localListDir) return { path: "", parent: null, entries: [] };
      const [canonical, parent, entries] = await client.localListDir(path);
      return { path: canonical, parent, entries: entries.map(normalizeRemoteEntry) };
    },
    [client, leftSid],
  );

  const refreshTransfers = useCallback(async () => {
    try {
      setTransfers((await client.sftpTransfers?.()) ?? []);
    } catch {
      // the list is best-effort; the copy itself reports its own errors
    }
  }, [client]);

  useEffect(() => {
    void refreshTransfers();
    if (active === 0) return;
    const id = setInterval(() => void refreshTransfers(), 400);
    return () => clearInterval(id);
  }, [active, refreshTransfers]);

  if (sessions.length === 0 || !sessionId) {
    return (
      <div className="view">
        <ViewHeader
          title="Files"
          subtitle="Copy files between this computer and a server you're connected to."
        />
        <div className="view-body">
          <StartPage
            title="Choose a server"
            body="Files travel over an open connection, so this signs you in first."
            hosts={hosts}
            onConnect={onConnect}
            onBrowse={onGoHosts}
            onAdd={onAddHost}
          />
        </div>
      </div>
    );
  }
  const sid = sessionId;

  function start(
    transfer: NonNullable<BackendClient["sftpTransfer"]>,
    to: Side,
    folder: string,
    e: RemoteEntry,
  ) {
    const there = joinRemote(folder, e.name);
    if (leftSid && client.sftpCopyBetween)
      return to === "remote"
        ? client.sftpCopyBetween(leftSid, e.path, sid, there)
        : client.sftpCopyBetween(sid, e.path, leftSid, there);
    return to === "remote"
      ? transfer(sid, "upload", e.path, there)
      : transfer(sid, "download", joinLocal(folder, e.name), e.path);
  }

  async function copy({ to, entries }: Copy) {
    const target = where.current[to];
    if (!target || !client.sftpTransfer) return;
    setActive((n) => n + 1);
    const done: string[] = [];
    try {
      for (const e of entries) {
        const job = await start(client.sftpTransfer.bind(client), to, target.path, e);
        // A failed job is a normal answer, not an exception.
        if (job.state.state === "failed")
          notify(`${shownName(e.name)}: ${job.state.message ?? "transfer failed"}`, "error");
        if (job.state.state === "completed") done.push(shownName(e.name));
        setRefresh((r) => ({ ...r, [to]: r[to] + 1 }));
      }
      if (done.length > 0)
        notify(
          `${left ? "Copied" : to === "remote" ? "Uploaded" : "Downloaded"} ${done.length === 1 ? done[0] : `${done.length} items`}`,
          "success",
        );
    } catch (err) {
      notify(errorText(err), "error");
    } finally {
      setActive((n) => n - 1);
    }
  }

  function startCopy(to: Side, entries: RemoteEntry[]) {
    if (entries.length === 0) return;
    const taken = new Set(where.current[to]?.entries.map((e) => e.name));
    const replacing = entries.filter((e) => taken.has(e.name)).map((e) => shownName(e.name));
    const job = { to, entries, replacing };
    if (replacing.length > 0) setConflict(job);
    else void copy(job);
  }

  async function change(fn: () => Promise<unknown> | undefined, ok: string) {
    try {
      await fn();
      notify(ok, "success");
    } catch (err) {
      notify(errorText(err), "error");
    }
    setRefresh((r) => ({ ...r, remote: r.remote + 1 }));
  }

  async function edit(entry: RemoteEntry) {
    if (!sid) return;
    const name = shownName(entry.name);
    try {
      await client.editRemote?.(sid, entry.path, (ev) => {
        if (ev.type === "saved") {
          notify(`Saved ${name} on the server`, "success");
          setRefresh((r) => ({ ...r, remote: r.remote + 1 }));
        } else if (ev.type === "conflict")
          notify(
            `${name} was changed on the server meanwhile. Your version was not sent.`,
            "error",
          );
        else if (ev.type === "failed") notify(`${name} was not saved: ${ev.message}`, "error");
        else if (ev.copy)
          notify(
            `The connection ended before your last changes to ${name} were sent. Your version is in`,
            "keep",
            { path: ev.copy },
          );
        else notify(`The connection closed. ${name} is no longer being edited.`);
      });
      notify(`Opened ${name} in your text editor. Saving sends it back.`);
    } catch (err) {
      notify(errorText(err), "error");
    }
  }

  return (
    <div className={`view view-files${onCloseBeside ? " is-beside" : ""}`}>
      {onCloseBeside ? (
        <header className="beside-head">
          <h2>Files</h2>
          <IconButton label="Close files" onClick={onCloseBeside}>
            <X size={16} />
          </IconButton>
        </header>
      ) : (
        <ViewHeader
          title="Files"
          subtitle="Drag between the two sides, or select and use the button. Folders copy whole."
        />
      )}
      <div className="file-panes">
        <FilePane
          side="local"
          title={
            <>
              {left ? (
                <Server size={15} aria-hidden="true" />
              ) : (
                <Laptop size={15} aria-hidden="true" />
              )}
              {client.sftpCopyBetween && sessions.length > 1 ? (
                <Select
                  label="Copy between"
                  labelHidden
                  value={leftSid ?? HERE}
                  onChange={setLeftId}
                  options={[
                    { value: HERE, label: "This computer" },
                    ...sessions
                      .filter((s) => s.sessionId !== sid)
                      .map((s) => ({ value: s.sessionId, label: s.title })),
                  ]}
                />
              ) : (
                "This computer"
              )}
            </>
          }
          name={left ? `Server ${left.title}` : undefined}
          verb={left ? "Copy" : undefined}
          list={listLocal}
          refresh={refresh.local}
          onListing={(l) => {
            where.current.local = l;
          }}
          onCopy={(e) => startCopy("remote", e)}
          onDragEntries={(e) => {
            dragged.current = e;
          }}
          onDropFromOther={() => startCopy("local", dragged.current)}
        />
        <FilePane
          key={sid}
          side="remote"
          title={
            <>
              <Server size={15} aria-hidden="true" />
              <Select
                label="Session"
                labelHidden
                value={sid ?? ""}
                onChange={onSessionChange}
                options={sessions.map((s) => ({ value: s.sessionId, label: s.title }))}
              />
            </>
          }
          verb={left ? "Copy" : undefined}
          list={listRemote}
          refresh={refresh.remote}
          goTo={goTo?.sessionId === sid ? goTo : null}
          shellFolder={shellFolder}
          follow={follow}
          onFollow={onFollow}
          onListing={(l) => {
            where.current.remote = l;
          }}
          onCopy={(e) => startCopy("local", e)}
          onDragEntries={(e) => {
            dragged.current = e;
          }}
          onDropFromOther={() => startCopy("remote", dragged.current)}
          onNewFolder={() => setDialog({ kind: "mkdir" })}
          onRename={(entry) => setDialog({ kind: "rename", entry })}
          onDelete={setDeleting}
          onEdit={client.editRemote ? (e) => void edit(e) : undefined}
        />
      </div>

      {transfers.length > 0 && (
        <section className="transfer-dock" aria-label="Transfers">
          <h2 className="panel-title">Transfers</h2>
          <ul>
            <AnimatePresence initial={false}>
              {transfers
                .slice(-4)
                .reverse()
                .map((j) => (
                  <motion.li
                    key={j.id}
                    layout="position"
                    className="transfer"
                    initial={{ opacity: 0, y: 8 }}
                    animate={{ opacity: 1, y: 0 }}
                    exit={{ opacity: 0 }}
                  >
                    <Transfer job={j} onCancel={() => void client.sftpCancel?.(j.id)} />
                  </motion.li>
                ))}
            </AnimatePresence>
          </ul>
        </section>
      )}

      {conflict && (
        <ConfirmDialog
          title={
            conflict.replacing.length === 1
              ? `Replace “${conflict.replacing[0]}”?`
              : `Replace ${conflict.replacing.length} items?`
          }
          body={
            conflict.to === "remote" || left
              ? "The server already has that name in this folder. Files inside folders are replaced too."
              : "This computer already has that name in this folder. Files inside folders are replaced too."
          }
          confirmLabel="Replace"
          onCancel={() => setConflict(null)}
          onConfirm={() => {
            const job = conflict;
            setConflict(null);
            void copy(job);
          }}
        />
      )}
      {dialog?.kind === "mkdir" && (
        <PathDialog
          title="New folder"
          label="Folder name"
          initial=""
          confirm="Create"
          onCancel={() => setDialog(null)}
          onSubmit={(name) => {
            setDialog(null);
            const dir = where.current.remote?.path ?? "/";
            return change(
              () => client.sftpMkdir?.(sid, joinRemote(dir, name)),
              `Created ${shownName(name)}`,
            );
          }}
        />
      )}
      {dialog?.kind === "rename" && (
        <PathDialog
          title={`Rename ${shownName(dialog.entry.name)}`}
          label="New name"
          initial={honestName(dialog.entry.name)}
          hint={
            honestName(dialog.entry.name) === dialog.entry.name
              ? undefined
              : "This name holds signs that can't be seen or that turn the text around. They are left out here."
          }
          confirm="Rename"
          onCancel={() => setDialog(null)}
          onSubmit={(name) => {
            const { path } = dialog.entry;
            setDialog(null);
            return change(
              () => client.sftpRename?.(sid, path, joinRemote(parentOf(path) ?? "/", name)),
              `Renamed to ${shownName(name)}`,
            );
          }}
        />
      )}
      {deleting && (
        <ConfirmDialog
          title={`Delete ${shownName(deleting.name)}?`}
          body={
            deleting.is_dir
              ? "The folder has to be empty. This can't be undone."
              : "The file is removed from the server. This can't be undone."
          }
          confirmLabel="Delete"
          onCancel={() => setDeleting(null)}
          onConfirm={() => {
            const e = deleting;
            setDeleting(null);
            void change(
              () => client.sftpDelete?.(sid, e.path, e.is_dir),
              `Deleted ${shownName(e.name)}`,
            );
          }}
        />
      )}
    </div>
  );
}

const DOING = { upload: "Uploading", download: "Downloading", between: "Copying" };

function Transfer({ job, onCancel }: { job: TransferJob; onCancel: () => void }) {
  const { state, message } = job.state;
  const running = state === "running" || state === "queued";
  const pct = job.total_bytes
    ? Math.min(100, (job.bytes_transferred / job.total_bytes) * 100)
    : undefined;
  const path = shownName(job.remote_path);
  const name = path.split("/").pop();
  const samples = useRef<Sample[]>([]);
  if (state === "running")
    samples.current = addSample(samples.current, {
      at: Date.now(),
      bytes: job.bytes_transferred,
    });
  const rate = state === "running" ? rateOf(samples.current) : null;
  const left = rate && job.total_bytes ? (job.total_bytes - job.bytes_transferred) / rate : null;
  return (
    <>
      {state === "completed" ? (
        <CircleCheck size={14} className="text-ok" aria-hidden="true" />
      ) : job.direction === "between" ? (
        <ArrowLeftRight size={14} aria-hidden="true" />
      ) : job.direction === "upload" ? (
        <Upload size={14} aria-hidden="true" />
      ) : (
        <Download size={14} aria-hidden="true" />
      )}
      <span className="mono transfer-name" title={path}>
        {name}
      </span>
      {running && <progress max={100} value={pct} aria-label={`${DOING[job.direction]} ${name}`} />}
      <span className={`transfer-state mono small ${state === "failed" ? "text-danger" : "muted"}`}>
        {state === "failed"
          ? (message ?? "failed")
          : rate === null
            ? `${formatBytes(job.bytes_transferred)}, ${state}`
            : [
                `${formatBytes(job.bytes_transferred)}${job.total_bytes ? ` of ${formatBytes(job.total_bytes)}` : ""}`,
                rate > 0 ? `${formatBytes(Math.round(rate))}/s` : "waiting",
                left && left > 0 && `${formatLeft(left)} left`,
              ]
                .filter(Boolean)
                .join(", ")}
      </span>
      {running && (
        <IconButton label={`Cancel ${name}`} onClick={onCancel}>
          <X size={14} />
        </IconButton>
      )}
    </>
  );
}

function PathDialog({
  title,
  label,
  hint,
  initial,
  placeholder,
  confirm,
  onCancel,
  onSubmit,
}: {
  title: string;
  label: string;
  hint?: string;
  initial: string;
  placeholder?: string;
  confirm: string;
  onCancel: () => void;
  onSubmit: (value: string) => void;
}) {
  const [value, setValue] = useState(initial);
  function submit(e: FormEvent) {
    e.preventDefault();
    const v = value.trim();
    if (v) onSubmit(v);
  }
  return (
    <Modal title={title} description={hint} size="sm" onClose={onCancel}>
      <Form className="form-stack" onSubmit={submit}>
        <label className="field">
          <span>{label}</span>
          <input
            value={value}
            placeholder={placeholder}
            spellCheck={false}
            // biome-ignore lint/a11y/noAutofocus: single-field dialog
            autoFocus
            onChange={(e) => setValue(e.target.value)}
            required
          />
        </label>
        <div className="row-end">
          <button type="button" className="btn" onClick={onCancel}>
            Cancel
          </button>
          <button type="submit" className="btn btn-primary">
            {confirm}
          </button>
        </div>
      </Form>
    </Modal>
  );
}
