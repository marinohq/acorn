import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";

const FIRST = 24;
/** How far ahead of the scrolling rows are made. */
const AHEAD_PX = 800;

/**
 * The rows of a list that may have a thousand: the first ones, and the others as they come near.
 * What is missing keeps its room, so the scrollbar tells the truth. The parent holds only these.
 */
export function LongList<T>({
  items,
  as: Rest,
  children,
}: {
  items: readonly T[];
  as: "li" | "div";
  children: (item: T, index: number) => ReactNode;
}) {
  const [made, setMade] = useState(
    typeof IntersectionObserver === "undefined" ? Number.POSITIVE_INFINITY : FIRST,
  );
  // React skips an element it has seen, so more rows don't render the ones above again.
  const rows = useRef<{ items: readonly T[]; children: typeof children; made: ReactNode[] }>(null);
  if (rows.current?.items !== items || rows.current.children !== children)
    rows.current = { items, children, made: [] };
  const shown = rows.current.made;
  for (let i = shown.length; i < Math.min(made, items.length); i++)
    shown.push(children(items[i] as T, i));
  const rest = useRef<HTMLLIElement & HTMLDivElement>(null);
  const left = Math.max(0, items.length - made);
  // A search made the list short: the next long one starts small again.
  if (made !== Number.POSITIVE_INFINITY && made > FIRST && items.length < made)
    setMade(Math.max(FIRST, items.length));

  const rowHeight = () => {
    const first = rest.current?.parentElement?.firstElementChild;
    return rest.current && first
      ? (rest.current.getBoundingClientRect().top - first.getBoundingClientRect().top) / made
      : 0;
  };
  useLayoutEffect(() => {
    if (left) rest.current?.style.setProperty("height", `${rowHeight() * left}px`);
  });
  useEffect(() => {
    const el = rest.current;
    if (!left || !el) return;
    const seen = new IntersectionObserver(
      ([entry]) => {
        if (!entry?.isIntersecting) return;
        const bottom = entry.rootBounds?.bottom ?? window.innerHeight;
        const missing = (bottom - entry.boundingClientRect.top) / (rowHeight() || 1);
        setMade(made + Math.max(FIRST, Math.ceil(missing)));
      },
      { root: el.closest(".view-body, .tree-list"), rootMargin: `${AHEAD_PX}px 0px` },
    );
    seen.observe(el);
    return () => seen.disconnect();
  });

  return (
    <>
      {shown.slice(0, made)}
      {left > 0 && <Rest ref={rest} className="rows-ahead" aria-hidden="true" />}
    </>
  );
}
