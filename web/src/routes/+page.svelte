<script lang="ts">
  import { onMount } from 'svelte';
  import { api, fmtTime } from '$lib/api';
  import { live } from '$lib/live.svelte';

  let sequences = $state<string[]>([]);
  let music = $state<any>(null);
  let error = $state('');
  let player = $state('');

  onMount(async () => {
    sequences = await api('/api/sequences').catch((e) => { error = e.message; return []; });
    music = await api('/api/music/now').catch(() => null);
  });

  async function play(name: string) {
    error = '';
    try { await api('/api/play', { method: 'POST', json: { sequence: name, player: player || null } }); }
    catch (e) { error = (e as Error).message; }
  }
  const stop = () => api('/api/stop', { method: 'POST' });
  function seek(ev: Event) {
    const v = Number((ev.target as HTMLInputElement).value);
    api('/api/seek', { method: 'POST', json: { position_ms: v } });
  }
</script>

<section class="transport" aria-live="polite">
  {#if live.state === 'playing'}
    <h1>{live.sequence}</h1>
    <input type="range" min="0" max={live.duration} value={live.position} onchange={seek} aria-label="Position" />
    <p class="time">{fmtTime(live.position)} of {fmtTime(live.duration)}</p>
    <button class="stop" onclick={stop}>Stop show</button>
  {:else}
    <h1>Nothing is playing</h1>
    <p class="muted">Pick a sequence to start the show now, or let the schedule start it at sunset.</p>
  {/if}
</section>

{#if error}<p role="alert" class="err">{error}</p>{/if}

<section>
  <h2>Sequences</h2>
  {#if sequences.length === 0}
    <p class="muted">No sequences yet. Generate one from a song, import an xLights .xsq, or run <code>marquee demo</code>.</p>
  {/if}
  <ul class="list">
    {#each sequences as s}
      <li>
        <a href="/sequences/{encodeURIComponent(s)}">{s}</a>
        <button class="primary" onclick={() => play(s)}>Play</button>
      </li>
    {/each}
  </ul>
  <label class="player">Audio player for latency compensation
    <input bind:value={player} placeholder="Music Assistant player id (optional)" />
  </label>
</section>

{#if music?.now_playing?.connected}
  <section>
    <h2>Music Assistant</h2>
    <p>{music.now_playing.title ?? 'Nothing'} on {music.now_playing.player_id ?? 'no player'} ({music.now_playing.state ?? 'unknown'})</p>
  </section>
{/if}

<style>
  section { margin-bottom: 2rem; }
  .transport { background: var(--panel); border-radius: var(--r-lg); padding: 1.25rem; }
  .transport input { width: 100%; accent-color: var(--bulb); }
  .time { font-variant-numeric: tabular-nums; }
  .list { list-style: none; padding: 0; margin: 0; }
  .list li { display: flex; justify-content: space-between; align-items: center; padding: .5rem 0; border-bottom: 1px solid var(--line); }
  .list a { color: var(--ink); font-size: 1.1rem; }
  .player { display: grid; gap: .3rem; margin-top: 1rem; color: var(--muted); max-width: 420px; }
  .err { color: var(--danger); }
</style>
