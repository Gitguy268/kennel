// Stands in for the Rust side, so the interface can be tested and photographed in a plain browser.
{
  const machines = window.machines ?? []
  const calls = (window.calls = [])
  const fails = (window.fails = {})
  const callbacks = {}
  const listeners = {}
  let n = 0
  const pictures = window.pictures ?? {}
  const answers = {
    about: () => ({ os: 'macos', arch: 'arm64', cpus: 10, memory: 16384, version: '0.1.0', systems: window.systems, folder: '/Users/ada/Kennel', ...window.host }),
    machines: () => structuredClone(machines),
    create: ({ wish }) => {
      const { url, file, ...m } = wish
      machines.push({ ...m, id: `0000000${++n}`, disc: file ?? null, gpu: true, vulkan: false, clipboard: true, used: 0, state: 'setup', job: { step: 'Downloading', done: 1.2e9, total: 4.6e9, error: null } })
    },
    start: ({ id }) => void (machines.find((m) => m.id === id).state = 'running'),
    power: ({ id }) => void (window.deaf || (machines.find((m) => m.id === id).state = 'off')),
    cancel: ({ id }) => void (machines.find((m) => m.id === id).job = null),
    resume: ({ id }) => void (machines.find((m) => m.id === id).job = { step: 'Checking the download', done: 0, total: 0, error: null }),
    change: ({ id, change }) => void Object.assign(machines.find((m) => m.id === id), change),
    delete: ({ id }) => void machines.splice(machines.findIndex((m) => m.id === id), 1),
    preview: ({ id }) => {
      if (!pictures[id]) throw 'No picture yet.'
      return Uint8Array.from(atob(pictures[id]), (c) => c.charCodeAt(0)).buffer
    },
    snapshot: ({ action, name }) => {
      const list = (window.snapshots ??= [])
      if (action === 'take') list.push({ id: String(list.length + 1), name, 'date-sec': 1798000000 })
      if (action === 'delete') list.splice(list.findIndex((s) => s.name === name), 1)
      return structuredClone(list)
    },
    inspect: ({ file }) => {
      if (!window.contents) throw 'This is not a disc.'
      return { what: 'disc', arch: 'arm64', legacy: false, windows: false, language: null, label: '', ...window.contents, file }
    },
    leftovers: () => 3.4e9,
    'plugin:dialog|open': () => window.chosen ?? null,
    'plugin:event|listen': ({ event, handler }) => ((listeners[event] ??= []).push(callbacks[handler]), 1),
  }
  window.emit = (event, payload) => (listeners[event] ?? []).forEach((f) => f({ event, id: 1, payload }))
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main', windowLabel: 'main' } },
    transformCallback: (f) => ((callbacks[++n] = f), n),
    invoke: async (command, args = {}) => {
      calls.push([command, args])
      if (fails[command]) throw fails[command]
      return answers[command]?.(args)
    },
  }
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
}
