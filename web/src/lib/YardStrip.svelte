<script lang="ts">
  // The content, first: what every light is showing right now, on the stage.
  // One group per device; multi-segment lights show each segment. A light
  // Marquee hasn't sent anything to yet is drawn as an outline (unknown),
  // never as a guessed colour (guide §2 rule 6).
  import { live } from './live.svelte';

  let { devices = [] }: { devices: { id: string; name: string }[] } = $props();

  const MAX_CELLS = 16;
  function cells(id: string): (string | null)[] {
    const c = live.colors[id];
    if (!c || c.length === 0) return [null];
    if (c.length <= MAX_CELLS) return c;
    return Array.from({ length: MAX_CELLS }, (_, i) => c[Math.floor(((i + 0.5) * c.length) / MAX_CELLS)]);
  }
  const lit = (hex: string | null) => {
    if (!hex) return false;
    const v = parseInt(hex.slice(1, 3), 16) + parseInt(hex.slice(3, 5), 16) + parseInt(hex.slice(5, 7), 16);
    return v > 24;
  };
  const anyLit = $derived(devices.some((d) => cells(d.id).some(lit)));
  const known = $derived(devices.some((d) => (live.colors[d.id]?.length ?? 0) > 0));
  const summary = $derived(
    devices.length === 0 ? 'No lights yet' : !known ? 'Waiting for the first show' : anyLit ? 'Live' : 'All lights off',
  );
</script>

<section class="yard stage" aria-labelledby="yard-h">
  <div class="yard-head">
    <h2 id="yard-h" class="headline">Your lights</h2>
    <span class="caption yard-state" role="status">{summary}</span>
  </div>
  {#if devices.length === 0}
    <p class="subhead yard-empty">Add your lights on the <a href="/devices">Lights</a> tab and they'll appear here, live.</p>
  {:else}
    <div class="yard-strip" aria-hidden="true">
      {#each devices as d (d.id)}
        {@const cs = cells(d.id)}
        <span class="dev" style:flex-grow={Math.max(1, Math.min(cs.length, 8))}>
          {#each cs as c}<i class:off={!lit(c)} style:background={lit(c) ? c : null}></i>{/each}
        </span>
      {/each}
    </div>
    <ul class="yard-names">
      {#each devices as d (d.id)}
        {@const cs = cells(d.id)}
        <li style:flex-grow={Math.max(1, Math.min(cs.length, 8))} title={d.name}>{d.name}</li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .yard { padding: 16px; display: grid; gap: 12px; }
  .yard-head { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; min-width: 0; }
  .yard-state { color: var(--on-stage); opacity: .85; }
  .yard-empty { color: var(--on-stage); }
  .yard-empty a { color: var(--on-stage); }
  .yard-strip { display: flex; gap: 6px; height: 64px; align-items: stretch; overflow: hidden; }
  .dev { flex: 1 1 0; min-width: 0; display: flex; gap: 2px; }
  .dev i { flex: 1 1 0; min-width: 0; border-radius: 4px; }
  .dev i.off { margin: 22px 0; box-shadow: inset 0 0 0 1px rgba(255, 255, 255, .26); }
  .yard-names { display: flex; gap: 6px; overflow: hidden; }
  .yard-names li { flex: 1 1 0; min-width: 0; font-size: .75rem; line-height: 1rem; font-weight: 500; color: var(--on-stage); opacity: .8; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  @media (max-width: 599px) { .yard-names { display: none; } }
</style>
