<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { api } from '#lib/api';
  import SongPicker from '#lib/SongPicker.svelte';
  import ScenePicker from '#lib/ScenePicker.svelte';
  import { title as songTitle, type Song } from '#lib/songs';
  import { findScene, motionLabel, type Scene, type Theme } from '#lib/scenes';

  let sequences = $state<string[]>([]);
  let msg = $state('');
  let gen = $state({ audio: '', sequence: '', strobe_allowed: false });
  let nameTouched = $state(false);

  // Colours: automatic (the analysis picks warm or cool) or a theme scene.
  let colourMode = $state<'auto' | 'scene'>('auto');
  let sceneKey = $state('');
  let fullScene = $state(false);
  let themes = $state<Theme[]>([]);
  let suggestion = $state<{ key: string; scene: string; song: string } | null>(null);
  const chosen = $derived(findScene(themes, sceneKey));

  async function pickSong(s: Song) {
    gen.audio = s.path;
    if (!nameTouched || !gen.sequence) gen.sequence = s.suggested_name;
    // A suggestion only: never changes the person's scene choice.
    const r = await api(`/api/themes/recommend?title=${encodeURIComponent(songTitle(s.path))}`).catch(() => []);
    suggestion = r[0] ?? null;
  }

  function useSuggestion() {
    if (!suggestion) return;
    colourMode = 'scene';
    sceneKey = suggestion.key;
  }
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
    const body: Record<string, unknown> = { ...gen };
    if (colourMode === 'scene' && sceneKey) {
      body.scene = sceneKey;
      body.scene_mode = fullScene ? 'full' : 'palette';
    }
    try {
      const r = await api('/api/analyze', { method: 'POST', json: body });
      const id = r.job as string;
      const target = gen.sequence;
      job = id;
      jobState = 'queued';
      const timer = setInterval(async () => {
        const s = await api(`/api/analyze/${id}`).catch(() => ({ state: 'error', error: 'lost job' }));
        if (job === id) jobState = s.state === 'error' ? `failed: ${s.error}` : s.state;
        if (s.state === 'done') { clearInterval(timer); if (job === id) goto(`/sequences/${encodeURIComponent(target)}`); }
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
    <div class="field">
      <span class="label">Song</span>
      <SongPicker selected={gen.audio} onpick={pickSong} />
      {#if gen.audio}<p class="chosen">Chosen: <strong>{gen.audio}</strong></p>{/if}
    </div>
    <label>Sequence name <input required bind:value={gen.sequence} oninput={() => (nameTouched = true)} title="Letters, numbers, spaces, - and _" placeholder="Carol of the Bells" /></label>
    {#if suggestion}
      <p class="suggest" aria-live="polite">
        Suggested scene for “{suggestion.song}”: <strong>{suggestion.scene}</strong>
        {#if !(colourMode === 'scene' && sceneKey === suggestion.key)}<button type="button" class="small" onclick={useSuggestion}>Use it</button>{/if}
      </p>
    {/if}
    <fieldset class="colours">
      <legend>Colours</legend>
      <label class="check"><input type="radio" bind:group={colourMode} value="auto" /> Automatic (warm or cool, from the song's key)</label>
      <label class="check"><input type="radio" bind:group={colourMode} value="scene" /> A theme scene</label>
    </fieldset>
    {#if colourMode === 'scene'}
      <div class="scenes">
        <ScenePicker bind:themes selected={sceneKey} onselect={(sc: Scene) => (sceneKey = sc.key)} />
      </div>
      {#if chosen}
        <div class="chosen-scene">
          <p><strong>{chosen.scene.name}</strong>: {chosen.scene.description}</p>
          <p class="muted">{chosen.scene.choreography}</p>
          <label class="check"><input type="checkbox" bind:checked={fullScene} /> Use the scene's effects, brightness and motion ({motionLabel(chosen.scene.motion).toLowerCase()}), not just its colours</label>
          <p class="muted small-print">{fullScene
            ? 'Full scene: its own effects per song section, brightness per light role, and role colours if you have mapped roles. Scenes never flash.'
            : "Palette only: the scene's exact colours, with the usual automatic effects."}</p>
        </div>
      {:else}
        <p class="muted">Choose a scene above.</p>
      {/if}
    {/if}
    <label class="check"><input type="checkbox" bind:checked={gen.strobe_allowed} /> Allow flashing effects (capped at 4 Hz{colourMode === 'scene' && fullScene ? '; full scenes never flash' : ''})</label>
    <button class="primary" disabled={!gen.audio || (colourMode === 'scene' && !chosen)}>Generate sequence</button>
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
  label, .field { display: grid; gap: .3rem; }
  .label { color: var(--ink); }
  .chosen { margin: 0; color: var(--muted); overflow-wrap: anywhere; }
  .check { display: flex; gap: .5rem; align-items: center; }
  .colours { border: 1px solid var(--line); border-radius: var(--r-sm); padding: .5rem .75rem; display: grid; gap: .3rem; }
  .colours legend { padding: 0 .3rem; }
  .scenes { background: var(--sky); border-radius: var(--r-lg); padding: .75rem; max-height: 520px; overflow: auto; }
  .chosen-scene p { margin: 0 0 .3rem; }
  .small-print { font-size: .85rem; }
  .suggest { margin: 0; display: flex; gap: .5rem; align-items: center; flex-wrap: wrap; }
  .small { min-height: 30px; padding: .2rem .55rem; font-size: .8rem; }
</style>
