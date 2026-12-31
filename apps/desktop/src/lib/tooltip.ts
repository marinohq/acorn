/** Long enough not to appear while the pointer only passes by. */
const WAIT_MS = 450;
/** After one was shown, the next ones come at once: the user is reading along a toolbar. */
const WARM_MS = 400;
const GAP = 8;

/**
 * Shows `title` texts in Acorn's own look instead of the system's box, for the mouse and for
 * keyboard focus. While it shows, the attribute is put aside so the system doesn't show it too.
 */
export function installTooltips(): () => void {
  let owner: HTMLElement | null = null;
  let text = "";
  let tip: HTMLElement | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let closedAt = Number.NEGATIVE_INFINITY;

  const place = () => {
    if (!owner?.isConnected) return leave();
    tip = document.createElement("div");
    tip.className = "tooltip";
    // Read out already, as the element's own title or label.
    tip.setAttribute("aria-hidden", "true");
    tip.textContent = text;
    document.body.append(tip);
    const at = owner.getBoundingClientRect();
    const { width, height } = tip.getBoundingClientRect();
    const x = at.x + at.width / 2 - width / 2;
    const below = at.bottom + GAP;
    const y = below + height > window.innerHeight ? at.y - GAP - height : below;
    tip.style.left = `${Math.round(Math.min(Math.max(GAP, x), Math.max(GAP, window.innerWidth - width - GAP)))}px`;
    tip.style.top = `${Math.round(Math.max(GAP, y))}px`;
  };
  function leave() {
    clearTimeout(timer);
    if (owner) {
      delete owner.dataset.title;
      // React may have given it a new one meanwhile.
      if (!owner.hasAttribute("title")) owner.setAttribute("title", text);
    }
    owner = null;
    if (!tip) return;
    tip.remove();
    tip = null;
    closedAt = performance.now();
  }
  const enter = (target: EventTarget | null) => {
    const el = target instanceof Element ? target.closest<HTMLElement>("[title]") : null;
    if (!el) {
      if (owner && !(target instanceof Node && owner.contains(target))) leave();
      return;
    }
    if (el === owner) return;
    leave();
    const title = el.getAttribute("title")?.trim();
    // What the element shows already needs no second telling, unless it is cut off.
    if (!title || (el.textContent?.trim() === title && el.scrollWidth <= el.clientWidth)) return;
    owner = el;
    text = title;
    el.dataset.title = title;
    el.removeAttribute("title");
    timer = setTimeout(place, performance.now() - closedAt < WARM_MS ? 0 : WAIT_MS);
  };

  const over = (e: PointerEvent) => e.pointerType !== "touch" && enter(e.target);
  const focus = (e: FocusEvent) => {
    if (e.target instanceof Element && e.target.matches(":focus-visible")) enter(e.target);
  };
  const key = (e: KeyboardEvent) => e.key !== "Tab" && leave();
  const events: Array<[string, (e: never) => unknown]> = [
    ["pointerover", over],
    ["focusin", focus],
    ["focusout", leave],
    ["pointerdown", leave],
    ["scroll", leave],
    ["keydown", key],
  ];
  for (const [name, run] of events) document.addEventListener(name, run as EventListener, true);
  document.documentElement.addEventListener("pointerleave", leave);
  return () => {
    leave();
    for (const [name, run] of events)
      document.removeEventListener(name, run as EventListener, true);
    document.documentElement.removeEventListener("pointerleave", leave);
  };
}
