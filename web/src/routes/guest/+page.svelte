<script lang="ts">
  // View-only page for guests: what's playing, what's next, and when the
  // shows are this week. No controls, no links into the app, no token: it
  // reads only the public /api/guest.
  import { onDestroy, onMount } from 'svelte';
  import { fmtClock, fmtRange, fmtSpan, fmtWhen, prettyTitle, weekSpan } from '#lib/showtime';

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

<div class="page">
  <div class="string" aria-hidden="true">
    <svg viewBox="0 0 400 24" preserveAspectRatio="none"><path d="M0 4 Q100 22 200 10 T400 6" /></svg>
    {#each bulbs as c, i}
      <span class="bulb" class:lit={!!c} style="--c:{c ?? '#3a4266'}; --i:{i}"></span>
    {/each}
  </div>

  {#if !g}
    <p class="muted center">{failed ? "Can't reach the show right now. This page will keep trying." : 'Loading…'}</p>
  {:else}
    <section class="now" aria-live="polite">
      {#if p}
        <p class="kicker"><span class="dot" aria-hidden="true"></span>Now playing</p>
        <h1>{prettyTitle(p.title)}</h1>
        <p class="meta">
          {#if p.playlist}Song {p.song} of {p.songs} · {p.playlist}{/if}
          {#if p.with_music}<span class="music">{p.playlist ? ' · ' : ''}♪ with music</span>{/if}
          {#if p.paused} · paused{/if}
        </p>
        <div class="bar" role="progressbar" aria-label="Song progress" aria-valuemin="0" aria-valuemax="100"
          aria-valuenow={Math.round((pos / Math.max(1, p.duration_ms)) * 100)}>
          <span style="width:{(pos / Math.max(1, p.duration_ms)) * 100}%"></span>
        </div>
        <p class="times"><span>{fmtSpan2(pos)}</span><span>{fmtSpan2(p.duration_ms)}</span></p>
        {#if p.next}
          <p class="next"><span class="muted">Up next</span> {prettyTitle(p.next)}</p>
        {/if}
      {:else if g.show_on}
        <p class="kicker"><span class="dot" aria-hidden="true"></span>Show time</p>
        <h1>The next song is about to start</h1>
        {#if g.show_on.until_ms}<p class="meta">Lights on until {fmtClock(g.show_on.until_ms, off)}</p>{/if}
      {:else}
        <p class="kicker">The lights are resting</p>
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
  .page { max-width: 560px; margin: 0 auto; padding: 0 1.1rem calc(2rem + env(safe-area-inset-bottom)); min-height: 100vh; }
  .center { text-align: center; padding-top: 3rem; }

  .string { position: relative; display: flex; justify-content: space-between; padding: 1.1rem .3rem 1.6rem; }
  .string svg { position: absolute; inset: .6rem 0 auto; width: 100%; height: 24px; }
  .string path { fill: none; stroke: var(--line); stroke-width: 1.5; vector-effect: non-scaling-stroke; }
  .bulb { position: relative; width: 14px; height: 20px; border-radius: 50% 50% 45% 45%; background: var(--c);
    opacity: .45; margin-top: calc(sin(var(--i) * 0.55) * 6px + 6px); transition: background .6s, opacity .6s; }
  .bulb::before { content: ''; position: absolute; top: -5px; left: 4px; width: 6px; height: 6px; border-radius: 1px; background: #2b3150; }
  .bulb.lit { opacity: 1; box-shadow: 0 0 14px 3px var(--c), 0 0 34px 6px color-mix(in srgb, var(--c) 35%, transparent);
    animation: twinkle 2.4s ease-in-out calc(var(--i) * -0.37s) infinite; }
  @keyframes twinkle { 50% { filter: brightness(1.25); } }
  @media (prefers-reduced-motion: reduce) { .bulb.lit { animation: none; } }

  .now { background: var(--panel); border-radius: var(--r-lg); padding: 1.3rem 1.25rem 1.2rem; margin-bottom: 1.25rem; }
  .kicker { margin: 0 0 .35rem; font-size: .8rem; text-transform: uppercase; letter-spacing: .09em; color: var(--muted); }
  .dot { display: inline-block; width: .55rem; height: .55rem; border-radius: 50%; background: var(--live);
    box-shadow: 0 0 8px var(--live); margin-right: .5rem; vertical-align: .05rem; }
  h1 { font: 700 clamp(1.7rem, 7.5vw, 2.4rem)/1.1 var(--display); margin: 0 0 .4rem; letter-spacing: -.015em; overflow-wrap: anywhere; }
  .meta { margin: 0 0 1rem; color: var(--bulb); }
  .music { color: var(--live); }
  .bar { height: 6px; border-radius: 3px; background: var(--raised); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--bulb); border-radius: 3px; transition: width .25s linear; }
  .times { display: flex; justify-content: space-between; margin: .35rem 0 0; font-size: .85rem; color: var(--muted); font-variant-numeric: tabular-nums; }
  .next { margin: 1rem 0 0; padding-top: .9rem; border-top: 1px solid var(--line); font-size: 1.05rem; }
  .next .muted { font-size: .8rem; text-transform: uppercase; letter-spacing: .09em; margin-right: .5rem; }

  .week h2 { font: 650 1.1rem var(--display); margin: 0 0 .7rem; }
  .axis { position: relative; height: 1rem; margin-left: 5.2rem; font-size: .72rem; color: var(--muted); }
  .axis span { position: absolute; transform: translateX(-50%); }
  ol { list-style: none; margin: 0; padding: 0; display: grid; gap: .55rem; }
  li { display: grid; grid-template-columns: 4.6rem 1fr; gap: .2rem .6rem; align-items: center; }
  .day { font-weight: 650; }
  li.today .day { color: var(--bulb); }
  .track { position: relative; height: 14px; border-radius: 7px; background: var(--panel); overflow: hidden; }
  .tick { position: absolute; top: 0; bottom: 0; width: 1px; background: var(--line); opacity: .6; }
  .show { position: absolute; top: 2px; bottom: 2px; border-radius: 5px; background: color-mix(in srgb, var(--bulb) 70%, var(--panel)); }
  .show.on { background: var(--bulb); box-shadow: 0 0 10px var(--bulb); }
  .nowline { position: absolute; top: 0; bottom: 0; width: 2px; background: var(--live); box-shadow: 0 0 6px var(--live); }
  .when { grid-column: 2; font-size: .82rem; color: var(--ink); }
  .foot { text-align: center; font-size: .8rem; margin-top: 1.75rem; }
</style>
