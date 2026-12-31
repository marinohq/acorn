/**
 * Heavy work, one piece at a time. Two terminals that are laid out again in the same frame make
 * that frame twice as long, and the eye sees the longest one. Between two pieces a frame goes by,
 * in which xterm.js draws what the last one changed.
 */
const waiting = new Set<() => void>();
/** Work nobody waits for. It gets every fourth turn while there is other work. */
const idle = new Set<() => void>();
let sinceIdle = 0;
let running = false;
let rest = false;

/** A minimised window gets no frames, and what waits there may be somebody's connection. */
const NO_FRAME_MS = 200;

function nextFrame() {
  let done = false;
  const go = () => {
    if (done) return;
    done = true;
    clearTimeout(timer);
    next();
  };
  const timer = setTimeout(go, NO_FRAME_MS);
  requestAnimationFrame(go);
}

function next() {
  if (waiting.size + idle.size === 0) {
    running = false;
    return;
  }
  nextFrame();
  rest = !rest;
  if (!rest) return;
  const from = waiting.size && (!idle.size || ++sinceIdle < 4) ? waiting : idle;
  if (from === idle) sinceIdle = 0;
  const [work] = from;
  if (!work) return;
  from.delete(work);
  work();
}

/** Do `work` in the next free frame. Returns how to call it off. */
export function inTurn(work: () => void, when: "soon" | "idle" = "soon"): () => void {
  const line = when === "idle" ? idle : waiting;
  line.add(work);
  if (!running) {
    running = true;
    rest = false;
    nextFrame();
  }
  return () => line.delete(work);
}
