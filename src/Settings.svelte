<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { open } from '@tauri-apps/plugin-dialog'
  import { bytes, type About } from './logic'
  let { about, act, moved }: { about: About; act: (c: string, a?: Record<string, unknown>) => Promise<boolean>; moved: (folder: string) => void } = $props()
  let old = $state(0)
  const count = () => invoke<number>('leftovers').then((n) => (old = n))
  count()

  async function choose() {
    const folder = await open({ directory: true, defaultPath: about.folder })
    if (folder && (await act('set_folder', { folder }))) moved(folder)
  }
</script>

<div class="page">
  <h1>Preferences</h1>
  <section>
    <h2>Folder for machines</h2>
    <p class="path">{about.folder}</p>
    <p class="soft">Another folder starts empty. Machines you already have stay in the old one and come back when you choose it again.</p>
    <button class="button" onclick={choose}>Choose another folder</button>
  </section>
  <section>
    <h2>Old downloads</h2>
    <p class="soft">{old ? `${bytes(old)} of discs that no machine uses.` : 'There are no discs without a machine.'}</p>
    <button class="button" disabled={!old} onclick={async () => (await act('clear_downloads'), count())}>Move to bin</button>
  </section>
  <section>
    <h2>About</h2>
    <p class="soft">Kennel {about.version}. Machines run in QEMU, a separate program under the GNU GPL.</p>
    <button class="button" onclick={() => act('open_link', { url: 'https://github.com/Gitguy268/kennel' })}>Source code and licences</button>
  </section>
</div>

<style>
  .page { max-width: 560px; margin: 0 auto; display: grid; gap: 34px; }
  section { display: grid; gap: 8px; justify-items: start; }
  .path { overflow-wrap: anywhere; -webkit-user-select: text; user-select: text; }
</style>
