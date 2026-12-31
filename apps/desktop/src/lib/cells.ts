import type { Terminal } from "@xterm/xterm";

type Inside = {
  _core?: {
    _renderService?: { dimensions?: { css?: { cell?: { width: number; height: number } } } };
  };
};
type Cells = { width: number; height: number; across: number; down: number };

/** What the fit addon leaves for the scrollbar. */
const SCROLLBAR = 14;

let known: { font: string; cells: Cells } | undefined;

/** Keep how large a character is in this terminal, and the room around the text. */
export function rememberCells(term: Terminal, font: string) {
  const cell = (term as unknown as Inside)._core?._renderService?.dimensions?.css?.cell;
  if (!cell?.width || !cell.height || !term.element) return;
  const style = getComputedStyle(term.element);
  const px = (side: string) => Number.parseInt(style.getPropertyValue(`padding-${side}`), 10) || 0;
  known = {
    font,
    cells: {
      width: cell.width,
      height: cell.height,
      across: px("left") + px("right") + SCROLLBAR,
      down: px("top") + px("bottom"),
    },
  };
}

/**
 * The columns and rows that fit into `host`, when the last terminal had the same font. A terminal
 * otherwise starts with 80 x 24 and is built again at once in its real size: a third of the work.
 * Only a head start: the fit addon still has the last word.
 */
export function sizeFor(host: HTMLElement, font: string) {
  if (known?.font !== font) return undefined;
  const { width, height, across, down } = known.cells;
  const style = getComputedStyle(host);
  const cols = Math.floor((Number.parseInt(style.width, 10) - across) / width);
  const rows = Math.floor((Number.parseInt(style.height, 10) - down) / height);
  return cols >= 2 && rows >= 1 ? { cols, rows } : undefined;
}
