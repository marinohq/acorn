import { refuse } from "./motion";

const GAP = 3;

/** What is wrong, in our words where the system's would be stiff. */
function problem(field: HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement): string {
  if (field.validity.valueMissing) return "Fill this in first.";
  return field.validationMessage || "This can't be right.";
}

/**
 * Says what is wrong with a field that a form refuses, right beside its label and in the app's own look.
 * The system's bubble ignores theme, font and interface size. One note at a time, for the first
 * field; it goes as soon as something is typed.
 */
export function installFieldErrors(): () => void {
  let field: HTMLElement | null = null;
  let before: string | null = null;
  let tip: HTMLElement | null = null;

  // The page can take the field away by itself, as when the vault locks.
  const gone = new MutationObserver(() => field && !field.isConnected && clear());

  function clear() {
    if (field) {
      field.removeAttribute("aria-invalid");
      if (before === null) field.removeAttribute("aria-describedby");
      else field.setAttribute("aria-describedby", before);
    }
    tip?.remove();
    gone.disconnect();
    field = null;
    tip = null;
  }
  const place = () => {
    if (!tip || !field) return;
    if (!field.isConnected) return clear();
    const at = field.getBoundingClientRect();
    const { width, height } = tip.getBoundingClientRect();
    // On the line of the field's own label, at the other end of it, where it covers nothing.
    const above = at.y - GAP - height;
    tip.style.left = `${Math.round(Math.max(GAP, at.right - width))}px`;
    tip.style.top = `${Math.round(above < GAP ? at.bottom + GAP : above)}px`;
  };
  const invalid = (e: Event) => {
    const el = e.target;
    if (
      !(
        el instanceof HTMLInputElement ||
        el instanceof HTMLTextAreaElement ||
        el instanceof HTMLSelectElement
      )
    )
      return;
    e.preventDefault();
    // The browser reports every wrong field of a form, one after the other. The first one counts.
    if (field?.isConnected && field.closest("form") === el.closest("form")) return;
    clear();
    field = el;
    before = el.getAttribute("aria-describedby");
    tip = document.createElement("div");
    tip.className = "field-tip";
    tip.id = "field-tip";
    tip.textContent = problem(el);
    document.body.append(tip);
    gone.observe(document.body, { childList: true, subtree: true });
    el.setAttribute("aria-invalid", "true");
    el.setAttribute("aria-describedby", before ? `${before} field-tip` : "field-tip");
    el.focus();
    place();
    refuse(el);
  };
  // A second try must be able to name another field.
  const press = (e: Event) => {
    if (e.target !== field) clear();
  };
  const key = (e: KeyboardEvent) => {
    if (e.key === "Enter" || e.key === "Escape") clear();
  };
  const events: Array<[string, (e: never) => unknown]> = [
    ["invalid", invalid],
    ["input", clear],
    ["focusout", (e: Event) => e.target === field && clear()],
    ["pointerdown", press],
    ["keydown", key],
    ["scroll", place],
  ];
  for (const [name, run] of events) document.addEventListener(name, run as EventListener, true);
  window.addEventListener("resize", place);
  return () => {
    clear();
    for (const [name, run] of events)
      document.removeEventListener(name, run as EventListener, true);
    window.removeEventListener("resize", place);
  };
}
