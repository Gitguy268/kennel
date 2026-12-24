<script lang="ts">
  import { memoryName, type About } from './logic'
  let { about, cpus = $bindable(), memory = $bindable(), disk = $bindable(), leastDisk = 8, fixedDisk = false }: { about: About; cpus: number; memory: number; disk: number; leastDisk?: number; fixedDisk?: boolean } = $props()
  const most = $derived(Math.floor(about.memory / 512) * 512)
</script>

<label>
  <span>Memory <output>{memoryName(memory)}</output></span>
  <input type="range" min="512" max={most} step="512" bind:value={memory} />
  {#if memory > about.memory * 0.6}<small>This leaves little for the rest of your computer.</small>{/if}
</label>
<label>
  <span>Processors <output>{cpus}</output></span>
  <input type="range" min="1" max={about.cpus} bind:value={cpus} />
</label>
{#if !fixedDisk}
  <label>
    <span>Largest disk size <output>{disk} GB</output></span>
    <input type="range" min={leastDisk} max={Math.max(512, leastDisk)} step={leastDisk % 8 ? 1 : 8} bind:value={disk} />
    <small>It only takes the room it really uses.</small>
  </label>
{/if}

<style>
  label { display: block; }
  span { display: flex; justify-content: space-between; font-weight: 550; margin-bottom: 4px; }
  output { font-variant-numeric: tabular-nums; }
  small { color: var(--soft); font-size: 13px; }
</style>
