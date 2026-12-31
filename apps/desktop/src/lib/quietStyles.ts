/**
 * Without a graphics chip xterm.js writes the stylesheet of each terminal again at every size, even
 * if not a letter of it changed, and WebKit works out the whole page again each time. Stylesheets
 * made while `make` runs ignore the text they already have.
 */
export function quietStyles<T>(make: () => T): T {
  const own = Object.getOwnPropertyDescriptor(document, "createElement");
  const create = document.createElement.bind(document);
  const text = Object.getOwnPropertyDescriptor(Node.prototype, "textContent");
  document.createElement = ((tag: string, options?: ElementCreationOptions) => {
    const el = create(tag, options);
    if (el instanceof HTMLStyleElement)
      Object.defineProperty(el, "textContent", {
        configurable: true,
        get: () => text?.get?.call(el),
        set: (now: string) => {
          if (text?.get?.call(el) !== now) text?.set?.call(el, now);
        },
      });
    return el;
  }) as typeof document.createElement;
  try {
    return make();
  } finally {
    if (own) Object.defineProperty(document, "createElement", own);
    else delete (document as Partial<Document>).createElement;
  }
}
