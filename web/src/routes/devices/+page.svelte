<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '#lib/api';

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
  async function remove(d: any) {
    if (!confirm(`Remove ${d.name}? Its place in the layout goes too; effects that targeted it stop doing anything.`)) return;
    await api(`/api/devices/${encodeURIComponent(d.id)}`, { method: 'DELETE' });
    msg = `Removed ${d.name}.`;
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

<div class="head">
  <h1>Devices</h1>
  <a class="add" href="/devices/add">Add a device</a>
</div>
<p class="muted">Each light gets a tier from how fast it can really change. Effects are compiled down to what each tier can show, and calibration replaces these starting numbers with measured ones.</p>

{#if waiting.length}
  <p class="notice">{waiting.length} device{waiting.length > 1 ? 's are' : ' is'} waiting to be found on the network ({waiting.map((d) => d.name).join(', ')}).
    {#each waitingEcos as e}<button onclick={() => resolve(e)}>Find {ecoName(e)} devices</button>{/each}</p>
{/if}
{#if msg}<p aria-live="polite">{msg}</p>{/if}

<div class="scroll">
<table>
  <thead><tr><th>Light</th><th>Model</th><th>Mode</th><th>Tier</th><th>Latency</th><th>Calibrated</th><th></th></tr></thead>
  <tbody>
    {#each devices as d (d.id)}
      {@const m = modelOf(d)}
      <tr class:off={!d.enabled}>
        <td><strong>{d.name}</strong><br /><span class="muted">{d.address === 'discover' ? 'Not found yet' : d.address || d.config?.channel || ''}</span></td>
        <td>{d.model ?? m?.name ?? d.driver}</td>
        <td>
          {#if m && m.modes.length > 1}
            <select value={d.config.mode} onchange={(e) => patch(d.id, { mode: (e.target as HTMLSelectElement).value })} aria-label="Mode for {d.name}">
              {#each m.modes as md}<option value={md.mode}>{md.mode}</option>{/each}
            </select>
          {:else}{d.config?.mode ?? '—'}{/if}
        </td>
        <td><span class="tier {d.tier}">{d.tier}</span></td>
        <td>{Math.round(d.timing.transport_latency_ms + d.timing.device_response_ms)} ms</td>
        <td>{d.timing.measured_at ? new Date(d.timing.measured_at * 1000).toLocaleDateString() : 'Estimate'}</td>
        <td class="row-actions">
          <button onclick={() => test(d.id)} disabled={d.address === 'discover'}>Test</button>
          <button onclick={() => patch(d.id, { enabled: !d.enabled })}>{d.enabled ? 'Disable' : 'Enable'}</button>
          <button onclick={() => remove(d)}>Remove</button>
        </td>
      </tr>
    {/each}
  </tbody>
</table>
</div>
{#if devices.length === 0}<p>No devices yet. <a href="/devices/add">Add your first light</a>.</p>{/if}

<style>
  .head { display: flex; justify-content: space-between; align-items: center; gap: 1rem; flex-wrap: wrap; }
  .add { background: var(--bulb); color: #241a00; font-weight: 700; padding: .6rem 1rem; border-radius: var(--r-sm); text-decoration: none; }
  .notice { background: var(--panel); border-left: 3px solid var(--bulb); padding: .75rem 1rem; display: flex; gap: 1rem; align-items: center; flex-wrap: wrap; }
  .scroll { overflow-x: auto; }
  tr.off { opacity: .5; }
  .row-actions { display: flex; gap: .4rem; flex-wrap: wrap; }
</style>
