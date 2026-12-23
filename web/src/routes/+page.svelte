<script lang="ts">
  import { onMount } from 'svelte';
  import { api, fmtTime } from '#lib/api';
  import { live } from '#lib/live.svelte';
  import { nextStep, setupSteps, type Step } from '#lib/setup';
  import ShowClock from '#lib/ShowClock.svelte';
  import YardStrip from '#lib/YardStrip.svelte';
  import Icon from '#lib/Icon.svelte';
  import Panel from '#lib/Panel.svelte';
  import { ui, useActions } from '#lib/ui.svelte';

  let sequences = $state<string[]>([]);
  let playlists = $state<any[]>([]);
  let running = $state<any>(null); // the playlist song playing, from /api/schedule/status
  let music = $state<any>(null);
  let error = $state('');
  let player = $state('');
  let players = $state<any>({ configured: false, players: [] });
  let steps = $state<Step[]>([]);
  let lights = $state<any[]>([]);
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
    lights = devices.filter((d: any) => d.config?.kind !== 'audio');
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
    if (ok) ui.say('Guest link copied. Anyone with it can see what’s playing and the show times.', { tone: 'ok', ms: 5000 });
    else ui.open('guest-link');
  }
  useActions(() => toolbar);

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

{#snippet toolbar()}
  <button class="icon-btn" onclick={shareGuest} aria-label="Share guest link"><Icon name="share-network" /></button>
{/snippet}

<div class="page-head"><h1 class="large-title">Show</h1></div>

<YardStrip devices={lights} />

<section class="card now" aria-live="polite" aria-labelledby="now-h">
  {#if live.state === 'playing'}
    <div class="stack-sm">
      <p class="status status-live"><Icon name={live.paused ? 'pause' : 'play'} />{live.paused ? 'Paused by the speaker' : 'Playing'}</p>
      <h2 class="title-1" id="now-h">{live.sequence}</h2>
      {#if fromPlaylist}
        <p class="subhead muted">Playlist “{fromPlaylist.playlist_name}” · song {fromPlaylist.position} of {fromPlaylist.total}{fromPlaylist.by_hand ? '' : ' · scheduled'}</p>
      {/if}
      <p class="subhead muted">{live.mode === 'show' ? `With music on ${playerName(live.player)}` : 'Lights only'}</p>
    </div>
    <div class="progress">
      <input class="slider" type="range" min="0" max={live.duration} value={live.position} onchange={seek} aria-label="Position in the song" style="--v:{live.duration ? (live.position / live.duration) * 100 : 0}%" />
      <p class="footnote muted num times"><span>{fmtTime(live.position)}</span><span>{fmtTime(live.duration)}</span></p>
    </div>
    <div class="actions">
      {#if fromPlaylist}<button class="btn" onclick={skip}><Icon name="skip-forward" />Next song</button>{/if}
      <button class="btn" onclick={stop}><Icon name="stop" />Stop show</button>
    </div>
  {:else}
    <h2 class="title-2" id="now-h">Nothing is playing</h2>
    <p class="subhead muted">Pick a playlist or a sequence below to start the show now, or let the schedule start it.</p>
  {/if}
</section>

{#if error}<p role="alert" class="err">{error}</p>{/if}
{#if music?.configured && music.status?.error}
  <p class="status status-error" role="status"><Icon name="warning-circle" />Music Assistant: {music.status.error}</p>
{/if}

<ShowClock />

{#if showSetup && next}
  <section class="section" aria-labelledby="setup-h">
    <div class="section-head">
      <h2 id="setup-h">{next.optional ? 'Your show is ready. A few extras' : 'Set up your show'}</h2>
      <span class="footnote muted">{required.filter((s) => s.done).length} of {required.length} steps done</span>
    </div>
    <ol class="list">
      {#each steps as st}
        <li>
          <span class="step-mark" class:done={st.done} aria-hidden="true">{#if st.done}<Icon name="check-circle" />{:else}<Icon name="circle" />{/if}</span>
          <span class="row-link"><span class="t">
            <b class:muted={st.done}>{st.title}{st.optional ? ' (optional)' : ''}<span class="sr-only">{st.done ? ' (done)' : ''}</span></b>
            {#if st.id === next.id}<span>{st.detail}</span>{/if}
          </span></span>
          {#if st.id === next.id}<a class="btn btn-prominent btn-sm" href={st.href}>{st.action}</a>
          {:else if !st.done}<a class="btn btn-plain btn-sm" href={st.href}>{st.action}</a>{/if}
        </li>
      {/each}
    </ol>
    {#if next.optional}<div><button class="btn btn-sm" onclick={hideSetup}>Hide these</button></div>{/if}
  </section>
{/if}

<section class="section" aria-labelledby="play-h">
  <h2 id="play-h">Play now</h2>
  {#if players.configured}
    <label class="label speaker"><span>Play music on</span>
      <select bind:value={player}>
        <option value="">No music (lights only)</option>
        {#each players.players as p}
          <option value={p.player_id}>{p.name ?? p.player_id}{p.player_id === players.default ? ' (default)' : ''}{p.latency_ms == null ? ' (delay not measured)' : ''}</option>
        {/each}
      </select>
    </label>
    {#if player && players.players.find((p: any) => p.player_id === player)?.latency_ms == null}
      <p class="help">Measure this speaker's delay on the <a href="/calibrate">Calibrate</a> page so the lights land on the beat.</p>
    {/if}
  {:else}
    <p class="help">Lights only. To play music with the lights, connect Music Assistant in <a href="/settings">Settings</a>.</p>
  {/if}

  {#if playlists.length}
    <h3 class="headline">Playlists</h3>
    <ul class="list">
      {#each playlists as pl}
        <li>
          <Icon name="music-notes" />
          <span class="row-link"><span class="t"><b>{pl.name}</b><span>{songCount(pl)} {songCount(pl) === 1 ? 'song' : 'songs'}{pl.shuffle ? ' · shuffle' : ''}{pl.repeat ? ' · repeats' : ''}</span></span></span>
          <button class="btn btn-sm" onclick={() => playPlaylist(pl.id)} disabled={songCount(pl) === 0} aria-label="Play playlist {pl.name}"><Icon name="play" />Play</button>
        </li>
      {/each}
    </ul>
  {/if}

  <h3 class="headline">Sequences</h3>
  {#if sequences.length === 0}
    <p class="empty">No sequences yet. <a href="/sequences">Generate one from a song</a> or import an xLights .xsq file.</p>
  {:else}
    <ul class="list">
      {#each sequences as s}
        <li>
          <Icon name="film-strip" />
          <a class="row-link" href="/sequences/{encodeURIComponent(s)}"><span class="t"><b>{s}</b></span></a>
          <button class="btn btn-sm" onclick={() => play(s)} aria-label="Play {s}"><Icon name="play" />Play</button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<Panel id="guest-link" title="Guest link">
  <p class="help">A view-only page for neighbours and guests: what's playing and the show times. Copy this link and share it.</p>
  <input class="input" readonly value={guestUrl()} aria-label="Guest link" onfocus={(e) => (e.target as HTMLInputElement).select()} />
</Panel>

<style>
  .now { display: grid; gap: 16px; }
  .progress { display: grid; gap: 2px; }
  .times { display: flex; justify-content: space-between; max-width: none; }
  .speaker { max-width: 420px; }
  .step-mark { color: var(--ink-3); display: grid; }
  .step-mark.done { color: var(--live); }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  h3.headline { margin-top: 4px; }
</style>
