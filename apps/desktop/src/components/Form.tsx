import { type ComponentProps, useLayoutEffect, useRef } from "react";

/**
 * A `<form>` that WebKitGTK can free. A form that is removed together with the page around it
 * stays in memory for good there (2.54), and so does the whole page. So it steps out just before,
 * and leaves what was in it behind: a closing dialog is still shown while it fades.
 * The box around it takes no part in the layout: React removes that one, or something further out.
 */
export function Form(props: ComponentProps<"form">) {
  const box = useRef<HTMLDivElement>(null);
  const left = useRef<{ form: HTMLFormElement; still: HTMLElement } | null>(null);
  useLayoutEffect(() => {
    // React runs this twice while developing, and again when a page that was put aside returns.
    if (left.current) {
      const { form, still } = left.current;
      form.append(...still.childNodes);
      still.replaceWith(form);
      left.current = null;
    }
    const form = box.current?.querySelector("form");
    return () => {
      if (!form) return;
      const still = document.createElement("div");
      still.className = form.className;
      still.append(...form.childNodes);
      form.replaceWith(still);
      left.current = { form, still };
    };
  }, []);
  return (
    <div ref={box} className="form-box">
      <form {...props} />
    </div>
  );
}
