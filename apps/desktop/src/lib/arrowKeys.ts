/** Lists that arrow keys walk through, with the search field above them. */
const LISTS = ".file-list, .view-main, .tree, .start";
const ROWS =
  ".file-name, .file-more, .host-main, .pick-row, .start-hosts button, .tree-list h2 button, .tree-server, .tree-session [role=tab]";

/** Not the terminals: arrow keys there belong to the shell. */
const PAGE_TABS = ".tabs-underline, .tabs-line";

const STEP: Record<string, number> = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 };

/** One listener for the whole window, so every list and choice answers the arrow keys alike. */
export function installArrowKeys(): () => void {
  const onKey = (e: KeyboardEvent) => {
    const step = STEP[e.key];
    const from = e.target;
    if (!step || e.defaultPrevented || !(from instanceof HTMLElement)) return;
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;

    const sideways = e.key === "ArrowLeft" || e.key === "ArrowRight";
    const choice = from.closest("[role=radio]")
      ? "[role=radio]"
      : sideways && from.closest(PAGE_TABS) && "[role=tab]";
    const choices = choice && from.closest(`[role=radiogroup], ${PAGE_TABS}`);
    if (choices) {
      const all = [...choices.querySelectorAll<HTMLElement>(`${choice}:not(:disabled)`)];
      const next = all[(all.indexOf(from) + step + all.length) % all.length];
      e.preventDefault();
      next?.focus();
      next?.click();
      return;
    }

    if (sideways) return;
    const list = from.closest(LISTS);
    const search = list?.querySelector<HTMLElement>("input[type=search]");
    const rows = [...(list?.querySelectorAll<HTMLElement>(ROWS) ?? [])];
    const at = rows.findIndex((r) => r === from || (r.closest("li")?.contains(from) ?? false));
    if (at < 0 && (from !== search || step < 0)) return;
    const next = at + step < 0 ? search : rows[at + step];
    if (!next) return;
    e.preventDefault();
    next.focus();
    next.scrollIntoView?.({ block: "nearest" });
  };
  document.addEventListener("keydown", onKey);
  return () => document.removeEventListener("keydown", onKey);
}
