import type { ITerminalAddon, Terminal } from "@xterm/xterm";

/**
 * What a server may make this computer keep. The defaults of the addon are 128 MB for each
 * terminal and pictures of 16 million points, which a small computer doesn't have to spare.
 */
export const PICTURE_LIMITS = {
  /** 2048 × 2048 points: 16 MB while it is drawn. */
  pixelLimit: 4_194_304,
  storageLimit: 32,
  sixelSizeLimit: 8_000_000,
  iipSizeLimit: 8_000_000,
};

/** Show pictures (Sixel and iTerm's) in this terminal until the returned function is called. */
export function showPictures(term: Terminal): () => void {
  let addon: ITerminalAddon | undefined;
  let stopped = false;
  // Fetched only by those who want it.
  import("@xterm/addon-image").then(
    ({ ImageAddon }) => {
      // The terminal may be closed by now.
      if (stopped || !term.element) return;
      addon = new ImageAddon(PICTURE_LIMITS);
      term.loadAddon(addon);
    },
    () => {},
  );
  return () => {
    stopped = true;
    try {
      addon?.dispose();
    } catch {
      // It went with the terminal.
    }
  };
}
