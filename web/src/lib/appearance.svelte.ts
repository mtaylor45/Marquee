// Theme, glass and motion choices (Settings → Appearance). Stored and applied
// by /lightwright-ui.js, which runs before the first paint.
type LWApi = { get(name: string): string; set(name: string, value: string): void };
const lw = (): LWApi | null => (typeof window !== 'undefined' ? ((window as any).LW as LWApi) ?? null : null);

class Appearance {
  theme = $state<'auto' | 'night' | 'day'>('night');
  glass = $state<'clear' | 'solid'>('clear');
  reduceMotion = $state(false);

  load() {
    const l = lw();
    if (!l) return;
    this.theme = l.get('theme') as any;
    this.glass = l.get('glass') as any;
    this.reduceMotion = document.documentElement.dataset.motion === 'reduce';
  }
  setTheme(v: 'auto' | 'night' | 'day') { this.theme = v; lw()?.set('theme', v); }
  setGlass(v: 'clear' | 'solid') { this.glass = v; lw()?.set('glass', v); }
  setReduceMotion(on: boolean) { this.reduceMotion = on; lw()?.set('motion', on ? 'reduce' : 'full'); }
}

export const appearance = new Appearance();
