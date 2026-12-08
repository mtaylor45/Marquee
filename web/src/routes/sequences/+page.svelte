<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api } from '#lib/api';
  import { ago, describeJob, type Job } from '#lib/jobs';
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
  // Generation queue: the worker runs one song at a time; any number can wait.
  let jobs = $state<Job[]>([]);
  let worker = $state<{ alive: boolean; last_seen: number | null } | null>(null);
  let queueMsg = $state('');
  let now = $state(Date.now() / 1000);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let player = $state<string | null>(null);
  const busy = $derived(jobs.some((j) => j.state === 'queued' || j.state === 'running'));
  const exists = $derived(gen.sequence.trim() !== '' && sequences.includes(gen.sequence.trim()));

  async function refreshJobs() {
    clearTimeout(timer);
    const before = new Set(jobs.filter((j) => j.state === 'done').map((j) => j.job));
    const r = await api('/api/analyze').catch(() => null);
    if (r) {
      jobs = r.jobs;
      worker = r.worker;
      if (jobs.some((j) => j.state === 'done' && !before.has(j.job))) sequences = await api('/api/sequences').catch(() => sequences);
    }
    now = Date.now() / 1000;
    timer = setTimeout(refreshJobs, busy ? 2000 : 10000);
  }

  onMount(async () => {
    sequences = await api('/api/sequences').catch(() => []);
    player = (await api('/api/music/players').catch(() => ({}))).default ?? null;
    refreshJobs();
  });
  onDestroy(() => clearTimeout(timer));

  async function removeJob(j: Job) {
    try { await api(`/api/analyze/${encodeURIComponent(j.job)}`, { method: 'DELETE' }); }
    catch (e) { queueMsg = (e as Error).message; }
    refreshJobs();
  }

  // Manage sequences: rename in place, duplicate, delete, start from scratch.
  let renaming = $state<string | null>(null);
  let newName = $state('');
  let blank = $state({ name: '', seconds: 60 });
  const refresh = async () => { sequences = await api('/api/sequences').catch(() => sequences); };
  const enc = encodeURIComponent;

  // One "More" menu open at a time; picking an item closes it.
  function onMenuToggle(e: Event) {
    const d = e.currentTarget as HTMLDetailsElement;
    if (d.open) document.querySelectorAll('details.more[open]').forEach((o) => { if (o !== d) (o as HTMLDetailsElement).open = false; });
  }
  function closeMenu(e: MouseEvent) { (e.currentTarget as HTMLElement).closest('details')!.open = false; }

  function startRename(n: string) { renaming = n; newName = n; }
  async function rename(ev: SubmitEvent) {
    ev.preventDefault();
    const from = renaming!;
    const to = newName.trim();
    if (!to || to === from) { renaming = null; return; }
    try {
      const r = await api(`/api/sequences/${enc(from)}/rename`, { method: 'POST', json: { to } });
      msg = `Renamed “${from}” to “${to}”.${r.playlists_updated.length ? ` Updated ${r.playlists_updated.join(', ')}.` : ''}`;
      renaming = null;
      await refresh();
    } catch (e) { msg = `Couldn't rename it: ${(e as Error).message}`; }
  }
  async function duplicate(n: string) {
    let to = `${n} copy`;
    for (let i = 2; sequences.includes(to); i++) to = `${n} copy ${i}`;
    try {
      await api(`/api/sequences/${enc(n)}/duplicate`, { method: 'POST', json: { to } });
      msg = `Made a copy called “${to}”.`;
      await refresh();
      startRename(to);
    } catch (e) { msg = `Couldn't duplicate it: ${(e as Error).message}`; }
  }
  async function remove(n: string) {
    if (!confirm(`Delete the sequence “${n}”? Its effects and any edits are gone for good, and it is taken out of playlists.`)) return;
    try {
      const r = await api(`/api/sequences/${enc(n)}`, { method: 'DELETE' });
      msg = `Deleted “${n}”.${r.removed_from_playlists.length ? ` Removed from ${r.removed_from_playlists.join(', ')}.` : ''}`;
      await refresh();
    } catch (e) { msg = `Couldn't delete it: ${(e as Error).message}`; }
  }
  async function createBlank(ev: SubmitEvent) {
    ev.preventDefault();
    const name = blank.name.trim();
    try {
      await api('/api/sequences', { method: 'POST', json: { name, duration_ms: Math.round(blank.seconds * 1000) } });
      location.href = `/sequences/${enc(name)}`;
    } catch (e) { blankMsg = `Couldn't create it: ${(e as Error).message}`; }
  }
  let blankMsg = $state('');

  async function play(name: string) {
    try { await api('/api/play', { method: 'POST', json: { sequence: name, player } }); msg = `Playing ${name}.`; }
    catch (e) { msg = `Couldn't play ${name}: ${(e as Error).message}`; }
  }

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
    const body: Record<string, unknown> = { ...gen, sequence: gen.sequence.trim() };
    if (colourMode === 'scene' && sceneKey) {
      body.scene = sceneKey;
      body.scene_mode = fullScene ? 'full' : 'palette';
    }
    try {
      await api('/api/analyze', { method: 'POST', json: body });
      queueMsg = `Added “${body.sequence}” to the queue. Pick another song to queue more.`;
      // Ready for the next song; colour choices stay.
      gen.audio = '';
      gen.sequence = '';
      nameTouched = false;
      suggestion = null;
      refreshJobs();
    } catch (e) { queueMsg = `Couldn't queue it: ${(e as Error).message}`; }
  }
</script>

<h1>Sequences</h1>
{#if sequences.length}
  <ul class="list">
    {#each sequences as s}
      <li>
        {#if renaming === s}
          <form class="rename" onsubmit={rename}>
            <input bind:value={newName} aria-label="New name for {s}" required pattern="[A-Za-z0-9 _.\-]+" title="Letters, numbers, spaces, - and _" onkeydown={(e) => { if (e.key === 'Escape') renaming = null; }} />
            <button class="small primary">Save</button>
            <button type="button" class="small" onclick={() => (renaming = null)}>Cancel</button>
          </form>
        {:else}
          <a href="/sequences/{encodeURIComponent(s)}">{s}</a>
          <span class="row-actions">
            <a class="btn small" href="/sequences/{encodeURIComponent(s)}" aria-label="Edit {s}">Edit</a>
            <button class="small" onclick={() => play(s)} aria-label="Play {s}">Play</button>
            <details class="more" ontoggle={onMenuToggle}>
              <summary class="btn small" aria-label="More actions for {s}">More</summary>
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div class="menu" onclick={closeMenu}>
                <button class="small" onclick={() => startRename(s)}>Rename</button>
                <button class="small" onclick={() => duplicate(s)}>Duplicate</button>
                <button class="small danger" onclick={() => remove(s)}>Delete</button>
              </div>
            </details>
          </span>
        {/if}
      </li>
    {/each}
  </ul>
{:else}
  <p class="muted">No sequences yet. Generate one from a song below, or import one from xLights.</p>
{/if}
{#if msg}<p aria-live="polite">{msg}</p>{/if}

{#if jobs.length || (worker && !worker.alive)}
  <section class="queue" aria-labelledby="queue-h">
    <h2 id="queue-h">Being generated</h2>
    {#if worker && !worker.alive}
      <div class="worker-down" role="status">
        <strong>The analysis worker isn't running{worker.last_seen ? ` (last seen ${ago(now - worker.last_seen)} ago)` : ''}.</strong>
        Songs wait here until it starts. On the server, run <code>marquee-worker watch --project &lt;your project folder&gt;</code> (or start the <code>worker</code> container).
      </div>
    {/if}
    {#if jobs.length}
      <ul class="jobs">
        {#each jobs as j (j.job)}
          <li class="job {j.state}">
            <span class="state">{j.state === 'queued' ? 'Waiting' : j.state === 'running' ? 'Generating' : j.state === 'done' ? 'Ready' : 'Failed'}</span>
            <span class="what"><strong>{j.sequence}</strong><span class="muted">{` · ${describeJob(j, now)}`}</span>
              {#if j.error}<br /><span class="err">{j.error}</span>{/if}
            </span>
            <span class="row-actions">
              {#if j.state === 'done'}<a class="btn small" href="/sequences/{encodeURIComponent(j.sequence)}">Open</a>{/if}
              {#if j.state === 'queued'}<button class="small" onclick={() => removeJob(j)} aria-label="Cancel {j.sequence}">Cancel</button>{/if}
              {#if j.state === 'done' || j.state === 'error'}<button class="small" onclick={() => removeJob(j)} aria-label="Clear {j.sequence} from the list">Clear</button>{/if}
            </span>
          </li>
        {/each}
      </ul>
      <p class="muted small-print">Generating a song usually takes from under a minute to a few minutes, depending on its length and the server. You can leave this page; jobs keep running.</p>
    {/if}
  </section>
{/if}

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
    {#if exists}<p class="muted small-print">“{gen.sequence.trim()}” already exists. Generating again replaces its generated effects and keeps everything you edited by hand.</p>{/if}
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
      {#if colourMode === 'scene'}<a class="manage" href="/scenes">Create or edit scenes</a>{/if}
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
    <button class="primary" disabled={!gen.audio || (colourMode === 'scene' && !chosen)}>{busy ? 'Add to queue' : 'Generate sequence'}</button>
    {#if queueMsg}<p aria-live="polite">{queueMsg}</p>{/if}
  </form>

  <div class="side">
    <form class="blank" onsubmit={createBlank}>
      <h2>Start from scratch</h2>
      <p class="muted">An empty sequence with one layer, to build by hand in the editor.</p>
      <label>Name <input bind:value={blank.name} required pattern="[A-Za-z0-9 _.\-]+" title="Letters, numbers, spaces, - and _" placeholder="Porch welcome" /></label>
      <label>Length (seconds) <input type="number" min="1" max="3600" bind:value={blank.seconds} required /></label>
      <button disabled={!blank.name.trim() || sequences.includes(blank.name.trim())}>Create and open</button>
      {#if sequences.includes(blank.name.trim())}<p class="muted small-print">That name is taken.</p>{/if}
      {#if blankMsg}<p aria-live="polite">{blankMsg}</p>{/if}
    </form>
    <div>
    <h2>Import from xLights</h2>
    <p class="muted">Effects, palettes, layers and timing tracks come across. Anything Marquee can't represent is listed after import.</p>
    <input type="file" accept=".xsq" onchange={importXsq} aria-label="Choose an .xsq file" />
  </div>
  </div>
</div>

<style>
  .list { list-style: none; padding: 0; margin: 0 0 1rem; display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); column-gap: 2rem; }
  .list li { display: flex; justify-content: space-between; align-items: center; gap: .5rem; padding: .35rem 0; border-bottom: 1px solid var(--line); }
  .list li > a { color: var(--ink); overflow-wrap: anywhere; }
  .row-actions { display: flex; gap: .4rem; flex-shrink: 0; align-items: center; }
  .rename { display: flex; gap: .4rem; flex: 1; }
  .rename input { flex: 1; min-width: 0; }
  .more { position: relative; }
  .more summary { list-style: none; cursor: pointer; padding: .2rem .55rem; min-height: 30px; }
  .more summary::-webkit-details-marker { display: none; }
  .menu { position: absolute; right: 0; top: calc(100% + 4px); z-index: 5; background: var(--raised); border: 1px solid var(--line); border-radius: var(--r-sm); padding: .4rem; display: grid; gap: .3rem; min-width: 8rem; }
  .danger { color: var(--danger); border-color: var(--danger); }
  .side { display: grid; gap: 2rem; align-content: start; }
  .blank { display: grid; gap: .6rem; }
  .manage { font-size: .9rem; }
  .btn { display: inline-flex; align-items: center; border: 1px solid var(--line); border-radius: var(--r-sm); color: var(--ink); text-decoration: none; background: var(--panel); }
  .queue { background: var(--panel); border-radius: var(--r-lg); padding: 1rem; margin: 1rem 0; }
  .queue h2 { margin-top: 0; }
  .worker-down { border-left: 3px solid var(--danger); padding: .5rem .75rem; margin-bottom: .75rem; background: var(--sky); }
  .jobs { list-style: none; padding: 0; margin: 0; display: grid; gap: .4rem; }
  .job { display: grid; grid-template-columns: 7rem 1fr auto; gap: .75rem; align-items: center; padding: .4rem 0; border-bottom: 1px solid var(--line); }
  .state { font-size: .8rem; font-weight: 700; padding: .15rem .5rem; border-radius: 999px; border: 1px solid var(--line); text-align: center; }
  .job.running .state { border-color: var(--bulb); color: var(--bulb); }
  .job.done .state { border-color: var(--live); color: var(--live); }
  .job.error .state { border-color: var(--danger); color: var(--danger); }
  .err { color: var(--danger); }
  @media (max-width: 560px) { .job { grid-template-columns: 1fr; gap: .25rem; } .state { justify-self: start; } }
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
