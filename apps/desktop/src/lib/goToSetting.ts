const TRIES = 40;
const EVERY_MS = 50;

/**
 * Bring a setting into view and put the keyboard there, once its page is drawn. The pages are
 * fetched when they are first opened, so it may take a moment.
 */
export function goToSetting(id: string, tries = TRIES) {
  setTimeout(() => {
    const el = document.getElementById(id);
    if (!el) {
      if (tries > 1) goToSetting(id, tries - 1);
      return;
    }
    el.scrollIntoView?.({ block: "center" });
    const control = el.querySelector<HTMLElement>("button, input, select, textarea");
    if (!control) el.tabIndex = -1;
    (control ?? el).focus({ preventScroll: true });
  }, EVERY_MS);
}
