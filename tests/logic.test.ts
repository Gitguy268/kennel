import { readFileSync } from 'node:fs'
import { expect, test } from 'vitest'
import { best, defaults, everything, fileTitle, freeName, ink, native, search, versions, WINDOWS, type About, type System } from '../src/logic'

const systems: System[] = JSON.parse(readFileSync(new URL('../src-tauri/catalogue.json', import.meta.url), 'utf8'))
const mac: About = { os: 'macos', arch: 'arm64', cpus: 10, memory: 16384, version: '', folder: '', systems }
const pc: About = { ...mac, os: 'windows', arch: 'x64' }

test('macOS is only offered on a Mac', () => {
  expect(everything(mac).some((s) => s.id === 'macos')).toBe(true)
  expect(everything(pc).some((s) => s.id === 'macos')).toBe(false)
  expect(everything(pc).slice(0, 2).map((s) => s.id)).toEqual(['ubuntu', 'windows'])
})

test('a PC never gets an Arm version, and a Mac gets the Arm version first', () => {
  for (const s of systems) {
    expect(versions(s, 'x64').every((i) => i.arch === 'x64')).toBe(true)
    if (native(s, 'arm64')) expect(best(versions(s, 'arm64'))!.arch, s.id).toBe('arm64')
  }
})

test('search needs every word', () => {
  expect(search(systems, ' ubuntu  mate ').map((s) => s.id)).toEqual(['ubuntu-mate'])
  expect(search(systems, 'zzz')).toEqual([])
})

test('a machine never gets more than the computer can miss', () => {
  for (const memory of [4096, 8192, 16384, 65536]) {
    for (const cpus of [1, 2, 4, 24]) {
      for (const s of [WINDOWS, systems[0]]) {
        const d = defaults({ ...mac, memory, cpus }, s)
        expect(d.memory).toBeLessThanOrEqual(memory * 0.75)
        expect(d.cpus).toBeGreaterThanOrEqual(1)
        expect(d.cpus).toBeLessThanOrEqual(cpus)
      }
    }
  }
  expect(defaults(mac, WINDOWS)).toEqual({ cpus: 5, memory: 4096, disk: 80 })
})

test('names', () => {
  expect(freeName('Ubuntu', ['Ubuntu', 'Ubuntu 2'])).toBe('Ubuntu 3')
  expect(fileTitle('C:\\discs\\my_own-os.iso', '')).toBe('my own os')
  expect(fileTitle('/a.iso', 'ALPINE_VIRT')).toBe('ALPINE VIRT')
  expect(ink('#000000')).toBe('#ffffff')
  expect(ink('#ffffff')).toBe('#1b1d22')
})
