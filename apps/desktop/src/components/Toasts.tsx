import { CircleAlert, CircleCheck, Info, X } from "lucide-react";
import {
  type CSSProperties,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { shownName } from "../lib/shownName";

/** `keep` is an error that stays until it is closed, for what can't be looked up later. */
type ToastKind = "info" | "success" | "error" | "keep";
export interface Toast {
  id: number;
  kind: ToastKind;
  text: string;
  extra?: ToastExtra;
}
interface ToastExtra {
  action?: { label: string; run: () => void };
  /** What the offer is about, if offers about other things may stand beside it. */
  about?: string;
  /** Shown after the text, with a button that copies it. */
  path?: string;
}

export type Notify = (text: string, kind?: ToastKind, extra?: ToastExtra) => void;

/** What fits the bottom line in any window. A longer error needs room and time to be read. */
const ONE_LINE = 60;
const stays = (t: Toast) =>
  t.kind === "keep" || !!t.extra || (t.kind === "error" && t.text.length > ONE_LINE);

const offerOf = (e?: ToastExtra) => e?.action && `${e.action.label} ${e.about ?? ""}`;

export function useToasts() {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const seq = useRef(1);

  const dismiss = useCallback((id: number) => {
    setToasts((t) => t.filter((x) => x.id !== id));
  }, []);

  const notify = useCallback<Notify>((text, kind = "info", extra) => {
    const id = seq.current++;
    setToasts((all) => {
      // The same offer again replaces the older one.
      const offer = offerOf(extra);
      const t = offer ? all.filter((x) => offerOf(x.extra) !== offer) : all;
      const recent = t.filter((x) => !stays(x)).slice(-3);
      return [...t.filter((x) => stays(x) || recent.includes(x)), { id, kind, text, extra }];
    });
  }, []);

  return { toasts, notify, dismiss };
}

/** One line at the bottom that leaves by itself. Clicks go through it. */
function Line({ toast, onDismiss }: { toast: Toast; onDismiss: (id: number) => void }) {
  // Beside the sidebar: its lock is what somebody may need at once.
  const [left] = useState(() => document.querySelector(".main")?.getBoundingClientRect().left ?? 0);
  useEffect(() => {
    const t = setTimeout(() => onDismiss(toast.id), toast.kind === "error" ? 8000 : 3800);
    return () => clearTimeout(t);
  }, [toast, onDismiss]);
  return (
    <div
      className={`toast-line toast-${toast.kind}`}
      role={toast.kind === "error" ? "alert" : "status"}
      style={{ "--from": `${left}px` } as CSSProperties}
    >
      <ToastIcon kind={toast.kind} />
      <span>{toast.text}</span>
    </div>
  );
}

/**
 * Messages never lie over anything. What stays until it is closed has a strip of its own at the
 * bottom of the window, and what is open ends above it (`--strip`). What leaves by itself takes
 * only a line, over the status bar: a terminal must not change its size twice for that.
 */
export function ToastRegion({
  toasts,
  onDismiss,
}: {
  toasts: Toast[];
  onDismiss: (id: number) => void;
}) {
  const strip = toasts.filter(stays);
  const line = toasts.filter((t) => !stays(t)).at(-1);
  const ref = useRef<HTMLDivElement>(null);
  const some = strip.length > 0;
  useLayoutEffect(() => {
    const el = ref.current;
    if (!some || !el) return;
    const root = document.documentElement.style;
    const measure = () => root.setProperty("--strip", `${el.offsetHeight}px`);
    measure();
    // A narrower window or another size breaks the text into more lines.
    const watch = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    watch?.observe(el);
    return () => {
      watch?.disconnect();
      root.removeProperty("--strip");
    };
  }, [some]);
  return (
    <section aria-live="polite" aria-label="Notifications">
      {line && <Line key={line.id} toast={line} onDismiss={onDismiss} />}
      {some && (
        <div ref={ref} className="toasts">
          {strip.map((t) => (
            <div
              key={t.id}
              className={`toast toast-${t.kind}`}
              role={t.kind === "error" || t.kind === "keep" ? "alert" : "status"}
            >
              <ToastIcon kind={t.kind} />
              <span>
                {t.text} {t.extra?.path && <PathText path={t.extra.path} />}
              </span>
              {t.extra?.path && (
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => void navigator.clipboard?.writeText(t.extra?.path ?? "")}
                >
                  Copy path
                </button>
              )}
              {t.extra?.action && (
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => {
                    t.extra?.action?.run();
                    onDismiss(t.id);
                  }}
                >
                  {t.extra.action.label}
                </button>
              )}
              <button
                type="button"
                className="icon-btn"
                aria-label="Dismiss notification"
                onClick={() => onDismiss(t.id)}
              >
                <X size={14} />
              </button>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}

function ToastIcon({ kind }: { kind: ToastKind }) {
  const Icon = kind === "success" ? CircleCheck : kind === "info" ? Info : CircleAlert;
  return <Icon size={16} aria-hidden="true" />;
}

/** A path on one line. If it is too long the folders are cut: the file's name says the most. */
export function PathText({ path }: { path: string }) {
  const at = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return (
    <code className="path-text" title={shownName(path)}>
      <span>{shownName(path.slice(0, at))}</span>
      <span>{shownName(path.slice(at))}</span>
    </code>
  );
}
