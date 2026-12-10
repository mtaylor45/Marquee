<script lang="ts">
  import { onMount } from 'svelte';
  import { api, fmtTime } from '#lib/api';
  import { live } from '#lib/live.svelte';
  import { nextStep, setupSteps, type Step } from '#lib/setup';
  import ShowClock from '#lib/ShowClock.svelte';

  let sequences = $state<string[]>([]);
  let playlists = $state<any[]>([]);
  let running = $state<any>(null); // the playlist song playing, from /api/schedule/status
  let music = $state<any>(null);
  let error = $state('');
  let player = $state('');
  let players = $state<any>({ configured: false, players: [] });
  let steps = $state<Step[]>([]);
  let hideOptional = $state(false);
  const next = $derived(nextStep(steps));
  const required = $derived(steps.filter((s) => !s.optional));
  const showSetup = $derived(!!next && (!next.optional || !hideOptional));

  onMount(async () => {
    try { hideOptional = localStorage.getItem('marquee-hide-setup') === '1'; } catch { /* private mode */ }
    const none = <T,>(v: T) => () => v;
    let devices: any[], schedules: any[], settings: any;
    [sequences, music, players, devices, schedules, playlists, settings] = await Promise.all([
      api('/api/sequences').catch((e) => { error = e.message; return []; }),
      api('/api/music/now').catch(none(null)),
      api('/api/music/players').catch(none({ configured: false, players: [] })),
      api('/api/devices').catch(none([])),
      api('/api/schedules').catch(none([])),
      api('/api/playlists').catch(none([])),
      api('/api/settings').catch(none(null)),
    ]);
    player = players.default ?? '';
    steps = setupSteps({ devices, sequences, schedules, playlists, settings, music: players });
  });

  function hideSetup() {
    hideOptional = true;
    try { localStorage.setItem('marquee-hide-setup', '1'); } catch { /* private mode */ }
  }
  const playerName = (id: string | null) => players.players.find((p: any) => p.player_id === id)?.name ?? id;

  const songCount = (p: any) => p.items.filter((i: any) => i.kind === 'sequence').length;
  const fromPlaylist = $derived(running && live.state === 'playing' && running.sequence === live.sequence ? running : null);

  async function refreshRunning() {
    try { running = (await api('/api/schedule/status')).running; } catch { /* keep */ }
  }
  // Which playlist (if any) the current song came from.
  let lastSeq: string | null = null;
  $effect(() => {
    const key = `${live.state}:${live.sequence}`;
    if (key !== lastSeq) { lastSeq = key; refreshRunning(); }
  });

  async function playPlaylist(id: string) {
    error = '';
    try {
      await api('/api/play-playlist', { method: 'POST', json: { playlist: id, player: player || null } });
      await refreshRunning();
    } catch (e) { error = (e as Error).message; }
  }
  async function skip() {
    error = '';
    try { await api('/api/playlist/skip', { method: 'POST' }); await refreshRunning(); }
    catch (e) { error = (e as Error).message; }
  }

  // Share the view-only guest page. Clipboard needs HTTPS or localhost, so
  // on a plain-http home network fall back to an old-style copy, and failing
  // that show the link to copy by hand.
  let shared = $state<'' | 'copied' | 'manual'>('');
  const guestUrl = () => `${location.origin}/guest`;
  async function shareGuest() {
    const url = guestUrl();
    let ok = false;
    try { await navigator.clipboard.writeText(url); ok = true; } catch { /* not a secure context */ }
    if (!ok) {
      const t = document.createElement('textarea');
      t.value = url; t.setAttribute('readonly', ''); t.style.position = 'fixed'; t.style.opacity = '0';
      document.body.append(t); t.select();
      try { ok = document.execCommand('copy'); } catch { ok = false; }
      t.remove();
    }
    shared = ok ? 'copied' : 'manual';
    if (ok) setTimeout(() => (shared = ''), 2500);
  }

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

<ShowClock />

<section class="transport" aria-live="polite">
  {#if live.state === 'playing'}
    <h1>{live.sequence}</h1>
    {#if fromPlaylist}
      <p class="from">Playlist “{fromPlaylist.playlist_name}” · song {fromPlaylist.position} of {fromPlaylist.total}{fromPlaylist.by_hand ? '' : ' · scheduled'}</p>
    {/if}
    <p class="muted">{live.mode === 'show' ? `With music on ${playerName(live.player)}` : 'Lights only'}{live.paused ? ', paused by the speaker' : ''}</p>
    <input type="range" min="0" max={live.duration} value={live.position} onchange={seek} aria-label="Position" />
    <p class="time">{fmtTime(live.position)} of {fmtTime(live.duration)}</p>
    <div class="buttons">
      <button class="stop" onclick={stop}>Stop show</button>
      {#if fromPlaylist}<button onclick={skip}>Next song</button>{/if}
    </div>
  {:else}
    <h1>Nothing is playing</h1>
    <p class="muted">Pick a playlist or a sequence to start the show now, or let the schedule start it.</p>
  {/if}
  <div class="share">
    <button onclick={shareGuest}>{shared === 'copied' ? 'Link copied' : 'Share guest link'}</button>
    <span class="muted">A view-only page for neighbours and guests: what's playing and show times.</span>
    {#if shared === 'manual'}
      <input readonly value={guestUrl()} aria-label="Guest link" onfocus={(e) => (e.target as HTMLInputElement).select()} />
    {/if}
  </div>
</section>

{#if error}<p role="alert" class="err">{error}</p>{/if}

{#if showSetup && next}
  <section class="setup" aria-labelledby="setup-h">
    <div class="setup-head">
      <h2 id="setup-h">{next.optional ? 'Your show is ready. A few extras:' : 'Set up your show'}</h2>
      <span class="muted">{required.filter((s) => s.done).length} of {required.length} steps done</span>
    </div>
    <ol class="steps">
      {#each steps as st}
        <li class:done={st.done} class:current={st.id === next.id}>
          <span class="mark" aria-hidden="true">{st.done ? '✓' : ''}</span>
          <span class="txt">
            <strong>{st.title}</strong>{#if st.optional}<span class="muted"> (optional)</span>{/if}{#if st.done}<span class="sr-only"> (done)</span>{/if}
            {#if st.id === next.id}<span class="detail muted">{st.detail}</span>{/if}
          </span>
          {#if st.id === next.id}<a class="cta" href={st.href}>{st.action}</a>{:else if !st.done}<a class="later" href={st.href}>{st.action}</a>{/if}
        </li>
      {/each}
    </ol>
    {#if next.optional}<button class="small" onclick={hideSetup}>Hide these</button>{/if}
  </section>
{/if}

<section>
  <h2>Play now</h2>
  {#if players.configured}
    <label class="player">Play music on
      <select bind:value={player}>
        <option value="">No music (lights only)</option>
        {#each players.players as p}
          <option value={p.player_id}>{p.name ?? p.player_id}{p.player_id === players.default ? ' (default)' : ''}{p.latency_ms == null ? ' (delay not measured)' : ''}</option>
        {/each}
      </select>
    </label>
    {#if player && players.players.find((p: any) => p.player_id === player)?.latency_ms == null}
      <p class="muted">Measure this speaker's delay on the Calibrate page so the lights land on the beat.</p>
    {/if}
  {:else}
    <p class="muted">Lights only. To play music with the lights, connect Music Assistant in <a href="/settings">Settings</a>.</p>
  {/if}
  {#if playlists.length}
    <h3>Playlists</h3>
    <ul class="list">
      {#each playlists as pl}
        <li>
          <span class="pl">
            <span class="name">{pl.name}</span>
            <span class="meta muted">{songCount(pl)} {songCount(pl) === 1 ? 'song' : 'songs'}{pl.shuffle ? ' · shuffle' : ''}{pl.repeat ? ' · repeats' : ''}</span>
          </span>
          <button class="primary" onclick={() => playPlaylist(pl.id)} disabled={songCount(pl) === 0} aria-label="Play playlist {pl.name}">Play</button>
        </li>
      {/each}
    </ul>
    <h3>Sequences</h3>
  {/if}
  {#if sequences.length === 0}
    <p class="muted">No sequences yet. <a href="/sequences">Generate one from a song</a>, import an xLights .xsq, or run <code>marquee demo</code>.</p>
  {/if}
  <ul class="list">
    {#each sequences as s}
      <li>
        <a href="/sequences/{encodeURIComponent(s)}">{s}</a>
        <button class="primary" onclick={() => play(s)} aria-label="Play {s}">Play</button>
      </li>
    {/each}
  </ul>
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
  .list li { gap: 1rem; }
  .pl { display: grid; min-width: 0; }
  .pl .name { font-size: 1.1rem; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pl .meta { font-size: .85rem; }
  h3 { margin: 1.25rem 0 .25rem; font-size: .85rem; text-transform: uppercase; letter-spacing: .06em; color: var(--muted); }
  .from { margin: -.25rem 0 .25rem; color: var(--bulb); }
  .buttons { display: flex; gap: .6rem; flex-wrap: wrap; }
  .share { display: flex; flex-wrap: wrap; align-items: center; gap: .4rem .8rem; margin-top: 1rem; padding-top: .9rem; border-top: 1px solid var(--line); font-size: .85rem; }
  .share input { flex-basis: 100%; }
  .share button { min-height: 36px; padding: .3rem .8rem; font-size: .9rem; }
  .player { display: grid; gap: .3rem; margin-bottom: 1rem; color: var(--muted); max-width: 420px; }
  .setup { background: var(--panel); border-radius: var(--r-lg); padding: 1.25rem; border-left: 4px solid var(--bulb); }
  .setup-head { display: flex; justify-content: space-between; align-items: baseline; gap: 1rem; flex-wrap: wrap; }
  .setup h2 { margin: 0 0 .5rem; }
  .steps { list-style: none; padding: 0; margin: 0 0 .5rem; display: grid; gap: .4rem; }
  .steps li { display: grid; grid-template-columns: 1.6rem 1fr auto; gap: .6rem; align-items: center; padding: .35rem 0; }
  .mark { width: 1.4rem; height: 1.4rem; border-radius: 50%; border: 2px solid var(--line); display: grid; place-items: center; font-size: .8rem; font-weight: 700; }
  .done .mark { background: var(--live); border-color: var(--live); color: #062019; }
  .current .mark { border-color: var(--bulb); }
  .done strong { color: var(--muted); font-weight: 400; }
  .txt { display: grid; }
  .detail { font-size: .9rem; }
  .cta { background: var(--bulb); color: #241a00; font-weight: 700; padding: .5rem .9rem; border-radius: var(--r-sm); text-decoration: none; white-space: nowrap; }
  .later { color: var(--muted); font-size: .85rem; white-space: nowrap; }
  .small { min-height: 30px; padding: .2rem .55rem; font-size: .8rem; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  @media (max-width: 560px) { .steps li { grid-template-columns: 1.6rem 1fr; } .cta, .later { grid-column: 2; justify-self: start; } }
  .err { color: var(--danger); }
</style>
