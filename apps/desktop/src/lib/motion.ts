/** Motion that CSS can't do alone. Everything here moves pictures, never the layout. */
import { canMove, watchPace } from "./pace";
import { play } from "./play";
import { inTurn } from "./turns";

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * The three speeds of the app in ms, as in app.css. QUICK: an answer under the pointer, and
 * everything that leaves. HERE: something appears or changes where it is. FAR: something travels.
 */
export const QUICK = 70;
export const HERE = 110;
export const FAR = 140;
const CURVE = [0.22, 1, 0.36, 1] as const;
const EASE = `cubic-bezier(${CURVE.join(", ")})`;

/** Markers that glide to what was chosen, and rows that make room. */
export const GLIDE = { type: "spring", stiffness: 520, damping: 40 } as const;

/** Unfolds the rows of a group. The size of a few rows, never of a terminal. */
export const FOLD = {
  initial: { height: 0, opacity: 0 },
  animate: { height: "auto", opacity: 1 },
  exit: { height: 0, opacity: 0 },
  transition: { duration: HERE / 1000, ease: CURVE },
} as const;

/** Whether the user wants to see things move, here and in the system's settings. */
export function motionOn(): boolean {
  return document.documentElement.getAttribute("data-motion") === "full" && systemMoves();
}

const systemMoves = () =>
  typeof Element.prototype.animate === "function" &&
  !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

/**
 * How a panel gets from its old place to its new one. A terminal's text is never stretched:
 * a panel that grew fades up at its new size, one that only moved slides.
 */
export function panelFrames(from: Rect | undefined, to: Rect): Keyframe[] | null {
  if (!from)
    return [
      { opacity: 0, transform: "scale(0.98)" },
      { opacity: 1, transform: "none" },
    ];
  const same = (a: number, b: number) => Math.abs(a - b) < 1;
  const moved = !same(from.x, to.x) || !same(from.y, to.y);
  if (same(from.w, to.w) && same(from.h, to.h)) {
    if (!moved) return null;
    return [
      { transform: `translate(${from.x - to.x}px, ${from.y - to.y}px)` },
      { transform: "none" },
    ];
  }
  // It shrank: its neighbour does the moving. It grew: there is nothing to slide.
  if (to.w * to.h <= from.w * from.h) return null;
  return [{ opacity: 0.6 }, { opacity: 1 }];
}

/** Which entry of a list or row of buttons has the marker. */
const marked = new WeakMap<Element, Element>();

/**
 * Let a marker glide to `el` from the entry that had it before. Only then is anything measured:
 * measuring lays the whole page out, and a page that opens has a dozen markers. Returns the
 * motion, to be cancelled when the marker goes away.
 */
export function glideMarker(el: HTMLElement | null): Animation | undefined {
  const entry = el?.parentElement;
  const list = entry?.closest("nav, [role=radiogroup], [role=tablist], [role=listbox]");
  if (!el || !entry || !list) return;
  const before = marked.get(list);
  marked.set(list, entry);
  if (!before?.isConnected || before === entry || !motionOn()) return;
  const [a, b, m] = [before, entry, el].map((e) => e.getBoundingClientRect()) as [
    DOMRect,
    DOMRect,
    DOMRect,
  ];
  if (!a.width || !m.width || !m.height) return;
  // The marker can be smaller than its entry, by the same amount in both.
  const [sx, sy] = [
    (a.width - b.width + m.width) / m.width,
    (a.height - b.height + m.height) / m.height,
  ];
  el.style.transformOrigin = "0 0";
  return play(
    el,
    [
      { transform: `translate(${a.x - b.x}px, ${a.y - b.y}px) scale(${sx}, ${sy})` },
      { transform: "none" },
    ],
    { duration: atSpeed(HERE), easing: EASE },
  );
}

let restAt = 0;

/** How long something of `ms` takes at the speed the user chose. */
function atSpeed(ms: number): number {
  const v = Number.parseFloat(document.documentElement.style.getPropertyValue("--speed"));
  return ms * (Number.isFinite(v) ? v : 1);
}

/**
 * Slide the sidebar out or in. The page takes its new size at once, so a terminal is measured
 * once and not on every frame. Call it before the change; `then` makes the change.
 */
export function slideSidebar(shell: HTMLElement | null, then: () => void) {
  const before = shell?.querySelector<HTMLElement>(":scope > .sidebar:not(.is-peek)");
  if (!shell || !motionOn() || !canMove()) return then();
  const toRight = document.documentElement.dataset.sidebar === "right";
  const away = `translateX(${toRight ? "" : "-"}100%)`;
  const timing = { duration: atSpeed(FAR), easing: EASE };
  if (before) {
    const tree = before.querySelector(":scope > .tree");
    const list = before.querySelector(".tree-list");
    const scrolled = list?.scrollTop ?? 0;
    then();
    // React has let go of it, so the sidebar itself slides away. A copy would have to be built,
    // styled and its picture read again, all in the frame the key was pressed in.
    let picture = before;
    if (before.isConnected) {
      // Its icons stay. They are in the picture too, or the list would slide over them.
      picture = before.cloneNode(true) as HTMLElement;
      if (tree && !tree.isConnected) picture.append(tree);
    }
    picture.inert = true;
    picture.setAttribute("aria-hidden", "true");
    picture.classList.add("is-leaving", "sidebar-picture");
    shell.append(picture);
    if (list && scrolled) list.scrollTop = scrolled; // Lost when an element is moved.
    const done = () => picture.remove();
    const run = play(picture, [{ transform: "none" }, { transform: away }], timing);
    watchPace(run);
    run.finished.then(done, done);
  } else {
    then();
    const bar = shell.querySelector(":scope > .sidebar:not(.is-peek)");
    if (bar) watchPace(play(bar, [{ transform: away }, { transform: "none" }], timing));
  }
  restAt = performance.now() + timing.duration;
}

/** How long until the panels rest: 0 when none is moving. */
export function msUntilRest(): number {
  return Math.max(0, restAt - performance.now());
}

/**
 * Do something heavy once the panels have come to rest, so it can't stop them on the way.
 * At once when nothing moves. Returns how to call it off.
 */
export function whenSettled(work: () => void): () => void {
  if (!motionOn()) {
    work();
    return () => {};
  }
  let callOff = () => {};
  const id = setTimeout(() => {
    callOff = inTurn(work);
  }, atSpeed(FAR) + 60);
  return () => {
    clearTimeout(id);
    callOff();
  };
}

const notes = new Set<() => void>();
let noting = false;
/** Terminals that got a new size are drawn again first. */
const AFTER_REST_MS = 90;

function showNotes() {
  noting = false;
  const all = [...notes];
  notes.clear();
  for (const one of all) one();
}

/**
 * Small news for the page, such as a title or a light: at once, but while panels move or terminals
 * take their new size it waits, and all that has come is shown together. The page is drawn again
 * for each.
 */
export function noteSoon(work: () => void) {
  const wait = msUntilRest();
  if (!noting && wait === 0) return work();
  notes.add(work);
  if (noting) return;
  noting = true;
  setTimeout(() => inTurn(showNotes), wait + AFTER_REST_MS);
}

/** Move panels from where they were. Returns where they are now, for the next time. */
export function movePanels(
  stage: HTMLElement | null,
  before: ReadonlyMap<string, Rect>,
): Map<string, Rect> {
  const now = new Map<string, Rect>();
  const slots = [...(stage?.querySelectorAll<HTMLElement>("[data-slot]:not([hidden])") ?? [])];
  for (const el of slots) {
    const { x, y, width: w, height: h } = el.getBoundingClientRect();
    now.set(el.dataset.slot ?? "", { x, y, w, h });
  }
  // Nothing to compare with yet, or a seam is being dragged and the panels follow the mouse.
  if (before.size === 0 || document.body.classList.contains("is-resizing") || !motionOn())
    return now;
  let moving = false;
  for (const el of slots) {
    const id = el.dataset.slot ?? "";
    // Another session in the same panel is a tab switch, which should be instant.
    if (!before.has(id) && now.size <= before.size) continue;
    const frames = panelFrames(before.get(id), now.get(id) as Rect);
    if (!frames) continue;
    if (!moving && !canMove()) return now;
    const duration = atSpeed(FAR);
    const run = play(el, frames, { duration, easing: EASE });
    if (!moving) watchPace(run);
    moving = true;
    restAt = performance.now() + duration;
  }
  return now;
}

let taken: { id: string; rect: Rect; at: number; from: string } | null = null;

/**
 * Remember where a server's tile is: the one that was clicked, if there are several.
 * `from` names the part of the page it leaves, for the place that waits for a tile from there.
 */
export function takeTile(id: string, from = "") {
  const tiles = [...document.querySelectorAll<HTMLElement>(`${from} [data-tile]`)].filter(
    (el) => el.dataset.tile === id && el.getClientRects().length > 0,
  );
  const clicked = document.activeElement?.closest("li, tr, article, button")?.parentElement;
  const el = tiles.find((t) => clicked?.contains(t)) ?? tiles[0];
  if (!el) return;
  const { x, y, width: w, height: h } = el.getBoundingClientRect();
  taken = { id, rect: { x, y, w, h }, at: performance.now(), from };
}

/**
 * Let the tile that was taken fly to its new place. With `above`, a picture of it flies over the
 * whole page: for a place that cuts off what is outside, such as the sidebar.
 */
export function landTile(el: HTMLElement | null, id: string, place = "", above = false) {
  const from = taken;
  if (from?.id !== id || from.from !== place) return;
  taken = null;
  if (!el || performance.now() - from.at > 500 || !motionOn()) return;
  const to = el.getBoundingClientRect();
  if (!to.width || !from.rect.w) return;
  const dx = from.rect.x - to.x;
  const dy = from.rect.y - to.y;
  const frames = [
    { transform: `translate(${dx}px, ${dy}px) scale(${from.rect.w / to.width})` },
    { transform: "none" },
  ];
  const timing = { duration: atSpeed(FAR), easing: EASE };
  if (!above) {
    el.style.transformOrigin = "0 0";
    play(el, frames, timing);
    return;
  }
  const picture = el.cloneNode(true) as HTMLElement;
  picture.inert = true;
  picture.setAttribute("aria-hidden", "true");
  picture.removeAttribute("data-tile");
  picture.classList.add("tile-picture");
  picture.style.left = `${to.x}px`;
  picture.style.top = `${to.y}px`;
  document.body.append(picture);
  play(el, [{ opacity: 0 }, { opacity: 0 }], timing);
  const done = () => picture.remove();
  play(picture, frames, timing).finished.then(done, done);
}

/** A new theme takes the whole window. It is seldom, and may be enjoyed. */
const OPENING = 380;

/** The window without a circle around x, y. Every path has the same parts, so they can blend. */
const around = (w: number, h: number, x: number, y: number, r: number) =>
  `path(evenodd, "M 0 0 H ${w} V ${h} H 0 Z M ${x - r} ${y} a ${r} ${r} 0 1 0 ${2 * r} 0 a ${r} ${r} 0 1 0 ${-2 * r} 0 Z")`;

/** Where the theme was chosen: under the mouse, else at what has the focus. */
function chosenAt(): [number, number] | undefined {
  // Not the focus alone: WebKit on macOS gives none to a button that was clicked.
  const e = window.event;
  if (e instanceof MouseEvent && e.detail > 0)
    return [Math.round(e.clientX), Math.round(e.clientY)];
  const el = document.activeElement?.closest("button, [role=option], input");
  const at = el?.getBoundingClientRect();
  if (at?.width) return [Math.round(at.x + at.width / 2), Math.round(at.y + at.height / 2)];
}

let opening = false;

/**
 * Change the theme. The new one opens as a circle from what was clicked, under a plain sheet in
 * the old colour, with a glow in the new accent at its edge. Letting every element change its
 * colours would be over a thousand animations at once; a copy of the page would hold it twice.
 * `startViewTransition` is no way either: WebKitGTK aborts the window without a graphics chip.
 */
export function openTheme(change: () => void) {
  const root = document.documentElement;
  const less = root.dataset.motion === "reduced";
  // Without a graphics chip the processor draws the edge: a fade gets a fifth more pictures there.
  const calm = less || root.dataset.drawing === "plain";
  // The next theme while one opens, as with a held arrow key, shows in the same circle.
  if (opening) return change();
  root.classList.add("is-restyling");
  if (!(less ? systemMoves() : motionOn()) || !canMove()) {
    change();
    // The first of these comes before the new colours are drawn.
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        if (!opening) root.classList.remove("is-restyling");
      }),
    );
    return;
  }
  opening = true;
  const [w, h] = [window.innerWidth, window.innerHeight];
  const [x, y] = chosenAt() ?? [w / 2, h / 2].map(Math.round);
  const far = Math.ceil(Math.hypot(Math.max(x, w - x), Math.max(y, h - y)));

  const sheet = document.createElement("div");
  sheet.className = "theme-sheet";
  sheet.style.background = getComputedStyle(root).getPropertyValue("--bg-canvas");
  const glow = document.createElement("div");
  glow.className = "theme-glow";
  glow.style.left = `${x}px`;
  glow.style.top = `${y}px`;
  const parts = calm ? [sheet] : [sheet, glow];
  for (const part of parts) part.setAttribute("aria-hidden", "true");
  document.body.append(...parts);
  const done = () => {
    for (const part of parts) part.remove();
    root.classList.remove("is-restyling");
    opening = false;
  };
  try {
    change();
  } catch (err) {
    done();
    throw err;
  }
  // The new colours cost a few frames. The circle waits for them, or it would begin half open.
  requestAnimationFrame(() => {
    const timing = {
      duration: atSpeed(less ? HERE : calm ? FAR : OPENING),
      easing: calm ? "linear" : "cubic-bezier(0.45, 0, 0.25, 1)",
      fill: "forwards",
    } as const;
    const fade = [{ opacity: 1 }, { opacity: 0 }];
    const open = [
      { clipPath: around(w, h, x, y, 1), opacity: 0.92 },
      { clipPath: around(w, h, x, y, far), opacity: 0.5 },
    ];
    const run = play(sheet, calm ? fade : open, timing);
    watchPace(run);
    run.finished.then(done, done);
    if (calm) return;
    // Its bright rim is at 80 % of its size of 256 px: on the edge of the circle.
    const rim = far / (128 * 0.8);
    play(
      glow,
      [
        { transform: "scale(0.01)", opacity: 0.55 },
        { transform: `scale(${rim})`, opacity: 0 },
      ],
      timing,
    );
  });
}

/** The app's own mark, which travels between the lock screen and the app. */
export const ACORN = "acorn";

/** No: a field that was refused shakes its head. It keeps its focus and takes typing meanwhile. */
export function refuse(el: HTMLElement | null) {
  if (!el || !motionOn()) return;
  const at = (x: number) => ({ transform: `translateX(${x}px)` });
  play(el, [at(0), at(-5), at(5), at(-3), at(0)], { duration: atSpeed(FAR), easing: "ease-out" });
}

/**
 * A closed dialog leaves instead of vanishing. React has already removed it, so a picture
 * of it fades out: nothing waits for it, and it can't be clicked or read out.
 */
export function leave(overlay: HTMLElement) {
  if (!motionOn()) return;
  const picture = overlay.cloneNode(true) as HTMLElement;
  picture.inert = true;
  picture.setAttribute("aria-hidden", "true");
  picture.classList.add("is-leaving");
  for (const el of picture.querySelectorAll("[role], [id]")) {
    el.removeAttribute("role");
    el.removeAttribute("id");
  }
  // What was typed has no business in a picture.
  for (const el of picture.querySelectorAll("input, textarea")) el.removeAttribute("value");
  document.body.append(picture);
  const panel = picture.querySelector<HTMLElement>(".modal, .sheet");
  const to = panel?.classList.contains("sheet") ? "translateX(24px)" : "scale(0.98)";
  if (panel)
    play(panel, [{ transform: "none" }, { transform: to }], {
      duration: atSpeed(QUICK),
      easing: "ease-in",
    });
  const fade = play(picture, [{ opacity: 1 }, { opacity: 0 }], {
    duration: atSpeed(QUICK),
    easing: "ease-in",
    fill: "forwards",
  });
  const gone = () => {
    for (const form of picture.querySelectorAll("form")) form.remove(); // As in Form.tsx.
    picture.remove();
  };
  fade.finished.then(gone, gone);
}
