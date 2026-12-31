import { Check, ChevronDown } from "lucide-react";
import {
  type CSSProperties,
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { search } from "../lib/search";
import { Found } from "./ui";

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
  /** Smaller text after the label. Also searched. */
  note?: string;
  icon?: ReactNode;
  /** For the label alone, like a font's name in that font. */
  style?: CSSProperties;
  disabled?: boolean;
}

interface Props<T extends string> {
  label: string;
  /** Hide the label visually, for a dropdown in a toolbar. */
  labelHidden?: boolean;
  value: T;
  options: ReadonlyArray<SelectOption<T>>;
  onChange: (value: T) => void;
  /** Shown when the value isn't one of the options. */
  placeholder?: string;
  disabled?: boolean;
}

/** From this many options on, typing filters the list instead of jumping to a match. */
const FILTER_FROM = 9;
const TYPING_PAUSE_MS = 700;
const GAP = 4;

/**
 * The one dropdown. Focus stays on the button, so it works inside dialogs without extra care.
 * Keys: arrows, Home, End, typing, Enter or Space to pick, Escape to close.
 */
export function Select<T extends string>({
  label,
  labelHidden,
  value,
  options,
  onChange,
  placeholder = "Choose…",
  disabled,
}: Props<T>) {
  const id = useId();
  const buttonRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const [typed, setTyped] = useState("");
  const [box, setBox] = useState<{ left: number; width: number; top?: number; bottom?: number }>();
  const typedAt = useRef(0);

  const filters = options.length >= FILTER_FROM;
  const shown = useMemo(() => {
    return filters ? search(options, typed, (o) => [o.label, o.note]) : options;
  }, [filters, options, typed]);
  const current = options.find((o) => o.value === value);

  function show() {
    if (disabled) return;
    setTyped("");
    setActive(
      Math.max(
        0,
        options.findIndex((o) => o.value === value),
      ),
    );
    setOpen(true);
  }
  function pick(o: SelectOption<T> | undefined) {
    if (!o || o.disabled) return;
    setOpen(false);
    if (o.value !== value) onChange(o.value);
  }
  function move(from: number, step: 1 | -1) {
    for (let i = from; i >= 0 && i < shown.length; i += step) {
      if (!shown[i]?.disabled) return setActive(i);
    }
  }
  function type(char: string) {
    if (filters) {
      setTyped((t) => t + char);
      setActive(0);
      return;
    }
    const now = Date.now();
    const text = (now - typedAt.current > TYPING_PAUSE_MS ? "" : typed) + char.toLowerCase();
    typedAt.current = now;
    setTyped(text);
    const hit = options.findIndex((o) => !o.disabled && o.label.toLowerCase().startsWith(text));
    if (hit >= 0) setActive(hit);
  }

  function onKey(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey) return;
    const typing = e.key.length === 1 && !e.altKey;
    if (!open) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) {
        e.preventDefault();
        show();
      } else if (typing) {
        e.preventDefault();
        show();
        type(e.key);
      }
      return;
    }
    if (e.key === "Tab") return setOpen(false);
    const spacePicks = e.key === " " && !(filters && typed);
    const actions: Record<string, () => void> = {
      Escape: () => setOpen(false),
      ArrowDown: () => move(active + 1, 1),
      ArrowUp: () => move(active - 1, -1),
      Home: () => move(0, 1),
      End: () => move(shown.length - 1, -1),
      Enter: () => pick(shown[active]),
      Backspace: () => setTyped((t) => t.slice(0, -1)),
    };
    const action = spacePicks ? actions.Enter : (actions[e.key] ?? (typing && (() => type(e.key))));
    if (!action) return;
    e.preventDefault();
    e.stopPropagation(); // or Escape would also close the dialog around it
    action();
  }

  // A listener on the element itself: dialogs listen above it, and React's own come after theirs.
  const onKeyRef = useRef(onKey);
  onKeyRef.current = onKey;
  useEffect(() => {
    const el = buttonRef.current;
    const listen = (e: KeyboardEvent) => onKeyRef.current(e);
    el?.addEventListener("keydown", listen);
    return () => el?.removeEventListener("keydown", listen);
  }, []);

  useLayoutEffect(() => {
    if (!open) return;
    const place = () => {
      const r = buttonRef.current?.getBoundingClientRect();
      if (!r) return;
      const below = window.innerHeight - r.bottom;
      const up = below < 240 && r.top > below;
      setBox({
        left: r.left,
        width: r.width,
        ...(up ? { bottom: window.innerHeight - r.top + GAP } : { top: r.bottom + GAP }),
      });
    };
    place();
    const outside = (e: Event) => {
      const t = e.target as Node;
      if (!buttonRef.current?.contains(t) && !listRef.current?.contains(t)) setOpen(false);
    };
    const scrolled = (e: Event) => {
      if (!listRef.current?.contains(e.target as Node)) place();
    };
    window.addEventListener("resize", place);
    window.addEventListener("scroll", scrolled, true);
    document.addEventListener("pointerdown", outside, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", scrolled, true);
      document.removeEventListener("pointerdown", outside, true);
    };
  }, [open]);

  const activeId = open && shown[active] ? `${id}-${active}` : undefined;
  useEffect(() => {
    if (activeId) document.getElementById(activeId)?.scrollIntoView?.({ block: "nearest" });
  }, [activeId]);

  return (
    <div className={labelHidden ? "select" : "field select"}>
      <label id={`${id}-label`} htmlFor={id} className={labelHidden ? "sr-only" : undefined}>
        {label}
      </label>
      <button
        ref={buttonRef}
        id={id}
        type="button"
        role="combobox"
        className="select-btn"
        aria-labelledby={`${id}-label`}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? `${id}-list` : undefined}
        aria-activedescendant={activeId}
        disabled={disabled}
        onClick={() => (open ? setOpen(false) : show())}
        onBlur={() => setOpen(false)}
      >
        {current?.icon}
        <span className={`select-value${current ? "" : " is-empty"}`}>
          <span style={current?.style}>{current?.label ?? placeholder}</span>
        </span>
        <ChevronDown size={14} aria-hidden="true" />
      </button>
      {open &&
        createPortal(
          <div
            ref={listRef}
            className="select-pop"
            style={{ ...box, minWidth: box?.width, width: undefined }}
          >
            {filters && (
              <p className="select-typed" role="status">
                {typed ? `Matching “${typed}”` : "Type to filter"}
              </p>
            )}
            <div id={`${id}-list`} role="listbox" aria-labelledby={`${id}-label`}>
              {shown.map((o, i) => (
                // biome-ignore lint/a11y/useKeyWithClickEvents: the button keeps the focus and handles the keys
                // biome-ignore lint/a11y/useFocusableInteractive: options are pointed at with aria-activedescendant
                <div
                  key={o.value}
                  id={`${id}-${i}`}
                  role="option"
                  className={`select-opt${i === active ? " is-active" : ""}`}
                  aria-selected={o.value === value}
                  aria-disabled={o.disabled || undefined}
                  onPointerMove={() => i !== active && !o.disabled && setActive(i)}
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => pick(o)}
                >
                  {o.icon}
                  <span className="select-label" style={o.style}>
                    <Found text={o.label} query={filters ? typed : ""} />
                  </span>
                  {o.note && <span className="select-note">{o.note}</span>}
                  {o.value === value && <Check size={14} aria-hidden="true" />}
                </div>
              ))}
            </div>
            {shown.length === 0 && <p className="select-typed">Nothing matches.</p>}
          </div>,
          document.body,
        )}
    </div>
  );
}
