<script lang="ts">
  // A sheet on phones and a panel on the right on wide screens (guide §7).
  // One open at a time; Escape, the close button and the background close it.
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';
  import { ui } from './ui.svelte';

  let { id, title, wide = false, children, footer }: { id: string; title: string; wide?: boolean; children: Snippet; footer?: Snippet } = $props();
  const open = $derived(ui.panel === id);
</script>

<aside class="panel glass-thick" class:open class:wide {id} aria-labelledby="{id}-title" tabindex="-1" aria-hidden={!open} inert={!open}>
  <div class="panel-head">
    <h2 class="title-2" id="{id}-title">{title}</h2>
    <button class="icon-btn" onclick={() => ui.close()} aria-label="Close"><Icon name="x" /></button>
  </div>
  <div class="panel-scroll">
    {#if open}{@render children()}{/if}
  </div>
  {#if footer && open}<div class="panel-foot">{@render footer()}</div>{/if}
</aside>
