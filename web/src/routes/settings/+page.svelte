<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '#lib/api';

  let s = $state<any>(null);
  let ma = $state({ url: '', token: '', player_id: '' });
  let msg = $state('');
  let locMsg = $state('');
  let players = $state<any[]>([]);
  let hostZone = $state<string | null>(null);
  let hostUtc = $state(false);
  const browserZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const zones: string[] = (Intl as any).supportedValuesOf?.('timeZone') ?? [browserZone];

  onMount(async () => {
    players = (await api('/api/music/players').catch(() => ({ players: [] }))).players ?? [];
    s = await api('/api/settings');
    s.time_zone ??= '';
    const clock = await api('/api/schedule/status').catch(() => null);
    hostZone = clock?.host_time_zone ?? null;
    hostUtc = !!clock?.time_zone_unset;
    // A server on UTC with no zone chosen: offer this device's zone, ready to save.
    if (hostUtc && !s.time_zone && browserZone) s.time_zone = browserZone;
    if (s.music_assistant) ma = { url: s.music_assistant.url, token: s.music_assistant.token, player_id: s.music_assistant.player_id ?? '' };
  });

  function useMyLocation() {
    if (!navigator.geolocation) { locMsg = "This browser can't share its location; type it in instead."; return; }
    locMsg = 'Asking the browser for your location…';
    navigator.geolocation.getCurrentPosition(
      (p) => {
        s.latitude = Math.round(p.coords.latitude * 10000) / 10000;
        s.longitude = Math.round(p.coords.longitude * 10000) / 10000;
        if (browserZone) s.time_zone = browserZone;
        locMsg = 'Filled in from this device, time zone too. Save to keep it.';
      },
      (e) => { locMsg = `Couldn't get the location (${e.message || 'permission denied'}). Type it in instead; a map app shows it.`; },
      { timeout: 10000 },
    );
  }

  async function save(ev: SubmitEvent) {
    ev.preventDefault();
    const body = { ...s, time_zone: s.time_zone || null, public_url: s.public_url || null, music_assistant: ma.url ? { url: ma.url, token: ma.token, player_id: ma.player_id || null } : null };
    try {
      await api('/api/settings', { method: 'PUT', json: body });
      msg = 'Saved.';
      if (s.time_zone) hostUtc = false;
      // A new address connects right away; list its speakers once it has.
      setTimeout(async () => {
        players = (await api('/api/music/players').catch(() => ({ players: [] }))).players ?? [];
      }, 1500);
    } catch (e) { msg = `Not saved: ${(e as Error).message}`; }
  }
</script>

<h1>Settings</h1>
{#if s}
  <form onsubmit={save}>
    <section>
      <h2>Music Assistant</h2>
      <p class="muted">Marquee hands each song to Music Assistant, which plays it on the speaker you choose; the lights follow the speaker.</p>
      <label>Address <input bind:value={ma.url} placeholder="ws://music-assistant.local:8095/ws" /></label>
      <label>Long-lived token <input type="password" bind:value={ma.token} autocomplete="off" placeholder="From Music Assistant settings → Security" /></label>
      {#if players.length}
        <label>Default speaker
          <select bind:value={ma.player_id}>
            <option value="">None (lights only)</option>
            {#each players as p}<option value={p.player_id}>{p.name ?? p.player_id}</option>{/each}
            {#if ma.player_id && !players.some((p) => p.player_id === ma.player_id)}<option value={ma.player_id}>{ma.player_id} (not found)</option>{/if}
          </select>
        </label>
      {:else}
        <label>Default speaker <input bind:value={ma.player_id} placeholder="Music Assistant player id (optional)" /></label>
        {#if ma.url}<p class="muted">Save to connect and list your speakers here.</p>{/if}
      {/if}
      <p class="muted">Scheduled shows play their music here unless a time slot picks another speaker, and Play now starts with it selected.</p>
      <label>Address speakers use to reach Marquee
        <input bind:value={s.public_url} placeholder="Leave empty to detect, e.g. http://192.168.1.10:8070" />
      </label>
      <p class="muted">Speakers download the song from Marquee. If they can't reach it (different network, a proxy), set the address here.</p>
    </section>
    <section>
      <h2>Location and safety</h2>
      <div class="grid">
        <label>Latitude <input type="number" step="0.0001" bind:value={s.latitude} /></label>
        <label>Longitude <input type="number" step="0.0001" bind:value={s.longitude} /></label>
        <label>Flashing limit (per second) <input type="number" min="0.5" max="8" step="0.5" bind:value={s.strobe_cap_hz} /></label>
        <label>Master brightness <input type="range" min="0" max="1" step="0.05" bind:value={s.master_brightness} /></label>
      </div>
      <label id="time-zone">Time zone
        <select bind:value={s.time_zone}>
          <option value="">Server's time zone ({hostZone ?? 'unknown'})</option>
          {#each zones as z}<option value={z}>{z.replaceAll('_', ' ')}</option>{/each}
          {#if s.time_zone && !zones.includes(s.time_zone)}<option value={s.time_zone}>{s.time_zone}</option>{/if}
        </select>
      </label>
      {#if hostUtc}<p class="warn" role="status">The server's clock is on UTC. Pick your time zone{browserZone ? ` (this device is on ${browserZone.replaceAll('_', ' ')})` : ''} and save, or shows start at UTC times.</p>{/if}
      <div class="loc"><button type="button" onclick={useMyLocation}>Use this device's location</button>{#if locMsg}<span class="muted" aria-live="polite">{locMsg}</span>{/if}</div>
      <p class="muted">Sunset times come from the location. Show times and the clock use the time zone, with daylight saving. Flashing is never faster than 8 per second, whatever is set here.</p>
    </section>
    <button class="primary">Save settings</button>
    {#if msg}<p aria-live="polite">{msg}</p>{/if}
  </form>
{/if}

<style>
  form { display: grid; gap: 1.5rem; max-width: 720px; }
  section { display: grid; gap: .75rem; background: var(--panel); border-radius: var(--r-lg); padding: 1.25rem; }
  label { display: grid; gap: .3rem; color: var(--muted); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: .75rem; }
  button { justify-self: start; }
  .warn { color: var(--bulb); border-left: 3px solid var(--bulb); padding-left: .6rem; margin: 0; }
  .loc { display: flex; gap: .75rem; align-items: center; flex-wrap: wrap; }
</style>
