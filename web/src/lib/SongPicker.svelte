<script lang="ts">
  // Search the music library and pick a song. Used by "Generate from a
  // song" and the sequence editor, so nobody has to type file paths.
  import { onMount } from 'svelte';
  import { api } from './api';
  import { formatSize, searchUrl, splitPath, type Song } from './songs';

  let { selected = '', onpick }: { selected?: string; onpick: (s: Song) => void } = $props();

  let q = $state('');
  let songs = $state<Song[]>([]);
  let total = $state(0);
  let librarySize = $state<number | null>(null);
  let loading = $state(false);
  let error = $state('');
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;

  async function load(refresh = false) {
    const mine = ++seq;
    loading = true;
    error = '';
    try {
      const r = await api(searchUrl(q, 30, refresh));
      if (mine !== seq) return; // a newer search has started
      songs = r.songs;
      total = r.total;
      librarySize = r.library_size;
    } catch (e) {
      if (mine === seq) error = (e as Error).message;
    }
    if (mine === seq) loading = false;
  }

  function onInput() {
    clearTimeout(timer);
    timer = setTimeout(() => load(), 250);
  }

  onMount(() => load());
</script>

<div class="picker">
  <div class="bar">
    <input type="search" bind:value={q} oninput={onInput} placeholder="Search songs, artists, albums…" aria-label="Search the music library" />
    <button type="button" onclick={() => load(true)} disabled={loading} title="Look for newly added files">Rescan</button>
  </div>

  {#if error}
    <p class="err" role="alert">{error}</p>
  {:else if librarySize === 0}
    <p class="muted">No songs in the music folder yet. Add files to the project's <code>audio</code> folder (or mount your library there), then press Rescan.</p>
  {:else}
    <p class="muted count" aria-live="polite">
      {loading ? 'Searching…' : q.trim() ? `${total} match${total === 1 ? '' : 'es'}${total > songs.length ? `, showing ${songs.length}` : ''}` : `${librarySize} songs in the library`}
    </p>
    <ul class="results">
      {#each songs as s (s.path)}
        {@const p = splitPath(s.path)}
        <li>
          <button type="button" class="song" class:sel={s.path === selected} aria-pressed={s.path === selected} onclick={() => onpick(s)}>
            <span class="file">{p.file}</span>
            <span class="meta">{p.folder || 'Top of the library'} · {formatSize(s.size)}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .picker { display: grid; gap: .5rem; }
  .bar { display: flex; gap: .5rem; }
  .bar input { flex: 1; min-width: 0; }
  .count { margin: 0; font-size: .85rem; }
  .results { list-style: none; margin: 0; padding: 0; max-height: 320px; overflow-y: auto; display: grid; gap: .25rem; }
  .song { width: 100%; display: grid; gap: .1rem; text-align: left; padding: .5rem .7rem; min-height: 44px; }
  .song.sel { border-color: var(--bulb); background: color-mix(in srgb, var(--bulb) 12%, var(--raised)); }
  .file { font-weight: 700; overflow-wrap: anywhere; }
  .meta { color: var(--muted); font-size: .8rem; overflow-wrap: anywhere; }
  .err { color: var(--danger); }
</style>
