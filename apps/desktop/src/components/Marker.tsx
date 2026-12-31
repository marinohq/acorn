import { useLayoutEffect, useRef } from "react";
import { glideMarker } from "../lib/motion";

/** On its way it lies over other entries, which must stay clickable. */
const THROUGH = { pointerEvents: "none" } as const;

/** Shows which entry is chosen, and glides there from the last one. Goes into the chosen entry. */
export function Marker({ className }: { className: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const motion = glideMarker(ref.current);
    // WebKitGTK never frees an element removed in the middle of its animation, nor its page.
    return () => motion?.cancel();
  }, []);
  return <span ref={ref} className={className} style={THROUGH} aria-hidden="true" />;
}
