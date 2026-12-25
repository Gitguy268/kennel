<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { listen } from '@tauri-apps/api/event'
  import { onMount } from 'svelte'
  import Mark from './Mark.svelte'
  import Size from './Size.svelte'
  import { best, bytes, defaults, freeName, versionName, versions, type About, type Machine, type System } from './logic'
  let { about, machines, system, file, act, own, done }: { about: About; machines: Machine[]; system: System; file?: string; act: (c: string, a?: Record<string, unknown>) => Promise<boolean>; own: () => void; done: () => void } = $props()

  // The screen is made anew for every system, so the first values are the right ones.
  // svelte-ignore state_referenced_locally
  const start = defaults(about, system)
  // svelte-ignore state_referenced_locally
  const list = versions(system, about.arch)
  let image = $state(best(list))
  // svelte-ignore state_referenced_locally
  let name = $state(freeName(system.name, machines.map((m) => m.name)))
  let user = $state('')
  let { cpus, memory, disk } = $state(start)
  let busy = $state(false)
  let waiting = $state(false)

  const family = $derived(system.family ?? 'linux')
  const arch = $derived(image?.arch ?? about.arch)
  const slow = $derived(arch !== about.arch)
  const fromMicrosoft = $derived(family === 'windows' && !file)

  async function create(url?: string) {
    if (busy) return
    busy = true
    const wish = { name, system: system.id, family, arch, cpus, memory, disk, url: file ? undefined : (url ?? (image?.url || undefined)), file, user }
    if (await act('create', { wish })) done()
    busy = false
  }

  async function press() {
    if (!fromMicrosoft) return create()
    waiting = await act('windows_page', { arch: about.arch })
  }

  onMount(() => {
    const heard = listen<string>('windows-disc', (e) => fromMicrosoft && create(e.payload))
    return () => {
      heard.then((stop) => stop())
      if (waiting) act('close_windows_page')
    }
  })
</script>

<div class="page">
  <div class="sign" style:background={system.icon?.colour ?? 'var(--slate)'}><Mark {system} size={84} /></div>
  <form onsubmit={(e) => (e.preventDefault(), press())}>
    <div>
      <h1>{system.name}</h1>
      <p class="soft about">{system.about}
        {#if system.site}<button type="button" class="link" onclick={() => act('open_link', { url: system.site })}>Website</button>{/if}</p>
    </div>

    {#if !file && list.length > 1}
      <label>Version
        <select bind:value={image}>
          {#each list as i (i.url)}<option value={i}>{versionName(i, about.arch)}</option>{/each}
        </select>
      </label>
    {/if}
    {#if family !== 'linux'}
      <label>Your name in {system.name}
        <input type="text" bind:value={user} maxlength="20" placeholder="User" autocomplete="off" spellcheck="false" />
      </label>
    {/if}

    {#if slow}<p>This system is made for {arch === 'x64' ? 'Intel and AMD' : 'Arm'} processors. Kennel imitates one, which is many times slower.</p>{/if}
    {#if fromMicrosoft}
      <p>Microsoft's own page opens. Choose Windows 11 and your language there, and press the download button. Kennel takes over from there.</p>
    {/if}
    {#if family === 'windows'}
      <p class="soft">The account gets no password. You need your own Windows licence; without one Windows runs, but asks you to activate it. Setup skips the check for a TPM chip.</p>
    {:else if family === 'macos'}
      <p class="soft">Experimental: the full installation has not been tested yet. The download is about 26 GB. The password of the account is "kennel".</p>
    {/if}
    {#if !file && image && !image.hash}<p class="soft">The makers publish no strong checksum for this download, so Kennel can't check that it arrived unchanged.</p>{/if}

    <details>
      <summary>Change settings</summary>
      <div class="more">
        <label>Name <input type="text" bind:value={name} maxlength="60" autocomplete="off" /></label>
        <Size {about} bind:cpus bind:memory bind:disk leastDisk={Math.max(8, system.disk ?? 0)} />
      </div>
    </details>

    <div class="row">
      <button class="button main big" disabled={busy || !name.trim()}>{fromMicrosoft ? (waiting ? 'Open the page again' : 'Get it from Microsoft') : 'Create'}</button>
      {#if fromMicrosoft}<button type="button" class="button" onclick={own}>Use an .iso I have</button>{/if}
      {#if !file && image?.size}<span class="soft">{bytes(image.size)} to download</span>{/if}
    </div>
  </form>
</div>

<style>
  .page { display: grid; grid-template-columns: minmax(180px, 300px) minmax(0, 1fr); gap: 48px; align-items: start; }
  .sign { aspect-ratio: 1; border-radius: 22px; display: grid; place-items: center; }
  form { display: grid; gap: 20px; max-width: 520px; }
  .about { margin-top: 8px; }
  label { display: grid; gap: 6px; font-weight: 550; }
  label > * { font-weight: 400; }
  summary { font-weight: 550; padding: 4px 0; }
  .more { display: grid; gap: 18px; padding: 14px 0 4px; }
  .big { padding: 12px 26px; font-size: 16px; }
  @media (max-width: 760px) {
    .page { grid-template-columns: 1fr; gap: 24px; }
    .sign { aspect-ratio: auto; height: 130px; }
  }
</style>
