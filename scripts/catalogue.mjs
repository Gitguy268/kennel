/**
 * Writes src-tauri/catalogue.json: every system Kennel can download, with its link, size and checksum.
 *   node scripts/catalogue.mjs [system ...]      (needs bash 4+, curl and jq)
 * The links come from Quickemu's quickget (MIT), which knows where each project keeps its files.
 * Only links that answer right now get in.
 */
import { execFile, execFileSync } from 'node:child_process'
import { chmodSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import * as icons from 'simple-icons'

const QUICKEMU = 'fd8dec106edf0db0e2a2e3bd4a7b3f5bd79e5b68'
const only = process.argv.slice(2)
const out = new URL('../src-tauri/catalogue.json', import.meta.url)
const bash = process.env.BASH_BIN ?? (process.platform === 'darwin' ? '/opt/homebrew/bin/bash' : 'bash')

const work = mkdtempSync(join(tmpdir(), 'kennel-catalogue-'))
const source = await (await fetch(`https://raw.githubusercontent.com/quickemu-project/quickemu/${QUICKEMU}/quickget`)).text()
// Print "link checksum" at the point where quickget would start downloading.
const patches = {
  web_get: 'KURL="${1}"; if [ "${OPERATION}" == "show" ]; then echo "KENNEL ${1}"; exit 0; fi; return 0',
  check_hash: 'echo "KENNEL ${KURL} ${2}"; exit 0',
  create_vm: 'echo "KENNEL ${1}"; exit 0',
}
let script = source
for (const [name, body] of Object.entries(patches)) {
  if (!script.includes(`function ${name}() {`)) throw new Error(`quickget has no ${name} any more`)
  script = script.replace(`function ${name}() {`, () => `function ${name}() { ${body}; }\nfunction old_${name}() {`)
}
writeFileSync(join(work, 'quickget'), script)
writeFileSync(join(work, 'quickemu'), '#!/bin/sh\necho 1\n')
chmodSync(join(work, 'quickemu'), 0o755)
const quickget = (...args) => new Promise((done) => execFile(bash, ['quickget', ...args], { cwd: work, timeout: 90000, maxBuffer: 1 << 26 }, (_, stdout) => done(stdout ?? '')))

// Windows and macOS have their own way in; the rest is unfinished, too old or not a plain disc image.
const skip = /^(windows|macos|freedos|batocera|easyos|netboot|proxmox)/
const legacy = new Set(['openindiana', 'dragonflybsd', 'haiku', 'openbsd', 'netbsd', 'slackware', 'slax', 'tinycore', 'kolibrios', 'reactos'])
const disk = { deepin: 64, bazzite: 64, vanillaos: 64, slint: 50, kolibrios: 2, tinycore: 8, reactos: 12 }
const memory = { kolibrios: 512, reactos: 2048, tinycore: 1024 }
const logo = { 'ubuntu-server': 'ubuntu', 'ubuntu-budgie': 'ubuntu', 'ubuntu-mate': 'ubuntumate', ubuntucinnamon: 'ubuntu', edubuntu: 'ubuntu', ubuntustudio: 'ubuntu', 'ubuntu-unity': 'ubuntu', ubuntukylin: 'ubuntu', alma: 'almalinux', popos: 'popos', parrotsec: 'parrotsecurity', 'centos-stream': 'centos', kdeneon: 'kdeneon', artixlinux: 'artixlinux', void: 'voidlinux', lmde: 'linuxmint', guix: 'guix', gnomeos: 'gnome' }
const icon = (id) => {
  const slugs = [logo[id] ?? id, id + 'linux', id + 'os']
  const found = Object.values(icons).find((i) => slugs.includes(i.slug))
  return found && { path: found.path, colour: '#' + found.hex }
}

/** Kennel checks SHA-256 and SHA-512. Anything else counts as no checksum, and the app says so. */
const strong = (hash = '') => (/^(sha\d+:)?([0-9a-f]{64}|[0-9a-f]{128})$/i.test(hash) ? hash.replace(/^\w+:/, '').toLowerCase() : undefined)

const text = async (url) => {
  const r = await fetch(url, { signal: AbortSignal.timeout(20000) })
  if (!r.ok) throw new Error(`${r.status} ${url}`)
  return r.text()
}
/** Arm images that quickget does not know: the newest match in a project's own checksum list. */
const arm = [
  { id: 'kali', release: 'current', edition: 'installer', sums: async () => 'https://cdimage.kali.org/current/SHA256SUMS', match: /kali-linux-[\d.]+[a-z]?-installer-arm64\.iso$/ },
  { id: 'opensuse', release: 'tumbleweed', edition: '', sums: async () => 'https://download.opensuse.org/ports/aarch64/tumbleweed/iso/openSUSE-Tumbleweed-DVD-aarch64-Current.iso.sha256', name: 'openSUSE-Tumbleweed-DVD-aarch64-Current.iso' },
  { id: 'rockylinux', release: '10', edition: 'minimal', sums: async () => 'https://download.rockylinux.org/pub/rocky/10/isos/aarch64/CHECKSUM', match: /Rocky-10-latest-aarch64-minimal\.iso$/ },
  { id: 'freebsd', release: '', edition: 'disc1', sums: async () => {
    const newest = [...(await text('https://download.freebsd.org/releases/arm64/aarch64/ISO-IMAGES/')).matchAll(/href="(\d+\.\d+)\/"/g)].map((m) => m[1]).sort((a, b) => b - a)[0]
    return `https://download.freebsd.org/releases/arm64/aarch64/ISO-IMAGES/${newest}/CHECKSUM.SHA256-FreeBSD-${newest}-RELEASE-arm64-aarch64`
  }, match: /disc1\.iso$/ },
  { id: 'nixos', release: '', edition: 'graphical', sums: async () => {
    const channels = [...(await text('https://nix-channels.s3.amazonaws.com/?delimiter=/&prefix=nixos-')).matchAll(/nixos-(\d\d\.\d\d)</g)].map((m) => m[1]).sort()
    return `https://channels.nixos.org/nixos-${channels.at(-1)}/latest-nixos-graphical-aarch64-linux.iso.sha256`
  }, name: 'latest-nixos-graphical-aarch64-linux.iso' },
]
async function armImage(a) {
  const sums = await a.sums()
  for (const line of (await text(sums)).split('\n')) {
    const hash = line.match(/\b[0-9a-f]{64}\b/i)?.[0]
    const name = line.match(/[\w.+-]+\.iso\b/)?.[0]
    if (!hash || !name || (a.match && !a.match.test(name))) continue
    return { id: a.id, release: a.release || (sums.match(/\d\d\.\d+/)?.[0] ?? ''), edition: a.edition, arch: 'arm64', url: new URL(a.name ?? name, sums).href, hash }
  }
  throw new Error('no match in ' + sums)
}

/** Follows the link once: gives the size, or nothing if it is dead. */
async function size(url) {
  for (const method of ['HEAD', 'GET']) {
    try {
      const stop = new AbortController()
      const timer = setTimeout(() => stop.abort(), 25000)
      const r = await fetch(url, { method, signal: stop.signal, headers: { range: 'bytes=0-0' } })
      clearTimeout(timer)
      const n = Number(r.headers.get('content-range')?.split('/')[1] ?? r.headers.get('content-length'))
      if (method === 'GET') stop.abort()
      if (r.ok && r.url.startsWith('https:') && n > 1e6) return n
    } catch {}
  }
}

const rows = (await quickget('--list-csv')).split('\n').slice(1).filter(Boolean).map((l) => l.split(','))
const systems = new Map()
for (const [name, id, release, edition] of rows) {
  if (skip.test(id) || (only.length && !only.includes(id)) || /daily|dvd$|beta|rc\d|unstable/i.test(release)) continue
  if (!systems.has(id)) {
    const info = source.match(new RegExp(`^ +${id.replace(/[+]/g, '\\+')}\\) +INFO="([^"]*)"`, 'm'))?.[1].split('|') ?? []
    systems.set(id, { id, name, about: info[3] ?? '', site: info[2] ?? '', login: info[1] && info[1] !== '-' ? info[1] : undefined, legacy: legacy.has(id) || undefined, disk: disk[id], memory: memory[id], icon: icon(id), jobs: [], images: [] })
  }
  systems.get(id).jobs.push({ release, edition })
}
if (!systems.size) throw new Error('quickget listed nothing')

const jobs = []
for (const s of systems.values()) {
  // The two newest numbered releases are enough; names such as "latest" all stay.
  const numbered = [...new Set(s.jobs.map((j) => j.release).filter((r) => /^v?\d/.test(r)))].sort((a, b) => b.localeCompare(a, 'en', { numeric: true })).slice(0, 2)
  for (const j of s.jobs) if (!/^v?\d/.test(j.release) || numbered.includes(j.release)) for (const arch of ['x64', 'arm64']) jobs.push({ s, ...j, arch })
}
const failed = []
const take = async () => {
  for (let j; (j = jobs.shift()); ) {
    const answer = await quickget('--arch', j.arch === 'x64' ? 'amd64' : 'arm64', j.s.id, j.release, ...(j.edition ? [j.edition] : []))
    const [, url, hash] = answer.match(/^KENNEL (\S+) ?(\S*)/m) ?? []
    const label = `${j.s.id} ${j.release} ${j.edition} ${j.arch}`
    if (!url) {
      if (!/not available for|not a supported/.test(answer)) failed.push(label + ': no link')
      continue
    }
    const secure = url.replace(/^http:/, 'https:')
    if (!/\.(iso|img)$/i.test(new URL(secure).pathname)) continue
    const bytes = await size(secure)
    if (!bytes) { failed.push(label + ': dead link ' + secure); continue }
    j.s.images.push({ release: j.release, edition: j.edition, arch: j.arch, url: secure, size: bytes, hash: strong(hash) })
  }
}
await Promise.all(Array.from({ length: 12 }, take))
await Promise.all(arm.filter((a) => systems.has(a.id)).map(async (a) => {
  try {
    const { id, ...image } = await armImage(a)
    const bytes = await size(image.url)
    if (!bytes) throw new Error('dead link ' + image.url)
    systems.get(id).images.push({ ...image, size: bytes })
  } catch (e) { failed.push(`${a.id} arm64: ${e.message}`) }
}))

const newest = (a, b) => b.release.localeCompare(a.release, 'en', { numeric: true }) || a.edition.localeCompare(b.edition) || a.arch.localeCompare(b.arch)
const list = [...systems.values()].filter((s) => s.images.length).map(({ jobs, images, ...s }) => ({ ...s, images: images.sort(newest) })).sort((a, b) => a.name.localeCompare(b.name))
console.log(failed.join('\n'))
console.log(`${list.length} systems, ${list.flatMap((s) => s.images).length} images, ${list.flatMap((s) => s.images).filter((i) => !i.hash).length} without a checksum, ${failed.length} failed`)
if (!only.length) {
  // A bad day on the internet must not empty the list.
  let before = 0
  try { before = JSON.parse(readFileSync(out, 'utf8')).length } catch {}
  if (list.length < Math.max(40, before * 0.8)) throw new Error('Too few systems answered; keeping the old list')
  writeFileSync(out, '[\n' + list.map((s) => JSON.stringify(s)).join(',\n') + '\n]\n')
} else for (const s of list) for (const i of s.images) console.log(s.id, i.release, i.edition, i.arch, i.url)
