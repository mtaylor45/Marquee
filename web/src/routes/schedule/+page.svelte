<script lang="ts">
  import { onMount } from 'svelte';
  import { beforeNavigate } from '$app/navigation';
  import { api } from '#lib/api';
  import { DAYS, DAY_NAMES, MONTH_NAMES, describeAnchor, describeRule, formatRule, parseRule } from '#lib/rrule';
  import Icon from '#lib/Icon.svelte';
  import { useActions } from '#lib/ui.svelte';

  useActions(() => toolbar);

  let schedules = $state<any[]>([]);
  let playlists = $state<any[]>([]);
  let sequences = $state<string[]>([]);
  let music = $state<any>({ configured: false, players: [] });
  let msg = $state('');
  let loaded = $state(false);
  let saved = $state('');
  const current = $derived(JSON.stringify([schedules, playlists]));
  const dirty = $derived(loaded && current !== saved);

  onMount(async () => {
    [schedules, playlists, sequences] = await Promise.all([api('/api/schedules'), api('/api/playlists'), api('/api/sequences')].map((p) => p.catch(() => [])));
    music = await api('/api/music/players').catch(() => ({ configured: false, players: [] }));
    saved = JSON.stringify([schedules, playlists]);
    loaded = true;
  });

  beforeNavigate((nav) => {
    if (dirty && !confirm('You have unsaved schedule changes. Leave without saving?')) nav.cancel();
  });

  async function save() {
    try {
      await api('/api/playlists', { method: 'PUT', json: playlists });
      await api('/api/schedules', { method: 'PUT', json: schedules });
      saved = JSON.stringify([schedules, playlists]);
      msg = 'Schedule saved.';
    } catch (e) { msg = `Not saved: ${(e as Error).message}`; }
  }

  const uniq = (prefix: string, taken: string[]) => { let n = taken.length + 1; while (taken.includes(`${prefix}${n}`)) n++; return `${prefix}${n}`; };
  const playlistName = (id: string) => playlists.find((p) => p.id === id)?.name ?? 'no playlist';
  const speakerName = (id: string | null | undefined) => music.players.find((p: any) => p.player_id === id)?.name ?? id;
  // A slot's speaker: absent = the default speaker, '' = lights only, else a player id.
  const DEFAULT = '__default';
  const speakerValue = (s: any) => (s.player == null ? DEFAULT : s.player);
  function setSpeaker(s: any, v: string) {
    if (v === DEFAULT) delete s.player;
    else s.player = v;
  }
  function describeSpeaker(s: any) {
    const id = s.player == null ? music.default : s.player;
    return id ? `music on ${speakerName(id)}` : 'lights only';
  }

  function addPlaylist(items: any[] = []) {
    const id = uniq('pl', playlists.map((p) => p.id));
    playlists.push({ id, name: items.length ? 'Evening show' : 'New playlist', items, repeat: true, shuffle: false });
    return id;
  }
  function addSchedule(playlist = playlists[0]?.id ?? '') {
    schedules.push({ id: uniq('s', schedules.map((s) => s.id)), playlist, rrule: 'FREQ=DAILY', start: { kind: 'sunset', offset_min: 15 }, end: { kind: 'clock', hhmm: '22:00' }, priority: 0, curfew: '22:30', enabled: true });
  }
  async function quickStart() {
    const id = addPlaylist(sequences.map((name) => ({ kind: 'sequence', name })));
    addSchedule(id);
    await save();
    if (!dirty) msg = 'Done: every sequence plays each evening from 15 min after sunset until 22:00. Change anything below.';
  }
  function removePlaylist(i: number) {
    const id = playlists[i].id;
    if (schedules.some((s) => s.playlist === id)) { msg = `“${playlists[i].name}” is used by a time slot; change or remove that slot first.`; return; }
    playlists.splice(i, 1);
  }

  // Days, season and end date, edited as chips instead of RRULE text.
  function setRule(s: any, change: (r: ReturnType<typeof parseRule>) => void) {
    const r = parseRule(s.rrule);
    change(r);
    s.rrule = formatRule(r);
  }
  const toggle = <T,>(xs: T[], x: T) => (xs.includes(x) ? xs.filter((y) => y !== x) : [...xs, x]);

  function setKind(owner: any, key: 'start' | 'end', kind: string) {
    owner[key] = kind === 'clock' ? { kind, hhmm: key === 'start' ? '18:00' : '22:00' } : { kind, offset_min: 0 };
  }
  function setOffset(a: any, minutes: number, sign: number) { a.offset_min = Math.abs(Math.round(minutes || 0)) * sign; }
</script>

{#snippet anchor(owner: any, key: 'start' | 'end', label: string)}
  {@const a = owner[key]}
  <fieldset class="anchor">
    <legend>{label}</legend>
    <select value={a.kind} onchange={(e) => setKind(owner, key, (e.target as HTMLSelectElement).value)} aria-label="{label}: based on">
      <option value="sunset">Sunset</option><option value="sunrise">Sunrise</option><option value="clock">A clock time</option>
    </select>
    {#if a.kind === 'clock'}
      <input class="input" type="time" bind:value={a.hhmm} aria-label="{label}: time" />
    {:else}
      <span class="offset">
        <input class="input" type="number" min="0" max="240" step="5" value={Math.abs(a.offset_min ?? 0)} onchange={(e) => setOffset(a, Number((e.target as HTMLInputElement).value), (a.offset_min ?? 0) < 0 ? -1 : 1)} aria-label="{label}: minutes" />
        <span>min</span>
        <select value={(a.offset_min ?? 0) < 0 ? 'before' : 'after'} onchange={(e) => setOffset(a, Math.abs(a.offset_min ?? 0), (e.target as HTMLSelectElement).value === 'before' ? -1 : 1)} aria-label="{label}: before or after">
          <option value="after">after</option><option value="before">before</option>
        </select>
      </span>
    {/if}
  </fieldset>
{/snippet}

{#snippet toolbar()}
  <button class="btn" class:btn-prominent={dirty} onclick={save} disabled={!dirty}>{dirty ? 'Save' : 'Saved'}</button>
{/snippet}

<div class="page-head"><h1 class="large-title">Schedule</h1></div>
<p class="help">Shows start on their own, at a clock time or around sunset, on the days you pick, and always stop by the curfew.</p>
{#if dirty}<p class="status" role="status"><Icon name="info" />Unsaved changes. Press Save at the top.</p>{/if}
{#if msg}<p class="callout" aria-live="polite">{msg}</p>{/if}

{#if loaded && !schedules.length}
  <section class="card stack">
    <h2 class="title-3">Start quickly</h2>
    {#if sequences.length}
      <p class="subhead">Play all {sequences.length} sequence{sequences.length === 1 ? '' : 's'} in a loop every evening, from 15 minutes after sunset until 22:00. You can change everything afterwards.</p>
      <div><button class="btn btn-prominent" onclick={quickStart}><Icon name="moon" />Set up an evening show</button></div>
    {:else}
      <p class="subhead muted">Make a sequence first on the <a href="/sequences">Sequences</a> tab; then come back to choose when it plays.</p>
    {/if}
  </section>
{/if}

<section class="section">
  <h2>When</h2>
  {#each schedules as s, si (s.id)}
    {@const rule = parseRule(s.rrule)}
    <div class="card slot">
      <div class="card-head">
        <label class="switch" title={s.enabled ? 'On' : 'Off'}><input type="checkbox" bind:checked={s.enabled} aria-label="Time slot on" /><span></span></label>
        <p class="summary subhead"><strong>{describeRule(rule)}</strong>, {describeAnchor(s.start)} until {describeAnchor(s.end)}{s.curfew ? ` (never after ${s.curfew})` : ''}: {playlistName(s.playlist)}, {describeSpeaker(s)}{s.enabled ? '' : ' · Off'}</p>
        <button class="icon-btn btn-destructive" onclick={() => schedules.splice(si, 1)} aria-label="Remove this time slot"><Icon name="trash" /></button>
      </div>

      <div class="what">
        <label>Plays
          <select bind:value={s.playlist}>{#each playlists as p}<option value={p.id}>{p.name}</option>{/each}</select>
        </label>
        <label>Music on
          <select value={speakerValue(s)} onchange={(e) => setSpeaker(s, (e.target as HTMLSelectElement).value)}>
            <option value={DEFAULT}>Default speaker{music.default ? ` (${speakerName(music.default)})` : ' (none set)'}</option>
            {#each music.players as p}<option value={p.player_id}>{p.name ?? p.player_id}</option>{/each}
            {#if s.player && !music.players.some((p: any) => p.player_id === s.player)}<option value={s.player}>{s.player} (not found)</option>{/if}
            <option value="">No music (lights only)</option>
          </select>
        </label>
      </div>
      {#if !music.configured && s.player !== ''}
        <p class="muted small-print">Music needs Music Assistant; connect it in <a href="/settings">Settings</a>. Until then this slot plays the lights only.</p>
      {/if}

      {#if rule.advanced}
        <label>Days (RRULE) <input class="input" bind:value={s.rrule} /></label>
        <p class="muted small-print">This rule uses options the day picker can't show, so it is edited as text.</p>
      {:else}
        <fieldset class="chips">
          <legend class="subhead">Days</legend>
          <button type="button" class="chip" aria-pressed={rule.days.length === 7} onclick={() => setRule(s, (r) => (r.days = r.days.length === 7 ? [] : [...DAYS]))}>Every day</button>
          {#each DAYS as d}
            <button type="button" class="chip" aria-pressed={rule.days.includes(d)} onclick={() => setRule(s, (r) => (r.days = toggle(r.days, d)))}>{DAY_NAMES[d]}</button>
          {/each}
        </fieldset>
        <fieldset class="chips">
          <legend class="subhead">Season</legend>
          <button type="button" class="chip" aria-pressed={rule.months.length === 0} onclick={() => setRule(s, (r) => (r.months = []))}>All year</button>
          {#each MONTH_NAMES as m, mi}
            <button type="button" class="chip" aria-pressed={rule.months.includes(mi + 1)} onclick={() => setRule(s, (r) => (r.months = toggle(r.months, mi + 1)))}>{m}</button>
          {/each}
        </fieldset>
        <label class="until">Last night (optional)
          <input class="input" type="date" value={rule.until} onchange={(e) => setRule(s, (r) => (r.until = (e.target as HTMLInputElement).value))} />
        </label>
      {/if}

      <div class="times">
        {@render anchor(s, 'start', 'Starts')}
        {@render anchor(s, 'end', 'Ends')}
        <label class="curfew">Never later than <input class="input" type="time" value={s.curfew ?? ''} onchange={(e) => (s.curfew = (e.target as HTMLInputElement).value || null)} /></label>
      </div>
    </div>
  {/each}
  <div><button class="btn" onclick={() => addSchedule()} disabled={!playlists.length} title={playlists.length ? '' : 'Add a playlist first'}><Icon name="plus" />Add a time slot</button></div>
</section>

<section class="section">
  <h2>What plays</h2>
  {#each playlists as p, pi (p.id)}
    <div class="card">
      <div class="card-head">
        <label class="grow">Name <input class="input" bind:value={p.name} /></label>
        <button class="icon-btn btn-destructive" onclick={() => removePlaylist(pi)} aria-label="Remove playlist {p.name}"><Icon name="trash" /></button>
      </div>
      {#if p.items.length}
        <ol class="list items">
          {#each p.items as item, i}
            <li>
              <span class="num footnote muted">{i + 1}</span>
              <span class="row-link"><span class="t"><b>{item.name ?? item.kind}</b></span></span>
              <span class="trail">
                <button class="icon-btn" disabled={i === 0} onclick={() => p.items.splice(i - 1, 0, p.items.splice(i, 1)[0])} aria-label="Move {item.name ?? item.kind} up"><Icon name="arrow-up" /></button>
                <button class="icon-btn" disabled={i === p.items.length - 1} onclick={() => p.items.splice(i + 1, 0, p.items.splice(i, 1)[0])} aria-label="Move {item.name ?? item.kind} down"><Icon name="arrow-down" /></button>
                <button class="icon-btn" onclick={() => p.items.splice(i, 1)} aria-label="Remove {item.name ?? item.kind}"><Icon name="x" /></button>
              </span>
            </li>
          {/each}
        </ol>
      {:else}
        <p class="muted">Empty: add sequences below.</p>
      {/if}
      <div class="add-row">
        <label>Add a sequence
          <select onchange={(e) => { const v = (e.target as HTMLSelectElement).value; if (v) p.items.push({ kind: 'sequence', name: v }); (e.target as HTMLSelectElement).value = ''; }}>
            <option value="">Choose…</option>{#each sequences as s}<option>{s}</option>{/each}
          </select>
        </label>
        {#if sequences.some((s) => !p.items.some((it: any) => it.name === s))}
          <button class="btn btn-sm" onclick={() => sequences.filter((s) => !p.items.some((it: any) => it.name === s)).forEach((name) => p.items.push({ kind: 'sequence', name }))}>Add all the others</button>
        {/if}
      </div>
      <div class="opts">
        <label class="check-row"><span>Repeat until the time slot ends</span><span class="switch"><input type="checkbox" bind:checked={p.repeat} /><span></span></span></label>
        <label class="check-row"><span>Shuffle</span><span class="switch"><input type="checkbox" bind:checked={p.shuffle} /><span></span></span></label>
      </div>
    </div>
  {/each}
  <div><button class="btn" onclick={() => addPlaylist()}><Icon name="plus" />Add a playlist</button></div>
</section>

<style>
  .card { display: grid; gap: 16px; }
  .slot:has(.card-head input:not(:checked)) > :not(.card-head) { opacity: .6; }
  .card-head { display: flex; gap: 12px; align-items: center; }
  .summary { flex: 1; min-width: 0; }
  .card label:not(.switch):not(.check-row) { display: grid; gap: 6px; color: var(--ink-2); font-size: .9375rem; }
  .grow { flex: 1; }
  .what { display: grid; gap: 12px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr)); }
  .chips { flex-wrap: wrap; }
  .chips legend { width: 100%; color: var(--ink-2); margin-bottom: 6px; }
  .chip { background: var(--surface-2); }
  .until { max-width: 240px; }
  .times { display: flex; gap: 16px 24px; flex-wrap: wrap; align-items: end; }
  .anchor { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .anchor legend { color: var(--ink-2); font-weight: 400; font-size: .9375rem; margin-bottom: 6px; }
  .offset { display: flex; gap: 6px; align-items: center; }
  .offset input { width: 5.5rem; }
  .items { background: var(--surface-2); }
  .items .num { width: 1.5rem; text-align: right; }
  .add-row { display: flex; gap: 12px; align-items: end; flex-wrap: wrap; }
  .opts { display: grid; gap: 0; }
  .small-print { font-size: .8125rem; }
</style>
