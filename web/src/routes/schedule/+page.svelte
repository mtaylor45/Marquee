<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';

  let schedules = $state<any[]>([]);
  let playlists = $state<any[]>([]);
  let sequences = $state<string[]>([]);
  let msg = $state('');

  onMount(async () => {
    [schedules, playlists, sequences] = await Promise.all([api('/api/schedules'), api('/api/playlists'), api('/api/sequences')].map((p) => p.catch(() => [])));
  });

  function startText(a: any) {
    if (a.kind === 'clock') return a.hhmm;
    const off = a.offset_min ? ` ${a.offset_min > 0 ? '+' : '−'}${Math.abs(a.offset_min)} min` : '';
    return `${a.kind}${off}`;
  }

  async function save() {
    try {
      await api('/api/playlists', { method: 'PUT', json: playlists });
      await api('/api/schedules', { method: 'PUT', json: schedules });
      msg = 'Schedule saved.';
    } catch (e) { msg = `Not saved: ${(e as Error).message}`; }
  }

  function addPlaylist() {
    playlists.push({ id: `pl${playlists.length + 1}`, name: 'New playlist', items: [], repeat: true, shuffle: false });
  }
  function addSchedule() {
    schedules.push({ id: `s${schedules.length + 1}`, playlist: playlists[0]?.id ?? '', rrule: 'FREQ=DAILY', start: { kind: 'sunset', offset_min: 15 }, end: { kind: 'clock', hhmm: '22:00' }, priority: 0, curfew: '22:30', enabled: true });
  }
</script>

<h1>Schedule</h1>
<p class="muted">Shows start on their own: at a clock time or relative to sunset, on the days you pick, and always stop at the curfew.</p>

<section>
  <h2>When</h2>
  {#each schedules as s}
    <div class="card">
      <label class="check"><input type="checkbox" bind:checked={s.enabled} /> {s.enabled ? 'On' : 'Off'}</label>
      <label>Playlist <select bind:value={s.playlist}>{#each playlists as p}<option value={p.id}>{p.name}</option>{/each}</select></label>
      <label>Days (RRULE) <input bind:value={s.rrule} /></label>
      <label>Start
        <select bind:value={s.start.kind}><option value="sunset">Sunset</option><option value="sunrise">Sunrise</option><option value="clock">Clock time</option></select>
        {#if s.start.kind === 'clock'}<input bind:value={s.start.hhmm} placeholder="18:00" />{:else}<input type="number" bind:value={s.start.offset_min} aria-label="Minutes after" />{/if}
      </label>
      <label>End <input bind:value={s.end.hhmm} placeholder="22:00" /></label>
      <label>Curfew <input bind:value={s.curfew} placeholder="22:30" /></label>
      <p class="muted">Starts at {startText(s.start)}.</p>
    </div>
  {/each}
  <button onclick={addSchedule}>Add a time slot</button>
</section>

<section>
  <h2>What plays</h2>
  {#each playlists as p}
    <div class="card">
      <label>Name <input bind:value={p.name} /></label>
      <ol>
        {#each p.items as item, i}<li>{item.name ?? item.kind} <button class="small" onclick={() => p.items.splice(i, 1)}>Remove</button></li>{/each}
      </ol>
      <label>Add a sequence
        <select onchange={(e) => { const v = (e.target as HTMLSelectElement).value; if (v) p.items.push({ kind: 'sequence', name: v }); (e.target as HTMLSelectElement).value = ''; }}>
          <option value="">Choose…</option>{#each sequences as s}<option>{s}</option>{/each}
        </select>
      </label>
      <label class="check"><input type="checkbox" bind:checked={p.repeat} /> Repeat until the slot ends</label>
    </div>
  {/each}
  <button onclick={addPlaylist}>Add a playlist</button>
</section>

<button class="primary" onclick={save}>Save schedule</button>
{#if msg}<p aria-live="polite">{msg}</p>{/if}

<style>
  section { margin-bottom: 2rem; }
  .card { background: var(--panel); border-radius: var(--r-lg); padding: 1rem; margin-bottom: 1rem; display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: .75rem; }
  .card label { display: grid; gap: .3rem; color: var(--muted); }
  .check { display: flex !important; align-items: center; gap: .5rem; }
  .card ol, .card p { grid-column: 1 / -1; margin: 0; }
  .small { min-height: 30px; padding: .2rem .5rem; font-size: .8rem; }
</style>
