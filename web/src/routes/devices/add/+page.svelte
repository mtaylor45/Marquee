<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { api } from '#lib/api';
  import { addClick, snapM, slug, toPlacement, uniqueId, type P } from '#lib/placement';
  import Icon from '#lib/Icon.svelte';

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

<div class="page-head">
  <div class="stack-sm">
    <a class="btn btn-plain back" href="/devices"><Icon name="caret-left" />Lights</a>
    <h1 class="large-title">Add a light</h1>
  </div>
</div>
<ol class="steps" aria-label="Progress">
  {#each ['Ecosystem', 'Connect', 'Light', 'Placement', 'Check'] as label, i}
    <li class:current={step === i + 1} class:done={step > i + 1} aria-current={step === i + 1 ? 'step' : undefined}>
      {#if step > i + 1}<Icon name="check-circle" />{:else}<span class="n num">{i + 1}</span>{/if}<span>{label}</span>
    </li>
  {/each}
</ol>

{#if error}<p role="alert" class="status status-error"><Icon name="warning-circle" />{error}</p>{/if}
{#if busy}<p aria-live="polite" class="subhead muted">{busy}</p>{/if}

{#if step === 1}
  <p class="help">Where does the light live today? Pick the app or hub you use to control it.</p>
  <div class="grid-cards">
    {#each catalog.ecosystems as e (e.id)}
      <button class="card eco" disabled={e.status !== 'available'} onclick={() => chooseEcosystem(e)}>
        <span class="row"><span class="t"><b>{e.name}</b></span><Icon name="caret-right" /></span>
        {#if e.status !== 'available'}<span class="status"><Icon name="clock" />Coming later</span>
        {:else if e.connected}<span class="status status-live"><Icon name="check-circle" />Connected</span>
        {:else if e.fields.length}<span class="status"><Icon name="plug" />Needs connecting</span>
        {:else}<span class="status status-live"><Icon name="check-circle" />Ready</span>{/if}
        <span class="footnote muted">{e.help}</span>
      </button>
    {/each}
  </div>
{/if}

{#if step === 2 && eco}
  <form class="card step" onsubmit={connect}>
    <h2 class="title-2">Connect {eco.name}</h2>
    <p class="subhead">{eco.help}</p>
    {#each eco.fields as f}
      <label>{f.label}
        <input class="input" type={f.type === 'secret' ? 'password' : 'text'} bind:value={fields[f.key]} required={f.required} placeholder={f.placeholder ?? ''} autocomplete="off" />
      </label>
    {/each}
    <div class="nav"><button class="btn" type="button" onclick={() => (step = 1)}>Back</button><button class="btn btn-prominent" disabled={!!busy}>Connect</button></div>
  </form>
{/if}

{#if step === 3 && eco}
  <section class="card step">
    <h2 class="title-2">Choose the light</h2>
    {#if eco.discovery}
      <div class="actions"><button class="btn btn-sm" onclick={discover} disabled={!!busy}><Icon name="magnifying-glass" />Search again</button>
        {#if eco.fields.length}<button class="btn btn-sm" onclick={() => (step = 2)}>Change connection</button>{/if}</div>
      {#if candidates && candidates.length === 0}<p class="help">Nothing found. Check the light is powered and on the same network (for Govee, LAN Control must be on), or add it by hand below.</p>{/if}
      {#if candidates?.length}
        <ul class="list cands">
          {#each candidates as c}
            {@const sel = address === c.address && JSON.stringify(extra.channel) === JSON.stringify(c.config.channel)}
            <li>
              <button class="row-link" aria-pressed={sel} disabled={c.added} onclick={() => pickCandidate(c)}>
                <Icon name="lightbulb" />
                <span class="t"><b>{c.name}</b><span>{c.reported} · {c.address}</span></span>
                {#if c.added}<span class="footnote muted">Already added</span>{:else if sel}<span class="status status-live"><Icon name="check-circle" />Chosen</span>{/if}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
    <div><button class="btn btn-plain" onclick={manual}><Icon name="plus" />Add one by hand</button></div>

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
        <label>Name <input class="input" bind:value={name} required /></label>
        <label>Id <input class="input" bind:value={id} oninput={() => (idTouched = true)} pattern="[A-Za-z0-9_-]+" /></label>
        <label>Address <input class="input" bind:value={address} placeholder={eco.id === 'home-assistant' ? 'light.porch' : 'IP address'} /></label>
        {#if model?.cells.configurable}
          <label>{model.cells.label} <input class="input" type="number" min={model.cells.min} max={model.cells.max} bind:value={cells} /></label>
        {/if}
      </div>
      {#if model}
        <div class="stack-sm">
          {#if model.support.level === 'official'}<p class="status status-live"><Icon name="check-circle" />Supported by the maker’s published API</p>
          {:else if model.support.level === 'community'}<p class="status"><Icon name="info" />Works per community projects; not confirmed by the maker</p>
          {:else}<p class="status status-error"><Icon name="warning-circle" />Not confirmed yet; Marquee will help you test it</p>{/if}
          {#if model.support.notes}<p class="help">{model.support.notes}</p>{/if}
        </div>
      {/if}
      <div class="nav"><button class="btn" onclick={() => (step = 1)}>Back</button><button class="btn btn-prominent" disabled={!name || !id} onclick={() => (step = 4)}>Next: placement</button></div>
    {/if}
  </section>
{/if}

{#if step === 4 && model}
  <section class="card step">
    <h2 class="title-2">Where is it?</h2>
    <p class="help">The front of the house, 30 m wide and 10 m tall. {geometry === 'point' ? 'Click where the light is.' : geometry === 'line' ? 'Click where the run starts, then where it ends.' : 'Click each corner along the run, in order.'}</p>
    <div class="row fields">
      <label>Shape <select bind:value={geometry} onchange={() => (pts = [])}><option value="point">A single spot</option><option value="line">A straight run</option><option value="polyline">A run with corners</option></select></label>
      <label>Distance from the house (m) <input class="input" type="number" step="0.5" bind:value={depth} /></label>
      {#if geometry !== 'point'}<label>Render points <input class="input" type="number" min="1" bind:value={nodes} placeholder={String(cells ?? '')} /></label>{/if}
      <button class="btn" onclick={() => (pts = [])}><Icon name="arrow-counter-clockwise" />Clear</button>
    </div>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <svg viewBox="0 0 600 200" class="yard" role="img" aria-label="Front of the house; click to place" onclick={click}>
      {#each Array.from({ length: 31 }) as _, i}<line x1={sx(i)} x2={sx(i)} y1="0" y2="200" class="grid-l" class:major={i % 5 === 0} />{/each}
      {#each Array.from({ length: 11 }) as _, i}<line x1="0" x2="600" y1={sy(i)} y2={sy(i)} class="grid-l" class:major={i % 5 === 0} />{/each}
      {#each layout.fixtures as f}{#each f.nodes as n}<circle cx={sx(n.x)} cy={sy(n.y)} r="2" class="other" />{/each}{/each}
      {#if pts.length > 1}<polyline points={pts.map((p) => `${sx(p.x)},${sy(p.y)}`).join(' ')} class="new-line" />{/if}
      {#each pts as p}<circle cx={sx(p.x)} cy={sy(p.y)} r="6" class="new" />{/each}
    </svg>
    <p class="footnote muted num">{pts.map((p) => `(${p.x}, ${p.y})`).join(' → ') || 'Nothing placed yet.'}</p>
    <div class="nav"><button class="btn" onclick={() => (step = 3)}>Back</button><button class="btn btn-prominent" disabled={!placement || !!busy} onclick={add}>Add {name}</button></div>
  </section>
{/if}

{#if step === 5 && added}
  <section class="card step">
    <p class="status status-live"><Icon name="check-circle" />Added</p>
    <h2 class="title-2">{added.name} is added</h2>
    {#if probeMode}
      <p>This model may or may not support “{probeMode}” mode, which decides how much detail it can show. Send a test and watch the light.</p>
      <div class="nav"><button class="btn btn-prominent" onclick={() => probe(probeMode!)}><Icon name="lightning" />Send test</button></div>
      {#if probeMsg}
        <p aria-live="polite">{probeMsg}</p>
        <div class="actions">
          <button class="btn" onclick={() => keepMode(probeMode!)}>It looked right, keep it</button>
          <button class="btn" onclick={() => nextMode(probeMode!)}>It didn't, try the next mode</button>
        </div>
      {/if}
    {:else}
      <p>Ready for shows. Calibrate it so it lands on the beat.</p>
      <div class="actions"><a class="btn btn-prominent" href="/devices">Done</a><a class="btn" href="/calibrate">Calibrate</a><a class="btn" href="/devices/add" onclick={() => location.reload()}>Add another</a></div>
    {/if}
  </section>
{/if}

<style>
  .back { justify-self: start; margin-left: -8px; min-height: 36px; }
  .steps { display: flex; gap: 6px; flex-wrap: wrap; }
  .steps li { display: inline-flex; align-items: center; gap: 6px; min-height: 32px; padding: 0 12px 0 6px; border-radius: var(--radius-pill); background: var(--surface); color: var(--ink-2); font-size: .875rem; font-weight: 600; }
  .steps li .n { display: grid; place-items: center; width: 22px; height: 22px; border-radius: 50%; background: var(--surface-3); color: var(--ink); font-size: .75rem; }
  .steps li.current { background: var(--ink); color: var(--ground); }
  .steps li.current .n { background: var(--ground); color: var(--ink); }
  .steps li.done { color: var(--live); }
  .eco { display: grid; gap: 8px; text-align: left; border: 0; color: var(--ink); cursor: pointer; align-content: start; }
  .eco:disabled { opacity: .55; cursor: not-allowed; }
  .eco:not(:disabled):hover { background: var(--surface-2); }
  .step { display: grid; gap: 16px; max-width: 860px; }
  .step label, .grid label { display: grid; gap: 6px; color: var(--ink-2); font-size: .9375rem; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 220px), 1fr)); gap: 12px; }
  .grid input, .grid select { width: 100%; min-width: 0; }
  .fields { flex-wrap: wrap; align-items: end; }
  .nav { display: flex; gap: 8px; flex-wrap: wrap; justify-content: flex-end; }
  .cands { background: var(--surface-2); max-height: 320px; overflow: auto; }
  .cands .row-link:disabled { opacity: .55; cursor: default; }
  /* Placement map: the stage, with the new light in the tint. */
  .yard { width: 100%; background: var(--stage); border-radius: var(--radius-inner); cursor: crosshair; touch-action: manipulation; }
  .grid-l { stroke: rgba(255, 255, 255, .07); stroke-width: 1; }
  .grid-l.major { stroke: rgba(255, 255, 255, .18); }
  .other { fill: var(--on-stage); opacity: .5; }
  .new { fill: var(--tint-fill); }
  .new-line { stroke: var(--tint-fill); stroke-width: 3; fill: none; }
</style>
