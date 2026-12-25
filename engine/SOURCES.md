# The engine and its source code

The engine is QEMU, a separate program that Kennel starts. It is licensed under the GNU General
Public License, version 2 (`QEMU-GPL-2.0.txt`). Kennel itself is MIT.

The complete source is QEMU 11.2.0 from https://download.qemu.org/qemu-11.2.0.tar.xz with the
patches in `engine/patches` (`sdl-mouse.patch` for Windows, `virgl-integers.patch` for virglrenderer, the rest for Mac), built by `engine/build-mac.sh` or `engine/build-windows.sh`.
Those files are in https://github.com/Gitguy268/kennel, and the source archives are attached to the
same release as the engine: https://github.com/Gitguy268/kennel/releases/tag/engine-2

## Mac

| Part | Version | Licence |
|---|---|---|
| QEMU | 11.2.0 | GPL-2.0 |
| OpenGL window for macOS | Miles Buckton, commit e9c0824d, shortened | GPL-2.0-or-later |
| Screenshots with OpenGL, the size of the window, a boot picture for Windows | the other patches of Kennel | GPL-2.0-or-later |
| virglrenderer | 1.3.0, with one patch | MIT |
| libslirp | 4.9.8 | BSD-3-Clause |
| spice-protocol | 0.14.5 | BSD-3-Clause |
| libepoxy | d1f952c | MIT |
| ANGLE | from Electron 43.10.1 | BSD-3-Clause |
| EDK II firmware | the copy in QEMU | BSD-2-Clause-Patent and others |
| GLib, gettext (libintl) | from Homebrew | LGPL-2.1-or-later |
| PCRE2, pixman, libpng, zstd | from Homebrew | BSD-3-Clause, MIT, libpng-2.0, BSD-3-Clause |

The LGPL libraries are separate files in `lib`, so you can replace them with your own build.

## Windows

| Part | Version | Licence |
|---|---|---|
| QEMU, with the EDK II firmware in it | 11.2.0, with one patch | GPL-2.0 |
| virglrenderer | 1.3.0, with one patch | MIT |
| libslirp, ANGLE, SDL, GLib and what they need | from MSYS2, listed in `MSYS2-packages.txt` | in the folder of each library |

Every library is a separate DLL, so you can replace it with your own build.

On Linux Kennel ships no engine. It uses the QEMU of your distribution.
