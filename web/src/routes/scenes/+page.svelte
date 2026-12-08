<script lang="ts">
  // Browse every scene; create, edit, duplicate and delete your own.
  // Built-in scenes are read-only: duplicating one makes an editable copy.
  import { beforeNavigate } from '$app/navigation';
  import { api } from '#lib/api';
  import ScenePicker from '#lib/ScenePicker.svelte';
  import SceneEditor from '#lib/SceneEditor.svelte';
  import { findScene, motionLabel, type Theme } from '#lib/scenes';
  import { blankScene, fromScene, type SceneInput } from '#lib/sceneEdit';

  const MY = 'my-scenes';
  let themes = $state<Theme[]>([]);
  let selected = $state('');
  let reload = $state(0);
  let msg = $state('');
  let editing = $state<{ mode: 'create' | 'edit'; theme: string; scene?: string; value: SceneInput; start: string } | null>(null);
  let saving = $state(false);
  let saveError = $state('');
  const chosen = $derived(findScene(themes, selected));
  const editable = $derived(chosen?.theme.source === 'project');
  const changed = $derived(!!editing && JSON.stringify(editing.value) !== editing.start);

  beforeNavigate((nav) => {
    if (changed && !confirm('Your scene has unsaved changes. Leave without saving?')) nav.cancel();
  });

  function open(mode: 'create' | 'edit', theme: string, value: SceneInput, scene?: string) {
    editing = { mode, theme, scene, value, start: JSON.stringify(value) };
    saveError = '';
    msg = '';
    queueMicrotask(() => document.getElementById('scene-editor')?.scrollIntoView({ behavior: 'smooth', block: 'start' }));
  }
  const create = () => open('create', MY, blankScene());
  const duplicate = () => chosen && open('create', MY, fromScene(chosen.scene, chosen.theme, true));
  const edit = () => chosen && open('edit', chosen.theme.id, fromScene(chosen.scene, chosen.theme), chosen.scene.id);

  function cancel() {
    if (changed && !confirm('Discard your changes to this scene?')) return;
    editing = null;
  }

  async function save() {
    if (!editing) return;
    saving = true;
    saveError = '';
    try {
      const url = editing.mode === 'create'
        ? `/api/themes/${encodeURIComponent(editing.theme)}/scenes`
        : `/api/themes/${encodeURIComponent(editing.theme)}/scenes/${encodeURIComponent(editing.scene!)}`;
      const r = await api(url, { method: editing.mode === 'create' ? 'POST' : 'PUT', json: editing.value });
      msg = `${editing.mode === 'create' ? 'Created' : 'Saved'} “${editing.value.name.trim()}”.`;
      selected = r.key;
      editing = null;
      reload++;
    } catch (e) {
      saveError = (e as Error).message;
    } finally {
      saving = false;
    }
  }

  async function remove() {
    if (!chosen) return;
    const { theme, scene } = chosen;
    const used: string[] = (await api(`/api/themes/${encodeURIComponent(theme.id)}/scenes/${encodeURIComponent(scene.id)}/usage`).catch(() => ({ sequences: [] }))).sequences;
    const note = used.length
      ? `\n\n${used.length} sequence${used.length === 1 ? ' has' : 's have'} effects from it (${used.join(', ')}). They keep those effects and still play.`
      : '';
    if (!confirm(`Delete the scene “${scene.name}”? This can't be undone.${note}`)) return;
    try {
      const r = await api(`/api/themes/${encodeURIComponent(theme.id)}/scenes/${encodeURIComponent(scene.id)}`, { method: 'DELETE' });
      msg = `Deleted “${scene.name}”.${r.collection_removed ? ` ${theme.name} is now empty and was removed.` : ''}`;
      selected = '';
      if (editing?.scene === scene.id) editing = null;
      reload++;
    } catch (e) {
      msg = `Couldn't delete it: ${(e as Error).message}`;
    }
  }
</script>

<div class="head">
  <h1>Scenes</h1>
  <button class="primary" onclick={create}>New scene</button>
</div>
<p class="muted">A scene is a palette plus how it moves. Use scenes when generating a sequence or in the editor's Scene library. Built-in scenes can't be changed, but you can duplicate one and edit the copy.</p>
{#if msg}<p aria-live="polite">{msg}</p>{/if}

<div class="layout">
  <div class="browse">
    {#key reload}
      <ScenePicker bind:themes {selected} onselect={(s) => { selected = s.key; }} />
    {/key}
  </div>

  {#if chosen && !editing}
    <aside class="detail" aria-labelledby="detail-h">
      <h2 id="detail-h">{chosen.scene.name}</h2>
      <p class="muted">{chosen.theme.name} · {editable ? 'yours' : chosen.theme.source === 'builtin' ? 'built-in' : 'read-only'}</p>
      <div class="swatches">{#each chosen.scene.palette as c}<span class="sw" style="background:{c.hex}" title="{c.name} {c.hex}"></span>{/each}</div>
      <p>{chosen.scene.description}</p>
      {#if chosen.scene.choreography}<p class="muted">{chosen.scene.choreography}</p>{/if}
      <p class="muted">Motion: {motionLabel(chosen.scene.motion)}{chosen.scene.mood.length ? ` · ${chosen.scene.mood.join(', ')}` : ''}</p>
      <div class="actions">
        {#if editable}
          <button class="primary" onclick={edit}>Edit</button>
        {/if}
        <button onclick={duplicate}>Duplicate{editable ? '' : ' and edit'}</button>
        {#if editable}<button class="danger" onclick={remove}>Delete</button>{/if}
      </div>
    </aside>
  {:else if !editing}
    <aside class="detail hint"><p class="muted">Pick a scene to see it, edit it or make a copy.</p></aside>
  {/if}
</div>

{#if editing}
  <div id="scene-editor">
    <SceneEditor bind:value={editing.value} title={editing.mode === 'create' ? 'New scene' : `Edit ${editing.value.name || 'scene'}`} {saving} error={saveError} onsave={save} oncancel={cancel} />
  </div>
{/if}

<style>
  .head { display: flex; justify-content: space-between; align-items: center; gap: 1rem; flex-wrap: wrap; }
  .layout { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 1rem; align-items: start; margin-bottom: 1rem; }
  .browse { background: var(--panel); border-radius: var(--r-lg); padding: 1rem; min-width: 0; }
  .detail { background: var(--panel); border-radius: var(--r-lg); padding: 1rem; position: sticky; top: 9rem; }
  .detail h2 { margin: 0; }
  .swatches { display: flex; gap: 3px; margin: .5rem 0; }
  .sw { flex: 1; height: 28px; border-radius: 4px; }
  .actions { display: flex; gap: .5rem; flex-wrap: wrap; }
  .danger { border-color: var(--danger); color: var(--danger); }
  @media (max-width: 860px) { .layout { grid-template-columns: 1fr; } .detail { position: static; } }
</style>
