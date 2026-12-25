/** Clicks through the interface with a stand-in backend: npm run build && npm run test:ui */
import assert from 'node:assert/strict'
import { machine, start } from './browser.mjs'

const browser = await start()
const button = (page, name) => page.getByRole('button', { name, exact: true })
const said = (page, command) => page.evaluate((c) => window.calls.filter(([n]) => n === c).map(([, a]) => a), command)

const tests = {
  async 'choose a system and create it in two clicks'({ open }) {
    const page = await open()
    await button(page, 'Ubuntu').click()
    await button(page, 'Create').click()
    await page.getByText('1.2 GB of 4.6 GB').waitFor()
    const [{ wish }] = await said(page, 'create')
    assert.equal(wish.system, 'ubuntu')
    assert.equal(wish.arch, 'arm64')
    assert.match(wish.url, /^https:.*arm64.*\.iso$/)
    await button(page, 'Pause').click()
    await button(page, 'Continue').click()
    await page.getByText('Checking the download').waitFor()
  },
  async 'systems for other processors are hidden until asked for'({ open }) {
    const page = await open()
    await page.getByRole('searchbox').fill('linux mint')
    await page.getByText('2 more are made for').waitFor()
    await button(page, 'Show them').click()
    await page.getByRole('button', { name: 'Linux Mint Slow here', exact: true }).click()
    await page.getByText('many times slower').waitFor()
  },
  async 'a PC sees no Arm systems and no macOS'({ open }) {
    const page = await open({ set: { host: { os: 'windows', arch: 'x64' } } })
    await button(page, 'Linux Mint').waitFor()
    assert.equal(await button(page, 'macOS').count(), 0)
    assert.equal(await page.getByText('more are made for').count(), 0)
  },
  async 'an own disc keeps its name'({ open }) {
    const page = await open({ set: { chosen: '/discs/alpine.iso', contents: { label: 'ALPINE_VIRT' } } })
    await button(page, 'Use my own file').click()
    await page.getByRole('heading', { name: 'ALPINE VIRT' }).waitFor()
    await button(page, 'Create').click()
    await page.getByRole('heading', { name: 'Your machines' }).waitFor()
    const [{ wish }] = await said(page, 'create')
    assert.equal(wish.file, '/discs/alpine.iso')
    assert.equal(wish.url, undefined)
  },
  async 'a file that is no disc says so'({ open }) {
    const page = await open({ set: { chosen: '/a.txt' } })
    await button(page, 'Use my own file').click()
    await page.getByRole('dialog').getByText('This is not a disc.').waitFor()
    await button(page, 'OK').click()
    await page.getByRole('heading', { name: 'What do you want to run?' }).waitFor()
  },
  async 'Windows comes from Microsoft'({ open }) {
    const page = await open()
    await button(page, 'Windows 11').click()
    await page.getByLabel('Your name in Windows 11').fill('Ada')
    await button(page, 'Get it from Microsoft').click()
    await button(page, 'Open the page again').waitFor()
    assert.deepEqual(await said(page, 'windows_page'), [{ arch: 'arm64' }])
    await page.evaluate(() => window.emit('windows-disc', 'https://x.microsoft.com/Win11.iso?t=1'))
    await page.getByRole('heading', { name: 'Your machines' }).waitFor()
    const [{ wish }] = await said(page, 'create')
    assert.deepEqual([wish.user, wish.family, wish.url], ['Ada', 'windows', 'https://x.microsoft.com/Win11.iso?t=1'])
  },
  async 'no room: the reason is shown and nothing is lost'({ open }) {
    const page = await open()
    await button(page, 'Debian').click()
    await page.evaluate(() => (window.fails.create = 'There is not enough room.'))
    await button(page, 'Create').click()
    await page.getByRole('dialog').getByText('There is not enough room.').waitFor()
    await button(page, 'OK').click()
    assert.ok(await button(page, 'Create').isEnabled())
  },
  async 'start, shut down and force off'({ open }) {
    const page = await open({ set: { machines: [machine()] } })
    await button(page, 'Start').click()
    await button(page, 'Shut down').click()
    await button(page, 'Start').click()
    await page.evaluate(() => (window.deaf = true))
    await button(page, 'Shut down').click()
    assert.ok(await button(page, 'Shutting down').isDisabled())
    await page.evaluate(() => ((window.deaf = false), (Date.now = ((t) => () => t + 31000)(Date.now()))))
    await page.getByText('It is still on.').waitFor()
    await button(page, 'Force off').click()
    assert.deepEqual((await said(page, 'power')).map((p) => p.what), ['shutdown', 'shutdown'])
    await page.getByRole('dialog').getByRole('button', { name: 'Force off' }).click()
    await button(page, 'Start').waitFor()
    assert.deepEqual((await said(page, 'power')).map((p) => p.what), ['shutdown', 'shutdown', 'off'])
  },
  async 'Windows acceleration that is off can be turned on'({ open }) {
    const page = await open({ set: { machines: [machine()] } })
    await page.evaluate(() => (window.fails.start = 'WHPX_OFF'))
    await button(page, 'Start').click()
    await button(page, 'Turn it on').click()
    await page.getByText('Restart the computer').waitFor()
    assert.equal((await said(page, 'enable_whpx')).length, 1)
  },
  async 'the same after making a machine'({ open }) {
    const page = await open({ set: { machines: [machine({ state: 'setup', job: { step: 'Starting', done: 0, total: 0, error: 'WHPX_OFF' } })] } })
    await button(page, 'Turn it on').click()
    await page.getByRole('dialog').getByRole('button', { name: 'Turn it on' }).click()
    await page.getByText('Restart the computer').waitFor()
  },
  async 'a dropped file starts the page over, and leaving it closes the page of Microsoft'({ open }) {
    const page = await open({ set: { chosen: '/discs/debian.iso', contents: { label: 'DEBIAN' } } })
    await button(page, 'Windows 11').click()
    await button(page, 'Get it from Microsoft').click()
    await button(page, 'Open the page again').waitFor()
    await button(page, 'Use an .iso I have').click()
    await page.getByRole('heading', { name: 'DEBIAN' }).waitFor()
    await button(page, 'Create').click()
    await page.getByRole('heading', { name: 'Your machines' }).waitFor()
    assert.equal((await said(page, 'create'))[0].wish.name, 'DEBIAN')
    assert.equal((await said(page, 'close_windows_page')).length, 1)
  },
  async 'a failed setup can be tried again or deleted'({ open }) {
    const page = await open({ set: { machines: [machine({ state: 'setup', job: { step: 'Downloading', done: 0, total: 0, error: 'No internet.' } }), machine({ id: '00000002', name: 'B' })] } })
    await page.getByText('No internet.').waitFor()
    await button(page, 'Delete').click()
    await button(page, 'Move to bin').click()
    await page.getByText('No internet.').waitFor({ state: 'detached' })
  },
  async 'settings, disc and snapshots'({ open }) {
    const page = await open({ set: { machines: [machine({ disc: '/a.iso' })], chosen: '/b.iso' } })
    await button(page, 'Settings').last().click()
    await page.getByLabel('Name', { exact: true }).fill('Work')
    await button(page, 'Eject').click()
    await button(page, 'Save').click()
    await page.getByRole('heading', { name: 'Work' }).waitFor()
    const [{ change }] = await said(page, 'change')
    assert.deepEqual([change.name, change.disc, change.disk], ['Work', null, 64])
    await page.getByLabel('Name of the new snapshot').fill('Fresh')
    await button(page, 'Take snapshot').click()
    await button(page, 'Go back').click()
    await page.getByRole('dialog').getByRole('button', { name: 'Go back' }).click()
    await page.waitForFunction(() => window.calls.some(([c, a]) => c === 'snapshot' && a.action === 'restore' && a.name === 'Fresh'))
  },
  async 'a running machine cannot be changed'({ open }) {
    const page = await open({ set: { machines: [machine({ state: 'running' })] } })
    await button(page, 'Settings').last().click()
    await page.getByText('Shut the machine down to change something.').waitFor()
    assert.ok(await page.getByLabel('Name', { exact: true }).isDisabled())
    assert.ok(await button(page, 'Delete machine').isDisabled())
  },
  async 'nothing sticks out of a small window'({ open }) {
    for (const theme of ['light', 'dark']) {
      const page = await open({ theme, size: { width: 560, height: 460 }, set: { machines: [machine({ state: 'running', name: 'A very long name for a machine that goes on' })] } })
      await page.getByRole('article').waitFor()
      const wide = () => page.evaluate(() => [...document.querySelectorAll('main, .foot')].filter((e) => e.scrollWidth > e.clientWidth).length)
      assert.equal(await wide(), 0)
      await button(page, 'New machine').click()
      assert.equal(await wide(), 0)
    }
  },
}

// Each test has its own window, so they can run side by side.
const only = process.argv[2]
const results = await Promise.all(
  Object.entries(tests).filter(([name]) => !only || name.includes(only)).map(async ([name, run]) => {
    const windows = []
    try {
      await run({ open: async (o) => (windows.push(await browser.open(o)), windows.at(-1).page) })
      for (const w of windows) assert.deepEqual(w.errors, [])
      return [name]
    } catch (e) {
      return [name, e]
    } finally {
      for (const w of windows) await w.context.close()
    }
  }),
)
await browser.stop()
for (const [name, error] of results) console.log(error ? `FAILED ${name}\n${error.stack}\n` : `ok     ${name}`)
process.exit(results.some(([, e]) => e) ? 1 : 0)
