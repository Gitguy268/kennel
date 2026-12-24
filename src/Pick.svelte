<script lang="ts">
  import Mark from './Mark.svelte'
  import { ink, native, possible, search, type About, type System } from './logic'
  let { about, systems, own, pick }: { about: About; systems: System[]; own: () => void; pick: (s: System) => void } = $props()
  let query = $state('')
  let slow = $state(false)
  const found = $derived(search(systems, query).filter((s) => possible(s, about.arch)))
  const shown = $derived(found.filter((s) => slow || native(s, about.arch)))
  const hidden = $derived(found.length - shown.length)
</script>

<h1>What do you want to run?</h1>
<div class="tools">
  <!-- svelte-ignore a11y_autofocus -->
  <input type="search" placeholder="Search {found.length} systems" aria-label="Search systems" bind:value={query} autofocus />
  <button class="button" onclick={own}>Use my own file</button>
</div>

<div class="grid">
  {#each shown as s (s.id)}
    <button class="card" style:background={s.icon?.colour ?? 'var(--slate)'} style:color={ink(s.icon?.colour ?? '#59636f')} onclick={() => pick(s)}>
      <Mark system={s} size={44} />
      <span>{s.name}{#if !native(s, about.arch)}<small>Slow here</small>{/if}</span>
    </button>
  {/each}
</div>

{#if hidden}
  <div class="more">
    <p class="soft">{hidden} more {hidden === 1 ? 'is' : 'are'} made for Intel and AMD processors. They work on this Mac too, but slowly.</p>
    <button class="button" onclick={() => (slow = true)}>Show them</button>
  </div>
{:else if !shown.length}
  <p class="soft none">Nothing here is called "{query}". If you have its .iso file, choose "Use my own file".</p>
{/if}

<style>
  .tools { display: flex; gap: 10px; margin: 20px 0 26px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(172px, 1fr)); gap: 14px; }
  .card { aspect-ratio: 1.12; border: 0; border-radius: 14px; padding: 18px; display: flex; flex-direction: column; justify-content: space-between; align-items: flex-start; text-align: left; font-weight: 650; font-size: 19px; line-height: 1.2; }
  .card:hover { box-shadow: 0 0 0 3px var(--ground), 0 0 0 5px var(--ink); }
  small { display: block; font-size: 13px; font-weight: 450; margin-top: 3px; }
  .more { margin-top: 30px; display: flex; gap: 18px; align-items: center; justify-content: space-between; }
  .none { margin-top: 8px; }
</style>
