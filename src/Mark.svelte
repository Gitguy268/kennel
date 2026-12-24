<script lang="ts">
  import { ink, type System } from './logic'
  let { system, size = 34 }: { system?: System; size?: number } = $props()
  const letters = $derived((system?.name ?? '?').replace(/[^\p{L}\p{N} ]/gu, '').split(' ').map((w) => w[0]).join('').slice(0, 2))
</script>

{#if system?.icon}
  <svg viewBox="0 0 24 24" width={size} height={size} fill={ink(system.icon.colour)} aria-hidden="true"><path d={system.icon.path} /></svg>
{:else}
  <span style:font-size="{size * 0.8}px" aria-hidden="true">{letters}</span>
{/if}

<style>
  span { color: #fff; font-weight: 700; line-height: 1; letter-spacing: -0.03em; }
  svg { display: block; }
</style>
