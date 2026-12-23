<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api } from '#lib/api';
  import { ago, describeJob, type Job } from '#lib/jobs';
  import SongPicker from '#lib/SongPicker.svelte';
  import ScenePicker from '#lib/ScenePicker.svelte';
  import { title as songTitle, type Song } from '#lib/songs';
  import { findScene, motionLabel, type Scene, type Theme } from '#lib/scenes';
  import Icon from '#lib/Icon.svelte';
  import Panel from '#lib/Panel.svelte';
  import { ui, useActions } from '#lib/ui.svelte';

  // How to make a new sequence: from a song (the usual way), blank, or imported.
  let makeMode = $state<'song' | 'blank' | 'import'>('song');
  function openNew(mode: 'song' | 'blank' | 'import', ev?: Event) {
    makeMode = mode;
    ui.open('new-sequence', ev?.currentTarget ?? null);
  }
  useActions(() => toolbar);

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
      ui.close();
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

{#snippet toolbar()}
  <button class="btn" onclick={(e) => openNew('song', e)}><Icon name="plus" />New</button>
{/snippet}

<div class="page-head"><h1 class="large-title">Sequences</h1></div>

{#if msg}<p class="callout" aria-live="polite">{msg}</p>{/if}

{#if jobs.length || (worker && !worker.alive)}
  <section class="section" aria-labelledby="queue-h">
    <h2 id="queue-h">Being generated</h2>
    {#if worker && !worker.alive}
      <div class="card stack-sm" role="status">
        <p class="status status-error"><Icon name="warning-circle" />The analysis worker isn't running{worker.last_seen ? ` (last seen ${ago(now - worker.last_seen)} ago)` : ''}</p>
        <p class="help">Songs wait here until it starts. On the server, run <code>marquee-worker watch --project &lt;your project folder&gt;</code> (or start the <code>worker</code> container).</p>
      </div>
    {/if}
    {#if jobs.length}
      <ul class="list">
        {#each jobs as j (j.job)}
          <li>
            <span class="row-link"><span class="t">
              <b>{j.sequence}</b>
              <span class="job-state">
                {#if j.state === 'queued'}<span class="status"><Icon name="clock" />Waiting</span>
                {:else if j.state === 'running'}<span class="status"><Icon name="waveform" />Generating</span>
                {:else if j.state === 'done'}<span class="status status-live"><Icon name="check-circle" />Ready</span>
                {:else}<span class="status status-error"><Icon name="warning-circle" />Failed</span>{/if}
                <span class="muted"> · {describeJob(j, now)}</span>
              </span>
              {#if j.error}<span class="err">{j.error}</span>{/if}
            </span></span>
            <span class="trail">
              {#if j.state === 'done'}<a class="btn btn-sm" href="/sequences/{encodeURIComponent(j.sequence)}">Open</a>{/if}
              {#if j.state === 'queued'}<button class="btn btn-sm" onclick={() => removeJob(j)} aria-label="Cancel {j.sequence}">Cancel</button>{/if}
              {#if j.state === 'done' || j.state === 'error'}<button class="icon-btn" onclick={() => removeJob(j)} aria-label="Clear {j.sequence} from the list"><Icon name="x" /></button>{/if}
            </span>
          </li>
        {/each}
      </ul>
      <p class="help">Generating a song usually takes from under a minute to a few minutes. You can leave this page; jobs keep running.</p>
    {/if}
  </section>
{/if}

<section class="section" aria-labelledby="all-h">
  <div class="section-head">
    <h2 id="all-h">Your sequences</h2>
    {#if sequences.length}<span class="footnote muted">{sequences.length}</span>{/if}
  </div>
  {#if sequences.length}
    <ul class="list">
      {#each sequences as s}
        <li>
          {#if renaming === s}
            <form class="rename" onsubmit={rename}>
              <input class="input" bind:value={newName} aria-label="New name for {s}" required pattern="[A-Za-z0-9 _.\-]+" title="Letters, numbers, spaces, - and _" onkeydown={(e) => { if (e.key === 'Escape') renaming = null; }} />
              <button class="btn btn-sm btn-prominent">Save</button>
              <button type="button" class="btn btn-sm" onclick={() => (renaming = null)}>Cancel</button>
            </form>
          {:else}
            <Icon name="film-strip" />
            <a class="row-link" href="/sequences/{encodeURIComponent(s)}" aria-label="Edit {s}"><span class="t"><b>{s}</b></span></a>
            <span class="trail">
              <button class="btn btn-sm" onclick={() => play(s)} aria-label="Play {s}"><Icon name="play" />Play</button>
              <details class="more" ontoggle={onMenuToggle}>
                <summary class="icon-btn" aria-label="More actions for {s}"><Icon name="dots-three" /></summary>
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <div class="menu glass" onclick={closeMenu}>
                  <a class="menu-item" href="/sequences/{encodeURIComponent(s)}"><Icon name="pencil-simple" />Edit</a>
                  <button class="menu-item" onclick={() => startRename(s)}><Icon name="pencil-simple" />Rename</button>
                  <button class="menu-item" onclick={() => duplicate(s)}><Icon name="copy" />Duplicate</button>
                  <button class="menu-item btn-destructive" onclick={() => remove(s)}><Icon name="trash" />Delete</button>
                </div>
              </details>
            </span>
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <div class="card stack">
      <p class="empty">No sequences yet. Generate one from a song, start one by hand, or import one from xLights.</p>
      <div class="actions">
        <button class="btn btn-prominent" onclick={(e) => openNew('song', e)}><Icon name="magic-wand" />Generate from a song</button>
        <button class="btn" onclick={(e) => openNew('blank', e)}>Start from scratch</button>
        <button class="btn" onclick={(e) => openNew('import', e)}>Import from xLights</button>
      </div>
    </div>
  {/if}
</section>

<Panel id="new-sequence" title="New sequence" wide>
  <div class="segmented" role="tablist" aria-label="How to make it">
    <button role="tab" aria-selected={makeMode === 'song'} onclick={() => (makeMode = 'song')}>From a song</button>
    <button role="tab" aria-selected={makeMode === 'blank'} onclick={() => (makeMode = 'blank')}>Blank</button>
    <button role="tab" aria-selected={makeMode === 'import'} onclick={() => (makeMode = 'import')}>Import</button>
  </div>

  {#if makeMode === 'song'}
    <form class="stack" onsubmit={generate}>
      <p class="help">Marquee finds beats, bars and sections, then lays out effects each light can actually show. Anything you edit afterwards is kept when you regenerate.</p>
      <div class="label">
        <span>Song</span>
        <SongPicker selected={gen.audio} onpick={pickSong} />
        {#if gen.audio}<p class="subhead chosen">Chosen: <strong>{gen.audio}</strong></p>{/if}
      </div>
      <label class="label"><span>Sequence name</span><input class="input" required bind:value={gen.sequence} oninput={() => (nameTouched = true)} title="Letters, numbers, spaces, - and _" placeholder="Carol of the Bells" /></label>
      {#if exists}<p class="help">“{gen.sequence.trim()}” already exists. Generating again replaces its generated effects and keeps everything you edited by hand.</p>{/if}
      {#if suggestion}
        <p class="suggest subhead" aria-live="polite">
          <span>Suggested scene for “{suggestion.song}”: <strong>{suggestion.scene}</strong></span>
          {#if !(colourMode === 'scene' && sceneKey === suggestion.key)}<button type="button" class="btn btn-sm" onclick={useSuggestion}>Use it</button>{/if}
        </p>
      {/if}
      <fieldset class="stack-sm">
        <legend class="subhead muted">Colours</legend>
        <div class="segmented" role="radiogroup" aria-label="Colours">
          <button type="button" role="radio" aria-checked={colourMode === 'auto'} onclick={() => (colourMode = 'auto')}>Automatic</button>
          <button type="button" role="radio" aria-checked={colourMode === 'scene'} onclick={() => (colourMode = 'scene')}>A theme scene</button>
        </div>
        <p class="help">{colourMode === 'auto' ? "Warm or cool, from the song's key." : ''}{#if colourMode === 'scene'}<a href="/scenes">Create or edit scenes</a>{/if}</p>
      </fieldset>
      {#if colourMode === 'scene'}
        <div class="scenes">
          <ScenePicker bind:themes selected={sceneKey} onselect={(sc: Scene) => (sceneKey = sc.key)} />
        </div>
        {#if chosen}
          <div class="stack-sm">
            <p class="subhead"><strong>{chosen.scene.name}</strong>: {chosen.scene.description}</p>
            <p class="help">{chosen.scene.choreography}</p>
            <label class="check-row"><span>Use the scene's effects, brightness and motion ({motionLabel(chosen.scene.motion).toLowerCase()}), not just its colours</span><span class="switch"><input type="checkbox" bind:checked={fullScene} /><span></span></span></label>
            <p class="help">{fullScene
              ? 'Full scene: its own effects per song section, brightness per light role, and role colours if you have mapped roles. Scenes never flash.'
              : "Palette only: the scene's exact colours, with the usual automatic effects."}</p>
          </div>
        {:else}
          <p class="help">Choose a scene above.</p>
        {/if}
      {/if}
      <label class="check-row"><span>Allow flashing effects (capped at 4 Hz{colourMode === 'scene' && fullScene ? '; full scenes never flash' : ''})</span><span class="switch"><input type="checkbox" bind:checked={gen.strobe_allowed} /><span></span></span></label>
      <button class="btn btn-prominent btn-wide" disabled={!gen.audio || (colourMode === 'scene' && !chosen)}><Icon name="magic-wand" />{busy ? 'Add to queue' : 'Generate sequence'}</button>
      {#if queueMsg}<p class="subhead" aria-live="polite">{queueMsg}</p>{/if}
    </form>
  {:else if makeMode === 'blank'}
    <form class="stack" onsubmit={createBlank}>
      <p class="help">An empty sequence with one layer, to build by hand in the editor.</p>
      <label class="label"><span>Name</span><input class="input" bind:value={blank.name} required pattern="[A-Za-z0-9 _.\-]+" title="Letters, numbers, spaces, - and _" placeholder="Porch welcome" /></label>
      <label class="label"><span>Length (seconds)</span><input class="input" type="number" min="1" max="3600" bind:value={blank.seconds} required /></label>
      {#if sequences.includes(blank.name.trim())}<p class="help">That name is taken.</p>{/if}
      <button class="btn btn-prominent btn-wide" disabled={!blank.name.trim() || sequences.includes(blank.name.trim())}>Create and open</button>
      {#if blankMsg}<p class="subhead" aria-live="polite">{blankMsg}</p>{/if}
    </form>
  {:else}
    <div class="stack">
      <p class="help">Effects, palettes, layers and timing tracks come across. Anything Marquee can't represent is listed after import.</p>
      <label class="btn btn-prominent btn-wide file"><Icon name="upload-simple" />Choose an .xsq file<input type="file" accept=".xsq" onchange={importXsq} /></label>
    </div>
  {/if}
</Panel>

<style>
  .rename { display: flex; gap: 8px; flex: 1; align-items: center; }
  .rename input { flex: 1; min-width: 0; }
  .job-state { display: flex !important; flex-wrap: wrap; align-items: center; gap: 0 4px; white-space: normal !important; }
  .job-state .status { font-size: .9375rem; }
  .more { position: relative; }
  .more summary { list-style: none; }
  .more summary::-webkit-details-marker { display: none; }
  .menu { position: absolute; right: 0; top: calc(100% + 6px); z-index: 25; border-radius: 18px; padding: 6px; display: grid; min-width: 11rem; }
  .menu-item { display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 0 12px; border: 0; border-radius: 12px; background: transparent; color: var(--ink); text-decoration: none; font-weight: 500; cursor: pointer; text-align: left; }
  .menu-item:hover { background: var(--glass-press); }
  .menu-item.btn-destructive { color: var(--stop-ink); }
  .chosen { color: var(--ink-2); overflow-wrap: anywhere; }
  .suggest { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .scenes { max-height: 440px; overflow: auto; }
  .check-row span:first-child { font-size: .9375rem; }
  .file { position: relative; overflow: hidden; }
  .file input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
</style>
