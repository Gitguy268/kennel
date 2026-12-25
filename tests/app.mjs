/**
 * Drives the real app with a real machine: creates Alpine Linux, boots it, logs in, uses the
 * network, closes Kennel, opens it again, and takes and restores a snapshot.
 *   npx tauri build --debug --no-bundle --features e2e
 *   KENNEL_ENGINE=<folder of the engine> node tests/app.mjs <path to the kennel program> [x64]
 * With x64 on an Arm Mac it imitates an Intel computer. SLOW=1 allows more time, for computers
 * without hardware virtualization.
 */
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { existsSync, globSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const [program, arch = ''] = process.argv.slice(2)
const temp = realpathSync(mkdtempSync(join(tmpdir(), 'kennel-app-')))
const slow = !!(arch || process.env.SLOW)
const home = join(temp, 'home')
// Windows only accepts folders that exist.
for (const f of ['Roaming', 'Local']) mkdirSync(join(home, 'AppData', f), { recursive: true })

// The machine reports here once someone is logged in and the network works.
let heard = 0
const server = createServer((req, res) => {
  if (req.url === '/heard') return res.end(String(heard))
  if (req.url === '/hello') heard++
  res.end('hello\n')
})
await new Promise((r) => server.listen(0, '0.0.0.0', r))
const port = server.address().port

/** Runs inside the window. `part` is 1 before and 2 after Kennel was closed. */
async function inside(part, arch, port, folder, slow, imported) {
  const invoke = window.__TAURI_INTERNALS__.invoke
  const steps = {}
  const errors = []
  window.addEventListener('error', (e) => errors.push(e.error?.stack ?? e.message))
  window.addEventListener('unhandledrejection', (e) => errors.push(e.reason?.stack ?? String(e.reason)))
  let last = performance.now()
  const done = (name) => {
    steps[name] = Math.round(performance.now() - last)
    last = performance.now()
  }
  const wait = (ms) => new Promise((r) => setTimeout(r, ms))
  const until = async (what, check, limit = 20000) => {
    const end = performance.now() + limit
    while (performance.now() < end) {
      const v = await check()
      if (v) return v
      await wait(50)
    }
    throw new Error('Never happened: ' + what + '\nErrors: ' + errors.join('\n') + '\nOn screen: ' + document.body.innerText.slice(0, 1500))
  }
  const button = (text) => [...document.querySelectorAll('dialog[open] button, .app button')].find((b) => b.textContent.trim().startsWith(text) && !b.disabled)
  const press = async (text, limit) => (await until('button ' + text, () => button(text), limit)).click()
  const fill = (el, v) => {
    el.value = v
    el.dispatchEvent(new Event('input', { bubbles: true }))
  }
  const only = async () => (await invoke('machines'))[0]
  const state = (s, limit) => until('state ' + s, async () => (await only())?.state === s, limit)
  const names = { ' ': 'spc', '\n': 'ret', '-': 'minus', '/': 'slash', '.': 'dot', ';': 'semicolon', ':': ['shift', 'semicolon'] }
  const type = async (id, text) => {
    for (const c of text) {
      const keys = [names[c] ?? (/[A-Z]/.test(c) ? ['shift', c.toLowerCase()] : c)].flat().map((data) => ({ type: 'qcode', data }))
      await invoke('e2e_qmp', { id, command: 'send-key', args: { keys, 'hold-time': 20 } })
      await wait(45)
    }
  }
  const ok = (what, value) => {
    if (!value) throw new Error(what)
  }
  try {
    if (part === 1) {
      await invoke('set_folder', { folder })
      fill(await until('search field', () => document.querySelector('[type=search]')), 'alpine')
      await press('Alpine Linux')
      if (arch) {
        const select = await until('versions', () => document.querySelector('select'))
        select.selectedIndex = [...select.options].findIndex((o) => o.textContent.includes('Intel'))
        select.dispatchEvent(new Event('change', { bubbles: true }))
      }
      done('choose')
      await press('Create')
      await until('machine is on', async () => {
        const m = await only()
        if (m?.job?.error) throw new Error(m.job.error)
        const said = document.querySelector('dialog[open] p')?.textContent
        if (said) throw new Error(said)
        return m?.state === 'running'
      }, 240000)
      done('download and start')
      const m = await only()
      ok('no picture', (await until('picture', () => invoke('preview', { id: m.id }).catch(() => 0))).byteLength > 200)
      ok('OpenGL did not start', (await only()).gpu)
      const heard = async () => Number(await invoke('e2e_heard', { port }))
      const end = performance.now() + (slow ? 400000 : 75000)
      // Typing too early lands in the start menu. The picture stands still once Alpine asks for a name.
      let still = 0
      let before = 0
      while (still < 8 && performance.now() < end) {
        await wait(slow ? 5000 : 1000)
        const size = (await invoke('preview', { id: m.id })).byteLength
        still = Math.abs(size - before) < 40 ? still + 1 : 0 // A cursor may blink.
        before = size
      }
      while (!(await heard()) && performance.now() < end) {
        await type(m.id, 'root\n')
        await wait(1500)
        await type(m.id, `ip link set eth0 up; udhcpc -i eth0; wget -O- http://10.0.2.2:${port}/hello\n`)
        await wait(4000)
      }
      ok('Alpine never reached the network', await heard())
      done('log in and use the network')
      const refused = await invoke('snapshot', { id: m.id, action: 'take', name: 'x' }).catch((e) => e)
      ok('snapshot of a running machine: ' + refused, String(refused).includes('Shut the machine down'))
    } else {
      await state('running')
      done('found again')
      await press('Force off')
      await wait(100)
      document.querySelector('dialog[open] .main').click()
      await state('off')
      done('off')
      await press('Settings')
      await until('settings page', () => document.querySelector('.new input'))
      const field = document.querySelector('.new input')
      await until('list of snapshots', () => !field.disabled)
      fill(field, 'Fresh')
      await press('Take snapshot')
      await press('Go back')
      await wait(100)
      document.querySelector('dialog[open] .main').click()
      await wait(300)
      await until('restored', () => !document.querySelector('.new input').disabled && !document.querySelector('dialog[open]'))
      const { id } = await only()
      ok('snapshot', (await invoke('snapshot', { id, action: 'list', name: '' }))[0].name === 'Fresh')
      done('snapshot and back')
      await invoke('start', { id })
      await state('running')
      await invoke('power', { id, what: 'off' })
      await state('off')
      done('start again')

      const { name, cpus, memory, disk, disc, gpu, vulkan, clipboard } = await only()
      const change = (c) => invoke('change', { id, change: { name, cpus, memory, disk, disc, gpu, vulkan, clipboard, ...c } })
      const snap = (action, name) => invoke('snapshot', { id, action, name })
      // QEMU could take these names for the numbers of the snapshots, and the disk grows in between.
      await snap('delete', 'Fresh')
      await snap('take', '2')
      await change({ name: 'A=1, b', disk: disk + 6 })
      await snap('take', '1')
      await snap('restore', '2')
      ok('the disk did not get its old size back', (await only()).disk === disk)
      await snap('restore', '1')
      ok('the wrong snapshot came back', (await only()).disk === disk + 6)
      await invoke('start', { id })
      ok('moved the folder under a running machine', String(await invoke('set_folder', { folder }).catch((e) => e)).includes('Shut your machines down'))
      await invoke('power', { id, what: 'off' })
      await state('off')
      done('numbers as names')

      const old = await invoke('create', { wish: { name: 'Old', system: 'own', family: 'linux', arch: (await invoke('about')).arch, cpus: 1, memory: 256, disk: 8, file: imported } })
      const it = async () => (await invoke('machines')).find((m) => m.id === old.id)
      const found = await until('the imported disk starts', async () => {
        const m = await it()
        if (m.job?.error) throw new Error(m.job.error)
        return m.state === 'running' && !m.job && m
      })
      ok('not seen as an old Intel disk: ' + JSON.stringify(found), found.legacy && found.arch === 'x64' && found.disk === 1)
      await invoke('power', { id: old.id, what: 'off' })
      await until('it is off', async () => (await it()).state === 'off')
      await invoke('delete', { id: old.id })
      ok('still there', !(await it()))
      done('an imported disk')
    }
    if (errors.length) throw new Error(errors.join('\n'))
    await invoke('e2e_done', { result: JSON.stringify({ ok: true, steps }) })
  } catch (e) {
    await invoke('e2e_done', { result: JSON.stringify({ ok: false, error: String(e?.message ?? e), steps }) })
  }
}

/** A disk of an old Intel system, with the kind of name cloud images have. */
const cloud = join(temp, 'cloud.img')
function makeCloud() {
  const raw = Buffer.alloc(2 << 20)
  raw.set([0x80, 0, 0, 0, 0x83], 446)
  raw.set([0x55, 0xaa], 510)
  writeFileSync(join(temp, 'raw'), raw)
  // The engine that Kennel fetched in part 1, or the one of the system.
  const [tool = 'qemu-img'] = [process.env.KENNEL_ENGINE, home].filter(Boolean).flatMap((d) => globSync('**/qemu-img{,.exe}', { cwd: d }).map((f) => join(d, f)))
  execFileSync(tool, ['convert', '-f', 'raw', '-O', 'qcow2', join(temp, 'raw'), cloud])
  return true
}

async function run(part) {
  const out = join(temp, `result-${part}.json`)
  const script = join(temp, `script-${part}.js`)
  writeFileSync(script, `(${inside})(${[part, arch, port, join(temp, 'Machines'), slow, cloud].map((v) => JSON.stringify(v)).join(', ')})`)
  // Its own home folder, so the test never touches real machines.
  const env = { ...process.env, KENNEL_E2E_SCRIPT: script, KENNEL_E2E_OUT: out, HOME: home, CFFIXED_USER_HOME: home, USERPROFILE: home, APPDATA: join(home, 'AppData/Roaming'), LOCALAPPDATA: join(home, 'AppData/Local') }
  for (const k of ['XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME']) delete env[k]
  const child = spawn(program, [], { env, stdio: ['ignore', 'inherit', 'inherit'] })
  const code = await new Promise((r) => {
    const timer = setTimeout(() => (child.kill(), r('took longer than 12 minutes')), 720000)
    child.on('exit', (c) => (clearTimeout(timer), r(c)))
  })
  const result = existsSync(out) ? JSON.parse(readFileSync(out, 'utf8')) : { ok: false, error: `no result, exit: ${code}` }
  console.log(`part ${part}`, result)
  return result.ok
}

const ok = (await run(1)) && makeCloud() && (await run(2))
server.close()
if (!ok) {
  console.log('Files stay in', temp)
  process.exit(1)
}
rmSync(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
assert.ok(heard)
process.exit(0)
