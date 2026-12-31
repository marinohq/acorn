/**
 * Switch off what a web page does and a desktop app should not: zoom, reload, print,
 * history navigation, the browser's context menu, and opening files dropped on the window.
 */
export function installNativeFeel(target: Window = window): () => void {
  const editable = (t: EventTarget | null) =>
    t instanceof Element && t.closest("input, textarea, [contenteditable]") !== null;

  const onKey = (e: KeyboardEvent) => {
    const mod = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    const inTerminal = e.target instanceof Element && e.target.closest(".xterm") !== null;
    const browserKey =
      ["f3", "f5", "f7", "browserback", "browserforward"].includes(key) ||
      (mod && ["=", "+", "-", "0"].includes(key)) ||
      (mod && ["r", "p", "u", "g", "s", "j", "o"].includes(key)) ||
      (e.altKey && (key === "arrowleft" || key === "arrowright"));
    // The terminal sends these to the shell itself, and cancels the browser's action.
    if (browserKey && !inTerminal) e.preventDefault();
  };
  const onWheel = (e: WheelEvent) => {
    if (e.ctrlKey) e.preventDefault();
  };
  const onMenu = (e: MouseEvent) => {
    if (!editable(e.target)) e.preventDefault();
  };
  const block = (e: Event) => e.preventDefault();

  target.addEventListener("keydown", onKey);
  target.addEventListener("wheel", onWheel, { passive: false });
  target.addEventListener("contextmenu", onMenu);
  const always = ["gesturestart", "gesturechange", "dragover", "drop"];
  for (const type of always) target.addEventListener(type, block);
  return () => {
    target.removeEventListener("keydown", onKey);
    target.removeEventListener("wheel", onWheel);
    target.removeEventListener("contextmenu", onMenu);
    for (const type of always) target.removeEventListener(type, block);
  };
}
