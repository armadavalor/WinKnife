/**
 * The open page's "what is this for" text. The page registers it through
 * PageHeader; the title bar shows it as an (i) next to the page name.
 */
class PageInfoStore {
  text = $state<string | null>(null);
  #owner: object | null = null;

  /** `owner` lets a page leaving after the next one arrived not wipe its text. */
  set(owner: object, text: string | undefined): void {
    this.#owner = owner;
    this.text = text ?? null;
  }

  clear(owner: object): void {
    if (this.#owner !== owner) return;
    this.#owner = null;
    this.text = null;
  }
}

export const pageInfo = new PageInfoStore();
