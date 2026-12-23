<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { page } from '$app/state';
  import { beforeNavigate } from '$app/navigation';
  import { History } from '#lib/history';
  import { api, fmtTime, hex, rgb } from '#lib/api';
  import { live } from '#lib/live.svelte';
  import { applyDrag, cssGradient, nextId, type Effect } from '#lib/timeline';
  import SongPicker from '#lib/SongPicker.svelte';
  import { title as songTitle } from '#lib/songs';
  import ScenePicker from '#lib/ScenePicker.svelte';
  import { describeSummary, findScene, ROLE_NAMES, sectionList, type Summary, type Theme } from '#lib/scenes';
  import Icon from '#lib/Icon.svelte';
  import Panel from '#lib/Panel.svelte';
  import { ui, useActions } from '#lib/ui.svelte';

  const name = decodeURIComponent(page.params.name ?? '');
  let seq = $state<any>(null);
  let layout = $state<any>({ fixtures: [], groups: [] });
  let effectTypes = $state<string[]>([]);
  let lanes = $state<any[]>([]);
  let pxPerSec = $state(40);
  let selected = $state<{ layer: number; idx: number } | null>(null);
  let dirty = $state(false);
  let status = $state('');
  let playhead = $state(0);
  let choosingSong = $state(false);

  // Undo/redo and the live preview both follow the sequence as it changes.
  const history = new History();
  let savedJson = $state('');
  let canUndo = $state(false);
  let canRedo = $state(false);
  let previewing = $state(false);
  let lastPreviewed = '';
  let previewSeq = 0;
  let settle: ReturnType<typeof setTimeout> | undefined;

  // Scene library. Applying asks the server to expand the scene into
  // ordinary effects on a copy of the unsaved sequence; nothing reaches
  // lights or disk until the usual Save.
  type ScopeKind = 'effect' | 'section' | 'range' | 'sequence';
  let scenePanel = $state(false);
  let sceneKey = $state('');
  let sceneThemes = $state<Theme[]>([]);
  let scopeKind = $state<ScopeKind>('sequence');
  let sectionIdx = $state(0);
  let rangeStart = $state(0);
  let rangeEnd = $state(0);
  let sceneTarget = $state('');
  let replaceLocked = $state(false);
  let sceneBusy = $state(false);
  let sceneError = $state('');
  let pending = $state<{ sequence: any; summary: Summary; mode: 'palette' | 'full'; where: string } | null>(null);
  let roles = $state<Record<string, string>>({});
  let rolesStatus = $state('');

  const targets = $derived([...layout.fixtures.map((f: any) => f.id), ...layout.groups.map((g: any) => g.id)]);
  const beats = $derived<number[]>(seq?.timing_tracks.find((t: any) => t.kind === 'beats')?.marks.map((m: any) => m.start_ms) ?? []);
  const width = $derived(seq ? (seq.duration_ms / 1000) * pxPerSec : 0);
  const sel = $derived<Effect | null>(selected && seq ? seq.layers[selected.layer].effects[selected.idx] : null);
  const x = (ms: number) => (ms / 1000) * pxPerSec;
  const sections = $derived(sectionList(seq));
  const chosen = $derived(findScene(sceneThemes, sceneKey));
  const scopeRange = $derived.by<[number, number] | null>(() => {
    if (!scenePanel || !seq) return null;
    if (scopeKind === 'section') { const s = sections[sectionIdx]; return s ? [s.start_ms, s.end_ms] : null; }
    if (scopeKind === 'range') return rangeEnd > rangeStart ? [rangeStart, rangeEnd] : null;
    return null;
  });
  const scopeWhere = $derived.by(() => {
    if (scopeKind === 'effect') return sel ? `the selected effect (${sel.type} on ${sel.target})` : 'the selected effect';
    if (scopeKind === 'section') { const s = sections[sectionIdx]; return s ? `section ${s.index + 1}, ${s.label} (${fmtTime(s.start_ms)}–${fmtTime(s.end_ms)})` : 'a section'; }
    if (scopeKind === 'range') return `${fmtTime(rangeStart)}–${fmtTime(rangeEnd)}`;
    return 'the whole sequence';
  });
  const scopeReady = $derived(
    !!chosen && (scopeKind === 'effect' ? !!sel : scopeKind === 'section' ? !!sections[sectionIdx] : scopeKind === 'range' ? rangeEnd > rangeStart : true),
  );

  onMount(async () => {
    [seq, layout, effectTypes] = await Promise.all([
      api(`/api/sequences/${encodeURIComponent(name)}`),
      api('/api/layout'),
      api('/api/effects').then((r) => r.effects),
    ]);
    savedJson = JSON.stringify(seq);
    lastPreviewed = savedJson;
    history.reset(savedJson);
    rangeEnd = Math.min(seq.duration_ms, 10000);
    roles = Object.fromEntries(Object.entries(layout.roles ?? {}).flatMap(([r, ids]) => (ids as string[]).map((id) => [id, r])));
    loadPreview();
  });

  async function loadPreview() {
    lanes = (await api(`/api/sequences/${encodeURIComponent(name)}/preview`).catch(() => ({ lanes: [] }))).lanes;
  }

  // Preview the working copy (unsaved), so the lanes always match the timeline.
  async function previewUnsaved(snap: string) {
    if (snap === lastPreviewed) return;
    const n = ++previewSeq;
    previewing = true;
    try {
      const r = await api('/api/preview', { method: 'POST', body: snap, headers: { 'content-type': 'application/json' } });
      if (n === previewSeq) { lanes = r.lanes; lastPreviewed = snap; }
    } catch { /* an invalid intermediate edit: keep the last good preview */ }
    finally { if (n === previewSeq) previewing = false; }
  }

  $effect(() => {
    if (!seq || !savedJson) return;
    const snap = JSON.stringify(seq);
    dirty = snap !== savedJson;
    clearTimeout(settle);
    settle = setTimeout(() => {
      history.push(snap);
      canUndo = history.canUndo;
      canRedo = history.canRedo;
      previewUnsaved(snap);
    }, 400);
  });

  function restore(state: string | null) {
    if (state === null) return;
    const id = sel?.id;
    seq = JSON.parse(state);
    selected = null;
    if (id) seq.layers.forEach((l: any, li: number) => l.effects.forEach((e: any, ei: number) => { if (e.id === id) selected = { layer: li, idx: ei }; }));
    canUndo = history.canUndo;
    canRedo = history.canRedo;
  }
  const undo = () => { clearTimeout(settle); history.push(JSON.stringify(seq)); restore(history.undo()); };
  const redo = () => restore(history.redo());

  function onKey(ev: KeyboardEvent) {
    const t = ev.target as HTMLElement;
    if (t.closest('input, textarea, select, [contenteditable]')) return; // keep native text undo
    if (!(ev.ctrlKey || ev.metaKey)) return;
    const k = ev.key.toLowerCase();
    if (k === 'z' && !ev.shiftKey) { undo(); ev.preventDefault(); }
    else if ((k === 'z' && ev.shiftKey) || k === 'y') { redo(); ev.preventDefault(); }
    else if (k === 's') { if (dirty) save(); ev.preventDefault(); }
  }
  const onUnload = (ev: BeforeUnloadEvent) => { if (dirty) { ev.preventDefault(); ev.returnValue = ''; } };
  onMount(() => { addEventListener('keydown', onKey); addEventListener('beforeunload', onUnload); });
  onDestroy(() => { removeEventListener('keydown', onKey); removeEventListener('beforeunload', onUnload); clearTimeout(settle); });
  beforeNavigate((nav) => {
    if (dirty && nav.type !== 'leave' && !confirm('This sequence has unsaved changes. Leave without saving?')) nav.cancel();
  });

  async function save() {
    status = 'Saving…';
    try {
      await api(`/api/sequences/${encodeURIComponent(name)}`, { method: 'PUT', json: seq });
      seq = await api(`/api/sequences/${encodeURIComponent(name)}`);
      savedJson = JSON.stringify(seq);
      dirty = false;
      status = 'Saved. Edited effects are now locked, so regeneration keeps them.';
    } catch (e) { status = `Save failed: ${(e as Error).message}`; }
  }

  function startDrag(ev: PointerEvent, layer: number, idx: number, mode: 'move' | 'start' | 'end') {
    ev.stopPropagation();
    selected = { layer, idx };
    const start = ev.clientX;
    const orig = { ...seq.layers[layer].effects[idx] };
    const tol = 8000 / pxPerSec; // ~8 px
    (ev.target as HTMLElement).setPointerCapture(ev.pointerId);
    const onMove = (m: PointerEvent) => {
      const dt = ((m.clientX - start) / pxPerSec) * 1000;
      seq.layers[layer].effects[idx] = applyDrag(orig, mode, dt, seq.duration_ms, beats, tol);
      dirty = true;
    };
    const onUp = () => { window.removeEventListener('pointermove', onMove); window.removeEventListener('pointerup', onUp); };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  }

  function keyNudge(ev: KeyboardEvent, layer: number, idx: number) {
    const step = ev.shiftKey ? 1000 : 100;
    const e = seq.layers[layer].effects[idx];
    if (ev.key === 'ArrowLeft' || ev.key === 'ArrowRight') {
      seq.layers[layer].effects[idx] = applyDrag(e, 'move', ev.key === 'ArrowLeft' ? -step : step, seq.duration_ms, [], 0);
      dirty = true;
      ev.preventDefault();
    } else if (ev.key === 'Delete' || ev.key === 'Backspace') {
      removeSelected();
    }
  }

  function addEffect(layer: number) {
    const ids = seq.layers.flatMap((l: any) => l.effects.map((e: any) => e.id));
    const start = Math.min(Math.round(playhead), seq.duration_ms - 2000);
    seq.layers[layer].effects.push({ id: nextId(ids), type: 'on', target: targets[0] ?? '', start_ms: Math.max(0, start), end_ms: Math.max(0, start) + 2000, params: {}, palette: { colors: [{ r: 255, g: 194, b: 75 }] }, locked: true, generated_by: null });
    selected = { layer, idx: seq.layers[layer].effects.length - 1 };
    dirty = true;
  }

  function addLayer() {
    seq.layers.push({ name: `Layer ${seq.layers.length + 1}`, blend: 'normal', opacity: 1, effects: [], generated: false });
    dirty = true;
  }

  // Layer settings: rename, blend, opacity, reorder, delete.
  let layerSel = $state<number | null>(null);
  const layerObj = $derived(layerSel !== null && seq ? seq.layers[layerSel] ?? null : null);
  const BLENDS = ['normal', 'add', 'max', 'multiply', 'mask'];
  function openLayer(li: number) { selected = null; layerSel = layerSel === li ? null : li; }
  function moveLayer(li: number, d: -1 | 1) {
    const to = li + d;
    if (to < 0 || to >= seq.layers.length) return;
    const [l] = seq.layers.splice(li, 1);
    seq.layers.splice(to, 0, l);
    layerSel = to;
    selected = null;
    dirty = true;
  }
  function deleteLayer(li: number) {
    const l = seq.layers[li];
    if (seq.layers.length === 1) { status = 'A sequence needs at least one layer.'; return; }
    if (l.effects.length && !confirm(`Delete “${l.name}” and its ${l.effects.length} effect${l.effects.length === 1 ? '' : 's'}?`)) return;
    seq.layers.splice(li, 1);
    layerSel = null;
    selected = null;
    dirty = true;
  }

  function removeSelected() {
    if (!selected) return;
    seq.layers[selected.layer].effects.splice(selected.idx, 1);
    selected = null;
    dirty = true;
  }

  function setNum(key: string, v: string) {
    if (!sel) return;
    if (v === '') delete sel.params[key]; else sel.params[key] = Number(v);
    dirty = true;
  }

  function setBrightnessRamp(a: string, b: string) {
    if (!sel) return;
    sel.params.brightness = { points: [{ x: 0, y: Number(a) }, { x: 1, y: Number(b) }] };
    dirty = true;
  }

  function openScenes(kind: ScopeKind) {
    scenePanel = true;
    scopeKind = kind;
    pending = null;
    sceneError = '';
  }

  // The panel follows what is selected: scene library, then the selected
  // effect, then layer settings, then the song picker. Closing the panel
  // (X, Escape, tapping outside) clears that selection.
  const wanted = $derived(scenePanel ? 'scene-library' : sel ? 'effect-settings' : layerObj ? 'layer-settings' : choosingSong ? 'song-panel' : null);
  let shown: string | null = null;
  $effect(() => {
    const w = wanted;
    if (w === shown) return;
    shown = w;
    if (w) ui.show(w);
    else if (ui.panel) ui.close();
  });
  $effect(() => {
    if (ui.panel === null && shown) {
      shown = null;
      scenePanel = false;
      pending = null;
      selected = null;
      layerSel = null;
      choosingSong = false;
    }
  });
  useActions(() => toolbar);

  async function applyScene(mode: 'palette' | 'full') {
    if (!chosen || !seq) return;
    sceneBusy = true;
    sceneError = '';
    pending = null;
    const scope =
      scopeKind === 'effect' ? { kind: 'effect', effect: sel?.id }
      : scopeKind === 'section' ? { kind: 'section', index: sectionIdx }
      : scopeKind === 'range' ? { kind: 'range', start_ms: Math.round(rangeStart), end_ms: Math.round(rangeEnd) }
      : { kind: 'sequence' };
    try {
      const r = await api('/api/themes/apply', {
        method: 'POST',
        json: { sequence: $state.snapshot(seq), scene: chosen.scene.key, mode, scope, targets: sceneTarget ? [sceneTarget] : null, replace_locked: replaceLocked },
      });
      if (scopeKind === 'effect') {
        // One effect the user picked: apply straight away (it is not saved
        // until Save, and can be changed again).
        const id = sel?.id;
        seq = r.sequence;
        dirty = true;
        reselect(id);
        status = `${chosen.scene.name} ${mode === 'full' ? 'applied to' : 'colours applied to'} ${id}. Save to keep it.`;
      } else {
        pending = { sequence: r.sequence, summary: r.summary, mode, where: scopeWhere };
      }
    } catch (e) {
      sceneError = (e as Error).message;
    } finally {
      sceneBusy = false;
    }
  }

  function confirmScene() {
    if (!pending || !chosen) return;
    seq = pending.sequence;
    selected = null;
    dirty = true;
    status = `${chosen.scene.name} ${pending.mode === 'full' ? 'applied to' : 'colours applied to'} ${pending.where}. Save to keep it.`;
    pending = null;
  }

  function reselect(id: string | undefined) {
    selected = null;
    if (!id) return;
    seq.layers.forEach((l: any, li: number) => l.effects.forEach((e: any, ei: number) => { if (e.id === id) selected = { layer: li, idx: ei }; }));
  }

  async function saveRoles() {
    const byRole: Record<string, string[]> = {};
    for (const [id, r] of Object.entries(roles)) if (r) (byRole[r] ??= []).push(id);
    rolesStatus = 'Saving…';
    try {
      const next = { ...$state.snapshot(layout), roles: byRole };
      await api('/api/layout', { method: 'PUT', json: next });
      layout = next;
      rolesStatus = 'Roles saved.';
    } catch (e) {
      rolesStatus = `Not saved: ${(e as Error).message}`;
    }
  }

  const playFromHere = () => api('/api/play', { method: 'POST', json: { sequence: name, from_ms: playhead } });

  function laneGradient(lane: any): string {
    if (!lane.events.length || !seq) return 'transparent';
    const stops: string[] = [];
    lane.events.forEach(([t, cells]: [number, string[]], i: number) => {
      const next = lane.events[i + 1]?.[0] ?? seq.duration_ms;
      const c = cells[Math.floor(cells.length / 2)];
      stops.push(`${c} ${(t / seq.duration_ms) * 100}%`, `${c} ${(next / seq.duration_ms) * 100}%`);
    });
    return `linear-gradient(90deg, ${stops.slice(0, 400).join(',')})`;
  }

  function clickRuler(ev: MouseEvent) {
    const r = (ev.currentTarget as HTMLElement).getBoundingClientRect();
    playhead = ((ev.clientX - r.left) / pxPerSec) * 1000;
  }
</script>

{#snippet toolbar()}
  {#if seq}
    <button class="icon-btn" onclick={undo} disabled={!canUndo} aria-keyshortcuts="Control+Z" aria-label="Undo" title="Undo (Ctrl+Z)"><Icon name="arrow-counter-clockwise" /></button>
    <button class="icon-btn" onclick={redo} disabled={!canRedo} aria-keyshortcuts="Control+Shift+Z" aria-label="Redo" title="Redo (Ctrl+Shift+Z)"><Icon name="arrow-clockwise" /></button>
    <button class="icon-btn" onclick={() => (scenePanel ? (scenePanel = false) : openScenes(sel ? 'effect' : 'sequence'))} aria-pressed={scenePanel} aria-label="Scene library" title="Scene library"><Icon name="palette" /></button>
    <button class="btn" class:btn-prominent={dirty} onclick={save} disabled={!dirty}>{dirty ? 'Save' : 'Saved'}</button>
  {/if}
{/snippet}

{#if !seq}
  <p class="muted">Loading {name}…</p>
{:else}
  <div class="page-head">
    <div class="stack-sm">
      <a class="btn btn-plain back" href="/sequences"><Icon name="caret-left" />Sequences</a>
      <h1 class="title-1">{seq.name}</h1>
    </div>
  </div>

  <div class="card bar">
    <span class="row-link song"><Icon name="music-notes" /><span class="t"><b>{seq.audio ? songTitle(seq.audio) : 'No song (lights only)'}</b>{#if seq.audio}<span>{seq.audio}</span>{/if}</span></span>
    <button class="btn btn-sm" onclick={() => (choosingSong = !choosingSong)}>{seq.audio ? 'Change song' : 'Choose a song'}</button>
    {#if seq.audio}<button class="icon-btn" onclick={() => { seq.audio = null; dirty = true; }} aria-label="Remove the song"><Icon name="x" /></button>{/if}
  </div>
  <div class="actions transport">
    <button class="btn" onclick={playFromHere} title={dirty ? 'Plays the saved version; save first to hear your changes' : ''}><Icon name="play" />Play {dirty ? 'saved version ' : ''}from <span class="num">{fmtTime(playhead)}</span></button>
    <div class="field zoom">
      <label for="zoom">Zoom</label>
      <input id="zoom" class="slider" type="range" min="10" max="200" bind:value={pxPerSec} style="--v:{((pxPerSec - 10) / 190) * 100}%" />
      <output for="zoom" class="num">{pxPerSec}</output>
    </div>
  </div>
  {#if status}<p class="subhead muted" aria-live="polite">{status}</p>{/if}

  <div class="editor">
    <div class="names">
      <div class="rowname ruler-name">Time</div>
      {#each seq.timing_tracks as t}<div class="rowname track">{t.name}</div>{/each}
      {#each seq.layers as l, li}
        <div class="rowname layer">
          <button class="layer-name" aria-pressed={layerSel === li} onclick={() => openLayer(li)} aria-label="Layer settings for {l.name}" title="Layer settings">{l.name}{l.generated ? ' (generated)' : ''}</button>
          <button class="icon-btn" onclick={() => addEffect(li)} aria-label="Add effect to {l.name}"><Icon name="plus" /></button>
        </div>
      {/each}
      <div class="rowname"><button class="btn btn-plain btn-sm" onclick={addLayer}><Icon name="plus" />Layer</button></div>
      <div class="rowname section">What each light will do{previewing ? '…' : ''}</div>
      {#each lanes as lane}<div class="rowname lane"><span class="tier">{lane.tier}</span> {lane.name}</div>{/each}
    </div>

    <div class="scroll">
      <div class="canvas" style="width:{width}px">
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="row ruler" onclick={clickRuler}>
          {#each Array.from({ length: Math.ceil(seq.duration_ms / 1000) }) as _, s}
            {#if s % (pxPerSec < 25 ? 10 : 5) === 0}<span class="tick num" style="left:{x(s * 1000)}px">{fmtTime(s * 1000)}</span>{/if}
          {/each}
        </div>
        {#each seq.timing_tracks as t}
          <div class="row track">
            {#each t.marks as m}
              <span class="mark" class:labelled={t.kind === 'sections' || t.kind === 'words'} style="left:{x(m.start_ms)}px" title={m.label}>{t.kind === 'sections' || t.kind === 'words' ? m.label : ''}</span>
            {/each}
          </div>
        {/each}
        {#each seq.layers as l, li}
          <div class="row layer">
            {#each l.effects as e, ei (e.id)}
              <div
                class="tl-step fx"
                aria-pressed={selected?.layer === li && selected?.idx === ei}
                class:locked={e.locked}
                role="button"
                tabindex="0"
                aria-label="{e.type} on {e.target}, {fmtTime(e.start_ms)} to {fmtTime(e.end_ms)}"
                style="left:{x(e.start_ms)}px;width:{Math.max(4, x(e.end_ms - e.start_ms))}px;--fill:{cssGradient(e.palette.colors)}"
                onpointerdown={(ev) => startDrag(ev, li, ei, 'move')}
                onkeydown={(ev) => keyNudge(ev, li, ei)}
                onfocus={() => (selected = { layer: li, idx: ei })}
              >
                <span class="grip l" role="separator" aria-orientation="vertical" aria-label="Resize start" onpointerdown={(ev) => startDrag(ev, li, ei, 'start')}></span>
                <span class="fxlabel">{e.type} · {e.target}</span>
                <span class="grip r" role="separator" aria-orientation="vertical" aria-label="Resize end" onpointerdown={(ev) => startDrag(ev, li, ei, 'end')}></span>
                <i aria-hidden="true"></i>
              </div>
            {/each}
          </div>
        {/each}
        <div class="row"></div>
        <div class="row section"></div>
        {#each lanes as lane}<div class="row lane" style="background:{laneGradient(lane)}"></div>{/each}
        {#if scopeRange}<div class="scope-range" style="left:{x(scopeRange[0])}px;width:{x(scopeRange[1] - scopeRange[0])}px" aria-hidden="true"></div>{/if}
        <div class="playhead" style="left:{x(playhead)}px"></div>
        {#if live.state === 'playing' && live.sequence === name}<div class="playhead live" style="left:{x(live.position)}px"></div>{/if}
      </div>
    </div>
  </div>
  <p class="help">Click the time ruler to move the playhead. Drag an effect to move it, drag its edges to resize, or select it and use the arrow keys.</p>

  <Panel id="song-panel" title="Song">
    <SongPicker selected={seq.audio ?? ''} onpick={(s) => { seq.audio = s.path; dirty = true; choosingSong = false; status = 'Song changed. Save to keep it; the timing tracks still come from the old song until you regenerate.'; }} />
  </Panel>

  <Panel id="layer-settings" title="Layer settings">
    {#if layerObj}
      <p class="subhead muted">{layerObj.effects.length} effect{layerObj.effects.length === 1 ? '' : 's'}</p>
      <label class="label"><span>Name</span><input class="input" bind:value={layerObj.name} oninput={() => (dirty = true)} /></label>
      <label class="label"><span>Blend</span><select bind:value={layerObj.blend} onchange={() => (dirty = true)}>{#each BLENDS as b}<option>{b}</option>{/each}</select></label>
      <div class="field">
        <label for="opacity">Opacity</label>
        <input id="opacity" class="slider" type="range" min="0" max="1" step="0.05" bind:value={layerObj.opacity} oninput={() => (dirty = true)} style="--v:{layerObj.opacity * 100}%" />
        <output for="opacity">{Math.round(layerObj.opacity * 100)}%</output>
      </div>
    {/if}
    {#snippet footer()}
      {#if layerSel !== null}
        <button class="icon-btn" onclick={() => moveLayer(layerSel!, -1)} disabled={layerSel === 0} aria-label="Move layer up"><Icon name="arrow-up" /></button>
        <button class="icon-btn" onclick={() => moveLayer(layerSel!, 1)} disabled={layerSel === seq.layers.length - 1} aria-label="Move layer down"><Icon name="arrow-down" /></button>
        <button class="btn btn-destructive" onclick={() => deleteLayer(layerSel!)} disabled={seq.layers.length === 1}><Icon name="trash" />Delete layer</button>
      {/if}
    {/snippet}
  </Panel>

  <Panel id="effect-settings" title={sel ? sel.type : 'Effect'}>
    {#if sel}
      <p class="subhead muted">{sel.id}{sel.locked ? ' · locked' : ''}{sel.generated_by ? ` · from ${sel.generated_by}` : ''}</p>
      <div class="stage swatch-row">
        {#each sel.palette.colors as c, i}
          <input type="color" value={hex(c)} oninput={(ev) => { sel.palette.colors[i] = rgb((ev.target as HTMLInputElement).value); dirty = true; }} aria-label="Colour {i + 1}" />
        {/each}
        <button class="icon-btn add-colour" onclick={() => { sel.palette.colors.push({ r: 255, g: 255, b: 255 }); dirty = true; }} aria-label="Add colour"><Icon name="plus" /></button>
        {#if sel.palette.colors.length > 1}<button class="icon-btn add-colour" onclick={() => { sel.palette.colors.pop(); dirty = true; }} aria-label="Remove the last colour"><Icon name="x" /></button>{/if}
      </div>
      <div class="form-grid tight">
        <label class="label"><span>Effect</span><select bind:value={sel.type} onchange={() => (dirty = true)}>{#each effectTypes as t}<option>{t}</option>{/each}</select></label>
        <label class="label"><span>On</span><select bind:value={sel.target} onchange={() => (dirty = true)}>{#each targets as t}<option>{t}</option>{/each}</select></label>
        <label class="label"><span>Start (ms)</span><input class="input" type="number" bind:value={sel.start_ms} oninput={() => (dirty = true)} /></label>
        <label class="label"><span>End (ms)</span><input class="input" type="number" bind:value={sel.end_ms} oninput={() => (dirty = true)} /></label>
        {#each ['speed', 'cycles', 'width', 'density', 'decay', 'hz'] as k}
          <label class="label"><span>{k[0].toUpperCase() + k.slice(1)}</span><input class="input" type="number" step="0.05" value={typeof sel.params[k] === 'number' ? Number(sel.params[k].toPrecision(6)) : ''} onchange={(ev) => setNum(k, (ev.target as HTMLInputElement).value)} /></label>
        {/each}
        <label class="label"><span>Brightness at start</span>
          <input class="input" type="number" min="0" max="1" step="0.05" value={sel.params.brightness?.points?.[0]?.y ?? sel.params.brightness ?? 1} onchange={(ev) => setBrightnessRamp((ev.target as HTMLInputElement).value, String(sel.params.brightness?.points?.[1]?.y ?? 1))} />
        </label>
        <label class="label"><span>Brightness at end</span>
          <input class="input" type="number" min="0" max="1" step="0.05" value={sel.params.brightness?.points?.[1]?.y ?? sel.params.brightness ?? 1} onchange={(ev) => setBrightnessRamp(String(sel.params.brightness?.points?.[0]?.y ?? 1), (ev.target as HTMLInputElement).value)} />
        </label>
      </div>
      {#if sel.scene}<p class="help">From scene: <strong>{sel.scene.name}</strong> ({sel.scene.theme}, version {sel.scene.version}). Edit freely; this note is only a record.</p>{/if}
    {/if}
    {#snippet footer()}
      <button class="btn" onclick={() => openScenes('effect')}><Icon name="palette" />Scene colours</button>
      <button class="btn btn-destructive" onclick={removeSelected}><Icon name="trash" />Delete effect</button>
    {/snippet}
  </Panel>

  <Panel id="scene-library" title="Scene library" wide>
    <p class="help"><a href="/scenes">Create or edit your own scenes</a>. Pick a scene, choose where it goes, then apply. Nothing plays on the lights and nothing is saved until you press Save.</p>

    <ScenePicker selected={sceneKey} bind:themes={sceneThemes} onselect={(s) => { sceneKey = s.key; pending = null; }} />

    <fieldset class="stack-sm scope">
      <legend class="headline">Apply to</legend>
      <label class="check"><input type="radio" bind:group={scopeKind} value="effect" onchange={() => (pending = null)} /> Selected effect{#if !sel}<span class="muted"> (select one on the timeline first)</span>{/if}</label>
      <label class="check"><input type="radio" bind:group={scopeKind} value="section" disabled={!sections.length} onchange={() => (pending = null)} /> Song section{#if !sections.length}<span class="muted"> (no analysed sections)</span>{/if}</label>
      {#if scopeKind === 'section' && sections.length}
        <label class="label indent"><span>Section</span>
          <select bind:value={sectionIdx} onchange={() => (pending = null)}>
            {#each sections as s}<option value={s.index}>{s.index + 1}. {s.label} ({fmtTime(s.start_ms)}–{fmtTime(s.end_ms)})</option>{/each}
          </select>
        </label>
      {/if}
      <label class="check"><input type="radio" bind:group={scopeKind} value="range" onchange={() => (pending = null)} /> Time range</label>
      {#if scopeKind === 'range'}
        <div class="indent range">
          <label class="label"><span>From (s)</span><input class="input" type="number" min="0" step="0.1" value={(rangeStart / 1000).toFixed(1)} onchange={(ev) => { rangeStart = Math.max(0, Number((ev.target as HTMLInputElement).value) * 1000); pending = null; }} /></label>
          <button class="btn btn-sm" onclick={() => { rangeStart = Math.round(playhead); pending = null; }}>Start at playhead</button>
          <label class="label"><span>To (s)</span><input class="input" type="number" min="0" step="0.1" value={(rangeEnd / 1000).toFixed(1)} onchange={(ev) => { rangeEnd = Math.min(seq.duration_ms, Number((ev.target as HTMLInputElement).value) * 1000); pending = null; }} /></label>
          <button class="btn btn-sm" onclick={() => { rangeEnd = Math.round(playhead); pending = null; }}>End at playhead</button>
          {#if rangeEnd <= rangeStart}<span class="err">The end must be after the start.</span>{/if}
        </div>
      {/if}
      <label class="check"><input type="radio" bind:group={scopeKind} value="sequence" onchange={() => (pending = null)} /> Entire sequence</label>
    </fieldset>

    {#if scopeKind !== 'effect'}
      <label class="label"><span>Lights</span>
        <select bind:value={sceneTarget} onchange={() => (pending = null)}>
          <option value="">All lights</option>
          {#each targets as t}<option value={t}>{t}</option>{/each}
        </select>
      </label>
      <label class="check-row"><span class="subhead">Also replace locked (hand-edited) effects</span><span class="switch"><input type="checkbox" bind:checked={replaceLocked} onchange={() => (pending = null)} /><span></span></span></label>
    {/if}

    <p class="help"><strong>Palette only</strong> keeps every effect's type, timing and settings and swaps in the scene's colours. <strong>Full scene</strong> also replaces the effects in scope with the scene's own looks, brightness and motion, shaped by the song's sections. Scenes never flash or strobe.</p>
    {#if sceneError}<p class="status status-error" role="alert"><Icon name="warning-circle" />{sceneError}</p>{/if}

    {#if pending}
      <div class="card confirm" role="alertdialog" aria-labelledby="confirm-h" aria-describedby="confirm-d">
        <h3 id="confirm-h">{pending.mode === 'full' ? 'Apply full scene' : 'Apply palette'} to {pending.where}?</h3>
        <p id="confirm-d" class="subhead">{describeSummary(pending.summary)}</p>
        <div class="actions">
          <button class="btn btn-prominent" onclick={confirmScene} disabled={!(pending.summary.recolored + pending.summary.restyled + pending.summary.removed + pending.summary.clipped + pending.summary.added)}>Confirm</button>
          <button class="btn" onclick={() => (pending = null)}>Cancel</button>
        </div>
      </div>
    {/if}

    <details class="roles">
      <summary class="headline">Lighting roles</summary>
      <div class="stack-sm">
        <p class="help">Scenes colour each part of the yard differently: a roofline, uplighting, a quieter pathway. Tell Marquee which lights play which part. Lights without a role use the scene's main palette.</p>
        {#each targets as t}
          <label class="label"><span>{t}</span>
            <select bind:value={roles[t]}>
              <option value="">No role</option>
              {#each Object.entries(ROLE_NAMES) as [id, label]}<option value={id}>{label}</option>{/each}
            </select>
          </label>
        {/each}
        <div class="actions"><button class="btn btn-sm" onclick={saveRoles}>Save roles</button>{#if rolesStatus}<span class="help" aria-live="polite">{rolesStatus}</span>{/if}</div>
      </div>
    </details>

    {#snippet footer()}
      {#if !chosen}<span class="help">Choose a scene first.</span>{/if}
      <button class="btn" onclick={() => applyScene('palette')} disabled={!scopeReady || sceneBusy}>Palette only</button>
      <button class="btn btn-prominent" onclick={() => applyScene('full')} disabled={!scopeReady || sceneBusy}>Apply full scene</button>
    {/snippet}
  </Panel>
{/if}

<style>
  .back { justify-self: start; margin-left: -8px; min-height: 36px; }
  .page-head h1 { overflow-wrap: anywhere; }
  .bar { display: flex; align-items: center; gap: 8px; padding: 8px 8px 8px 16px; }
  .song .t span { font-size: .8125rem; }
  .transport { justify-content: space-between; }
  .zoom { grid-template-columns: auto minmax(120px, 220px) 36px; }
  /* Timeline: rows sit on surface-2 lanes; effects are lit colour on the stage. */
  .editor { display: grid; grid-template-columns: 170px minmax(0, 1fr); background: var(--surface); border-radius: var(--radius-card); overflow: hidden; }
  .names { border-right: 1px solid var(--line); }
  .rowname, .row { height: 48px; border-bottom: 1px solid var(--line); }
  .rowname { display: flex; align-items: center; justify-content: space-between; gap: 4px; padding: 0 4px 0 12px; font-size: .8125rem; overflow: hidden; white-space: nowrap; }
  .rowname.track, .row.track { height: 28px; }
  .rowname.ruler-name, .row.ruler { height: 30px; }
  .rowname.lane, .row.lane { height: 22px; }
  .rowname.lane { gap: 6px; justify-content: flex-start; }
  .rowname.section, .row.section { height: 32px; color: var(--ink-2); }
  .rowname.section { font-weight: 600; }
  .scroll { overflow-x: auto; }
  .canvas { position: relative; min-width: 100%; }
  .row { position: relative; }
  .row.layer { background: var(--surface-2); }
  .row.lane { background-color: var(--stage); }
  .ruler { cursor: pointer; }
  .tick { position: absolute; top: 6px; font-size: .75rem; color: var(--ink-2); border-left: 1px solid var(--line-control); padding-left: 4px; }
  .mark { position: absolute; top: 5px; bottom: 5px; border-left: 1px solid var(--ink-3); font-size: .75rem; padding-left: 3px; white-space: nowrap; color: var(--ink-2); }
  .mark.labelled { color: var(--ink); border-left-color: var(--ink); }
  .fx { padding: 0; align-items: center; touch-action: none; }
  .fx i { background: var(--fill); height: 12px !important; }
  .fx.locked { box-shadow: inset 0 0 0 2px var(--on-stage); }
  .fx[aria-pressed='true'] { z-index: 2; }
  .fxlabel { flex: 1; align-self: flex-start; padding: 6px 4px 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font-size: .75rem; }
  .grip { width: 10px; align-self: stretch; cursor: ew-resize; flex: none; position: relative; z-index: 1; }
  .playhead { position: absolute; top: 0; bottom: 0; width: 2px; background: var(--ink); pointer-events: none; }
  .playhead.live { background: var(--live); }
  .scope-range { position: absolute; top: 0; bottom: 0; background: var(--glass-press); border-left: 2px dashed var(--ink); border-right: 2px dashed var(--ink); pointer-events: none; }
  .layer-name { flex: 1; min-width: 0; min-height: 44px; border: 0; padding: 0; background: none; color: var(--ink); font: inherit; font-weight: 600; text-align: left; overflow: hidden; text-overflow: ellipsis; cursor: pointer; }
  .layer-name[aria-pressed='true'] { color: var(--tint-ink); }
  .rowname .icon-btn { width: 36px; height: 36px; }
  .swatch-row { display: flex; flex-wrap: wrap; gap: 6px; padding: 10px; border-radius: var(--radius-inner); }
  .swatch-row input[type='color'] { border-color: rgba(255, 255, 255, .26); background: transparent; }
  .add-colour { color: var(--on-stage); background: transparent !important; }
  .tight { grid-template-columns: repeat(auto-fill, minmax(min(100%, 140px), 1fr)); }
  .check { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; font-size: .9375rem; min-height: 36px; }
  .indent { margin-left: 28px; }
  .range { display: flex; gap: 8px; align-items: end; flex-wrap: wrap; }
  .range input { width: 6.5rem; }
  .confirm { display: grid; gap: 8px; }
  .roles summary { cursor: pointer; min-height: 44px; display: flex; align-items: center; }
  @media (max-width: 640px) { .editor { grid-template-columns: 112px minmax(0, 1fr); } }
</style>
