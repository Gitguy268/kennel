<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'
  let { id, running, name }: { id: string; running: boolean; name: string } = $props()
  let picture = $state<string>()

  async function look() {
    try {
      const fresh = URL.createObjectURL(new Blob([await invoke<ArrayBuffer>('preview', { id })], { type: 'image/png' }))
      if (picture) URL.revokeObjectURL(picture)
      picture = fresh
    } catch {
      // No picture yet; the plain wall stays.
    }
  }

  onMount(() => {
    look()
    const timer = setInterval(() => running && document.hasFocus() && look(), 5000)
    return () => {
      clearInterval(timer)
      if (picture) URL.revokeObjectURL(picture)
    }
  })
</script>

{#if picture}<img src={picture} class={{ running }} alt="Screen of {name}" draggable="false" />{/if}

<style>
  img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; object-position: top; filter: grayscale(1) brightness(0.45); }
  img.running { filter: none; }
</style>
