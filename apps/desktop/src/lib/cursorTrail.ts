import type { Terminal } from "@xterm/xterm";
import { motionOn, type Rect } from "./motion";
import { play } from "./play";

/** The cursor must have stood still this long: a program that is drawing leaves no trail. */
const RESTED_MS = 60;
const DURATION_MS = 170;

/**
 * The beam between the two places, from the new one (its middle) back to the old. It shrinks
 * towards the cursor. Only its size on screen changes, which the graphics chip does alone.
 */
export function trailBeam(from: Rect, to: Rect) {
  const dx = from.x - to.x;
  const dy = from.y - to.y;
  const angle = Math.atan2(dy, dx);
  return {
    x: to.x + to.w / 2,
    y: to.y + to.h / 2,
    length: Math.hypot(dx, dy),
    thickness: Math.abs(Math.cos(angle)) * to.h + Math.abs(Math.sin(angle)) * to.w,
    angle,
  };
}

/** Whether a move is a jump. Typing one letter after the other isn't. */
export function isJump(from: { x: number; y: number }, to: { x: number; y: number }): boolean {
  return from.y !== to.y || Math.abs(to.x - from.x) > 2;
}

/** Draws a short trail when the cursor jumps. Costs nothing while it stands still. */
export class CursorTrail {
  enabled = true;
  private last: { x: number; y: number; at: number; screen: string } | null = null;
  private readonly subs: Array<{ dispose(): void }>;
  private hidden = false;
  private ghost: HTMLElement | null = null;
  private run: Animation | undefined;

  constructor(private readonly term: Terminal) {
    // DECTCEM: a program such as htop hides the cursor while it draws.
    const visible = (final: string, hidden: boolean) =>
      term.parser.registerCsiHandler({ prefix: "?", final }, (params) => {
        if (params.includes(25)) this.hidden = hidden;
        return false;
      });
    this.subs = [term.onRender(() => this.look()), visible("h", false), visible("l", true)];
  }

  dispose() {
    for (const s of this.subs) s.dispose();
    this.run?.cancel();
    this.ghost?.remove();
  }

  private look() {
    const buffer = this.term.buffer.active;
    const now = {
      x: Math.min(buffer.cursorX, this.term.cols - 1),
      y: buffer.cursorY,
      at: performance.now(),
      screen: `${buffer.type} ${this.term.cols}x${this.term.rows}`,
    };
    const { last } = this;
    if (last && last.x === now.x && last.y === now.y && last.screen === now.screen) return;
    this.last = now;
    if (!last || last.screen !== now.screen || now.at - last.at < RESTED_MS) return;
    if (!this.enabled || this.hidden || !isJump(last, now) || buffer.viewportY !== buffer.baseY)
      return;
    if (!this.term.element?.contains(document.activeElement) || !motionOn()) return;
    this.draw(last, now);
  }

  private draw(from: { x: number; y: number }, to: { x: number; y: number }) {
    const screen = this.term.element?.querySelector<HTMLElement>(".xterm-screen");
    if (!screen) return;
    const w = screen.clientWidth / this.term.cols;
    const h = screen.clientHeight / this.term.rows;
    const cell = (c: { x: number; y: number }) => ({ x: c.x * w, y: c.y * h, w, h });
    this.run?.cancel();
    this.ghost?.remove();
    const beam = trailBeam(cell(from), cell(to));
    const el = document.createElement("div");
    el.className = "cursor-trail";
    Object.assign(el.style, {
      background: this.term.options.theme?.cursor ?? "currentColor",
      left: `${beam.x}px`,
      top: `${beam.y - beam.thickness / 2}px`,
      width: `${beam.length}px`,
      height: `${beam.thickness}px`,
    });
    this.ghost = el;
    screen.append(el);
    const turn = `rotate(${beam.angle}rad)`;
    const run = play(el, [{ transform: `${turn} scaleX(1)` }, { transform: `${turn} scaleX(0)` }], {
      duration: DURATION_MS,
      easing: "cubic-bezier(0.22, 1, 0.36, 1)",
    });
    this.run = run;
    const gone = () => el.remove();
    run.finished.then(gone, gone);
  }
}
