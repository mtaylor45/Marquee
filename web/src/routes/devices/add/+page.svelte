<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import { addClick, snapM, slug, toPlacement, uniqueId, type P } from '$lib/placement';

  let catalog = $state<any>({ ecosystems: [], models: [] });
  let layout = $state<any>({ fixtures: [] });
  let deviceIds = $state<string[]>([]);
  let step = $state(1);
  let eco = $state<any>(null);
  let fields = $state<Record<string, string>>({});
  let busy = $state('');
  let error = $state('');
  let candidates = $state<any[] | null>(null);

  // Device being added
  let modelId = $state('');
  let mode = $state('');
  let name = $state('');
  let id = $state('');
  let idTouched = $state(false);
  let address = $state('');
  let extra = $state<Record<string, any>>({});
  let cells = $state<number | null>(null);
  let nodes = $state<number | null>(null);
  let geometry = $state<'point' | 'line' | 'polyline'>('point');
  let pts = $state<P[]>([]);
  let depth = $state(0);
  let added = $state<any>(null);
  let probeMode = $state<string | null>(null);
  let probeMsg = $state('');

  const models = $derived(catalog.models.filter((m: any) => m.ecosystem === eco?.id));
  const model = $derived(models.find((m: any) => m.id === modelId));
  const placement = $derived(toPlacement(geometry, pts.map((p) => ({ ...p, z: depth }))));

  onMount(load);
  async function load() {
    [catalog, layout] = await Promise.all([api('/api/catalog'), api('/api/layout')]);
    deviceIds = (await api('/api/devices')).map((d: any) => d.id);
  }

  function chooseEcosystem(e: any) {
    if (e.status !== 'available') return;
    eco = e;
    error = '';
    candidates = null;
    fields = Object.fromEntries(e.fields.map((f: any) => [f.key, '']));
    step = e.fields.length && !e.connected ? 2 : 3;
    if (step === 3 && e.discovery) discover();
  }

  async function connect(ev: SubmitEvent) {
    ev.preventDefault();
    busy = eco.pairing ? 'Waiting for the bridge…' : 'Connecting…';
    error = '';
    try {
      await api(`/api/ecosystems/${eco.id}/connect`, { method: 'POST', json: fields });
      await load();
      eco = catalog.ecosystems.find((e: any) => e.id === eco.id);
      step = 3;
      if (eco.discovery) await discover();
    } catch (e) { error = (e as Error).message; }
    busy = '';
  }

  async function discover() {
    busy = 'Looking for devices…';
    error = '';
    try { candidates = (await api(`/api/ecosystems/${eco.id}/discover`)).candidates; }
    catch (e) { error = (e as Error).message; candidates = []; }
    busy = '';
  }

  function pickModel(mid: string) {
    modelId = mid;
    const m = catalog.models.find((x: any) => x.id === mid);
    if (!m) return;
    mode = m.modes[0].mode;
    if (cells === null || !m.cells.configurable) cells = m.cells.default;
    geometry = m.placement.geometry;
    pts = [];
  }

  function pickCandidate(c: any) {
    name = c.name;
    address = c.address;
    extra = { ...c.config, ...(c.reference ? { reference: c.reference } : {}) };
    cells = c.cells ?? null;
    pickModel(c.suggested_model ?? models[0]?.id);
    if (!idTouched) id = uniqueId(slug(name), deviceIds);
  }

  function manual() {
    name = ''; address = ''; extra = {}; cells = null;
    pickModel(models[0]?.id);
  }

  $effect(() => { if (!idTouched && name) id = uniqueId(slug(name), deviceIds); });

  // Front view of the house: x across (0–30 m), y height (0–10 m).
  const W = 30, H = 10;
  function click(ev: MouseEvent) {
    const svg = ev.currentTarget as SVGSVGElement;
    const r = svg.getBoundingClientRect();
    const p = { x: snapM(((ev.clientX - r.left) / r.width) * W), y: snapM(H - ((ev.clientY - r.top) / r.height) * H) };
    pts = addClick(geometry, pts, p);
  }
  const sx = (x: number) => (x / W) * 600;
  const sy = (y: number) => 200 - (y / H) * 200;

  async function add() {
    error = '';
    busy = 'Adding…';
    try {
      added = (await api('/api/devices/add', { method: 'POST', json: { id, name, model: modelId, mode, address, cells, nodes, placement, config: extra } })).device;
      step = 5;
      probeMode = model.modes.find((m: any) => m.needs_probe)?.mode ?? null;
    } catch (e) { error = (e as Error).message; }
    busy = '';
  }

  async function probe(m: string) {
    probeMsg = '';
    try {
      const r = await api(`/api/devices/${added.id}/probe`, { method: 'POST', json: { mode: m } });
      probeMsg = `Sent a test in "${m}" mode. Expect: ${r.expect}.`;
    } catch (e) { probeMsg = `Couldn't send: ${(e as Error).message}`; }
  }
  async function keepMode(m: string) {
    await api(`/api/devices/${added.id}`, { method: 'PATCH', json: { mode: m } });
    goto('/devices');
  }
  function nextMode(m: string) {
    const i = model.modes.findIndex((x: any) => x.mode === m);
    probeMode = model.modes[i + 1]?.mode ?? null;
    probeMsg = '';
  }
</script>

<h1>Add a device</h1>
<ol class="steps" aria-label="Progress">
  {#each ['Ecosystem', 'Connect', 'Device', 'Placement', 'Check'] as label, i}
    <li class:current={step === i + 1} class:done={step > i + 1}>{label}</li>
  {/each}
</ol>

{#if error}<p role="alert" class="err">{error}</p>{/if}
{#if busy}<p aria-live="polite" class="muted">{busy}</p>{/if}

{#if step === 1}
  <p class="muted">Where does the light live today? Pick the app or hub you use to control it.</p>
  <div class="ecos">
    {#each catalog.ecosystems as e (e.id)}
      <button class="eco" class:planned={e.status !== 'available'} disabled={e.status !== 'available'} onclick={() => chooseEcosystem(e)}>
        <strong>{e.name}</strong>
        <span class="state">{e.status !== 'available' ? 'Coming later' : e.connected ? 'Connected' : e.fields.length ? 'Needs connecting' : 'Ready'}</span>
        <span class="help">{e.help}</span>
      </button>
    {/each}
  </div>
{/if}

{#if step === 2 && eco}
  <form class="panel" onsubmit={connect}>
    <h2>Connect {eco.name}</h2>
    <p>{eco.help}</p>
    {#each eco.fields as f}
      <label>{f.label}
        <input type={f.type === 'secret' ? 'password' : 'text'} bind:value={fields[f.key]} required={f.required} placeholder={f.placeholder ?? ''} autocomplete="off" />
      </label>
    {/each}
    <div class="row"><button type="button" onclick={() => (step = 1)}>Back</button><button class="primary" disabled={!!busy}>Connect</button></div>
  </form>
{/if}

{#if step === 3 && eco}
  <section class="panel">
    <h2>Choose the device</h2>
    {#if eco.discovery}
      <div class="row"><button onclick={discover} disabled={!!busy}>Search again</button>
        {#if eco.fields.length}<button onclick={() => (step = 2)}>Change connection</button>{/if}</div>
      {#if candidates && candidates.length === 0}<p class="muted">Nothing found. Check the device is powered and on the same network (for Govee, LAN Control must be on), or add it by hand below.</p>{/if}
      {#if candidates?.length}
        <ul class="cands">
          {#each candidates as c}
            <li>
              <button class="cand" class:sel={address === c.address && JSON.stringify(extra.channel) === JSON.stringify(c.config.channel)} disabled={c.added} onclick={() => pickCandidate(c)}>
                <strong>{c.name}</strong> <span class="muted">{c.reported} · {c.address}</span>
                {#if c.added}<span class="tag">Already added</span>{/if}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
    <button class="link" onclick={manual}>Add one by hand</button>

    {#if modelId}
      <div class="grid">
        <label>Model
          <select value={modelId} onchange={(e) => pickModel((e.target as HTMLSelectElement).value)}>
            {#each models as m}<option value={m.id}>{m.make} {m.model} {m.name}</option>{/each}
          </select>
        </label>
        {#if model?.modes.length > 1}
          <label>How to drive it
            <select bind:value={mode}>{#each model.modes as m}<option value={m.mode}>{m.mode} ({m.tier})</option>{/each}</select>
          </label>
        {/if}
        <label>Name <input bind:value={name} required /></label>
        <label>Id <input bind:value={id} oninput={() => (idTouched = true)} pattern="[A-Za-z0-9_-]+" /></label>
        <label>Address <input bind:value={address} placeholder={eco.id === 'home-assistant' ? 'light.porch' : 'IP address'} /></label>
        {#if model?.cells.configurable}
          <label>{model.cells.label} <input type="number" min={model.cells.min} max={model.cells.max} bind:value={cells} /></label>
        {/if}
      </div>
      {#if model}
        <p class="support {model.support.level}">
          {model.support.level === 'official' ? 'Supported by the maker’s published API.' : model.support.level === 'community' ? 'Works per community projects; not confirmed by the maker.' : 'Not confirmed yet; Marquee will help you test it.'}
          {model.support.notes}
        </p>
      {/if}
      <div class="row"><button onclick={() => (step = 1)}>Back</button><button class="primary" disabled={!name || !id} onclick={() => (step = 4)}>Next: placement</button></div>
    {/if}
  </section>
{/if}

{#if step === 4 && model}
  <section class="panel">
    <h2>Where is it?</h2>
    <p class="muted">The front of the house, 30 m wide and 10 m tall. {geometry === 'point' ? 'Click where the light is.' : geometry === 'line' ? 'Click where the run starts, then where it ends.' : 'Click each corner along the run, in order.'}</p>
    <div class="row">
      <label>Shape <select bind:value={geometry} onchange={() => (pts = [])}><option value="point">A single spot</option><option value="line">A straight run</option><option value="polyline">A run with corners</option></select></label>
      <label>Distance from the house (m) <input type="number" step="0.5" bind:value={depth} /></label>
      {#if geometry !== 'point'}<label>Render points <input type="number" min="1" bind:value={nodes} placeholder={String(cells ?? '')} /></label>{/if}
      <button onclick={() => (pts = [])}>Clear</button>
    </div>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <svg viewBox="0 0 600 200" class="yard" role="img" aria-label="Front of the house; click to place" onclick={click}>
      {#each Array.from({ length: 31 }) as _, i}<line x1={sx(i)} x2={sx(i)} y1="0" y2="200" class="grid-l" class:major={i % 5 === 0} />{/each}
      {#each Array.from({ length: 11 }) as _, i}<line x1="0" x2="600" y1={sy(i)} y2={sy(i)} class="grid-l" class:major={i % 5 === 0} />{/each}
      {#each layout.fixtures as f}{#each f.nodes as n}<circle cx={sx(n.x)} cy={sy(n.y)} r="2" class="other" />{/each}{/each}
      {#if pts.length > 1}<polyline points={pts.map((p) => `${sx(p.x)},${sy(p.y)}`).join(' ')} class="new-line" />{/if}
      {#each pts as p}<circle cx={sx(p.x)} cy={sy(p.y)} r="6" class="new" />{/each}
    </svg>
    <p class="muted">{pts.map((p) => `(${p.x}, ${p.y})`).join(' → ') || 'Nothing placed yet.'}</p>
    <div class="row"><button onclick={() => (step = 3)}>Back</button><button class="primary" disabled={!placement || !!busy} onclick={add}>Add {name}</button></div>
  </section>
{/if}

{#if step === 5 && added}
  <section class="panel">
    <h2>{added.name} is added</h2>
    {#if probeMode}
      <p>This model may or may not support “{probeMode}” mode, which decides how much detail it can show. Send a test and watch the light.</p>
      <div class="row"><button class="primary" onclick={() => probe(probeMode!)}>Send test</button></div>
      {#if probeMsg}
        <p aria-live="polite">{probeMsg}</p>
        <div class="row">
          <button onclick={() => keepMode(probeMode!)}>It looked right, keep it</button>
          <button onclick={() => nextMode(probeMode!)}>It didn't, try the next mode</button>
        </div>
      {/if}
    {:else}
      <p>Ready for shows. Calibrate it so it lands on the beat.</p>
      <div class="row"><a href="/calibrate">Calibrate</a><a href="/devices/add" onclick={() => location.reload()}>Add another</a><a href="/devices">Done</a></div>
    {/if}
  </section>
{/if}

<style>
  .steps { display: flex; gap: .5rem; list-style: none; padding: 0; margin: 0 0 1.25rem; flex-wrap: wrap; }
  .steps li { color: var(--muted); padding: .2rem .6rem; border-radius: 999px; border: 1px solid var(--line); font-size: .85rem; }
  .steps li.current { color: #241a00; background: var(--bulb); border-color: var(--bulb); font-weight: 700; }
  .steps li.done { color: var(--ink); }
  .ecos { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: .75rem; }
  .eco { display: grid; gap: .3rem; text-align: left; padding: 1rem; background: var(--panel); border-radius: var(--r-lg); align-content: start; }
  .eco.planned { opacity: .55; cursor: not-allowed; }
  .eco .state { color: var(--live); font-size: .85rem; }
  .eco.planned .state { color: var(--muted); }
  .eco .help { color: var(--muted); font-size: .85rem; }
  .panel { background: var(--panel); border-radius: var(--r-lg); padding: 1.25rem; display: grid; gap: .9rem; max-width: 900px; }
  .panel label, .grid label { display: grid; gap: .3rem; color: var(--muted); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: .75rem; }
  .grid input, .grid select { width: 100%; min-width: 0; }
  .row { display: flex; gap: .5rem; flex-wrap: wrap; align-items: end; }
  .row a { padding: .55rem .9rem; }
  .cands { list-style: none; padding: 0; margin: 0; display: grid; gap: .35rem; max-height: 320px; overflow: auto; }
  .cand { width: 100%; text-align: left; display: flex; gap: .6rem; align-items: center; flex-wrap: wrap; }
  .cand.sel { border-color: var(--bulb); }
  .tag { font-size: .75rem; color: var(--muted); border: 1px solid var(--line); border-radius: 999px; padding: .1rem .5rem; }
  .link { background: none; border: none; color: var(--bulb); text-decoration: underline; justify-self: start; padding-left: 0; }
  .support { border-left: 3px solid var(--line); padding-left: .75rem; color: var(--muted); }
  .support.official { border-color: var(--live); }
  .support.community { border-color: var(--bulb); }
  .support.unverified { border-color: var(--danger); }
  .yard { width: 100%; background: var(--sky); border-radius: var(--r-sm); cursor: crosshair; touch-action: manipulation; }
  .grid-l { stroke: #232a48; stroke-width: 1; }
  .grid-l.major { stroke: var(--line); }
  .other { fill: var(--muted); opacity: .6; }
  .new { fill: var(--bulb); }
  .new-line { stroke: var(--bulb); stroke-width: 3; fill: none; }
  .err { color: var(--danger); }
</style>
