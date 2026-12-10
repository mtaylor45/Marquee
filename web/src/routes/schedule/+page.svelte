<script lang="ts">
  import { onMount } from 'svelte';
  import { beforeNavigate } from '$app/navigation';
  import { api } from '#lib/api';
  import { DAYS, DAY_NAMES, MONTH_NAMES, describeAnchor, describeRule, formatRule, parseRule } from '#lib/rrule';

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
      <input type="time" bind:value={a.hhmm} aria-label="{label}: time" />
    {:else}
      <span class="offset">
        <input type="number" min="0" max="240" step="5" value={Math.abs(a.offset_min ?? 0)} onchange={(e) => setOffset(a, Number((e.target as HTMLInputElement).value), (a.offset_min ?? 0) < 0 ? -1 : 1)} aria-label="{label}: minutes" />
        <span>min</span>
        <select value={(a.offset_min ?? 0) < 0 ? 'before' : 'after'} onchange={(e) => setOffset(a, Math.abs(a.offset_min ?? 0), (e.target as HTMLSelectElement).value === 'before' ? -1 : 1)} aria-label="{label}: before or after">
          <option value="after">after</option><option value="before">before</option>
        </select>
      </span>
    {/if}
  </fieldset>
{/snippet}

<div class="head">
  <h1>Schedule</h1>
  <div class="save">
    {#if dirty}<span class="unsaved">Unsaved changes</span>{/if}
    <button class="primary" onclick={save} disabled={!dirty}>Save schedule</button>
  </div>
</div>
<p class="muted">Shows start on their own, at a clock time or around sunset, on the days you pick, and always stop by the curfew.</p>
{#if msg}<p aria-live="polite">{msg}</p>{/if}

{#if loaded && !schedules.length}
  <section class="quick">
    <h2>Start quickly</h2>
    {#if sequences.length}
      <p>Play all {sequences.length} sequence{sequences.length === 1 ? '' : 's'} in a loop every evening, from 15 minutes after sunset until 22:00. You can change everything afterwards.</p>
      <button class="primary" onclick={quickStart}>Set up an evening show</button>
    {:else}
      <p class="muted">Make a sequence first on the <a href="/sequences">Sequences</a> page; then come back to choose when it plays.</p>
    {/if}
  </section>
{/if}

<section>
  <h2>When</h2>
  {#each schedules as s, si (s.id)}
    {@const rule = parseRule(s.rrule)}
    <div class="card" class:off={!s.enabled}>
      <div class="card-head">
        <label class="check"><input type="checkbox" bind:checked={s.enabled} /> {s.enabled ? 'On' : 'Off'}</label>
        <p class="summary"><strong>{describeRule(rule)}</strong>, {describeAnchor(s.start)} until {describeAnchor(s.end)}{s.curfew ? ` (never after ${s.curfew})` : ''}: {playlistName(s.playlist)}, {describeSpeaker(s)}</p>
        <button class="small" onclick={() => schedules.splice(si, 1)} aria-label="Remove this time slot">Remove</button>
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
        <label>Days (RRULE) <input bind:value={s.rrule} /></label>
        <p class="muted small-print">This rule uses options the day picker can't show, so it is edited as text.</p>
      {:else}
        <fieldset class="chips">
          <legend>Days</legend>
          <button type="button" class="chip" aria-pressed={rule.days.length === 7} onclick={() => setRule(s, (r) => (r.days = r.days.length === 7 ? [] : [...DAYS]))}>Every day</button>
          {#each DAYS as d}
            <button type="button" class="chip" aria-pressed={rule.days.includes(d)} onclick={() => setRule(s, (r) => (r.days = toggle(r.days, d)))}>{DAY_NAMES[d]}</button>
          {/each}
        </fieldset>
        <fieldset class="chips">
          <legend>Season</legend>
          <button type="button" class="chip" aria-pressed={rule.months.length === 0} onclick={() => setRule(s, (r) => (r.months = []))}>All year</button>
          {#each MONTH_NAMES as m, mi}
            <button type="button" class="chip" aria-pressed={rule.months.includes(mi + 1)} onclick={() => setRule(s, (r) => (r.months = toggle(r.months, mi + 1)))}>{m}</button>
          {/each}
        </fieldset>
        <label class="until">Last night (optional)
          <input type="date" value={rule.until} onchange={(e) => setRule(s, (r) => (r.until = (e.target as HTMLInputElement).value))} />
        </label>
      {/if}

      <div class="times">
        {@render anchor(s, 'start', 'Starts')}
        {@render anchor(s, 'end', 'Ends')}
        <label class="curfew">Never later than <input type="time" value={s.curfew ?? ''} onchange={(e) => (s.curfew = (e.target as HTMLInputElement).value || null)} /></label>
      </div>
    </div>
  {/each}
  <button onclick={() => addSchedule()} disabled={!playlists.length} title={playlists.length ? '' : 'Add a playlist first'}>Add a time slot</button>
</section>

<section>
  <h2>What plays</h2>
  {#each playlists as p, pi (p.id)}
    <div class="card">
      <div class="card-head">
        <label class="grow">Name <input bind:value={p.name} /></label>
        <button class="small" onclick={() => removePlaylist(pi)} aria-label="Remove playlist {p.name}">Remove</button>
      </div>
      {#if p.items.length}
        <ol class="items">
          {#each p.items as item, i}
            <li>
              <span>{item.name ?? item.kind}</span>
              <span class="row-actions">
                <button class="small" disabled={i === 0} onclick={() => p.items.splice(i - 1, 0, p.items.splice(i, 1)[0])} aria-label="Move {item.name ?? item.kind} up">↑</button>
                <button class="small" disabled={i === p.items.length - 1} onclick={() => p.items.splice(i + 1, 0, p.items.splice(i, 1)[0])} aria-label="Move {item.name ?? item.kind} down">↓</button>
                <button class="small" onclick={() => p.items.splice(i, 1)} aria-label="Remove {item.name ?? item.kind}">Remove</button>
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
          <button class="small" onclick={() => sequences.filter((s) => !p.items.some((it: any) => it.name === s)).forEach((name) => p.items.push({ kind: 'sequence', name }))}>Add all the others</button>
        {/if}
      </div>
      <div class="opts">
        <label class="check"><input type="checkbox" bind:checked={p.repeat} /> Repeat until the time slot ends</label>
        <label class="check"><input type="checkbox" bind:checked={p.shuffle} /> Shuffle</label>
      </div>
    </div>
  {/each}
  <button onclick={() => addPlaylist()}>Add a playlist</button>
</section>

<style>
  section { margin-bottom: 2rem; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 1rem; flex-wrap: wrap; }
  .save { display: flex; gap: .75rem; align-items: center; }
  .unsaved { color: var(--bulb); font-size: .9rem; }
  .quick { background: var(--panel); border-radius: var(--r-lg); padding: 1rem 1.25rem; border-left: 4px solid var(--bulb); }
  .quick h2 { margin-top: 0; }
  .card { background: var(--panel); border-radius: var(--r-lg); padding: 1rem; margin-bottom: 1rem; display: grid; gap: .85rem; }
  .card.off { opacity: .65; }
  .card-head { display: flex; gap: 1rem; align-items: center; flex-wrap: wrap; }
  .summary { flex: 1; margin: 0; min-width: 200px; }
  .card label { display: grid; gap: .3rem; color: var(--muted); }
  .grow { flex: 1; }
  .what { display: grid; gap: .85rem; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); }
  .check { display: flex !important; align-items: center; gap: .5rem; }
  fieldset { border: 0; padding: 0; margin: 0; min-width: 0; }
  legend { color: var(--muted); padding: 0; margin-bottom: .3rem; }
  .chips { display: flex; flex-wrap: wrap; gap: .3rem; }
  .chips legend { width: 100%; }
  .chip { min-height: 32px; padding: .2rem .6rem; font-size: .85rem; border-radius: 999px; }
  .chip[aria-pressed='true'] { background: var(--bulb); color: #241a00; border-color: var(--bulb); font-weight: 700; }
  .until { max-width: 220px; }
  .times { display: flex; gap: 1.5rem; flex-wrap: wrap; align-items: end; }
  .anchor { display: flex; gap: .4rem; align-items: center; flex-wrap: wrap; }
  .offset { display: flex; gap: .3rem; align-items: center; }
  .offset input { width: 5rem; }
  .items { margin: 0; padding-left: 1.4rem; display: grid; gap: .2rem; }
  .items li > * { vertical-align: middle; }
  .items li { padding: .15rem 0; }
  .items li span:first-child { margin-right: .6rem; }
  .row-actions { display: inline-flex; gap: .3rem; }
  .add-row, .opts { display: flex; gap: 1rem; align-items: end; flex-wrap: wrap; }
  .small { min-height: 30px; padding: .2rem .5rem; font-size: .8rem; }
  .small-print { font-size: .85rem; margin: 0; }
</style>
