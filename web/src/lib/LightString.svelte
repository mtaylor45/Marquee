<script lang="ts">
  // The signature element: one glowing bulb per device, mirroring live output.
  import { live } from './live.svelte';
  let { devices = [] }: { devices: { id: string; name: string; tier: string }[] } = $props();

  function colorOf(id: string): string {
    const c = live.colors[id];
    if (!c || c.length === 0) return '#2a3050';
    return c[Math.floor(c.length / 2)];
  }
  function lit(hex: string) {
    const v = parseInt(hex.slice(1, 3), 16) + parseInt(hex.slice(3, 5), 16) + parseInt(hex.slice(5, 7), 16);
    return v > 60;
  }
</script>

<div class="string" aria-label="Live output">
  <svg class="wire" viewBox="0 0 100 10" preserveAspectRatio="none" aria-hidden="true">
    <path d="M0 2 Q50 12 100 2" />
  </svg>
  {#each devices as d, i (d.id)}
    {@const c = colorOf(d.id)}
    <div class="socket" style="--sag:{Math.sin((i + 0.5) / devices.length * Math.PI) * 14}px">
      <span class="bulb" class:lit={lit(c)} style="--c:{c}" title="{d.name}: {c}"></span>
      <span class="label">{d.name}</span>
    </div>
  {/each}
  {#if devices.length === 0}
    <p class="muted empty">No devices yet. Add them on the Devices page.</p>
  {/if}
</div>

<style>
  .string { position: relative; display: flex; justify-content: space-around; gap: .25rem; padding: .4rem 1rem 0; min-height: 92px; overflow-x: auto; }
  .wire { position: absolute; inset: 6px 0 auto; width: 100%; height: 34px; }
  .wire path { stroke: var(--line); stroke-width: .5; fill: none; vector-effect: non-scaling-stroke; }
  .socket { position: relative; display: flex; flex-direction: column; align-items: center; flex: 0 0 auto; width: 72px; transform: translateY(var(--sag)); }
  .socket::before { content: ''; width: 8px; height: 10px; background: #4a5480; border-radius: 2px; }
  .bulb {
    width: 22px; height: 32px; border-radius: 50% 50% 46% 46% / 60% 60% 40% 40%;
    background: color-mix(in srgb, var(--c) 80%, #3a4266); transition: background .08s linear, box-shadow .08s linear;
  }
  .bulb.lit { background: var(--c);
  }
  .bulb.lit { box-shadow: 0 0 14px 4px color-mix(in srgb, var(--c) 70%, transparent), 0 0 36px 10px color-mix(in srgb, var(--c) 30%, transparent); }
  .label { font-size: .72rem; color: var(--muted); margin-top: .35rem; max-width: 70px; text-align: center; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .empty { align-self: center; margin: 0; }
</style>
