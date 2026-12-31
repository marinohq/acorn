/**
 * Animate an element once. WebKitGTK keeps a finished animation, with its element and what is in
 * it, for as long as the page lives: a quarter of a megabyte each time the sidebar was hidden.
 * Cancelling it at its end sets it free. What stays afterwards must therefore be the last frame.
 */
export function play(el: Element, frames: Keyframe[], timing: KeyframeAnimationOptions) {
  const run = el.animate(frames, timing);
  // Called off halfway counts as ended too.
  const free = () => run.cancel?.();
  run?.finished?.then(free, () => {});
  return run;
}
