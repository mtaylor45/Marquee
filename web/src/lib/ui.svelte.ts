// App chrome state: the page's toolbar actions, the one open panel, and the
// result banner (e.g. after Stop). See the Liquid Glass guide, sections 7–8.
import type { Snippet } from 'svelte';

class Ui {
  /** Page actions shown in the floating toolbar (set by each page). */
  actions = $state<Snippet | null>(null);
  /** The open panel's id; at most one at a time. */
  panel = $state<string | null>(null);
  /** A message for the whole app, with an optional action. */
  notice = $state<{ text: string; tone?: 'ok' | 'error'; action?: { label: string; run: () => void } } | null>(null);
  #opener: HTMLElement | null = null;

  open(id: string, opener?: EventTarget | null) {
    this.#opener = opener instanceof HTMLElement ? opener : (document.activeElement as HTMLElement | null);
    this.panel = id;
    // Focus moves into the panel once it is drawn.
    requestAnimationFrame(() => document.getElementById(id)?.focus({ preventScroll: true }));
  }

  /** Show a panel without moving focus (e.g. following a selection on a timeline). */
  show(id: string) {
    if (this.panel !== id) this.#opener = null;
    this.panel = id;
  }

  close() {
    if (!this.panel) return;
    this.panel = null;
    this.#opener?.focus({ preventScroll: true });
    this.#opener = null;
  }

  toggle(id: string, opener?: EventTarget | null) {
    if (this.panel === id) this.close();
    else this.open(id, opener);
  }

  say(text: string, opts: { tone?: 'ok' | 'error'; action?: { label: string; run: () => void }; ms?: number } = {}) {
    const n = { text, tone: opts.tone, action: opts.action };
    this.notice = n;
    if (opts.ms) setTimeout(() => { if (this.notice === n) this.notice = null; }, opts.ms);
  }
}

export const ui = new Ui();

/** Set the floating toolbar's actions for the lifetime of a page. */
export function useActions(get: () => Snippet | null) {
  $effect(() => {
    ui.actions = get();
    return () => { ui.actions = null; };
  });
}
