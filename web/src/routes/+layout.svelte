<script lang="ts">
  import '../app.css';
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { api, fmtTime } from '#lib/api';
  import { live } from '#lib/live.svelte';
  import LightString from '#lib/LightString.svelte';

  let { children } = $props();
  let devices = $state<any[]>([]);
  // The guest page stands alone: no header, navigation, controls or API token.
  const guest = $derived(page.url.pathname === '/guest' || page.url.pathname.startsWith('/guest/'));

  // Everyday work first (play, make sequences, schedule), then one-time setup.
  const nav = [
    ['/', 'Show'],
    ['/sequences', 'Sequences'],
    ['/scenes', 'Scenes'],
    ['/schedule', 'Schedule'],
    ['/devices', 'Devices'],
    ['/calibrate', 'Calibrate'],
    ['/settings', 'Settings'],
    ['/about', 'About'],
  ];

  onMount(async () => {
    if (guest) return;
    live.connect();
    if ('serviceWorker' in navigator && location.protocol === 'https:') navigator.serviceWorker.register('/sw.js');
    devices = (await api('/api/devices').catch(() => [])).filter((d: any) => d.config?.kind !== 'audio');
  });

  async function blackout() {
    await api('/api/blackout', { method: 'POST' });
  }
</script>

{#if guest}
  {@render children()}
{:else}
<header>
  <div class="bar">
    <a class="brand" href="/">Marquee</a>
    <nav>
      {#each nav as [href, label]}
        <a {href} aria-current={page.url.pathname === href || (href !== '/' && page.url.pathname.startsWith(href)) ? 'page' : undefined}>{label}</a>
      {/each}
    </nav>
    <div class="now">
      <span class="dot" class:on={live.connected} title={live.connected ? 'Connected' : 'Reconnecting'}></span>
      {#if live.state === 'playing'}
        <span>{live.sequence} · {fmtTime(live.position)}{live.paused ? ' (paused)' : ''}</span>
      {:else}
        <span class="muted">Idle</span>
      {/if}
      <button class="stop" onclick={blackout} aria-label="Blackout all lights">Blackout</button>
    </div>
  </div>
  <LightString {devices} />
</header>

<main>{@render children()}</main>
{/if}

<style>
  header { position: sticky; top: 0; z-index: 10; background: linear-gradient(var(--sky) 80%, transparent); }
  .bar { display: flex; align-items: center; gap: 1rem; padding: .6rem 1rem; flex-wrap: wrap; }
  .brand { font: 700 1.35rem/1 var(--display); color: var(--bulb); text-decoration: none; letter-spacing: -0.02em; }
  nav { display: flex; gap: .2rem; flex-wrap: wrap; flex: 1; }
  nav a { color: var(--muted); text-decoration: none; padding: .45rem .7rem; border-radius: var(--r-sm); }
  nav a[aria-current='page'] { color: var(--ink); background: var(--panel); }
  .now { display: flex; align-items: center; gap: .6rem; }
  .dot { width: 10px; height: 10px; border-radius: 50%; background: var(--danger); }
  .dot.on { background: var(--live); }
  main { padding: 1rem; max-width: 1200px; margin: 0 auto; }
  @media (max-width: 640px) { .bar { gap: .5rem; } nav { order: 3; flex-basis: 100%; overflow-x: auto; flex-wrap: nowrap; } }
</style>
