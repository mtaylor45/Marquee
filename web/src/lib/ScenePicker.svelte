<script lang="ts">
  // Browse theme collections and pick a scene. Shows colours only: nothing
  // here talks to lights.
  import { onMount } from 'svelte';
  import { api } from '#lib/api';
  import { groupScenes, motionLabel, pct, type Scene, type Theme } from '#lib/scenes';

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
      <button class="small" onclick={load}>Try again</button>
    </div>
  {:else if !themes.length}
    <p class="muted">No theme collections are installed. <a href="/scenes">Create a scene</a>.</p>
  {:else}
    <div class="bar">
      <label>Theme
        <select bind:value={themeId}>
          {#each themes as t}<option value={t.id}>{t.name}{t.source === 'builtin' ? '' : ` (${t.source})`}</option>{/each}
        </select>
      </label>
      <label class="search">Search scenes
        <input type="search" bind:value={query} placeholder="Name, mood or colour" />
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
              <button class="card" class:on aria-pressed={on} onclick={() => onselect(s, theme!)}>
                <span class="top">
                  <strong>{s.name}</strong>
                  <span class="badge">{theme?.source === 'builtin' ? 'Built-in' : theme?.source === 'project' ? 'Yours' : 'Shared'}</span>
                  {#if on}<span class="badge sel">Selected</span>{/if}
                </span>
                <span class="swatches" role="img" aria-label="Colours: {s.palette.map((c) => `${c.name} ${c.hex}`).join(', ')}">
                  {#each s.palette as c}
                    <span class="sw" class:unlit={s.unlit.includes(c.id)} style="background:{c.hex}" title="{c.name} {c.hex}"></span>
                  {/each}
                </span>
                <span class="mood">{s.mood.join(', ')}</span>
                <span class="meta muted">Motion: {motionLabel(s.motion)} · Brightness up to {pct(Math.max(...Object.values(s.brightness)))}</span>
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
  .picker { display: grid; gap: .6rem; }
  .bar { display: flex; gap: .75rem; flex-wrap: wrap; align-items: end; }
  .bar label { display: grid; gap: .25rem; font-size: .85rem; color: var(--muted); }
  .search { flex: 1; min-width: 180px; }
  .search input { width: 100%; }
  .desc { margin: 0; font-size: .85rem; }
  h3 { margin: .4rem 0 .3rem; font-size: .95rem; color: var(--muted); }
  .cards { list-style: none; padding: 0; margin: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: .5rem; }
  .card { width: 100%; height: 100%; display: grid; gap: .35rem; text-align: left; padding: .6rem .7rem; background: var(--panel); border: 2px solid var(--line); }
  .card.on { border-color: var(--bulb); background: var(--raised); }
  .top { display: flex; flex-wrap: wrap; gap: .35rem; align-items: center; }
  .top strong { flex: 1 1 100%; line-height: 1.2; }
  .badge { font-size: .7rem; padding: .05rem .4rem; border-radius: 999px; border: 1px solid var(--line); color: var(--muted); }
  .badge.sel { border-color: var(--bulb); color: var(--bulb); font-weight: 700; }
  .swatches { display: flex; gap: 3px; }
  .sw { flex: 1; height: 22px; border-radius: 4px; box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--ink) 35%, transparent); }
  .sw.unlit { background-image: repeating-linear-gradient(45deg, transparent 0 4px, color-mix(in srgb, var(--ink) 25%, transparent) 4px 5px) !important; }
  .mood { font-size: .85rem; }
  .meta { font-size: .75rem; }
  .small { min-height: 30px; padding: .2rem .55rem; font-size: .8rem; }
</style>
