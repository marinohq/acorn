import { isMac } from "./shortcuts";

/**
 * macOS draws the window with an overlay title bar (tauri.conf.json:
 * titleBarStyle "Overlay"): the traffic lights float over our sidebar and the
 * app owns the whole window, like native Mac apps. Windows and Linux keep the
 * system frame, which handles snapping, resizing and accessibility for free.
 */
export function usesOverlayTitleBar(
  win: object = typeof window === "undefined" ? {} : window,
  mac: boolean = isMac,
): boolean {
  return mac && "__TAURI_INTERNALS__" in win;
}
