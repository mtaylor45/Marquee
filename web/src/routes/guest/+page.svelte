<script lang="ts">
  // View-only page for guests: what's playing, what's next, and when the
  // shows are this week. No controls, no links into the app, no token: it
  // reads only the public /api/guest.
  import { onDestroy, onMount } from 'svelte';
  import { fmtClock, fmtRange, fmtSpan, fmtWhen, prettyTitle, weekSpan } from '#lib/showtime';
  import Icon from '#lib/Icon.svelte';

  let g = $state<any>(null);
  let failed = $state(false);
  let skew = 0; // server clock − this device's clock
  let fetchedAt = $state(0); // this device's clock when `g` arrived
  let tick = $state(Date.now());
  const now = $derived(tick + skew);
  const off = $derived(g?.utc_offset_min ?? 0);
  const p = $derived(g?.playing);
  // Position moves on between polls.
  const pos = $derived(p ? Math.min(p.duration_ms, p.position_ms + (p.paused ? 0 : tick - fetchedAt)) : 0);
  const span = $derived(g ? weekSpan(g.week) : [960, 1380]);
  const DAY = 86_400_000;
  const dayName = (ms: number, i: number) =>
    i === 0 ? 'Today' : i === 1 ? 'Tomorrow' : ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'][new Date(ms + off * 60_000).getUTCDay()];
  const hours = $derived.by(() => {
    const out: number[] = [];
    const step = span[1] - span[0] > 8 * 60 ? 180 : 60;
    for (let m = Math.ceil(span[0] / step) * step; m <= span[1]; m += step) out.push(m);
    return out;
  });
  const pct = (m: number) => ((m - span[0]) / (span[1] - span[0])) * 100;
  const hourLabel = (m: number) => { const h = Math.floor(m / 60) % 24; return `${h % 12 || 12}${h < 12 ? 'a' : 'p'}`; };
  const bulbs = $derived(
    g?.colors?.length ? Array.from({ length: 12 }, (_, i) => g.colors[i % g.colors.length]) : Array(12).fill(null),
  );

  async function load() {
    try {
      const t0 = Date.now();
      const r = await fetch('/api/guest', { cache: 'no-store' });
      if (!r.ok) throw new Error(String(r.status));
      const v = await r.json();
      const t1 = Date.now();
      skew = v.server_ms - (t0 + t1) / 2;
      fetchedAt = t1;
      g = v;
      failed = false;
    } catch {
      failed = true;
    }
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  let clock: ReturnType<typeof setInterval> | undefined;
  async function poll() {
    await load();
    timer = setTimeout(poll, g?.playing ? 3000 : 5000);
  }
  onMount(() => {
    poll();
    clock = setInterval(() => (tick = Date.now()), 250);
  });
  onDestroy(() => { clearTimeout(timer); clearInterval(clock); });
</script>

<svelte:head>
  <title>{p ? `${prettyTitle(p.title)} · Light show` : 'Light show'}</title>
  <meta name="robots" content="noindex" />
</svelte:head>

<div class="guest">
  <header class="g-head"><span class="headline">Light show</span></header>
  <div class="stage lights" aria-hidden="true">
    {#each bulbs as c}<i class:off={!c} style:background={c}></i>{/each}
  </div>

  {#if !g}
    <p class="muted center">{failed ? "Can't reach the show right now. This page will keep trying." : 'Loading…'}</p>
  {:else}
    <section class="now" aria-live="polite">
      {#if p}
        <p class="status status-live"><Icon name="play" />Now playing</p>
        <h1>{prettyTitle(p.title)}</h1>
        <p class="meta">
          {#if p.playlist}Song {p.song} of {p.songs} · {p.playlist}{/if}
          {#if p.with_music}{p.playlist ? ' · ' : ''}With music{/if}
          {#if p.paused} · paused{/if}
        </p>
        <div class="bar" role="progressbar" aria-label="Song progress" aria-valuemin="0" aria-valuemax="100"
          aria-valuenow={Math.round((pos / Math.max(1, p.duration_ms)) * 100)}>
          <span style="width:{(pos / Math.max(1, p.duration_ms)) * 100}%"></span>
        </div>
        <p class="times"><span>{fmtSpan2(pos)}</span><span>{fmtSpan2(p.duration_ms)}</span></p>
        {#if p.next}
          <p class="next"><span class="footnote muted">Up next</span><span>{prettyTitle(p.next)}</span></p>
        {/if}
      {:else if g.show_on}
        <p class="status status-live"><Icon name="check-circle" />Show time</p>
        <h1>The next song is about to start</h1>
        {#if g.show_on.until_ms}<p class="meta">Lights on until {fmtClock(g.show_on.until_ms, off)}</p>{/if}
      {:else}
        <p class="status"><Icon name="moon" />The lights are resting</p>
        {#if g.next_show}
          <h1>Next show in {fmtSpan(g.next_show.at_ms - now)}</h1>
          <p class="meta">{fmtWhen(g.next_show.at_ms, now, off)[0].toUpperCase() + fmtWhen(g.next_show.at_ms, now, off).slice(1)}</p>
        {:else}
          <h1>No shows scheduled right now</h1>
          <p class="meta">Check back soon.</p>
        {/if}
      {/if}
    </section>

    <section class="week" aria-labelledby="week-h">
      <h2 id="week-h">Show times this week</h2>
      <div class="axis" aria-hidden="true">
        {#each hours as m}<span style="left:{pct(m)}%">{hourLabel(m)}</span>{/each}
      </div>
      <ol>
        {#each g.week as d, i}
          <li class:today={i === 0}>
            <span class="day">{dayName(d.day_ms, i)}</span>
            <span class="track" aria-hidden="true">
              {#each hours as m}<i class="tick" style="left:{pct(m)}%"></i>{/each}
              {#each d.shows as s}
                <span class="show" class:on={now >= s.start_ms && now < s.end_ms}
                  style="left:{pct((s.start_ms - d.day_ms) / 60000)}%; width:{pct((s.end_ms - d.day_ms) / 60000) - pct((s.start_ms - d.day_ms) / 60000)}%"></span>
              {/each}
              {#if i === 0 && now - d.day_ms < DAY}
                {@const m = (now - d.day_ms) / 60000}
                {#if m >= span[0] && m <= span[1]}<i class="nowline" style="left:{pct(m)}%"></i>{/if}
              {/if}
            </span>
            <span class="when">
              {#if d.shows.length}
                {d.shows.map((s: any) => fmtRange(s.start_ms, s.end_ms, off)).join(', ')}
              {:else}<span class="muted">No show</span>{/if}
            </span>
          </li>
        {/each}
      </ol>
    </section>

    <p class="foot muted">{fmtClock(now, off)} · updates by itself</p>
  {/if}
</div>

<script module lang="ts">
  function fmtSpan2(ms: number) {
    const s = Math.max(0, Math.floor(ms / 1000));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  }
</script>

<style>
  .guest { max-width: 560px; margin: 0 auto; padding: calc(12px + env(safe-area-inset-top)) 16px calc(32px + env(safe-area-inset-bottom)); min-height: 100dvh; display: grid; gap: 16px; align-content: start; }
  .g-head { display: flex; justify-content: center; padding: 8px 0 0; color: var(--ink-2); }
  .center { text-align: center; padding-top: 48px; }
  /* The stage: what the lights are doing now. Unknown lights are outlines. */
  .lights { display: flex; gap: 3px; height: 72px; padding: 12px; }
  .lights i { flex: 1; border-radius: 6px; transition: background .6s; }
  .lights i.off { margin: 22px 0; box-shadow: inset 0 0 0 1px rgba(255, 255, 255, .26); }
  .now { background: var(--surface); border-radius: var(--radius-card); padding: 20px; display: grid; gap: 6px; }
  h1 { font: 700 clamp(1.75rem, 7.5vw, 2.125rem)/1.15 var(--font-sans); letter-spacing: -.02em; overflow-wrap: anywhere; }
  .meta { color: var(--ink-2); margin-bottom: 8px; }
  .bar { height: 8px; border-radius: 4px; background: var(--surface-3); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--tint-track); border-radius: 4px; transition: width .25s linear; }
  .times { display: flex; justify-content: space-between; max-width: none; font-size: .8125rem; color: var(--ink-2); font-variant-numeric: tabular-nums; }
  .next { display: grid; gap: 2px; margin-top: 10px; padding-top: 12px; border-top: 1px solid var(--line); font-weight: 600; }
  .week { display: grid; gap: 10px; }
  .week h2 { font: 600 1.25rem/1.5625rem var(--font-sans); }
  .axis { position: relative; height: 16px; margin-left: 5.2rem; font-size: .75rem; color: var(--ink-2); }
  .axis span { position: absolute; transform: translateX(-50%); }
  ol { display: grid; gap: 10px; }
  li { display: grid; grid-template-columns: 4.6rem 1fr; gap: 2px 10px; align-items: center; }
  .day { font-weight: 600; }
  li.today .day { color: var(--tint-ink); }
  .track { position: relative; height: 16px; border-radius: 8px; background: var(--surface); overflow: hidden; }
  .tick { position: absolute; top: 0; bottom: 0; width: 1px; background: var(--line); }
  .show { position: absolute; top: 3px; bottom: 3px; border-radius: 5px; background: var(--ink-3); }
  .show.on { background: var(--tint-track); }
  .nowline { position: absolute; top: 0; bottom: 0; width: 2px; background: var(--ink); }
  .when { grid-column: 2; font-size: .8125rem; }
  .foot { text-align: center; font-size: .8125rem; margin-top: 12px; max-width: none; }
</style>
