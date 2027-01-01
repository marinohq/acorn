import type { BackendClient } from "../api/client";
import { errorText } from "../components/ui";
import type { UpdateProgress } from "../types";

export type UpdateClient = Pick<
  BackendClient,
  | "updateWay"
  | "updateLook"
  | "updateDownload"
  | "updateStop"
  | "updateCloses"
  | "updateInstall"
  | "openLink"
>;

export const RELEASES = "https://github.com/marinohq/acorn/releases";

export type UpdateState = (
  | { at: "start" | "looking" | "newest" }
  | { at: "offered" | "ready" | "installing"; version: string }
  | { at: "downloading"; version: string; progress: UpdateProgress | null }
) & {
  /** What went wrong on the way to the next step. The same step can be tried again. */
  problem?: string;
};

/** The way to a new version. It outlives the page: a download goes on while you work elsewhere. */
export class Updater {
  state: UpdateState = { at: "start" };
  private readonly listeners = new Set<() => void>();

  constructor(private readonly client: UpdateClient) {}

  readonly subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  private set(state: UpdateState) {
    this.state = state;
    for (const listener of this.listeners) listener();
  }

  async look() {
    this.set({ at: "looking" });
    try {
      const version = (await this.client.updateLook?.()) ?? null;
      this.set(version ? { at: "offered", version } : { at: "newest" });
    } catch (err) {
      this.set({ at: "start", problem: errorText(err) });
    }
  }

  async download(version: string) {
    this.set({ at: "downloading", version, progress: null });
    try {
      const here = await this.client.updateDownload?.((progress) => {
        // The last word may arrive after the end.
        if (this.state.at === "downloading") this.set({ at: "downloading", version, progress });
      });
      this.set({ at: here ? "ready" : "offered", version });
    } catch (err) {
      this.set({ at: "offered", version, problem: errorText(err) });
    }
  }

  async install(version: string) {
    this.set({ at: "installing", version });
    try {
      // If it works, Acorn starts again.
      await this.client.updateInstall?.();
    } catch (err) {
      this.set({ at: "ready", version, problem: errorText(err) });
    }
  }
}

const updaters = new WeakMap<UpdateClient, Updater>();

export function updaterOf(client: UpdateClient): Updater {
  const updater = updaters.get(client) ?? new Updater(client);
  updaters.set(client, updater);
  return updater;
}
