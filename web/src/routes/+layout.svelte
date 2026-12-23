<script lang="ts">
  import '#lib/styles/lightwright.css';
  import '#lib/styles/marquee.css';
  import { onMount, untrack } from 'svelte';
  import { page } from '$app/state';
  import { api, fmtTime, setToken, token, whenUnauthorized } from '#lib/api';
  import { live } from '#lib/live.svelte';
  import { ui } from '#lib/ui.svelte';
  import Icon from '#lib/Icon.svelte';
  import Brand from '#lib/Brand.svelte';
  import Panel from '#lib/Panel.svelte';

  let { children } = $props();
  // The guest page stands alone: no navigation, controls or API token.
  const guest = $derived(page.url.pathname === '/guest' || page.url.pathname.startsWith('/guest/'));

  // Tabs are places (guide §7): everyday work first, one-time setup last.
  const tabs = [
    { href: '/', label: 'Show', icon: 'play-circle', also: [] as string[] },
    { href: '/sequences', label: 'Sequences', icon: 'film-strip', also: [] },
    { href: '/scenes', label: 'Scenes', icon: 'palette', also: [] },
    { href: '/schedule', label: 'Schedule', icon: 'calendar-dots', also: [] },
    { href: '/devices', label: 'Lights', icon: 'lightbulb', also: ['/calibrate'] },
  ];
  const path = $derived(page.url.pathname);
  const isCurrent = (t: { href: string; also: string[] }) =>
    path === t.href || (t.href !== '/' && path.startsWith(t.href)) || t.also.some((a) => path.startsWith(a));
  const inSettings = $derived(path.startsWith('/settings') || path.startsWith('/about'));

  let devices = $state<any[]>([]);
  let stopping = $state(false);
  let tokenInput = $state('');
  let tokenError = $state('');

  onMount(async () => {
    if (guest) return;
    whenUnauthorized(() => {
      if (ui.panel !== 'sign-in') ui.open('sign-in');
    });
    live.connect();
    if ('serviceWorker' in navigator && location.protocol === 'https:') navigator.serviceWorker.register('/sw.js');
    devices = (await api('/api/devices').catch(() => [])).filter((d: any) => d.config?.kind !== 'audio');
  });

  // Panels beside the page from 1200px need the page to make room.
  $effect(() => {
    document.body.classList.toggle('has-panel', !!ui.panel);
    document.body.classList.toggle('has-wide-panel', !!ui.panel && !!document.getElementById(ui.panel)?.classList.contains('wide'));
  });
  // A new page starts with no panel open.
  $effect(() => {
    void path;
    untrack(() => ui.close());
  });

  /** Stop: one tap, no confirmation, result where the person already is (guide §7). */
  async function stopAll() {
    stopping = true;
    try {
      const r = await api('/api/blackout', { method: 'POST' });
      ui.say(r.schedule_held ? 'All lights stopped. Schedule is paused.' : 'All lights stopped.', {
        tone: 'ok',
        action: r.schedule_held ? { label: 'Turn back on', run: resumeSchedule } : undefined,
        ms: r.schedule_held ? undefined : 6000,
      });
    } catch (e) {
      ui.say(`Couldn't stop the lights: ${(e as Error).message}. Try Stop again.`, { tone: 'error' });
    } finally {
      stopping = false;
    }
  }

  async function resumeSchedule() {
    try {
      await api('/api/schedule/resume', { method: 'POST' });
      ui.say('Schedule is back on. The next show starts at its usual time.', { tone: 'ok', ms: 6000 });
    } catch (e) {
      ui.say(`Couldn't turn the schedule back on: ${(e as Error).message}`, { tone: 'error' });
    }
  }

  async function signIn(ev: SubmitEvent) {
    ev.preventDefault();
    tokenError = '';
    const before = token();
    setToken(tokenInput.trim());
    try {
      await api('/api/devices');
      ui.close();
      location.reload();
    } catch (e) {
      setToken(before);
      tokenError = 'That token wasn’t accepted. Check MARQUEE_TOKEN on the server and try again.';
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape' && ui.panel) ui.close();
  }

  // The capsule's thumbnail shows what the lights are doing right now.
  const thumb = $derived(
    devices.slice(0, 8).map((d) => {
      const c = live.colors[d.id];
      return c && c.length ? c[Math.floor(c.length / 2)] : null;
    }),
  );
  const playing = $derived(live.state === 'playing');
</script>

<svelte:window onkeydown={onKey} />

{#if guest}
  {@render children()}
{:else}
  <main class="page" id="main">{@render children()}</main>

  <div class="edge-top" aria-hidden="true"></div>
  <div class="edge" aria-hidden="true"></div>

  <!-- Wide screens: sidebar. Placed directly under <body> so glass doesn't capture fixed children. -->
  <nav class="sidebar-nav sidebar glass-thick" aria-label="Sections">
    <a class="brand" href="/"><Brand /> Marquee</a>
    {#each tabs as t}
      <a href={t.href} aria-current={isCurrent(t) ? 'page' : undefined}><Icon name={t.icon} />{t.label}</a>
    {/each}
    <div class="sidebar-foot">
      <a href="/settings" aria-current={inSettings ? 'page' : undefined}><Icon name="gear" />Settings</a>
      <p class="conn" role="status">
        {#if live.connected}<span class="status status-live"><Icon name="check-circle" />Connected</span>
        {:else}<span class="status status-error"><Icon name="warning-circle" />Reconnecting…</span>{/if}
      </p>
    </div>
  </nav>

  <!-- Page actions (top right) and, on phones, the way to Settings. -->
  <div class="toolbar">
    {#if ui.actions}<div class="glass bar-group">{@render ui.actions()}</div>{/if}
    <div class="glass bar-group gear"><a class="icon-btn" href="/settings" aria-label="Settings" aria-current={inSettings ? 'page' : undefined}><Icon name="gear" /></a></div>
  </div>

  <button class="stop-btn stop-wide" onclick={stopAll} disabled={stopping} aria-label="Stop all lights and music"><Icon name="stop" /><span>Stop</span></button>

  <div class="dock">
    {#if playing}
      <a class="glass accessory" href="/" aria-label="Now playing: {live.sequence}. Open the Show page">
        <span class="thumb" aria-hidden="true">{#each thumb as c}<i style:background={c ?? 'transparent'}></i>{/each}</span>
        <span class="t">
          <b>{live.sequence}</b>
          <span class="num">{live.paused ? 'Paused · ' : ''}{fmtTime(live.position)} of {fmtTime(live.duration)}{live.mode === 'show' ? ' · with music' : ' · lights only'}</span>
        </span>
      </a>
    {/if}
    <nav class="glass tabbar" aria-label="Sections">
      {#each tabs as t}
        <a href={t.href} aria-current={isCurrent(t) ? 'page' : undefined}><Icon name={t.icon} /><span>{t.label}</span></a>
      {/each}
    </nav>
    <button class="stop-btn" onclick={stopAll} disabled={stopping} aria-label="Stop all lights and music"><Icon name="stop" /><span>Stop</span></button>
  </div>

  {#if ui.notice}
    <div class="banner-host" role="status" aria-live="polite">
      <div class="banner" class:error={ui.notice.tone === 'error'}>
        <span>{ui.notice.text}</span>
        {#if ui.notice.action}
          {@const a = ui.notice.action}
          <button class="btn" onclick={() => { ui.notice = null; a.run(); }}>{a.label}</button>
        {/if}
        <button class="icon-btn" onclick={() => (ui.notice = null)} aria-label="Dismiss"><Icon name="x" /></button>
      </div>
    </div>
  {/if}

  {#if !live.connected && live.everConnected}
    <div class="banner-host" role="status"><div class="banner error"><span>Can't reach Marquee. Retrying…</span></div></div>
  {/if}

  <div class="scrim" hidden={!ui.panel} onclick={() => ui.close()} aria-hidden="true"></div>

  <Panel id="sign-in" title="Sign in">
    <form class="stack" onsubmit={signIn}>
      <p class="help">This Marquee server needs an access token. It's the <code>MARQUEE_TOKEN</code> value set on the server.</p>
      <label class="label"><span>Access token</span><input class="input" type="password" bind:value={tokenInput} autocomplete="current-password" required /></label>
      {#if tokenError}<p class="err" role="alert">{tokenError}</p>{/if}
      <button class="btn btn-prominent">Sign in</button>
    </form>
  </Panel>
{/if}
