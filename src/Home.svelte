<script lang="ts">
  import Mark from './Mark.svelte'
  import Screen from './Screen.svelte'
  import { bytes, WHPX_OFF, type Machine, type System } from './logic'
  let { machines, systems, act, ask, fail, pick, edit }: {
    machines: Machine[]
    systems: System[]
    act: (c: string, a?: Record<string, unknown>) => Promise<boolean>
    ask: (text: string, yes?: string, act?: () => void) => void
    fail: (e: unknown) => void
    pick: () => void
    edit: (id: string) => void
  } = $props()

  /** When each machine was asked to shut down. Some systems ask a question first, or ignore it. */
  let asked = $state<Record<string, number>>({})
  const since = (m: Machine) => (m.state === 'running' && asked[m.id] ? Date.now() - asked[m.id] : 0)
  function shutdown(m: Machine) {
    asked[m.id] = Date.now()
    act('power', { id: m.id, what: 'shutdown' })
  }
  function start(m: Machine) {
    delete asked[m.id]
    act('start', { id: m.id })
  }

  const percent = (m: Machine) => (m.job && m.job.total ? Math.min(100, (m.job.done / m.job.total) * 100) : undefined)
  const off = (m: Machine) => ask(`Turn ${m.name} off right now? Work that is not saved inside it is lost.`, 'Force off', () => act('power', { id: m.id, what: 'off' }))
  const remove = (m: Machine) => ask(`Move ${m.name} to the bin?`, 'Move to bin', () => act('delete', { id: m.id }))
</script>

<div class="top">
  <h1>Your machines</h1>
  <button class={['button', { main: !machines.length }]} onclick={pick}>New machine</button>
</div>

<div class="grid">
  {#each machines as m (m.id)}
    {const system = $derived(systems.find((s) => s.id === m.system))}
    {const p = $derived(percent(m))}
    <article aria-label={m.name}>
      <div class="roof" style:background={system?.icon?.colour ?? 'var(--slate)'}></div>
      <div class="room">
        {#if m.state === 'setup'}
          <div class="setup">
            {#if m.job?.error === 'WHPX_OFF'}
              <p class="error">{WHPX_OFF}</p>
              <button class="button" onclick={() => fail('WHPX_OFF')}>Turn it on</button>
            {:else if m.job?.error}
              <p class="error" title={m.job.error}>{m.job.error}</p>
            {:else if m.job}
              <p>{m.job.step}</p>
              <progress max="100" value={p} aria-label={m.job.step}></progress>
              <p class="numbers">{#if m.job.done && m.job.step.startsWith('Down')}{bytes(m.job.done)}{m.job.total ? ` of ${bytes(m.job.total)}` : ''}{:else if p !== undefined}{Math.round(p)}%{/if}</p>
            {:else}
              <p>Setup stopped halfway. It goes on where it was.</p>
            {/if}
          </div>
        {:else}
          <div class="mark"><Mark system={system ?? { id: 'own', name: m.name, about: '', images: [], icon: null }} size={52} /></div>
          <Screen id={m.id} running={m.state === 'running'} name={m.name} />
        {/if}
      </div>
      <div class="foot">
        <h2 title={m.name}>{m.name}</h2>
        {#if since(m) >= 30000}<p class="soft hint">It is still on. Look in its window: it may be asking you something.</p>{/if}
        <p class="soft state"><i class={{ on: m.state === 'running' }}></i>{{ running: 'On', starting: 'Starting', off: 'Off', setup: m.job?.error ? 'Needs attention' : m.job ? 'Getting ready' : 'Not ready yet' }[m.state]}</p>
        <div class="row">
          {#if m.state === 'running'}
            <button class="button main" disabled={since(m) > 0 && since(m) < 30000} onclick={() => shutdown(m)}>{since(m) > 0 && since(m) < 30000 ? 'Shutting down' : 'Shut down'}</button>
            <button class="button plain" onclick={() => off(m)}>Force off</button>
          {:else if m.state === 'setup'}
            {#if m.job && !m.job.error}
              <button class="button" onclick={() => act('cancel', { id: m.id })}>Pause</button>
            {:else}
              <button class="button main" onclick={() => act('resume', { id: m.id })}>{m.job ? 'Try again' : 'Continue'}</button>
              <button class="button plain" onclick={() => remove(m)}>Delete</button>
            {/if}
          {:else}
            <button class="button main" disabled={m.state === 'starting'} onclick={() => start(m)}>Start</button>
          {/if}
          {#if m.state !== 'setup'}<button class="button plain settings" onclick={() => edit(m.id)}>Settings</button>{/if}
        </div>
      </div>
    </article>
  {/each}
</div>

<style>
  .top { display: flex; align-items: center; justify-content: space-between; margin-bottom: 26px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(310px, 1fr)); gap: 30px 26px; }
  article { min-width: 0; }
  .roof { height: 40px; clip-path: polygon(50% 0, 100% 100%, 0 100%); }
  .room { position: relative; aspect-ratio: 16 / 10; margin: 0 12px; overflow: hidden; color-scheme: dark; background: #343b44; color: #fff; }
  .mark { position: absolute; inset: 0; display: grid; place-items: center; }
  .mark :global(svg) { fill: #fff; }
  .setup { position: absolute; inset: 0; padding: 18px; display: flex; flex-direction: column; justify-content: center; gap: 10px; }
  .error { overflow-y: auto; white-space: pre-line; overflow-wrap: anywhere; -webkit-user-select: text; user-select: text; }
  .numbers { min-height: 1.5em; color: #cdd4dc; }
  progress { width: 100%; height: 8px; accent-color: var(--lamp); }
  .foot { margin: 0 12px; padding: 14px; background: var(--surface); border-radius: 0 0 14px 14px; display: grid; grid-template-columns: 1fr auto; gap: 12px 10px; align-items: center; }
  h2 { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .state { display: flex; align-items: center; gap: 8px; }
  i { width: 10px; height: 10px; border-radius: 50%; background: var(--line); }
  i.on { background: var(--lamp); box-shadow: 0 0 0 4px rgb(242 182 60 / 0.28); }
  .hint { grid-column: 1 / -1; order: 1; font-size: 13px; }
  .foot .row { grid-column: 1 / -1; gap: 4px; }
  .settings { margin-left: auto; }
</style>
