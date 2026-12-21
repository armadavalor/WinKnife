/** Which tools the dashboard shows as tiles. Stored locally, like hiddenModules. */
import { movePinned, parsePinnedModules, togglePinned } from "$lib/pinnedModules";

const STORAGE_KEY = "winknife.pinnedModules";

class PinnedModulesStore {
  ids = $state<string[]>(parsePinnedModules(null));

  /** Call once from +layout.svelte on mount. */
  init(): void {
    try {
      this.ids = parsePinnedModules(localStorage.getItem(STORAGE_KEY));
    } catch {
      this.ids = parsePinnedModules(null);
    }
  }

  toggle(id: string): void {
    this.save(togglePinned(this.ids, id));
  }

  /** Move a pin `by` places earlier (negative) or later. */
  move(id: string, by: number): void {
    this.save(movePinned(this.ids, id, by));
  }

  private save(ids: string[]): void {
    this.ids = ids;
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(this.ids));
    } catch {
      // Storage blocked: the choice lasts for this session only.
    }
  }
}

export const pinnedModulesStore = new PinnedModulesStore();
