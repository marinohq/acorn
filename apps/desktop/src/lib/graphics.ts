import type { BackendClient } from "../api/client";
import type { TerminalSettings } from "../types";

let chip = true;

/** Asked once, at the start: long before a terminal can be open. */
export async function findGraphicsChip(client: BackendClient): Promise<void> {
  try {
    chip = (await client.graphicsChip?.()) ?? true;
  } catch {
    chip = true;
  }
  document.documentElement.dataset.drawing = chip ? "chip" : "plain";
}

/** The user's choice, or else whatever is faster on this computer. */
export const drawsWithChip = (settings: TerminalSettings): boolean => settings.gpuDrawing ?? chip;
