<script lang="ts">
  import { onMount } from 'svelte';
  import { api, setToken, token } from '#lib/api';
  import { appearance } from '#lib/appearance.svelte';
  import Icon from '#lib/Icon.svelte';
  import { useActions } from '#lib/ui.svelte';

  useActions(() => toolbar);
  let hasToken = $state(false);
  function signOut() {
    setToken('');
    location.reload();
  }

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
    appearance.load();
    hasToken = !!token();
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

  async function save(ev?: SubmitEvent) {
    ev?.preventDefault();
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

{#snippet toolbar()}
  <button class="btn btn-prominent" type="submit" form="settings-form" disabled={!s}>Save</button>
{/snippet}

<div class="page-head"><h1 class="large-title">Settings</h1></div>
{#if msg}<p class="callout" aria-live="polite">{msg}</p>{/if}

<section class="section" aria-labelledby="look-h">
  <h2 id="look-h">Appearance</h2>
  <p class="help">These apply straight away, on this device only.</p>
  <ul class="list">
    <li class="setting">
      <span class="row-link"><span class="t"><b>Theme</b></span></span>
      <div class="segmented" role="radiogroup" aria-label="Theme">
        <button role="radio" aria-checked={appearance.theme === 'auto'} onclick={() => appearance.setTheme('auto')}>Auto</button>
        <button role="radio" aria-checked={appearance.theme === 'day'} onclick={() => appearance.setTheme('day')}>Light</button>
        <button role="radio" aria-checked={appearance.theme === 'night'} onclick={() => appearance.setTheme('night')}>Dark</button>
      </div>
    </li>
    <li class="setting">
      <span class="row-link"><span class="t"><b>Glass</b><span>Solid is easier to read over busy content</span></span></span>
      <div class="segmented" role="radiogroup" aria-label="Glass">
        <button role="radio" aria-checked={appearance.glass === 'clear'} onclick={() => appearance.setGlass('clear')}>Clear</button>
        <button role="radio" aria-checked={appearance.glass === 'solid'} onclick={() => appearance.setGlass('solid')}>Solid</button>
      </div>
    </li>
    <li>
      <label class="row-link" for="reduce-motion"><span class="t"><b>Reduce motion</b><span>Turns off sliding and springy animations</span></span></label>
      <span class="switch"><input id="reduce-motion" type="checkbox" checked={appearance.reduceMotion} onchange={(e) => appearance.setReduceMotion((e.target as HTMLInputElement).checked)} /><span></span></span>
    </li>
  </ul>
</section>

{#if s}
  <form id="settings-form" class="stack sections" onsubmit={save}>
    <section class="section" aria-labelledby="music-h">
      <h2 id="music-h">Music Assistant</h2>
      <div class="card stack">
        <p class="help">Marquee hands each song to Music Assistant, which plays it on the speaker you choose; the lights follow the speaker.</p>
        <label class="label"><span>Address</span><input class="input" bind:value={ma.url} placeholder="ws://music-assistant.local:8095/ws" /></label>
        <label class="label"><span>Long-lived token</span><input class="input" type="password" bind:value={ma.token} autocomplete="off" placeholder="From Music Assistant settings → Security" /></label>
        {#if players.length}
          <label class="label"><span>Default speaker</span>
            <select bind:value={ma.player_id}>
              <option value="">None (lights only)</option>
              {#each players as p}<option value={p.player_id}>{p.name ?? p.player_id}</option>{/each}
              {#if ma.player_id && !players.some((p) => p.player_id === ma.player_id)}<option value={ma.player_id}>{ma.player_id} (not found)</option>{/if}
            </select>
          </label>
        {:else}
          <label class="label"><span>Default speaker</span><input class="input" bind:value={ma.player_id} placeholder="Music Assistant player id (optional)" /></label>
          {#if ma.url}<p class="help">Save to connect and list your speakers here.</p>{/if}
        {/if}
        <p class="help">Scheduled shows play their music here unless a time slot picks another speaker, and Play now starts with it selected. <a href="/calibrate">Measure a speaker's delay</a>.</p>
        <label class="label"><span>Address speakers use to reach Marquee</span>
          <input class="input" bind:value={s.public_url} placeholder="Leave empty to detect, e.g. http://192.168.1.10:8070" />
        </label>
        <p class="help">Speakers download the song from Marquee. If they can't reach it (different network, a proxy), set the address here.</p>
      </div>
    </section>

    <section class="section" aria-labelledby="loc-h">
      <h2 id="loc-h">Location and time</h2>
      <div class="card stack">
        <div class="form-grid">
          <label class="label"><span>Latitude</span><input class="input" type="number" step="0.0001" bind:value={s.latitude} /></label>
          <label class="label"><span>Longitude</span><input class="input" type="number" step="0.0001" bind:value={s.longitude} /></label>
        </div>
        <div class="actions"><button class="btn btn-sm" type="button" onclick={useMyLocation}><Icon name="house-line" />Use this device's location</button>{#if locMsg}<span class="help" aria-live="polite">{locMsg}</span>{/if}</div>
        <label class="label" id="time-zone"><span>Time zone</span>
          <select bind:value={s.time_zone}>
            <option value="">Server's time zone ({hostZone ?? 'unknown'})</option>
            {#each zones as z}<option value={z}>{z.replaceAll('_', ' ')}</option>{/each}
            {#if s.time_zone && !zones.includes(s.time_zone)}<option value={s.time_zone}>{s.time_zone}</option>{/if}
          </select>
        </label>
        {#if hostUtc}<p class="status status-error" role="status"><Icon name="warning-circle" /><span>The server's clock is on UTC. Pick your time zone{browserZone ? ` (this device is on ${browserZone.replaceAll('_', ' ')})` : ''} and save, or shows start at UTC times.</span></p>{/if}
        <p class="help">Sunset times come from the location. Show times and the clock use the time zone, with daylight saving.</p>
      </div>
    </section>

    <section class="section" aria-labelledby="safety-h">
      <h2 id="safety-h">Brightness and safety</h2>
      <div class="card stack">
        <div class="field">
          <label for="master">Brightness</label>
          <input id="master" class="slider" type="range" min="0" max="1" step="0.05" bind:value={s.master_brightness} style="--v:{s.master_brightness * 100}%" />
          <output for="master">{Math.round(s.master_brightness * 100)}%</output>
        </div>
        <label class="label"><span>Flashing limit (flashes per second)</span><input class="input" type="number" min="0.5" max="8" step="0.5" bind:value={s.strobe_cap_hz} /></label>
        <p class="help">Flashing is never faster than 8 per second, whatever is set here.</p>
      </div>
    </section>

    <div><button class="btn">Save settings</button></div>
  </form>
{/if}

<section class="section" aria-labelledby="more-h">
  <h2 id="more-h">More</h2>
  <ul class="list">
    <li><a class="row-link" href="/about"><Icon name="info" /><span class="t"><b>About and updates</b><span>Version, release notes and updating Marquee</span></span><Icon name="caret-right" /></a></li>
    <li><a class="row-link" href="/guest" target="_blank" rel="noopener"><Icon name="eye" /><span class="t"><b>Guest page</b><span>The view-only page for neighbours</span></span><Icon name="arrow-square-out" /></a></li>
    {#if hasToken}
      <li><button class="row-link" onclick={signOut}><Icon name="x" /><span class="t"><b>Sign out on this device</b><span>Forget the access token saved here</span></span></button></li>
    {/if}
  </ul>
</section>

<style>
  .sections { gap: 24px; }
  .setting { flex-wrap: wrap; padding-top: 10px !important; padding-bottom: 10px !important; }
  .setting .row-link { min-width: 160px; }
  .setting .segmented { flex: 0 1 300px; }
  .field { grid-template-columns: 92px 1fr 52px; }
</style>
