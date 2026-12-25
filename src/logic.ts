export type Arch = 'x64' | 'arm64'
export type Family = 'linux' | 'windows' | 'macos'
export type Image = { release: string; edition: string; arch: Arch; url: string; size: number; hash?: string | null }
export type Icon = { path: string; colour: string }
export type System = {
  id: string
  name: string
  about: string
  site?: string | null
  login?: string | null
  legacy?: boolean
  disk?: number | null
  memory?: number | null
  icon?: Icon | null
  images: Image[]
  family?: Family
}
export type About = { os: string; arch: Arch; cpus: number; memory: number; version: string; systems: System[]; folder: string }
export type Job = { step: string; done: number; total: number; error: string | null }
export type Machine = {
  id: string
  name: string
  system: string
  family: Family
  arch: Arch
  cpus: number
  memory: number
  disk: number
  disc: string | null
  gpu: boolean
  vulkan: boolean
  clipboard: boolean
  user: string
  state: 'running' | 'setup' | 'starting' | 'off'
  job: Job | null
  used: number
}
export type Contents = { what: 'disc' | 'disk' | 'ipsw'; arch: Arch | null; legacy: boolean; windows: boolean; label: string }
export type Snapshot = { id: string; name: string; 'date-sec': number }

export const WHPX_OFF = 'Windows has the part that runs machines at full speed turned off.'

export const WINDOWS: System = {
  id: 'windows',
  name: 'Windows 11',
  about: 'Sets itself up, from the installation disc to the desktop. The disc comes from Microsoft.',
  site: 'https://www.microsoft.com/windows',
  icon: { path: 'M0 0h11.4v11.4H0zM12.6 0H24v11.4H12.6zM0 12.6h11.4V24H0zM12.6 12.6H24V24H12.6z', colour: '#0067C0' },
  images: [],
  family: 'windows',
}
export const MACOS: System = {
  id: 'macos',
  name: 'macOS',
  about: 'The newest macOS this Mac can run, straight from Apple. This part of Kennel is experimental.',
  site: 'https://www.apple.com/macos/',
  icon: { path: 'M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701', colour: '#3A3A3C' },
  images: [],
  family: 'macos',
}

/** The ones most people look for come first. */
const FIRST = ['ubuntu', 'windows', 'macos', 'fedora', 'debian', 'linuxmint', 'zorin', 'elementary', 'archlinux', 'kali', 'alpine', 'opensuse']

export function everything(about: About): System[] {
  const list = [...about.systems, WINDOWS, ...(about.os === 'macos' && about.arch === 'arm64' ? [MACOS] : [])]
  const place = (s: System) => (FIRST.includes(s.id) ? FIRST.indexOf(s.id) : FIRST.length)
  return list.sort((a, b) => place(a) - place(b) || a.name.localeCompare(b.name))
}

/** Whether the system has a version for the processor of this computer. */
export const native = (s: System, arch: Arch) => !!s.family || s.images.some((i) => i.arch === arch)

/** What this computer can run at all. An Intel or AMD computer can't run Arm systems here. */
export const possible = (s: System, arch: Arch) => native(s, arch) || arch === 'arm64'

export function search(list: System[], query: string): System[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean)
  return list.filter((s) => words.every((w) => (s.name + ' ' + s.id).toLowerCase().includes(w)))
}

/** The versions to choose from, those for this processor first. */
export function versions(s: System, arch: Arch): Image[] {
  return s.images.filter((i) => i.arch === arch || arch === 'arm64').sort((a, b) => Number(b.arch === arch) - Number(a.arch === arch))
}

/** The version most people want: the newest with an ordinary desktop. */
export function best(images: Image[]): Image | undefined {
  const own = images.filter((i) => i.arch === images[0]?.arch && i.release === images[0].release)
  for (const e of ['', 'desktop', 'workstation', 'gnome', 'cinnamon', 'kde', 'xfce']) {
    const found = own.find((i) => i.edition.toLowerCase() === e)
    if (found) return found
  }
  return images[0]
}

export function versionName(i: Image, arch: Arch): string {
  const name = [i.release, i.edition].filter(Boolean).join(' ').replaceAll('_', ' ')
  return i.arch === arch ? name : `${name} (for Intel and AMD, slow here)`
}

/** Half of the computer at most, and never so little that a desktop is no fun. Memory in MB, disk in GB. */
export function defaults(about: About, s: System): { cpus: number; memory: number; disk: number } {
  const heavy = s.family === 'windows' || s.family === 'macos'
  const quarter = Math.round(about.memory / 4 / 512) * 512
  const least = Math.max(heavy ? 4096 : 2048, Math.ceil((s.memory ?? 0) / 512) * 512)
  return {
    cpus: Math.max(1, Math.min(8, Math.max(2, Math.floor(about.cpus / 2)), about.cpus)),
    memory: Math.min(Math.max(least, Math.min(8192, quarter)), Math.floor((about.memory * 0.75) / 512) * 512),
    disk: Math.max(heavy ? 80 : 64, s.disk ?? 0),
  }
}

export function bytes(n: number): string {
  if (n >= 1e9) return (n / 1e9).toFixed(1) + ' GB'
  if (n >= 1e6) return Math.round(n / 1e6) + ' MB'
  return Math.round(n / 1e3) + ' KB'
}

export const memoryName = (mb: number) => (mb % 1024 ? (mb / 1024).toFixed(1) : mb / 1024) + ' GB'

/** Black or white, whichever reads best on a colour. */
export function ink(colour: string): string {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(colour.slice(i, i + 2), 16) / 255
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.3 ? '#1b1d22' : '#ffffff'
}

/** A name for a file of the user: the label on the disc, or else the file name. */
export function fileTitle(path: string, label: string): string {
  const file = path.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, '')
  const text = (label.trim() || file).replace(/[_-]+/g, ' ').trim()
  return text.slice(0, 40) || 'My system'
}

/** A name no other machine has yet. */
export function freeName(name: string, taken: string[]): string {
  let n = 1
  let result = name
  while (taken.includes(result)) result = `${name} ${++n}`
  return result
}
