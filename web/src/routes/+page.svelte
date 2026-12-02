<script lang="ts">
  import { onMount } from 'svelte';
  import { api, fmtTime } from '$lib/api';
  import { live } from '$lib/live.svelte';

  let sequences = $state<string[]>([]);
  let music = $state<any>(null);
  let error = $state('');
  let player = $state('');
  let players = $state<any>({ configured: false, players: [] });

  onMount(async () => {
    sequences = await api('/api/sequences').catch((e) => { error = e.message; return []; });
    music = await api('/api/music/now').catch(() => null);
    players = await api('/api/music/players').catch(() => ({ configured: false, players: [] }));
    player = players.default ?? '';
  });
  const playerName = (id: string | null) => players.players.find((p: any) => p.player_id === id)?.name ?? id;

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
    <p class="muted">{live.mode === 'show' ? `With music on ${playerName(live.player)}` : 'Lights only'}{live.paused ? ', paused by the speaker' : ''}</p>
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
  {#if players.configured}
    <label class="player">Play music on
      <select bind:value={player}>
        <option value="">No music (lights only)</option>
        {#each players.players as p}
          <option value={p.player_id}>{p.name ?? p.player_id}{p.latency_ms == null ? ' (delay not measured)' : ''}</option>
        {/each}
      </select>
    </label>
    {#if player && players.players.find((p: any) => p.player_id === player)?.latency_ms == null}
      <p class="muted">Measure this speaker's delay on the Calibrate page so the lights land on the beat.</p>
    {/if}
  {:else}
    <p class="muted">To play music with the lights, connect Music Assistant in <a href="/settings">Settings</a>.</p>
  {/if}
</section>

{#if music?.configured && music.status?.error}
  <p class="err">Music Assistant: {music.status.error}</p>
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
