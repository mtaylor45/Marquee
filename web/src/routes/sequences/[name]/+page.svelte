<script lang="ts">
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { api, fmtTime, hex, rgb } from '#lib/api';
  import { live } from '#lib/live.svelte';
  import { applyDrag, cssGradient, nextId, type Effect } from '#lib/timeline';
  import SongPicker from '#lib/SongPicker.svelte';
  import { title as songTitle } from '#lib/songs';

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

  const targets = $derived([...layout.fixtures.map((f: any) => f.id), ...layout.groups.map((g: any) => g.id)]);
  const beats = $derived<number[]>(seq?.timing_tracks.find((t: any) => t.kind === 'beats')?.marks.map((m: any) => m.start_ms) ?? []);
  const width = $derived(seq ? (seq.duration_ms / 1000) * pxPerSec : 0);
  const sel = $derived<Effect | null>(selected && seq ? seq.layers[selected.layer].effects[selected.idx] : null);
  const x = (ms: number) => (ms / 1000) * pxPerSec;

  onMount(async () => {
    [seq, layout, effectTypes] = await Promise.all([
      api(`/api/sequences/${encodeURIComponent(name)}`),
      api('/api/layout'),
      api('/api/effects').then((r) => r.effects),
    ]);
    loadPreview();
  });

  async function loadPreview() {
    lanes = (await api(`/api/sequences/${encodeURIComponent(name)}/preview`).catch(() => ({ lanes: [] }))).lanes;
  }

  async function save() {
    status = 'Saving…';
    try {
      await api(`/api/sequences/${encodeURIComponent(name)}`, { method: 'PUT', json: seq });
      seq = await api(`/api/sequences/${encodeURIComponent(name)}`);
      dirty = false;
      status = 'Saved. Edited effects are now locked, so regeneration keeps them.';
      loadPreview();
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

{#if !seq}
  <p class="muted">Loading {name}…</p>
{:else}
  <div class="head">
    <h1>{seq.name}</h1>
    <div class="actions">
      <label class="zoom">Zoom <input type="range" min="10" max="200" bind:value={pxPerSec} /></label>
      <button onclick={playFromHere}>Play from {fmtTime(playhead)}</button>
      <button class="primary" onclick={save} disabled={!dirty}>Save changes</button>
    </div>
  </div>
  <div class="song-row">
    <span class="muted">Song:</span>
    <strong>{seq.audio ? songTitle(seq.audio) : 'None (lights only)'}</strong>
    {#if seq.audio}<span class="muted path">{seq.audio}</span>{/if}
    <button class="small" onclick={() => (choosingSong = !choosingSong)}>{choosingSong ? 'Close' : seq.audio ? 'Change song' : 'Choose a song'}</button>
    {#if seq.audio}<button class="small" onclick={() => { seq.audio = null; dirty = true; }}>Remove song</button>{/if}
  </div>
  {#if choosingSong}
    <div class="song-picker">
      <SongPicker selected={seq.audio ?? ''} onpick={(s) => { seq.audio = s.path; dirty = true; choosingSong = false; status = 'Song changed. Save to keep it; the timing tracks still come from the old song until you regenerate.'; }} />
    </div>
  {/if}
  {#if status}<p class="muted" aria-live="polite">{status}</p>{/if}

  <div class="editor">
    <div class="names">
      <div class="rowname ruler-name">Time</div>
      {#each seq.timing_tracks as t}<div class="rowname track">{t.name}</div>{/each}
      {#each seq.layers as l, li}
        <div class="rowname layer">
          <span>{l.name}{l.generated ? ' (generated)' : ''}</span>
          <button class="small" onclick={() => addEffect(li)} aria-label="Add effect to {l.name}">Add</button>
        </div>
      {/each}
      <div class="rowname"><button class="small" onclick={addLayer}>Add layer</button></div>
      <div class="rowname section">What each light will do</div>
      {#each lanes as lane}<div class="rowname lane"><span class="tier {lane.tier}">{lane.tier}</span> {lane.name}</div>{/each}
    </div>

    <div class="scroll">
      <div class="canvas" style="width:{width}px">
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="row ruler" onclick={clickRuler}>
          {#each Array.from({ length: Math.ceil(seq.duration_ms / 1000) }) as _, s}
            {#if s % (pxPerSec < 25 ? 10 : 5) === 0}<span class="tick" style="left:{x(s * 1000)}px">{fmtTime(s * 1000)}</span>{/if}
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
                class="fx"
                class:sel={selected?.layer === li && selected?.idx === ei}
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
              </div>
            {/each}
          </div>
        {/each}
        <div class="row"></div>
        <div class="row section"></div>
        {#each lanes as lane}<div class="row lane" style="background:{laneGradient(lane)}"></div>{/each}
        <div class="playhead" style="left:{x(playhead)}px"></div>
        {#if live.state === 'playing' && live.sequence === name}<div class="playhead live" style="left:{x(live.position)}px"></div>{/if}
      </div>
    </div>
  </div>

  {#if sel}
    <aside class="inspector" aria-label="Effect settings">
      <h2>{sel.type} <span class="muted">{sel.id}{sel.locked ? ', locked' : ''}{sel.generated_by ? `, from ${sel.generated_by}` : ''}</span></h2>
      <div class="grid">
        <label>Effect <select bind:value={sel.type} onchange={() => (dirty = true)}>{#each effectTypes as t}<option>{t}</option>{/each}</select></label>
        <label>On <select bind:value={sel.target} onchange={() => (dirty = true)}>{#each targets as t}<option>{t}</option>{/each}</select></label>
        <label>Start (ms) <input type="number" bind:value={sel.start_ms} oninput={() => (dirty = true)} /></label>
        <label>End (ms) <input type="number" bind:value={sel.end_ms} oninput={() => (dirty = true)} /></label>
        {#each ['speed', 'cycles', 'width', 'density', 'decay', 'hz'] as k}
          <label>{k} <input type="number" step="0.05" value={typeof sel.params[k] === 'number' ? sel.params[k] : ''} onchange={(ev) => setNum(k, (ev.target as HTMLInputElement).value)} /></label>
        {/each}
        <label>Brightness ramp
          <span class="ramp">
            <input type="number" min="0" max="1" step="0.05" value={sel.params.brightness?.points?.[0]?.y ?? sel.params.brightness ?? 1} onchange={(ev) => setBrightnessRamp((ev.target as HTMLInputElement).value, String(sel.params.brightness?.points?.[1]?.y ?? 1))} aria-label="Brightness at start" />
            <input type="number" min="0" max="1" step="0.05" value={sel.params.brightness?.points?.[1]?.y ?? sel.params.brightness ?? 1} onchange={(ev) => setBrightnessRamp(String(sel.params.brightness?.points?.[0]?.y ?? 1), (ev.target as HTMLInputElement).value)} aria-label="Brightness at end" />
          </span>
        </label>
      </div>
      <div class="palette">
        {#each sel.palette.colors as c, i}
          <input type="color" value={hex(c)} oninput={(ev) => { sel.palette.colors[i] = rgb((ev.target as HTMLInputElement).value); dirty = true; }} aria-label="Colour {i + 1}" />
        {/each}
        <button class="small" onclick={() => { sel.palette.colors.push({ r: 255, g: 255, b: 255 }); dirty = true; }}>Add colour</button>
        {#if sel.palette.colors.length > 1}<button class="small" onclick={() => { sel.palette.colors.pop(); dirty = true; }}>Remove colour</button>{/if}
      </div>
      <button onclick={removeSelected}>Delete effect</button>
    </aside>
  {/if}
{/if}

<style>
  .song-row { display: flex; gap: .5rem; align-items: center; flex-wrap: wrap; margin-bottom: .75rem; }
  .song-row .path { font-size: .8rem; overflow-wrap: anywhere; }
  .song-picker { background: var(--panel); border-radius: var(--r-lg); padding: 1rem; margin-bottom: 1rem; max-width: 720px; }
  .head { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 1rem; }
  .actions { display: flex; gap: .5rem; align-items: center; flex-wrap: wrap; }
  .zoom { display: flex; gap: .4rem; align-items: center; color: var(--muted); }
  .editor { display: grid; grid-template-columns: 170px 1fr; background: var(--panel); border-radius: var(--r-lg); overflow: hidden; }
  .names { border-right: 1px solid var(--line); }
  .rowname, .row { height: 40px; border-bottom: 1px solid var(--line); }
  .rowname { display: flex; align-items: center; justify-content: space-between; gap: .3rem; padding: 0 .5rem; font-size: .85rem; overflow: hidden; white-space: nowrap; }
  .rowname.track, .row.track { height: 26px; }
  .rowname.ruler-name, .row.ruler { height: 28px; }
  .rowname.lane, .row.lane { height: 22px; }
  .rowname.section, .row.section { height: 30px; color: var(--muted); }
  .scroll { overflow-x: auto; }
  .canvas { position: relative; min-width: 100%; }
  .row { position: relative; }
  .ruler { cursor: pointer; }
  .tick { position: absolute; top: 4px; font-size: .72rem; color: var(--muted); border-left: 1px solid var(--line); padding-left: 3px; }
  .mark { position: absolute; top: 4px; bottom: 4px; border-left: 1px solid var(--live); opacity: .55; font-size: .7rem; padding-left: 2px; white-space: nowrap; }
  .mark.labelled { opacity: 1; color: var(--live); }
  .fx { position: absolute; top: 5px; bottom: 5px; border-radius: var(--r-sm); background: var(--fill); display: flex; align-items: center; cursor: grab; touch-action: none; box-shadow: inset 0 0 0 1px rgba(255,255,255,.25); }
  .fx.locked { box-shadow: inset 0 0 0 2px var(--ink); }
  .fx.sel { outline: 3px solid var(--bulb); outline-offset: 1px; z-index: 2; }
  .fxlabel { flex: 1; font-size: .72rem; color: #10131f; font-weight: 700; padding: 0 6px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; background: rgba(255,255,255,.45); border-radius: 4px; margin: 0 2px; }
  .grip { width: 8px; align-self: stretch; cursor: ew-resize; }
  .playhead { position: absolute; top: 0; bottom: 0; width: 2px; background: var(--bulb); pointer-events: none; }
  .playhead.live { background: var(--live); }
  .small { min-height: 30px; padding: .2rem .55rem; font-size: .8rem; }
  .inspector { margin-top: 1rem; background: var(--panel); border-radius: var(--r-lg); padding: 1rem; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: .75rem; margin-bottom: .75rem; }
  .grid label { display: grid; gap: .25rem; font-size: .85rem; color: var(--muted); min-width: 0; }
  .grid input, .grid select { width: 100%; min-width: 0; }
  .ramp { display: flex; gap: .3rem; } .ramp input { width: 50%; }
  .palette { display: flex; gap: .4rem; align-items: center; flex-wrap: wrap; margin-bottom: .75rem; }
  .palette input[type='color'] { width: 44px; height: 44px; padding: 2px; }
  @media (max-width: 640px) { .editor { grid-template-columns: 110px 1fr; } }
</style>
