import { useLayoutEffect, useRef } from "react";
import { APP_NAME } from "../brand";
import { ACORN, landTile } from "../lib/motion";
import { Logo } from "./Logo";

interface Props {
  mascotUrl?: string;
  size?: "sm" | "lg";
  label?: string;
}

/**
 * Mascot slot (rail header, empty states, unlock screen). Shows the user's
 * custom image (stored as a data: URL so the strict CSP allows it), otherwise
 * the app mark.
 */
export function MascotBadge({ mascotUrl, size = "sm", label = APP_NAME }: Props) {
  const px = size === "lg" ? 96 : 30;
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => landTile(ref.current, ACORN, "", true), []);
  return (
    <div
      ref={ref}
      className={`mascot-slot mascot-${size}`}
      data-mascot-slot={size}
      data-tile={ACORN}
    >
      {mascotUrl ? (
        <img src={mascotUrl} alt={label} width={px} height={px} className="mascot-img" />
      ) : (
        <Logo size={px} />
      )}
    </div>
  );
}
