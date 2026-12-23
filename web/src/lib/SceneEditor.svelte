<script lang="ts">
  // Form for creating or editing one scene. Saving is the parent's job.
  import { BRIGHTNESS_KEYS, SCENE_EFFECTS, problems, removeColor, setLookType, type SceneInput } from '#lib/sceneEdit';
  import { motionLabel, pct, ROLE_NAMES } from '#lib/scenes';
  import Icon from './Icon.svelte';

  let { value = $bindable(), title, saving = false, error = '', onsave, oncancel }: {
    value: SceneInput;
    title: string;
    saving?: boolean;
    error?: string;
    onsave: () => void;
    oncancel: () => void;
  } = $props();

  let tried = $state(false);
  const issues = $derived(problems(value));
  const uid = Math.random().toString(36).slice(2, 8);
  const up = (h: string) => h.toUpperCase();
  const choices = $derived([...value.colors, ...value.extra_colors.filter((e) => !value.colors.some((c) => up(c.hex) === up(e.hex)))]);

  function submit(ev: SubmitEvent) {
    ev.preventDefault();
    tried = true;
    if (!issues.length) onsave();
  }
  function move(i: number, d: number) {
    const c = [...value.colors];
    [c[i], c[i + d]] = [c[i + d], c[i]];
    value.colors = c;
  }
  function toggleIn(list: string[], hex: string): string[] {
    return list.includes(up(hex)) ? list.filter((h) => h !== up(hex)) : [...list, up(hex)];
  }
  function setHex(i: number, hex: string) {
    const old = up(value.colors[i].hex);
    const nu = up(hex);
    const swap = (hs: string[]) => hs.map((h) => (h === old ? nu : h));
    value.colors[i].hex = nu;
    value.unlit = swap(value.unlit);
    for (const r of Object.keys(value.roles)) value.roles[r] = swap(value.roles[r]);
    for (const l of [value.looks.calm, value.looks.lift, value.looks.sparkle]) if (l) l.colors = swap(l.colors);
  }
</script>

<form class="editor" onsubmit={submit} aria-label={title} novalidate>
  <div class="grid">
    <label>Name <input class="input" bind:value={value.name} required maxlength="80" aria-invalid={tried && !value.name.trim()} /></label>
    <label>Mood <span class="hint">(words separated by commas)</span>
      <input class="input" value={value.mood.join(', ')} onchange={(e) => (value.mood = (e.target as HTMLInputElement).value.split(',').map((m) => m.trim()).filter(Boolean))} placeholder="cosy, warm, festive" />
    </label>
  </div>
  <label>Description <textarea bind:value={value.description} rows="2" placeholder="One line people see in the scene picker"></textarea></label>
  <label>How it should move <span class="hint">(optional, for your own notes)</span><textarea bind:value={value.choreography} rows="2"></textarea></label>

  <fieldset>
    <legend>Colours <span class="hint">in the order they're used</span></legend>
    <ol class="colors">
      {#each value.colors as c, i}
        <li>
          <input type="color" value={c.hex.toLowerCase()} oninput={(e) => setHex(i, (e.target as HTMLInputElement).value)} aria-label="Colour {i + 1}" />
          <input class="input cname" bind:value={c.name} placeholder={c.hex} aria-label="Name of colour {i + 1}" />
          <code>{up(c.hex)}</code>
          <label class="check" title="Used only between brighter colours on pixel lights, never as a fill"><input type="checkbox" checked={value.unlit.includes(up(c.hex))} onchange={() => (value.unlit = toggleIn(value.unlit, c.hex))} /> Dark gap</label>
          <span class="row-actions">
            <button type="button" class="icon-btn" disabled={i === 0} onclick={() => move(i, -1)} aria-label="Move colour {i + 1} up"><Icon name="arrow-up" /></button>
            <button type="button" class="icon-btn" disabled={i === value.colors.length - 1} onclick={() => move(i, 1)} aria-label="Move colour {i + 1} down"><Icon name="arrow-down" /></button>
            <button type="button" class="icon-btn btn-destructive" disabled={value.colors.length === 1} onclick={() => (value = removeColor(value, i))} aria-label="Remove colour {i + 1}"><Icon name="trash" /></button>
          </span>
        </li>
      {/each}
    </ol>
    <button type="button" class="btn btn-sm add" onclick={() => value.colors.push({ name: '', hex: '#FFFFFF' })} disabled={value.colors.length >= 12}><Icon name="plus" />Add a colour</button>
  </fieldset>

  <fieldset>
    <legend>Movement and brightness</legend>
    <label class="range">Motion: <strong>{motionLabel(value.motion)}</strong>
      <input class="slider" type="range" min="0" max="1" step="0.05" bind:value={value.motion} />
    </label>
    <div class="grid">
      {#each BRIGHTNESS_KEYS as b}
        <label class="range">{b.name}: <strong>{value.brightness[b.id] == null ? 'same as no role' : pct(value.brightness[b.id])}</strong>
          <input class="slider" type="range" min="0" max="1" step="0.05" value={value.brightness[b.id] ?? value.brightness.default ?? 0.8} oninput={(e) => (value.brightness[b.id] = Number((e.target as HTMLInputElement).value))} />
        </label>
      {/each}
    </div>
    <p class="hint">Pathway and entrance lights always stay steady and gentle, whatever you choose here.</p>
  </fieldset>

  <fieldset>
    <legend>Effects</legend>
    <div class="grid">
      <label>Quiet parts of the song
        <select value={value.looks.calm.type} onchange={(e) => (value.looks.calm = setLookType(value.looks.calm, (e.target as HTMLSelectElement).value))}>
          {#each SCENE_EFFECTS.filter((x) => x.id !== 'twinkle') as fx}<option value={fx.id}>{fx.name}</option>{/each}
        </select>
      </label>
      <label>Choruses and build-ups
        <select value={value.looks.lift.type} onchange={(e) => (value.looks.lift = setLookType(value.looks.lift, (e.target as HTMLSelectElement).value))}>
          {#each SCENE_EFFECTS.filter((x) => x.id !== 'twinkle') as fx}<option value={fx.id}>{fx.name}</option>{/each}
        </select>
      </label>
    </div>
    <label class="check-row"><span>Add a sparkle layer on pixel lights</span><span class="switch"><input type="checkbox" checked={!!value.looks.sparkle} onchange={(e) => (value.looks.sparkle = (e.target as HTMLInputElement).checked ? { type: 'twinkle', params: { density: 0.1 }, colors: [] } : null)} /><span></span></span></label>
    {#if value.looks.sparkle}
      {@const sp = value.looks.sparkle}
      <div class="indent">
        <label class="range">Sparkle amount: <strong>{pct(Number(sp.params.density ?? 0.1))}</strong>
          <input class="slider" type="range" min="0.02" max="0.4" step="0.02" value={Number(sp.params.density ?? 0.1)} oninput={(e) => (sp.params = { ...sp.params, density: Number((e.target as HTMLInputElement).value) })} />
        </label>
        <div class="chips" role="group" aria-label="Sparkle colours (none chosen means all)">
          <span class="hint">Sparkle colours:</span>
          {#each choices as c}
            <button type="button" class="chip" aria-pressed={sp.colors.includes(up(c.hex))} onclick={() => (sp.colors = toggleIn(sp.colors, c.hex))}><span class="dot" style:background={c.hex}></span>{c.name || up(c.hex)}</button>
          {/each}
        </div>
      </div>
    {/if}
  </fieldset>

  <details>
    <summary>Colours for each part of the yard (optional)</summary>
    <p class="hint">Leave a part empty to use all the scene's colours there.</p>
    {#each Object.entries(ROLE_NAMES) as [role, label]}
      <div class="chips" role="group" aria-label="{label} colours">
        <span class="role">{label}</span>
        {#each choices as c}
          <button type="button" class="chip" aria-pressed={(value.roles[role] ?? []).includes(up(c.hex))} onclick={() => (value.roles[role] = toggleIn(value.roles[role] ?? [], c.hex))}><span class="dot" style:background={c.hex}></span>{c.name || up(c.hex)}</button>
        {/each}
      </div>
    {/each}
  </details>

  {#if tried && issues.length}<ul class="err" role="alert">{#each issues as m}<li>{m}</li>{/each}</ul>{/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  <div class="actions">
    <button class="btn btn-prominent" disabled={saving}>{saving ? 'Saving…' : 'Save scene'}</button>
    <button class="btn" type="button" onclick={oncancel}>Cancel</button>
  </div>
</form>

<style>
  .editor { display: grid; gap: 16px; }
  label:not(.check-row):not(.check) { display: grid; gap: 6px; color: var(--ink-2); font-size: .9375rem; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 200px), 1fr)); gap: 12px; }
  textarea { resize: vertical; }
  fieldset { display: grid; gap: 10px; padding-top: 4px; }
  legend { font-weight: 600; margin-bottom: 6px; }
  .hint { font-size: .8125rem; color: var(--ink-2); font-weight: 400; }
  .colors { display: grid; gap: 8px; }
  .colors li { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .cname { flex: 1; min-width: 110px; }
  code { font-size: .8125rem; color: var(--ink-2); }
  .check { display: flex; gap: 6px; align-items: center; font-size: .875rem; color: var(--ink-2); }
  .row-actions { display: inline-flex; gap: 0; }
  .add { justify-self: start; }
  .range strong { color: var(--ink); font-weight: 600; }
  .indent { display: grid; gap: 8px; }
  .chips { flex-wrap: wrap; align-items: center; }
  .role { min-width: 9rem; color: var(--ink-2); font-size: .9375rem; }
  .chip { display: inline-flex; gap: 6px; align-items: center; }
  .dot { width: 12px; height: 12px; border-radius: 50%; box-shadow: inset 0 0 0 1px rgba(255,255,255,.3); }
  details summary { cursor: pointer; font-weight: 600; min-height: 44px; display: flex; align-items: center; }
  .err { color: var(--stop-ink); }
  .actions { display: flex; gap: 8px; position: sticky; bottom: -20px; padding: 12px 0; background: var(--glass-fill-thick); }
</style>
