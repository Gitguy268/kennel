/** Writes THIRD-PARTY-LICENSES.txt: the licence texts of everything that ends up in the app. */
import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

const systems = ['aarch64-apple-darwin', 'x86_64-pc-windows-msvc', 'x86_64-unknown-linux-gnu']
const meta = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--manifest-path', 'src-tauri/Cargo.toml', '--format-version', '1', ...systems.flatMap((s) => ['--filter-platform', s])], { maxBuffer: 1 << 28 }))
const lock = JSON.parse(readFileSync('package-lock.json', 'utf8')).packages
const parts = [
  ...meta.packages.filter((p) => p.name !== 'kennel').map((p) => ({ name: `${p.name} ${p.version}`, licence: p.license, dir: dirname(p.manifest_path), url: p.repository })),
  ...Object.entries(lock).filter(([k, v]) => k && !v.dev && existsSync(k)).map(([k, v]) => ({ name: `${k.replace(/.*node_modules\//, '')} ${v.version}`, licence: v.license, dir: k, url: `https://www.npmjs.com/package/${k.replace(/.*node_modules\//, '')}` })),
]
const texts = new Map()
const without = []
for (const p of parts) {
  const files = readdirSync(p.dir, { withFileTypes: true }).filter((f) => f.isFile() && /^(licen[cs]e|copying|notice|unlicense)/i.test(f.name) && !/\.(js|rs|html)$/.test(f.name))
  for (const f of files) {
    const text = readFileSync(join(p.dir, f.name), 'utf8').replaceAll('\r\n', '\n').trim()
    texts.set(text, [...(texts.get(text) ?? []), p.name])
  }
  if (!files.length) without.push(p)
}
const line = '='.repeat(78)
writeFileSync('THIRD-PARTY-LICENSES.txt', [
  'Kennel contains the software below. Made by scripts/licences.mjs.',
  parts.map((p) => `${p.name}: ${p.licence}`).sort().join('\n'),
  `These packages come without a licence file of their own:\n${without.map((p) => `${p.name}: ${p.licence}, ${p.url ?? 'crates.io'}`).join('\n')}`,
  ...[...texts].map(([text, names]) => `${line}\n${names.join(', ')}\n${line}\n\n${text}`),
].join('\n\n') + '\n')
console.log(`${parts.length} packages, ${texts.size} texts, ${without.length} without a file`)
