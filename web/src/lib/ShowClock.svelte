<script lang="ts">
  // Server clock and the schedule at a glance: what's on, what's next, and
  // anything that stopped a scheduled show from playing.
  import { onDestroy, onMount } from 'svelte';
  import { api } from '#lib/api';
  import { live } from '#lib/live.svelte';
  import { fmtClock, fmtDate, fmtOffset, fmtSpan, fmtWhen } from '#lib/showtime';
  import Icon from './Icon.svelte';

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

<section class="card clock" aria-label="Time and schedule">
  <div class="time">
    <span class="title-1 num" aria-live="off">{st ? fmtClock(now, off, true) : '—'}</span>
    {#if st}<span class="footnote muted">{fmtDate(now, off)} · {st.time_zone ?? fmtOffset(off)}</span>{/if}
  </div>

  {#if st}
    <div class="sched stack-sm">
      {#if st.active && st.paused}
        <p class="status"><Icon name="pause" />Schedule paused after Stop</p>
        <p class="subhead muted">“{st.active.playlist_name}” would run until {fmtClock(st.active.until_ms, off)}.</p>
        <div><button class="btn btn-sm" onclick={resume} disabled={busy}>Turn schedule back on</button></div>
      {:else if st.active}
        <p class="status status-live"><Icon name="check-circle" />Show time</p>
        <p class="subhead">“{st.active.playlist_name}”, {speaker(st.active)}</p>
        {#if st.active.until_ms}<p class="subhead muted num">Until {fmtClock(st.active.until_ms, off)} · {fmtSpan(st.active.until_ms - now)} left</p>{/if}
      {:else if st.next}
        <p class="subhead muted">Next show</p>
        <p class="title-3 num">in {fmtSpan(st.next.at_ms - now)}</p>
        <p class="subhead muted">“{st.next.playlist_name}” {fmtWhen(st.next.at_ms, now, off)}, {speaker(st.next)}</p>
      {:else}
        <p class="subhead muted">No shows scheduled. <a href="/schedule">Set one up</a>.</p>
      {/if}
      {#if st.time_zone_unset}
        <p class="status status-error" role="status"><Icon name="warning-circle" /><span>Shows run on UTC time. <a href="/settings#time-zone">Set your time zone</a>.</span></p>
      {/if}
      {#if st.problem}
        <p class="status status-error" role="status"><Icon name="warning-circle" /><span>{st.problem.message}</span></p>
      {/if}
    </div>
  {/if}
</section>

<style>
  .clock { display: grid; gap: 12px; }
  .time { display: grid; gap: 2px; }
  .status span a { color: inherit; }
  @media (min-width: 640px) { .clock { grid-template-columns: auto 1fr; align-items: center; gap: 24px; } }
</style>
