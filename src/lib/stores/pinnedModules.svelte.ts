/** Which tools the dashboard shows as tiles. Stored locally, like hiddenModules. */
import { movePinnedTo, parsePinnedModules, togglePinned } from "$lib/pinnedModules";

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

  /** Move a pin to where `target` is now. */
  moveTo(id: string, target: string): void {
    this.save(movePinnedTo(this.ids, id, target));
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
