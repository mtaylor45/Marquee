<script lang="ts">
  // Browse theme collections and pick a scene. Shows colours only: nothing
  // here talks to lights.
  import { onMount } from 'svelte';
  import { api } from '#lib/api';
  import { groupScenes, motionLabel, pct, type Scene, type Theme } from '#lib/scenes';
  import Icon from './Icon.svelte';

  let { selected = '', onselect, themes = $bindable([]) }: {
    selected?: string;
    onselect: (scene: Scene, theme: Theme) => void;
    themes?: Theme[];
  } = $props();

  let loadState = $state<'loading' | 'ready' | 'error'>('loading');
  let error = $state('');
  let themeId = $state('');
  let query = $state('');
  const uid = Math.random().toString(36).slice(2, 8);

  const theme = $derived(themes.find((t) => t.id === themeId) ?? themes[0]);
  const groups = $derived(groupScenes(theme, query));

  async function load() {
    loadState = 'loading';
    try {
      const r = await api('/api/themes');
      themes = r.themes;
      themeId = selected.split(':')[0] || themes[0]?.id || '';
      loadState = 'ready';
    } catch (e) {
      error = (e as Error).message;
      loadState = 'error';
    }
  }
  onMount(load);
</script>

<div class="picker">
  {#if loadState === 'loading'}
    <p class="muted" aria-live="polite">Loading scenes…</p>
  {:else if loadState === 'error'}
    <div role="alert">
      <p>Couldn't load the scene library: {error}</p>
      <button class="btn btn-sm" onclick={load}>Try again</button>
    </div>
  {:else if !themes.length}
    <p class="muted">No theme collections are installed. <a href="/scenes">Create a scene</a>.</p>
  {:else}
    <div class="bar">
      <label class="label"><span>Theme</span>
        <select bind:value={themeId}>
          {#each themes as t}<option value={t.id}>{t.name}{t.source === 'builtin' ? '' : ` (${t.source})`}</option>{/each}
        </select>
      </label>
      <label class="label search"><span>Search scenes</span>
        <input class="input" type="search" bind:value={query} placeholder="Name, mood or colour" />
      </label>
    </div>
    {#if theme}<p class="muted desc">{theme.description}</p>{/if}
    {#each groups as g (g.id)}
      <section aria-labelledby="{uid}-{g.id}">
        <h3 id="{uid}-{g.id}">{g.name}</h3>
        <ul class="cards">
          {#each g.scenes as s (s.key)}
            {@const on = selected === s.key}
            <li>
              <button class="scene" aria-pressed={on} onclick={() => onselect(s, theme!)}>
                <span class="art" role="img" aria-label="Colours: {s.palette.map((c) => `${c.name} ${c.hex}`).join(', ')}">
                  {#each s.palette as c}
                    <span class="sw" class:unlit={s.unlit.includes(c.id)} style:background={s.unlit.includes(c.id) ? null : c.hex} title="{c.name} {c.hex}"></span>
                  {/each}
                </span>
                <span class="cap">
                  <span class="cap-t">
                    <b>{s.name}</b>
                    <span class="meta">{s.mood.join(', ')}</span>
                    <span class="meta">{motionLabel(s.motion)} · up to {pct(Math.max(...Object.values(s.brightness)))} · {theme?.source === 'builtin' ? 'Built-in' : theme?.source === 'project' ? 'Yours' : 'Shared'}</span>
                  </span>
                  {#if on}<span class="status status-live"><Icon name="check-circle" /><span class="sr">Selected</span></span>{/if}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {:else}
      <p class="muted">No scenes match “{query}”.</p>
    {/each}
  {/if}
</div>

<style>
  .picker { display: grid; gap: 12px; }
  .bar { display: flex; gap: 12px; flex-wrap: wrap; align-items: end; }
  .search { flex: 1; min-width: 180px; }
  .desc { font-size: .8125rem; }
  h3 { font-size: .9375rem; color: var(--ink-2); margin: 4px 0 8px; }
  .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 180px), 1fr)); gap: 10px; }
  .scene { height: 100%; }
  /* The stage: scene colours shown as lit segments on black. */
  .art { display: flex !important; gap: 3px; height: 64px !important; padding: 10px; background: var(--stage); }
  .sw { flex: 1; border-radius: 6px; }
  .sw.unlit { box-shadow: inset 0 0 0 1px rgba(255, 255, 255, .26); margin: 18px 0; }
  .cap { align-items: flex-start !important; }
  .cap-t { display: grid; gap: 2px; min-width: 0; color: var(--ink); }
  .meta { font-size: .8125rem; line-height: 1.1rem; color: var(--ink-2); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }
</style>
