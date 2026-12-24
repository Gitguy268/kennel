<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { open } from '@tauri-apps/plugin-dialog'
  import { onMount } from 'svelte'
  import Size from './Size.svelte'
  import { bytes, type About, type Machine, type Snapshot, type System } from './logic'
  let { about, machine, system, act, ask, fail, done }: {
    about: About
    machine: Machine
    system?: System
    act: (c: string, a?: Record<string, unknown>) => Promise<boolean>
    ask: (text: string, yes?: string, act?: () => void) => void
    fail: (e: unknown) => void
    done: () => void
  } = $props()

  // A copy to change; the list of machines is read again all the time.
  // svelte-ignore state_referenced_locally
  let { name, cpus, memory, disk, disc, gpu, vulkan, clipboard } = $state({ ...machine })
  let snapshots = $state<Snapshot[]>([])
  let title = $state('')
  let busy = $state(false)
  const on = $derived(machine.state !== 'off')
  const changed = $derived(name !== machine.name || cpus !== machine.cpus || memory !== machine.memory || disk !== machine.disk || disc !== machine.disc || gpu !== machine.gpu || vulkan !== machine.vulkan || clipboard !== machine.clipboard)

  async function snapshot(action: string, name = '') {
    busy = true
    try {
      snapshots = (await invoke<Snapshot[] | null>('snapshot', { id: machine.id, action, name })) ?? []
      if (action === 'take') title = ''
    } catch (e) {
      fail(e)
    }
    busy = false
  }
  onMount(() => {
    if (machine.family !== 'macos') snapshot('list')
  })

  async function insert() {
    const path = await open({ filters: [{ name: 'Discs', extensions: ['iso', 'img'] }] })
    if (path) disc = path
  }
</script>

<div class="page">
  <div>
    <h1>{machine.name}</h1>
    <p class="soft">{bytes(machine.used)} on your disk.{#if system?.login}{' '}The installation disc signs in with {system.login.replaceAll(':', ' and password ').replaceAll(' root and', ', or root and')}.{/if}</p>
  </div>
  {#if on}<p>Shut the machine down to change something.</p>{/if}

  <fieldset disabled={on || busy}>
    <label class="name">Name <input type="text" bind:value={name} maxlength="60" autocomplete="off" /></label>
    <Size {about} bind:cpus bind:memory bind:disk leastDisk={machine.disk} fixedDisk={machine.family === 'macos'} />
    {#if machine.family !== 'macos'}
      <div>
        <h2>Disc drive</h2>
        <p class="soft path">{disc ?? 'Empty'}</p>
        <div class="row">
          <button class="button" onclick={insert}>Insert a disc</button>
          {#if disc}<button class="button plain" onclick={() => (disc = null)}>Eject</button>{/if}
        </div>
      </div>
      {#if machine.family === 'linux'}
        <label class="check"><input type="checkbox" bind:checked={gpu} /><span>Draw with the graphics card<small>Turn this off if the picture is wrong.</small></span></label>
        {#if about.os === 'linux' && gpu}
          <label class="check"><input type="checkbox" bind:checked={vulkan} /><span>Vulkan<small>Experimental.</small></span></label>
        {/if}
      {/if}
    {/if}
    <label class="check"><input type="checkbox" bind:checked={clipboard} /><span>Share the clipboard<small>Copy and paste text between this computer and the machine. Linux needs the program spice-vdagent for it.</small></span></label>
    <button class="button main save" disabled={!changed || !name.trim()} onclick={() => act('change', { id: machine.id, change: { name, cpus, memory, disk, disc, gpu, vulkan, clipboard } })}>Save</button>
  </fieldset>

  {#if machine.family !== 'macos'}
    <section>
      <h2>Snapshots</h2>
      <p class="soft">A snapshot remembers the whole disk, so you can go back to it later.</p>
      <ul>
        {#each snapshots as s (s.id)}
          <li>
            <span><b>{s.name}</b><small>{new Date(s['date-sec'] * 1000).toLocaleString()}</small></span>
            <button class="button" disabled={on || busy} onclick={() => ask(`Go back to "${s.name}"? Everything that changed in ${machine.name} since then is lost.`, 'Go back', () => snapshot('restore', s.name))}>Go back</button>
            <button class="button plain" disabled={on || busy} onclick={() => ask(`Delete the snapshot "${s.name}"? The machine itself stays as it is.`, 'Delete', () => snapshot('delete', s.name))}>Delete</button>
          </li>
        {/each}
      </ul>
      <form class="new" onsubmit={(e) => (e.preventDefault(), snapshot('take', title))}>
        <input type="text" bind:value={title} placeholder="Name, for example: before the update" aria-label="Name of the new snapshot" maxlength="60" disabled={on || busy} />
        <button class="button" disabled={on || busy || !title.trim()}>Take snapshot</button>
      </form>
    </section>
  {/if}

  <section class="last">
    {#if machine.state === 'running'}
      <button class="button" onclick={() => ask(`Restart ${machine.name} right now? Work that is not saved inside it is lost.`, 'Restart', () => act('power', { id: machine.id, what: 'restart' }))}>Restart</button>
    {/if}
    <button class="button alert" disabled={on} onclick={() => ask(`Move ${machine.name} and everything on its disk to the bin?`, 'Move to bin', async () => (await act('delete', { id: machine.id })) && done())}>Delete machine</button>
  </section>
</div>

<style>
  .page { max-width: 560px; margin: 0 auto; display: grid; gap: 30px; }
  fieldset { border: 0; padding: 0; display: grid; gap: 22px; min-width: 0; }
  fieldset:disabled { opacity: 0.55; }
  .name { display: grid; gap: 6px; font-weight: 550; }
  .name input { font-weight: 400; }
  .path { overflow-wrap: anywhere; margin: 2px 0 8px; }
  .check { display: flex; gap: 12px; align-items: flex-start; font-weight: 550; }
  .check input { margin-top: 2px; }
  small { display: block; color: var(--soft); font-weight: 400; font-size: 13px; }
  .save { justify-self: start; }
  ul { list-style: none; padding: 0; margin: 12px 0; display: grid; gap: 8px; }
  li { display: flex; gap: 8px; align-items: center; }
  li span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .new { display: flex; gap: 10px; }
  .last { display: flex; gap: 10px; border-top: 1px solid var(--line); padding-top: 24px; }
</style>
