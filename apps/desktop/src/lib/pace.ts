/** Slower than this from picture to picture, a movement is a few jerks. */
const JERKY_MS = 45;
/** So many times in a row, and it is the computer and not the moment. */
const TIMES = 3;
/** After so many changes without movement it looks again. The computer may have been busy. */
const LOOK_AGAIN = 20;

let jerky = 0;
let still = 0;

/** Whether this computer can move large parts of the page. Drawing them costs it up to 40 %. */
export function canMove(): boolean {
  if (jerky < TIMES) return true;
  if (++still < LOOK_AGAIN) return false;
  still = 0;
  return true;
}

/** Count the pictures a movement really gets. */
export function watchPace(run: Animation | undefined) {
  if (!run?.finished) return;
  const from = performance.now();
  let pictures = 0;
  let over = false;
  const count = () => {
    // Whatever became of it: nothing here moves for so long.
    if (over || performance.now() - from > 2000) return;
    pictures++;
    requestAnimationFrame(count);
  };
  requestAnimationFrame(count);
  run.finished.then(
    () => {
      over = true;
      if (document.hidden) return;
      const slow = (performance.now() - from) / Math.max(1, pictures) > JERKY_MS;
      jerky = slow ? Math.min(TIMES, jerky + 1) : 0;
    },
    () => {
      over = true;
    },
  );
}

/** For tests. */
export function forgetPace() {
  jerky = 0;
  still = 0;
}
