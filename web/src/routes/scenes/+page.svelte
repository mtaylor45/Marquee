<script lang="ts">
  // Browse every scene; create, edit, duplicate and delete your own.
  // Built-in scenes are read-only: duplicating one makes an editable copy.
  import { beforeNavigate } from '$app/navigation';
  import { api } from '#lib/api';
  import ScenePicker from '#lib/ScenePicker.svelte';
  import SceneEditor from '#lib/SceneEditor.svelte';
  import { findScene, motionLabel, type Theme } from '#lib/scenes';
  import { blankScene, fromScene, type SceneInput } from '#lib/sceneEdit';
  import Icon from '#lib/Icon.svelte';
  import Panel from '#lib/Panel.svelte';
  import { ui, useActions } from '#lib/ui.svelte';

  useActions(() => toolbar);
  // The editor panel can't be closed with unsaved changes by accident.
  $effect(() => {
    if (editing && ui.panel !== 'scene-editor') {
      if (changed && !confirm('Discard your changes to this scene?')) ui.open('scene-editor');
      else editing = null;
    }
  });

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
    ui.open('scene-editor');
  }
  const create = () => open('create', MY, blankScene());
  const duplicate = () => chosen && open('create', MY, fromScene(chosen.scene, chosen.theme, true));
  const edit = () => chosen && open('edit', chosen.theme.id, fromScene(chosen.scene, chosen.theme), chosen.scene.id);

  function cancel() {
    if (changed && !confirm('Discard your changes to this scene?')) return;
    editing = null;
    ui.close();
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
      ui.open('scene-detail');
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
      ui.close();
      reload++;
    } catch (e) {
      msg = `Couldn't delete it: ${(e as Error).message}`;
    }
  }
</script>

{#snippet toolbar()}
  <button class="btn" onclick={create}><Icon name="plus" />New scene</button>
{/snippet}

<div class="page-head"><h1 class="large-title">Scenes</h1></div>
<p class="help">A scene is a palette plus how it moves. Use scenes when generating a sequence or in the editor's scene library. Built-in scenes can't be changed, but you can duplicate one and edit the copy.</p>
{#if msg}<p class="callout" aria-live="polite">{msg}</p>{/if}

{#key reload}
  <ScenePicker bind:themes {selected} onselect={(s) => { selected = s.key; ui.open('scene-detail'); }} />
{/key}

<Panel id="scene-detail" title={chosen?.scene.name ?? 'Scene'}>
  {#if chosen}
    <p class="subhead muted">{chosen.theme.name} · {editable ? 'Yours' : chosen.theme.source === 'builtin' ? 'Built-in' : 'Read-only'}</p>
    <div class="stage art" role="img" aria-label="Colours: {chosen.scene.palette.map((c) => c.name).join(', ')}">
      {#each chosen.scene.palette as c}<span class="sw" class:unlit={chosen.scene.unlit.includes(c.id)} style:background={chosen.scene.unlit.includes(c.id) ? null : c.hex} title="{c.name} {c.hex}"></span>{/each}
    </div>
    <ul class="list names">
      {#each chosen.scene.palette as c}<li><span class="dot" style:background={c.hex}></span><span class="row-link"><span class="t"><b>{c.name}</b></span></span><code>{c.hex.toUpperCase()}</code></li>{/each}
    </ul>
    <p class="body">{chosen.scene.description}</p>
    {#if chosen.scene.choreography}<p class="help">{chosen.scene.choreography}</p>{/if}
    <p class="help">Motion: {motionLabel(chosen.scene.motion)}{chosen.scene.mood.length ? ` · ${chosen.scene.mood.join(', ')}` : ''}</p>
  {/if}
  {#snippet footer()}
    {#if editable}<button class="btn btn-prominent" onclick={edit}><Icon name="pencil-simple" />Edit</button>{/if}
    <button class="btn" onclick={duplicate}><Icon name="copy" />Duplicate{editable ? '' : ' and edit'}</button>
    {#if editable}<button class="btn btn-destructive" onclick={remove}><Icon name="trash" />Delete</button>{/if}
  {/snippet}
</Panel>

<Panel id="scene-editor" title={editing ? (editing.mode === 'create' ? 'New scene' : `Edit ${editing.value.name || 'scene'}`) : 'Scene'} wide>
  {#if editing}
    <SceneEditor bind:value={editing.value} title={editing.mode === 'create' ? 'New scene' : `Edit ${editing.value.name || 'scene'}`} {saving} error={saveError} onsave={save} oncancel={cancel} />
  {/if}
</Panel>

<style>
  .art { display: flex; gap: 3px; height: 72px; padding: 10px; }
  .sw { flex: 1; border-radius: 6px; }
  .sw.unlit { box-shadow: inset 0 0 0 1px rgba(255, 255, 255, .26); margin: 22px 0; }
  .names li { min-height: 44px; }
  .dot { width: 16px; height: 16px; border-radius: 50%; flex: none; box-shadow: inset 0 0 0 1px rgba(255,255,255,.3); }
  code { font-size: .8125rem; color: var(--ink-2); }
</style>
