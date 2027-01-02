import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { APP_NAME } from "../brand";
import { RELEASES, type UpdateClient, type UpdateState, updaterOf } from "../lib/update";
import type { UpdateCloses, UpdateWay } from "../types";
import { SettingGroup, SettingRow } from "./SettingRows";
import type { Notify } from "./Toasts";
import { ConfirmDialog, errorText, formatBytes } from "./ui";

function words(state: UpdateState, way: UpdateWay): [label: string, note: string] {
  if (way === "never")
    return ["New versions", "This build can't update itself. Look on the releases page."];
  switch (state.at) {
    case "start":
    case "looking":
      return [
        state.at === "looking" ? "Looking for an update" : "New versions",
        `${APP_NAME} never looks by itself. If you do, GitHub sees your internet address, as with any page you open there.`,
      ];
    case "newest":
      return ["New versions", `GitHub has nothing newer than this ${APP_NAME}.`];
    case "offered":
      return [
        `${APP_NAME} ${state.version} is available`,
        way === "itself"
          ? "It comes from GitHub, and is only used if its maintainers signed it."
          : `This ${APP_NAME} can't replace itself. Update it the way you installed it, or download it from the releases page.`,
      ];
    case "downloading":
      return [`Downloading ${APP_NAME} ${state.version}`, "You can go on working."];
    case "ready":
      return [
        `${APP_NAME} ${state.version} is downloaded`,
        `Its signature is right. To install it, ${APP_NAME} has to start again.`,
      ];
    case "installing":
      return [`Installing ${APP_NAME} ${state.version}`, `${APP_NAME} starts again in a moment.`];
  }
}

const count = (n: number, what: string) => `${n} open ${what}${n === 1 ? "" : "s"}`;

/** What the user has to know before saying yes. */
function whatCloses({ sessions, tunnels, otherWindows }: UpdateCloses): string {
  if (otherWindows) return "Acorn is open in another window or terminal too. Close that first.";
  const open = [
    sessions > 0 && count(sessions, "session"),
    tunnels > 0 && count(tunnels, "tunnel"),
  ].filter(Boolean);
  const ends = open.length
    ? `This closes ${open.join(" and ")}, and whatever still runs there may stop.`
    : "No session is open.";
  const unsure =
    otherWindows === null
      ? ` ${APP_NAME} can't tell whether it is open in another window or terminal: close those first.`
      : "";
  return `${ends} Then ${APP_NAME} starts again, and you unlock your vault.${unsure}`;
}

export function UpdateSettings({ client, notify }: { client: UpdateClient; notify: Notify }) {
  const updater = updaterOf(client);
  const state = useSyncExternalStore(updater.subscribe, () => updater.state);
  const [way, setWay] = useState<UpdateWay | null>(null);
  const [asking, setAsking] = useState<UpdateCloses | null>(null);
  const main = useRef<HTMLButtonElement>(null);
  /** Stop goes with the download, and would take the keyboard's place with it. */
  const keepFocus = useCallback(
    (stop: HTMLButtonElement) => () => {
      if (stop === document.activeElement) main.current?.focus();
    },
    [],
  );
  useEffect(() => {
    let here = true;
    void client
      .updateWay?.()
      .then((w) => here && setWay(w))
      .catch(() => {});
    return () => {
      here = false;
    };
  }, [client]);
  if (!way) return null;

  const tell = (err: unknown) => notify(errorText(err), "error");
  const [label, note] = words(state, way);
  const busy = state.at === "looking" || state.at === "downloading" || state.at === "installing";
  // One button for every step, so that the keyboard stays where it is.
  const next = (): [text: string, run: () => void] | null => {
    switch (state.at) {
      case "start":
      case "looking":
      case "newest":
        return [
          state.at === "looking" ? "Looking…" : "Look for an update",
          () => void updater.look(),
        ];
      case "offered":
        return way === "itself" ? ["Download", () => void updater.download(state.version)] : null;
      case "downloading":
        return ["Downloading…", () => {}];
      case "ready":
        return [
          "Install and restart…",
          () => void client.updateCloses?.().then(setAsking).catch(tell),
        ];
      case "installing":
        return ["Installing…", () => {}];
    }
  };
  const step = way === "never" ? null : next();
  const progress = state.at === "downloading" ? state.progress : null;

  return (
    <SettingGroup title="Updates">
      <SettingRow label={label} note={note}>
        {step && (
          <button
            ref={main}
            type="button"
            className={`btn${state.at === "offered" || state.at === "ready" ? " btn-primary" : ""}`}
            aria-disabled={busy}
            onClick={() => !busy && step[1]()}
          >
            {step[0]}
          </button>
        )}
        {state.at === "downloading" && (
          <button
            type="button"
            className="btn"
            ref={keepFocus}
            onClick={() => void client.updateStop?.().catch(tell)}
          >
            Stop
          </button>
        )}
        {(way === "never" || state.at === "offered" || state.problem) && (
          <button
            type="button"
            className="btn"
            onClick={() => void client.openLink?.(RELEASES).catch(tell)}
          >
            Open releases page
          </button>
        )}
      </SettingRow>
      {state.at === "downloading" && (
        <div className="update-progress">
          <progress
            aria-label={label}
            max={progress?.total ?? undefined}
            value={progress?.total ? progress.done : undefined}
          />
          <span className="muted small">
            {progress
              ? `${formatBytes(progress.done)}${progress.total ? ` of ${formatBytes(progress.total)}` : ""}`
              : "Starting…"}
          </span>
        </div>
      )}
      {state.problem && (
        <div className="alert alert-error" role="alert">
          {state.problem}
        </div>
      )}
      {/* Said once per step, not for every megabyte. */}
      <span className="sr-only" role="status">
        {state.at !== "start" && way !== "never" ? label : ""}
        {state.at === "newest" ? `. ${note}` : ""}
      </span>
      {asking && state.at === "ready" && (
        <ConfirmDialog
          title={`Install ${APP_NAME} ${state.version}?`}
          body={whatCloses(asking)}
          confirmLabel="Install and restart"
          tone="default"
          busy={asking.otherWindows === true}
          onConfirm={() => {
            setAsking(null);
            void updater.install(state.version);
          }}
          onCancel={() => setAsking(null)}
        />
      )}
    </SettingGroup>
  );
}
