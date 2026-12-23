<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '#lib/api';
  import { live } from '#lib/live.svelte';
  import Icon from '#lib/Icon.svelte';
  import Panel from '#lib/Panel.svelte';
  import { ui, useActions } from '#lib/ui.svelte';

  useActions(() => toolbar);
  // The light whose details panel is open.
  let openId = $state<string | null>(null);
  const opened = $derived(devices.find((d) => d.id === openId));
  function details(d: any, ev: Event) {
    openId = d.id;
    editing = null;
    ui.open('light-detail', ev.currentTarget);
  }
  // A light's live colours, or null where Marquee hasn't sent it anything yet.
  function cells(id: string): (string | null)[] {
    const c = live.colors[id];
    if (!c?.length) return [null];
    const n = Math.min(c.length, 24);
    return Array.from({ length: n }, (_, i) => c[Math.floor(((i + 0.5) * c.length) / n)]);
  }
  const lit = (h: string | null) => !!h && parseInt(h.slice(1, 3), 16) + parseInt(h.slice(3, 5), 16) + parseInt(h.slice(5, 7), 16) > 24;

  let devices = $state<any[]>([]);
  let catalog = $state<any>({ models: [] });
  let msg = $state('');

  onMount(load);
  async function load() {
    [devices, catalog] = await Promise.all([api('/api/devices').catch(() => []), api('/api/catalog').catch(() => ({ models: [] }))]);
  }
  const modelOf = (d: any) => catalog.models.find((m: any) => m.id === d.config?.catalog_model);

  async function test(id: string) {
    try { const r = await api(`/api/devices/${encodeURIComponent(id)}/probe`, { method: 'POST', json: {} }); msg = `Sent a test to ${id}. Expect: ${r.expect}.`; }
    catch (e) { msg = `${id}: ${(e as Error).message}`; }
  }
  async function patch(id: string, body: object) {
    try { await api(`/api/devices/${encodeURIComponent(id)}`, { method: 'PATCH', json: body }); await load(); }
    catch (e) { msg = `${id}: ${(e as Error).message}`; }
  }
  let editing = $state<string | null>(null);
  let draft = $state({ name: '', address: '' });
  function startEdit(d: any) { editing = d.id; draft = { name: d.name, address: d.address === 'discover' ? '' : d.address ?? '' }; }
  async function saveEdit(ev: SubmitEvent, d: any) {
    ev.preventDefault();
    const body: Record<string, string> = {};
    if (draft.name.trim() && draft.name.trim() !== d.name) body.name = draft.name.trim();
    if (d.address !== 'discover' && draft.address.trim() && draft.address.trim() !== d.address) body.address = draft.address.trim();
    if (Object.keys(body).length) { await patch(d.id, body); msg = `Saved ${body.name ?? d.name}.`; }
    editing = null;
  }

  async function remove(d: any) {
    if (!confirm(`Remove ${d.name}? Its place in the layout goes too; effects that targeted it stop doing anything.`)) return;
    await api(`/api/devices/${encodeURIComponent(d.id)}`, { method: 'DELETE' });
    msg = `Removed ${d.name}.`;
    ui.close();
    await load();
  }
  async function resolve(eco: string) {
    try { const r = await api(`/api/ecosystems/${eco}/resolve`, { method: 'POST' }); msg = r.assigned.length ? `Found addresses for ${r.assigned.map((a: any) => a[0]).join(', ')}.` : 'No new matches found.'; await load(); }
    catch (e) { msg = (e as Error).message; }
  }
  const waiting = $derived(devices.filter((d) => d.address === 'discover'));
  const waitingEcos = $derived([...new Set(waiting.map((d) => d.config?.connection).filter(Boolean))] as string[]);
  const ecoName = (id: string) => catalog.ecosystems?.find((e: any) => e.id === id)?.name ?? id;
</script>

{#snippet toolbar()}
  <a class="btn" href="/calibrate"><Icon name="clock" />Calibrate</a>
  <a class="btn" href="/devices/add"><Icon name="plus" />Add</a>
{/snippet}

<div class="page-head"><h1 class="large-title">Lights</h1></div>
<p class="help">Each light gets a tier from how fast it can really change (T0 fastest, T4 on and off only). Effects are fitted to what each light can show, and calibration replaces the starting delays with measured ones.</p>

{#if waiting.length}
  <div class="card stack-sm" role="status">
    <p class="status"><Icon name="wifi-high" />{waiting.length} light{waiting.length > 1 ? 's are' : ' is'} waiting to be found on the network</p>
    <p class="subhead muted">{waiting.map((d) => d.name).join(', ')}</p>
    <div class="actions">{#each waitingEcos as e}<button class="btn btn-sm" onclick={() => resolve(e)}>Find {ecoName(e)} lights</button>{/each}</div>
  </div>
{/if}
{#if msg}<p class="callout" aria-live="polite">{msg}</p>{/if}

{#if devices.length === 0}
  <div class="card stack">
    <p class="empty">No lights yet. Connect an ecosystem (Govee, Hue, WLED, Lutron, Home Assistant and more), pick the model and where it is.</p>
    <div><a class="btn btn-prominent" href="/devices/add"><Icon name="plus" />Add your first light</a></div>
  </div>
{:else}
  <ul class="grid-cards">
    {#each devices as d (d.id)}
      {@const m = modelOf(d)}
      {@const cs = cells(d.id)}
      <li class="card light-card">
        <div class="row">
          <span class="t">
            <b>{d.name}</b>
            <span>{d.model ?? m?.name ?? d.driver}</span>
          </span>
          <span class="tier" title="Tier {d.tier}">{d.tier}</span>
        </div>
        <div class="strip" aria-hidden="true">
          <div class="px">{#each cs as c}<i class:off={!lit(c)} style:background={lit(c) ? c : null}></i>{/each}</div>
          <div class="px hi">{#each cs as c}{#if lit(c)}<i style:background={c}></i>{:else}<i style:visibility="hidden"></i>{/if}{/each}</div>
        </div>
        <div class="row">
          <span class="t">
            {#if !d.enabled}<span class="status"><Icon name="pause" />Off: not used in shows</span>
            {:else if d.address === 'discover'}<span class="status status-error"><Icon name="warning-circle" />Not found on the network yet</span>
            {:else}<span class="muted">{d.address || d.config?.channel || ''} · {Math.round(d.timing.transport_latency_ms + d.timing.device_response_ms)} ms{d.timing.measured_at ? ' measured' : ' estimated'}</span>{/if}
          </span>
          <button class="btn btn-sm" onclick={() => test(d.id)} disabled={d.address === 'discover'} aria-label="Test {d.name}"><Icon name="lightning" />Test</button>
          <button class="icon-btn" onclick={(e) => details(d, e)} aria-label="Details for {d.name}"><Icon name="dots-three" /></button>
        </div>
      </li>
    {/each}
  </ul>
{/if}

<Panel id="light-detail" title={opened?.name ?? 'Light'}>
  {#if opened}
    {@const d = opened}
    {@const m = modelOf(d)}
    {#if editing === d.id}
      <form class="stack" onsubmit={(ev) => saveEdit(ev, d)}>
        <label class="label"><span>Name</span><input class="input" bind:value={draft.name} required /></label>
        {#if d.address !== 'discover' && d.address}<label class="label"><span>Address</span><input class="input" bind:value={draft.address} placeholder="Address" /></label>{/if}
        <div class="actions"><button class="btn btn-prominent">Save</button><button type="button" class="btn" onclick={() => (editing = null)}>Cancel</button></div>
      </form>
    {:else}
      <ul class="list">
        <li><span class="row-link"><span class="t"><b>Model</b><span>{d.model ?? m?.name ?? d.driver}</span></span></span></li>
        <li><span class="row-link"><span class="t"><b>Address</b><span>{d.address === 'discover' ? 'Not found yet' : d.address || d.config?.channel || '—'}</span></span></span></li>
        <li><span class="row-link"><span class="t"><b>Tier</b><span>{d.tier}</span></span></span></li>
        <li><span class="row-link"><span class="t"><b>Delay</b><span>{Math.round(d.timing.transport_latency_ms + d.timing.device_response_ms)} ms · {d.timing.measured_at ? `measured ${new Date(d.timing.measured_at * 1000).toLocaleDateString()}` : 'estimate'}</span></span></span><a class="btn btn-sm" href="/calibrate">Calibrate</a></li>
        {#if m && m.modes.length > 1}
          <li><label class="row-link" for="mode-{d.id}"><span class="t"><b>Mode</b></span></label>
            <select id="mode-{d.id}" value={d.config.mode} onchange={(e) => patch(d.id, { mode: (e.target as HTMLSelectElement).value })}>
              {#each m.modes as md}<option value={md.mode}>{md.mode}</option>{/each}
            </select></li>
        {:else if d.config?.mode}
          <li><span class="row-link"><span class="t"><b>Mode</b><span>{d.config.mode}</span></span></span></li>
        {/if}
        <li><label class="row-link" for="on-{d.id}"><span class="t"><b>Use in shows</b><span>{d.enabled ? 'On' : 'Off'}</span></span></label>
          <span class="switch"><input id="on-{d.id}" type="checkbox" checked={d.enabled} onchange={() => patch(d.id, { enabled: !d.enabled })} /><span></span></span></li>
      </ul>
    {/if}
  {/if}
  {#snippet footer()}
    {#if opened && editing !== opened.id}
      <button class="btn" onclick={() => test(opened.id)} disabled={opened.address === 'discover'}><Icon name="lightning" />Test</button>
      <button class="btn" onclick={() => startEdit(opened)}><Icon name="pencil-simple" />Rename</button>
      <button class="btn btn-destructive" onclick={() => remove(opened)}><Icon name="trash" />Remove</button>
    {/if}
  {/snippet}
</Panel>

<style>
  .grid-cards { align-items: start; }
  .light-card .row .t span { white-space: nowrap; }
  .light-card .status { font-size: .875rem; display: flex !important; white-space: normal !important; }
</style>
