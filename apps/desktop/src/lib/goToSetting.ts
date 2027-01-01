const TRIES = 40;
const EVERY_MS = 50;
/** Only the last one counts. An earlier one would take the keyboard away again. */
let waiting: ReturnType<typeof setTimeout> | undefined;

/**
 * Bring a setting into view and put the keyboard there, once its page is drawn. The pages are
 * fetched when they are first opened, so it may take a moment.
 */
export function goToSetting(id: string, tries = TRIES) {
  clearTimeout(waiting);
  waiting = setTimeout(() => {
    const el = document.getElementById(id);
    if (!el) {
      if (tries > 1) goToSetting(id, tries - 1);
      return;
    }
    el.scrollIntoView?.({ block: "center" });
    const controls = "button, input, select, textarea";
    const control = el.matches(controls) ? el : el.querySelector<HTMLElement>(controls);
    if (!control) el.tabIndex = -1;
    (control ?? el).focus({ preventScroll: true });
  }, EVERY_MS);
}
