import { LoaderCircle, Search, X } from "lucide-react";
import {
  type ButtonHTMLAttributes,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  type Ref,
  type RefObject,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { leave } from "../lib/motion";
import { pieces } from "../lib/search";
import { Marker } from "./Marker";

const FOCUSABLE =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/**
 * Focus management shared by every dialog and sheet: moves focus inside on
 * open, keeps Tab cycling within, closes on Escape, and restores focus after.
 */
export function useDialogFocus(
  ref: RefObject<HTMLElement | null>,
  onClose: (() => void) | undefined,
  initialFocus?: RefObject<HTMLElement | null>,
) {
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  // Read before a field with autoFocus takes it.
  const [previous] = useState(() => document.activeElement as HTMLElement | null);
  useEffect(() => {
    const el = ref.current;
    if (!el?.contains(document.activeElement))
      // Not the cross in its head, if there is anything to fill in: Enter would close it.
      (
        initialFocus?.current ??
        el?.querySelector(".modal-body, .sheet-body")?.querySelector<HTMLElement>(FOCUSABLE) ??
        el?.querySelector<HTMLElement>(FOCUSABLE) ??
        el
      )?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && onCloseRef.current) {
        e.stopPropagation();
        onCloseRef.current();
        return;
      }
      if (e.key !== "Tab" || !el) return;
      const items = Array.from(el.querySelectorAll<HTMLElement>(FOCUSABLE));
      if (items.length === 0) return;
      const first = items[0];
      const last = items[items.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last?.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first?.focus();
      }
    };
    el?.addEventListener("keydown", onKey);
    return () => {
      el?.removeEventListener("keydown", onKey);
      if (previous && document.contains(previous)) previous.focus();
    };
  }, [ref, initialFocus, previous]);
}

interface ModalProps {
  title: ReactNode;
  description?: ReactNode;
  onClose?: () => void;
  children: ReactNode;
  footer?: ReactNode;
  role?: "dialog" | "alertdialog";
  size?: "sm" | "md" | "lg";
  tone?: "default" | "danger";
  icon?: ReactNode;
  initialFocus?: RefObject<HTMLElement | null>;
}

/** For the element of a dialog: when React takes it away, it fades instead of vanishing. */
function useLeave() {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    return () => {
      // After React is done. Still there means it wasn't closed (React checks effects twice).
      if (el) queueMicrotask(() => !el.isConnected && leave(el));
    };
  }, []);
  return ref;
}

export function Modal({
  title,
  description,
  onClose,
  children,
  footer,
  role = "dialog",
  size = "md",
  tone = "default",
  icon,
  initialFocus,
}: ModalProps) {
  const ref = useRef<HTMLElement>(null);
  const titleId = useId();
  const descId = useId();
  useDialogFocus(ref, onClose, initialFocus);
  const overlay = useLeave();
  return (
    <div className="overlay" ref={overlay}>
      <button
        type="button"
        className="overlay-scrim"
        tabIndex={-1}
        aria-hidden="true"
        onClick={onClose}
      />
      {/* biome-ignore lint/a11y/useAriaPropsSupportedByRole: role is dialog or alertdialog, both support aria-modal */}
      <section
        ref={ref}
        className={`modal modal-${size} tone-${tone}`}
        role={role}
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={description ? descId : undefined}
      >
        <div className="modal-head">
          {icon && <span className={`modal-icon tone-${tone}`}>{icon}</span>}
          <div className="modal-titles">
            <h2 id={titleId}>{title}</h2>
            {description && (
              <p id={descId} className="muted">
                {description}
              </p>
            )}
          </div>
          {onClose && (
            <IconButton label="Close" onClick={onClose} className="modal-close">
              <X size={16} />
            </IconButton>
          )}
        </div>
        <div className="modal-body">{children}</div>
        {footer && <div className="modal-foot">{footer}</div>}
      </section>
    </div>
  );
}

interface ConfirmProps {
  title: string;
  body: ReactNode;
  confirmLabel: string;
  tone?: "default" | "danger";
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmDialog({
  title,
  body,
  confirmLabel,
  tone = "danger",
  busy,
  onConfirm,
  onCancel,
}: ConfirmProps) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  return (
    <Modal
      title={title}
      role="alertdialog"
      size="sm"
      tone={tone}
      onClose={onCancel}
      initialFocus={cancelRef}
      footer={
        <>
          <button ref={cancelRef} type="button" className="btn" onClick={onCancel}>
            Cancel
          </button>
          <button
            type="button"
            className={`btn ${tone === "danger" ? "btn-danger" : "btn-primary"}`}
            disabled={busy}
            onClick={onConfirm}
          >
            {confirmLabel}
          </button>
        </>
      }
    >
      <div className="muted">{body}</div>
    </Modal>
  );
}

interface SheetProps {
  title: ReactNode;
  subtitle?: ReactNode;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  label: string;
}

/** Right-hand slide-over inspector (host editor, snippet editor, …). */
export function Sheet({ title, subtitle, onClose, children, footer, label }: SheetProps) {
  const ref = useRef<HTMLDivElement>(null);
  const typed = useRef(false);
  const [asking, setAsking] = useState(false);
  // Its own Cancel button means what it says. Escape or a click beside it can be a slip.
  const slip = () => (typed.current ? setAsking(true) : onClose());
  useDialogFocus(ref, slip);
  const overlay = useLeave();
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: it only notes what its controls did
    // biome-ignore lint/a11y/useKeyWithClickEvents: keys press the same controls
    <div
      className="overlay overlay-sheet"
      ref={overlay}
      onInput={() => {
        typed.current = true;
      }}
      // A choice is an entry too. Any other click, such as on a heading, is not.
      onClick={(e) => {
        if ((e.target as Element).closest('[role="radio"], [role="option"], [aria-pressed]'))
          typed.current = true;
      }}
    >
      <button
        type="button"
        className="overlay-scrim"
        tabIndex={-1}
        aria-hidden="true"
        onClick={slip}
      />
      <div ref={ref} className="sheet" role="dialog" aria-modal="true" aria-label={label}>
        <div className="sheet-head">
          <div>
            <h2>{title}</h2>
            {subtitle && <p className="muted">{subtitle}</p>}
          </div>
          <IconButton label={`Close ${label.toLowerCase()}`} onClick={onClose}>
            <X size={16} />
          </IconButton>
        </div>
        <div className="sheet-body">{children}</div>
        {footer && <div className="sheet-foot">{footer}</div>}
      </div>
      {asking && (
        <ConfirmDialog
          title="Discard what you entered?"
          body="It hasn't been saved yet."
          confirmLabel="Discard"
          onConfirm={onClose}
          onCancel={() => setAsking(false)}
        />
      )}
    </div>
  );
}

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  shortcut?: string;
  active?: boolean;
}

/** Borderless icon button. The label doubles as accessible name and tooltip. */
export function IconButton({
  label,
  shortcut,
  active,
  className = "",
  children,
  ...rest
}: IconButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      title={shortcut ? `${label} (${shortcut})` : label}
      className={`icon-btn${active ? " is-active" : ""} ${className}`}
      {...rest}
    >
      {children}
    </button>
  );
}

export function Spinner({ size = 14 }: { size?: number }) {
  return <LoaderCircle size={size} className="spin" aria-hidden="true" />;
}

export function EmptyState({
  title,
  body,
  actions,
}: {
  title: string;
  body: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <div className="empty">
      <h3>{title}</h3>
      <p className="muted">{body}</p>
      {actions && <div className="empty-actions">{actions}</div>}
    </div>
  );
}

/** In place of a list that is still being read, or couldn't be: never the page for an empty one. */
export function NotRead({
  what,
  error,
  onRetry,
}: {
  what: string;
  error: string | null;
  onRetry: () => void;
}) {
  if (error === null)
    return (
      <div className="empty not-read" role="status">
        <Spinner size={20} />
        <span className="sr-only">Reading your {what}</span>
      </div>
    );
  return (
    <div role="alert" className="not-read">
      <EmptyState
        title={`Couldn't read your ${what}`}
        body={error}
        actions={
          <button type="button" className="btn" onClick={onRetry}>
            Try again
          </button>
        }
      />
    </div>
  );
}

interface SegmentedProps<T extends string> {
  label: string;
  value: T;
  /** `title`: what it means, for those who wait on it. */
  options: Array<{ value: T; label: string; icon?: ReactNode; title?: string }>;
  onChange: (v: T) => void;
}

export function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
}: SegmentedProps<T>) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((o) => (
        // biome-ignore lint/a11y/useSemanticElements: styled radio buttons need button semantics for keyboard parity
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={value === o.value}
          title={o.title}
          className={value === o.value ? "is-on" : ""}
          onClick={() => onChange(o.value)}
        >
          {value === o.value && <Marker className="segmented-pill" />}
          {o.icon}
          <span>{o.label}</span>
        </button>
      ))}
    </div>
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return <kbd className="kbd">{children}</kbd>;
}

export function ViewHeader({
  title,
  subtitle,
  search,
  actions,
  children,
}: {
  title: string;
  subtitle?: ReactNode;
  search?: ReactNode;
  actions?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <header className="view-head">
      <div className="view-head-row">
        <div className="view-titles">
          <h1>{title}</h1>
          {subtitle && <p className="muted">{subtitle}</p>}
        </div>
        {search}
        {actions && <div className="view-actions">{actions}</div>}
      </div>
      {children}
    </header>
  );
}

/** What is selected in the list beside it. */
export function DetailPane({
  label,
  title,
  subtitle,
  onClose,
  actions,
  children,
}: {
  label: string;
  title: ReactNode;
  subtitle?: ReactNode;
  onClose?: () => void;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="detail" aria-label={label}>
      <header className="detail-head">
        <div className="detail-titles">
          <h2>{title}</h2>
          {subtitle && <p className="muted">{subtitle}</p>}
        </div>
        {onClose && (
          <IconButton label="Close details" onClick={onClose}>
            <X size={16} />
          </IconButton>
        )}
      </header>
      {actions && <div className="detail-actions">{actions}</div>}
      <div className="detail-body">{children}</div>
    </section>
  );
}

export function Facts({ items }: { items: Array<[string, ReactNode] | false | null | undefined> }) {
  return (
    <dl className="facts">
      {items
        .filter((x): x is [string, ReactNode] => Boolean(x))
        .map(([k, v]) => (
          <div key={k}>
            <dt>{k}</dt>
            <dd>{v}</dd>
          </div>
        ))}
    </dl>
  );
}

/** One line of a list whose details show beside it. */
export function PickRow({
  selected,
  onSelect,
  title,
  note,
  aside,
}: {
  selected: boolean;
  onSelect: () => void;
  title: ReactNode;
  note?: ReactNode;
  aside?: ReactNode;
}) {
  return (
    <li>
      <button
        type="button"
        className="pick-row"
        aria-current={selected || undefined}
        onClick={onSelect}
      >
        <span className="pick-text">
          <strong>{title}</strong>
          {note && <span className="pick-note">{note}</span>}
        </span>
        {aside}
      </button>
    </li>
  );
}

export function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) return "—";
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

export function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/** Why a form was not saved. If the item is newer than the form, the newer one can be loaded. */
export function SaveError({ error, onLoadNewer }: { error: string; onLoadNewer?: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  // The button that saves is at the bottom of a long form, the message at the top.
  // biome-ignore lint/correctness/useExhaustiveDependencies: again for every new message
  useEffect(() => {
    ref.current?.scrollIntoView?.({ block: "nearest" });
  }, [error]);
  return (
    <div ref={ref} className="alert alert-error save-error" role="alert">
      <span>
        {error}
        {onLoadNewer && " Loading it replaces what you typed here."}
      </span>
      {onLoadNewer && (
        <button type="button" className="btn btn-sm" onClick={onLoadNewer}>
          Load the newer version
        </button>
      )}
    </div>
  );
}

/** From this many rows on, a list is worth searching. */
export const SEARCH_FROM = 8;

export function SearchField({
  label,
  placeholder,
  value,
  onChange,
  onKeyDown,
  ref,
}: {
  label: string;
  placeholder: string;
  value: string;
  onChange: (value: string) => void;
  onKeyDown?: (e: ReactKeyboardEvent<HTMLInputElement>) => void;
  ref?: Ref<HTMLInputElement>;
}) {
  return (
    <label className="search-field">
      <Search size={15} aria-hidden="true" />
      <input
        ref={ref}
        type="search"
        aria-label={label}
        placeholder={placeholder}
        spellCheck={false}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={onKeyDown}
      />
    </label>
  );
}

/** What a result was found by, where its other texts don't show it. */
export function Why({ texts, query }: { texts: readonly string[]; query: string }) {
  if (!texts.length) return null;
  return (
    <span className="why">
      <Found text={texts.join(", ")} query={query} />
    </span>
  );
}

/** Text with the letters that match the search picked out. */
export function Found({ text, query }: { text: string; query: string }) {
  if (!query.trim()) return text;
  let at = 0;
  return (
    // One element, so a row that spaces its parts doesn't pull the word apart.
    <span>
      {pieces(text, query).map((p) => {
        const key = at;
        at += p.text.length;
        return p.hit ? (
          <mark key={key} className="found">
            {p.text}
          </mark>
        ) : (
          p.text
        );
      })}
    </span>
  );
}
