<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { getCurrentWebview } from '@tauri-apps/api/webview'
  import { open } from '@tauri-apps/plugin-dialog'
  import { onMount, tick } from 'svelte'
  import Create from './Create.svelte'
  import Edit from './Edit.svelte'
  import Home from './Home.svelte'
  import Pick from './Pick.svelte'
  import Settings from './Settings.svelte'
  import { everything, fileTitle, MACOS, WINDOWS, type About, type Contents, type Machine, type System } from './logic'

  type Screen = { name: 'home' } | { name: 'pick' } | { name: 'settings' } | { name: 'create'; system: System; file?: string } | { name: 'edit'; id: string }
  let about = $state<About>()
  let machines = $state<Machine[]>([])
  let screen = $state<Screen>({ name: 'home' })
  let question = $state<{ text: string; yes?: string; act?: () => void }>()
  let dialog = $state<HTMLDialogElement>()
  let dropping = $state(false)

  const systems = $derived(about ? everything(about) : [])
  const mac = navigator.userAgent.includes('Mac')

  async function ask(text: string, yes?: string, act?: () => void) {
    question = { text, yes, act }
    await tick()
    if (!dialog!.open) dialog!.showModal()
  }

  function fail(e: unknown) {
    const text = String(e)
    if (text !== 'WHPX_OFF') return void ask(text)
    ask('Windows has the part that runs machines at full speed turned off. Kennel can turn it on. Windows asks for your permission, and you need to restart the computer once.', 'Turn it on', () =>
      invoke('enable_whpx').then(() => ask('Restart the computer, then start the machine again.'), fail),
    )
  }

  async function refresh() {
    try {
      machines = await invoke<Machine[]>('machines')
    } catch (e) {
      console.error(e)
    }
  }

  /** Runs a command, shows what went wrong, and looks at the machines again. */
  async function act(command: string, args: Record<string, unknown> = {}): Promise<boolean> {
    try {
      const going = invoke(command, args)
      if (command === 'start') setTimeout(refresh, 150)
      await going
      return true
    } catch (e) {
      fail(e)
      return false
    } finally {
      await refresh()
    }
  }

  async function ownFile(path?: string | null) {
    path ??= await open({ filters: [{ name: 'Discs and disks', extensions: ['iso', 'img', 'ipsw', 'qcow2', 'vmdk', 'vdi', 'vhd', 'vhdx', 'raw'] }, { name: 'All files', extensions: ['*'] }] })
    if (!path) return
    try {
      const c = await invoke<Contents>('inspect', { file: path })
      const own: System = { id: 'own', name: fileTitle(path, c.label), about: c.what === 'disk' ? 'A copy is made. Your file stays as it is.' : 'Your own disc.', images: [], legacy: c.legacy }
      const system = c.what === 'ipsw' ? MACOS : c.windows ? WINDOWS : own
      // The processor it is for; the name of a version is not known.
      screen = { name: 'create', file: path, system: { ...system, images: [{ release: '', edition: '', arch: c.arch ?? about!.arch, url: '', size: 0 }] } }
    } catch (e) {
      fail(e)
    }
  }

  onMount(() => {
    let gone = false
    let timer: ReturnType<typeof setTimeout>
    async function watch() {
      await refresh()
      const busy = machines.some((m) => m.state === 'setup' || m.state === 'starting')
      if (!gone) timer = setTimeout(watch, busy ? 700 : 2000)
    }
    invoke<About>('about').then(async (a) => {
      await refresh()
      about = a
      if (!machines.length) screen = { name: 'pick' }
      watch()
    }, fail)
    const drop = getCurrentWebview().onDragDropEvent(({ payload: p }) => {
      dropping = p.type === 'enter' || p.type === 'over'
      if (p.type === 'drop' && p.paths[0]) ownFile(p.paths[0])
    })
    return () => {
      gone = true
      clearTimeout(timer)
      drop.then((stop) => stop())
    }
  })
</script>

<div class={['app', { mac }]}>
  <header data-tauri-drag-region>
    {#if screen.name !== 'home' && machines.length}
      <button class="button plain" onclick={() => (screen = { name: 'home' })}>Back to machines</button>
    {:else if screen.name !== 'home' && screen.name !== 'pick'}
      <button class="button plain" onclick={() => (screen = { name: 'pick' })}>Back</button>
    {/if}
    <span class="space" data-tauri-drag-region></span>
    {#if screen.name === 'home' || screen.name === 'pick'}
      <button class="button plain" onclick={() => (screen = { name: 'settings' })}>Preferences</button>
    {/if}
  </header>
  <main>
    {#if !about}
      <!-- Only for the blink before the first answer. -->
    {:else if screen.name === 'home'}
      <Home {machines} {systems} {act} {ask} pick={() => (screen = { name: 'pick' })} edit={(id) => (screen = { name: 'edit', id })} />
    {:else if screen.name === 'pick'}
      <Pick {about} {systems} own={() => ownFile()} pick={(system) => (screen = { name: 'create', system })} />
    {:else if screen.name === 'settings'}
      <Settings {about} {act} moved={(folder) => (about!.folder = folder)} />
    {:else if screen.name === 'create'}
      <Create {about} {machines} system={screen.system} file={screen.file} {act} own={() => ownFile()} done={() => (screen = { name: 'home' })} />
    {:else if screen.name === 'edit'}
      {const id = $derived(screen.id)}
      {const machine = $derived(machines.find((m) => m.id === id))}
      {#if machine}
        <Edit {about} {machine} system={systems.find((s) => s.id === machine.system)} {act} {ask} {fail} done={() => (screen = { name: machines.length ? 'home' : 'pick' })} />
      {/if}
    {/if}
  </main>
</div>

{#if dropping}<div class="drop">Drop your disc here</div>{/if}

<dialog bind:this={dialog} aria-labelledby="question">
  <p id="question">{question?.text}</p>
  <div class="row">
    <button class={['button', { main: !question?.yes }]} onclick={() => dialog!.close()}>{question?.yes ? 'Cancel' : 'OK'}</button>
    {#if question?.yes}
      <button class="button main" onclick={() => { const act = question!.act!; dialog!.close(); act() }}>{question.yes}</button>
    {/if}
  </div>
</dialog>

<style>
  .app { height: 100%; display: flex; flex-direction: column; }
  header { flex: none; height: 56px; padding: 0 20px; display: flex; align-items: center; }
  .mac header { padding-left: 88px; }
  .space { flex: 1; height: 100%; }
  main { flex: 1; overflow-y: auto; padding: 12px max(32px, calc(50vw - 520px)) 48px; }
  .drop { position: fixed; inset: 14px; display: grid; place-items: center; border-radius: 18px; background: var(--button); color: var(--on-button); font-size: 26px; font-weight: 650; opacity: 0.94; }
</style>
