<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';

  let sequences = $state<string[]>([]);
  let msg = $state('');
  let gen = $state({ audio: '', sequence: '', strobe_allowed: false });
  let job = $state<string | null>(null);
  let jobState = $state('');

  onMount(async () => { sequences = await api('/api/sequences').catch(() => []); });

  async function importXsq(ev: Event) {
    const f = (ev.target as HTMLInputElement).files?.[0];
    if (!f) return;
    const name = f.name.replace(/\.xsq$/i, '').replace(/[^A-Za-z0-9 _.-]/g, '');
    try {
      const r = await api(`/api/import/xsq/${encodeURIComponent(name)}`, { method: 'POST', body: await f.text() });
      msg = r.lossiness.length ? `Imported ${name}. Not carried over: ${r.lossiness.join('; ')}` : `Imported ${name}.`;
      sequences = await api('/api/sequences');
    } catch (e) { msg = `Import failed: ${(e as Error).message}`; }
  }

  async function generate(ev: SubmitEvent) {
    ev.preventDefault();
    try {
      const r = await api('/api/analyze', { method: 'POST', json: gen });
      job = r.job;
      jobState = 'queued';
      const timer = setInterval(async () => {
        const s = await api(`/api/analyze/${job}`).catch(() => ({ state: 'error', error: 'lost job' }));
        jobState = s.state === 'error' ? `failed: ${s.error}` : s.state;
        if (s.state === 'done') { clearInterval(timer); goto(`/sequences/${encodeURIComponent(gen.sequence)}`); }
        if (s.state === 'error') clearInterval(timer);
      }, 2000);
    } catch (e) { jobState = `failed: ${(e as Error).message}`; }
  }
</script>

<h1>Sequences</h1>
<ul class="list">
  {#each sequences as s}<li><a href="/sequences/{encodeURIComponent(s)}">{s}</a></li>{/each}
</ul>

<div class="cols">
  <form onsubmit={generate}>
    <h2>Generate from a song</h2>
    <p class="muted">The worker finds beats, bars and sections, then lays out effects each light can actually show. Anything you edit afterwards is kept when you regenerate.</p>
    <label>Audio file in the project's audio folder <input required bind:value={gen.audio} placeholder="carol-of-the-bells.mp3" /></label>
    <label>Sequence name <input required bind:value={gen.sequence} placeholder="Carol of the Bells" /></label>
    <label class="check"><input type="checkbox" bind:checked={gen.strobe_allowed} /> Allow flashing effects (capped at 4 Hz)</label>
    <button class="primary">Generate sequence</button>
    {#if job}<p aria-live="polite">Job {jobState}</p>{/if}
  </form>

  <div>
    <h2>Import from xLights</h2>
    <p class="muted">Effects, palettes, layers and timing tracks come across. Anything Marquee can't represent is listed after import.</p>
    <input type="file" accept=".xsq" onchange={importXsq} aria-label="Choose an .xsq file" />
    {#if msg}<p aria-live="polite">{msg}</p>{/if}
  </div>
</div>

<style>
  .list { list-style: none; padding: 0; columns: 2 220px; }
  .list li { padding: .35rem 0; }
  .list a { color: var(--ink); }
  .cols { display: grid; grid-template-columns: repeat(auto-fit, minmax(300px, 1fr)); gap: 2rem; margin-top: 2rem; }
  form { display: grid; gap: .75rem; align-content: start; }
  label { display: grid; gap: .3rem; }
  .check { display: flex; gap: .5rem; align-items: center; }
</style>
