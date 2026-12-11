<script lang="ts">
  // Server clock and the schedule at a glance: what's on, what's next, and
  // anything that stopped a scheduled show from playing.
  import { onDestroy, onMount } from 'svelte';
  import { api } from '#lib/api';
  import { live } from '#lib/live.svelte';
  import { fmtClock, fmtDate, fmtOffset, fmtSpan, fmtWhen } from '#lib/showtime';

  let st = $state<any>(null);
  let skew = $state(0); // server time − this device's time
  let tick = $state(Date.now());
  let busy = $state(false);
  const now = $derived(tick + skew);
  const off = $derived(st?.utc_offset_min ?? 0);

  async function load() {
    try {
      const t0 = Date.now();
      const s = await api('/api/schedule/status');
      skew = s.server_ms - (t0 + Date.now()) / 2;
      st = s;
    } catch { /* keep the last answer; the page shows the connection dot */ }
  }

  let timer: ReturnType<typeof setInterval> | undefined;
  let poll: ReturnType<typeof setInterval> | undefined;
  onMount(() => {
    load();
    timer = setInterval(() => (tick = Date.now()), 1000);
    poll = setInterval(load, 30_000);
  });
  onDestroy(() => { clearInterval(timer); clearInterval(poll); });

  // Refresh when playback starts or stops (a show began, or Stop was pressed).
  let lastState = '';
  $effect(() => {
    const s = live.state;
    if (lastState && s !== lastState) setTimeout(load, 800);
    lastState = s;
  });
  // And when the countdown runs out.
  $effect(() => {
    const at = st?.next?.at_ms ?? st?.active?.until_ms;
    if (at && now >= at && now - at < 2000) setTimeout(load, 2500);
  });

  async function resume() {
    busy = true;
    try { await api('/api/schedule/resume', { method: 'POST' }); await load(); } finally { busy = false; }
  }
  const speaker = (x: any) => (x?.player ? `with music on ${x.player_name ?? x.player}` : 'lights only');
</script>

<section class="clock" aria-label="Server time and schedule">
  <div class="time">
    <span class="now" aria-live="off">{st ? fmtClock(now, off, true) : '—'}</span>
    {#if st}<span class="zone muted">{fmtDate(now, off)} · {st.time_zone ?? fmtOffset(off)}</span>{/if}
  </div>

  {#if st}
    <div class="sched">
      {#if st.active && st.paused}
        <p><strong>Schedule paused</strong> after Stop. “{st.active.playlist_name}” would run until {fmtClock(st.active.until_ms, off)}.</p>
        <button class="small" onclick={resume} disabled={busy}>Resume schedule</button>
      {:else if st.active}
        <p><span class="on" aria-hidden="true"></span><strong>Show time</strong>: “{st.active.playlist_name}”, {speaker(st.active)}</p>
        {#if st.active.until_ms}<p class="muted">Until {fmtClock(st.active.until_ms, off)} · {fmtSpan(st.active.until_ms - now)} left</p>{/if}
      {:else if st.next}
        <p class="label muted">Next show</p>
        <p class="countdown">in {fmtSpan(st.next.at_ms - now)}</p>
        <p class="muted">“{st.next.playlist_name}” {fmtWhen(st.next.at_ms, now, off)}, {speaker(st.next)}</p>
      {:else}
        <p class="muted">No shows scheduled. <a href="/schedule">Set one up</a>.</p>
      {/if}
      {#if st.time_zone_unset}
        <p class="warn" role="status">The server's clock is on UTC, so shows run at UTC times. <a href="/settings#time-zone">Set your time zone</a>.</p>
      {/if}
      {#if st.problem}
        <p class="warn" role="status">{st.problem.message}</p>
      {/if}
    </div>
  {/if}
</section>

<style>
  .clock { background: var(--panel); border-radius: var(--r-lg); padding: 1rem 1.25rem; margin-bottom: 1rem;
    display: grid; gap: .75rem; }
  .time { display: flex; flex-wrap: wrap; align-items: baseline; gap: .25rem .9rem; }
  .now { font-size: clamp(2rem, 9vw, 2.75rem); font-weight: 700; font-variant-numeric: tabular-nums; letter-spacing: -.01em; line-height: 1.1; }
  .zone { font-size: .9rem; }
  .sched p { margin: 0 0 .2rem; }
  .label { font-size: .8rem; text-transform: uppercase; letter-spacing: .06em; }
  .countdown { font-size: 1.5rem; font-weight: 650; color: var(--bulb); font-variant-numeric: tabular-nums; }
  .on { display: inline-block; width: .6rem; height: .6rem; border-radius: 50%; background: var(--live);
    box-shadow: 0 0 8px var(--live); margin-right: .45rem; vertical-align: .05rem; }
  .warn { color: var(--bulb); font-size: .9rem; margin-top: .4rem !important; border-left: 3px solid var(--bulb); padding-left: .6rem; }
  .small { min-height: 34px; padding: .25rem .7rem; font-size: .85rem; margin-top: .3rem; }
  @media (min-width: 640px) { .clock { grid-template-columns: auto 1fr; align-items: center; gap: 1.5rem; }
    .time { flex-direction: column; gap: .1rem; } }
</style>
