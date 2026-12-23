<script lang="ts">
  // One icon from the Phosphor sprite (/icons.svg). Decorative unless a label is given.
  let { name, label }: { name: string; label?: string } = $props();
</script>

<svg class="i" aria-hidden={label ? undefined : 'true'} role={label ? 'img' : undefined} aria-label={label}><use href="/icons.svg#{name}" /></svg>
