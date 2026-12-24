/** Serves the built interface with the app's own security policy and opens it in WebKit. */
import { readFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { webkit } from 'playwright'

const here = fileURLToPath(new URL('.', import.meta.url))
const dist = join(here, '../dist')
const { app } = JSON.parse(await readFile(join(here, '../src-tauri/tauri.conf.json'), 'utf8'))
const systems = JSON.parse(await readFile(join(here, '../src-tauri/catalogue.json'), 'utf8'))
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' }

export async function start() {
  const server = createServer(async (req, res) => {
    const path = req.url === '/' ? '/index.html' : req.url.split('?')[0]
    try {
      const body = await readFile(join(dist, path))
      res.writeHead(200, { 'content-type': types[extname(path)] ?? 'application/octet-stream', 'content-security-policy': app.security.csp })
      res.end(body)
    } catch {
      res.writeHead(404).end()
    }
  })
  // WebKit reuses idle connections that Node is just closing.
  server.keepAliveTimeout = 60000
  await new Promise((r) => server.listen(0, '127.0.0.1', r))
  const browser = await webkit.launch()
  return {
    /** A fresh window. `set` becomes global variables for the fake backend. */
    async open({ theme = 'light', size = { width: 1080, height: 760 }, set = {}, scale = 1 } = {}) {
      const context = await browser.newContext({ viewport: size, colorScheme: theme, deviceScaleFactor: scale, reducedMotion: 'reduce', userAgent: 'Mozilla/5.0 (Macintosh) test' })
      const page = await context.newPage()
      page.setDefaultTimeout(5000)
      const errors = []
      page.on('pageerror', (e) => errors.push(e.stack ?? String(e)))
      page.on('console', (m) => m.type() === 'error' && errors.push(m.text()))
      await page.addInitScript((g) => Object.assign(window, g), { systems, ...set })
      await page.addInitScript({ path: join(here, 'fake-backend.js') })
      await page.goto(`http://127.0.0.1:${server.address().port}/`)
      return { page, errors, context }
    },
    stop: async () => (await browser.close(), server.close(), server.closeAllConnections()),
  }
}

export const machine = (m) => ({ id: '0a1b2c3d', name: 'Ubuntu', system: 'ubuntu', family: 'linux', arch: 'arm64', cpus: 5, memory: 4096, disk: 64, disc: null, gpu: true, vulkan: false, clipboard: true, user: '', used: 9.4e9, state: 'off', job: null, ...m })
