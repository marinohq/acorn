import logoUrl from "../../src-tauri/icons/source.svg";
import lockUrl from "../art/lock.webp";
import mascotUrl from "../art/mascot-laptop.webp";

/**
 * The app icon, the padlock on its tile. `src-tauri/icons/source.svg` is the only copy the app shows:
 * see docs/packaging.md for the platform icons made from it.
 */
export function Logo({ size = 28, title = "" }: { size?: number; title?: string }) {
  return <img src={logoUrl} alt={title} width={size} height={size} className="logo" />;
}

/** The logo: the name as drawn on the brand sheet. It takes the colour of the text around it. */
export function Wordmark({ label }: { label?: string }) {
  return label ? (
    <span className="wordmark" role="img" aria-label={label} />
  ) : (
    <span className="wordmark" aria-hidden="true" />
  );
}

/** The chipmunk at its laptop. It only keeps you company, so screen readers skip it. */
export function Mascot() {
  return <img src={mascotUrl} alt="" width={720} height={653} className="mascot" />;
}

/** The padlock without its tile. One picture per screen: it stands in where the chipmunk has no room. */
export function Padlock() {
  return <img src={lockUrl} alt="" width={320} height={444} className="padlock" />;
}
