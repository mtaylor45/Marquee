<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';

  let devices = $state<any[]>([]);
  let found = $state<any[] | null>(null);
  let busy = $state(false);
  let msg = $state('');
  let hue = $state({ bridge: '', application_id: '' });

  onMount(load);
  async function load() { devices = await api('/api/devices').catch(() => []); }

  async function discover() {
    busy = true; msg = '';
    try { found = (await api('/api/devices/discover', { method: 'POST', json: { add: true } })).found; await load(); }
    catch (e) { msg = (e as Error).message; }
    busy = false;
  }
  async function test(id: string) {
    try { await api(`/api/devices/${encodeURIComponent(id)}/test`, { method: 'POST', json: { color: '#ffffff' } }); msg = `Sent white to ${id}.`; }
    catch (e) { msg = `${id}: ${(e as Error).message}`; }
  }
  async function toggle(d: any) {
    d.enabled = !d.enabled;
    await api('/api/devices', { method: 'PUT', json: devices });
  }
  async function pairHue() {
    try {
      const r = await api('/api/hue/pair', { method: 'POST', json: { bridge: hue.bridge } });
      const ok = Array.isArray(r) ? r[0]?.success : null;
      if (ok) { hue.application_id = ok.username; msg = `Paired. Application key ${ok.username}; client key ${ok.clientkey}. Add both to the Hue device's settings.`; }
      else msg = `Bridge said: ${JSON.stringify(r)}. Press the link button on the bridge, then try again.`;
    } catch (e) { msg = (e as Error).message; }
  }
</script>

<h1>Devices</h1>
<p class="muted">Every light gets a tier from how fast it can really change. Effects are compiled down to what each tier can show, and calibration replaces these starting numbers with measured ones.</p>

<div class="toolbar">
  <button class="primary" onclick={discover} disabled={busy}>{busy ? 'Searching…' : 'Find Govee and LIFX lights'}</button>
</div>
{#if msg}<p aria-live="polite">{msg}</p>{/if}
{#if found}<p class="muted">Found {found.length} on the network; new ones were added below.</p>{/if}

<div class="scroll">
<table>
  <thead><tr><th>Light</th><th>Driver</th><th>Tier</th><th>Max rate</th><th>Latency</th><th>Calibrated</th><th></th></tr></thead>
  <tbody>
    {#each devices as d (d.id)}
      <tr class:off={!d.enabled}>
        <td><strong>{d.name}</strong><br /><span class="muted">{d.address}</span></td>
        <td>{d.driver}{d.config?.mode ? ` (${d.config.mode})` : ''}</td>
        <td><span class="tier {d.tier}">{d.tier}</span></td>
        <td>{d.timing.max_rate_hz} Hz</td>
        <td>{Math.round(d.timing.transport_latency_ms + d.timing.device_response_ms)} ms</td>
        <td>{d.timing.measured_at ? new Date(d.timing.measured_at * 1000).toLocaleDateString() : 'Estimate'}</td>
        <td class="row-actions">
          <button onclick={() => test(d.id)}>Flash white</button>
          <button onclick={() => toggle(d)}>{d.enabled ? 'Disable' : 'Enable'}</button>
        </td>
      </tr>
    {/each}
  </tbody>
</table>
</div>

<section>
  <h2>Pair a Hue bridge</h2>
  <p class="muted">Press the round link button on the bridge, then pair within 30 seconds. Use a dedicated entertainment area for the show: lights in a streaming area ignore other commands until the show ends.</p>
  <div class="toolbar">
    <input bind:value={hue.bridge} placeholder="Bridge IP, e.g. 192.168.40.2" aria-label="Hue bridge address" />
    <button onclick={pairHue} disabled={!hue.bridge}>Pair bridge</button>
  </div>
</section>

<style>
  .toolbar { display: flex; gap: .5rem; flex-wrap: wrap; margin: 1rem 0; }
  .scroll { overflow-x: auto; }
  tr.off { opacity: .5; }
  .row-actions { display: flex; gap: .4rem; flex-wrap: wrap; }
  section { margin-top: 2.5rem; }
</style>
