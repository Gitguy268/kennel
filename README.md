<div align="center">

<img src="src-tauri/icons/icon.svg" width="112" alt="">

# Kennel

Virtual machines without the setup, for macOS, Windows and Linux.

[Install](#install) | [How it works](#how-it-works) | [Speed and graphics](#speed-and-graphics) | [Windows](#windows) | [macOS](#macos) | [Tested](#tested) | [Limits](#limits) | [Build it yourself](#build-it-yourself)

[![Builds](https://github.com/Gitguy268/kennel/actions/workflows/build.yml/badge.svg)](https://github.com/Gitguy268/kennel/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/Gitguy268/kennel)](https://github.com/Gitguy268/kennel/releases/latest)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)
![Systems: macOS, Windows, Linux](https://img.shields.io/badge/systems-macOS%20%7C%20Windows%20%7C%20Linux-blue)

<img src="docs/machines.webp" width="860" alt="Three machines drawn as little houses, each with a roof in the colour of its system and its screen inside">

</div>

I wanted to try another system without first answering twenty questions about controllers and network modes. In Kennel you click a system and then Create. It downloads the disc, checks it, picks the memory and processors that suit your computer, and starts the machine.

## Install

Download the file for your system from the [latest release](https://github.com/Gitguy268/kennel/releases/latest). The builds are not signed with a paid certificate, so macOS and Windows warn you the first time.

| System | File | First start |
|---|---|---|
| macOS 15 or newer, Apple silicon | `aarch64.dmg` | Drag Kennel to Applications and open it once. Then go to System Settings, Privacy & Security, and choose Open Anyway. |
| Windows 10 or 11, Intel or AMD | `x64-setup.exe` | Choose More info, then Run anyway |
| Debian, Ubuntu | `amd64.deb` | `sudo apt install ./Kennel_*_amd64.deb`, which also installs QEMU |
| Other Linux, Intel or AMD | `amd64.AppImage` | `chmod +x` the file and start it. Kennel shows the command that installs QEMU if you don't have it. |

`SHA256SUMS` in the release has the checksums. The Rolling Release has a build of the newest commit.

## How it works

<img src="docs/pick.webp" width="860" alt="The list of systems: large cards for Ubuntu, Windows 11, macOS, Fedora, Debian and more, with a search field above">

1. Pick one of 84 systems, or choose Use my own file for an `.iso`, `.img`, `.qcow2`, `.vmdk`, `.vdi` or `.vhdx`. You can also drop the file on the window.
2. Press Create. A download that stops goes on where it was, also after a restart of your computer.
3. The machine opens in its own window. Closing Kennel does not stop it. Use Shut down in Kennel or in the machine itself to turn it off.

Most Linux discs start a desktop where you can look around first. To keep the system, use the installer on that desktop. When it asks you to remove the disc at the end, press Enter.

You can change the memory, processors, disk size, disc and name of a machine later. Snapshots remember the whole disk, so you can go back after something breaks. Deleted machines go to the bin.

The list comes from [Quickemu](https://github.com/quickemu-project/quickemu) and is renewed every week. A system that is not made for your processor is hidden until you ask for it, because imitating another processor is slow.

## Speed and graphics

Machines run on your real processor, through the part of your system that is made for it: Hypervisor on a Mac, WHPX on Windows and KVM on Linux.

| Inside the machine | Graphics |
|---|---|
| Linux | OpenGL on your graphics card. On Linux hosts there is also a switch for Vulkan. |
| macOS | Metal, by Apple's own framework |
| Windows | A smooth desktop, but no 3D. There is no signed open 3D driver for Windows machines yet. |

On a Mac and on Windows the OpenGL inside the machine is version 2.1 (OpenGL ES 3.0). Desktops, browsers and video work with it; some games and 3D programs want more.

If OpenGL does not start on your computer, Kennel uses a plain picture instead.

## Windows

Windows 11 comes from Microsoft. Kennel opens Microsoft's download page; choose your language and press the download button. After that Windows installs by itself, up to the desktop, with a local account and the drivers it needs.

- You need your own licence. Windows runs without one, but asks you to activate it.
- The setup skips the check for a TPM chip, because the machine has none.
- The account has no password. Set one in Windows if others use your computer.

## macOS

This part is experimental: I have not been able to test the whole installation, because it needs about 60 GB. Apple only allows macOS in a machine on a Mac, so you see it only on Macs with Apple silicon. Kennel downloads the newest version your Mac can run from Apple (about 26 GB) and installs it. If the Mac and the machine both have macOS 27 or newer, the account is made for you, with the password `kennel`.

## Tested

On a MacBook Air M4 with macOS 27, version 0.1.0:

| What | Result |
|---|---|
| Ubuntu 26.10, installed by hand from the list of systems | Works, with OpenGL, sound, network and Firefox, also after a restart. Installing took about 9 minutes |
| Debian 13.8, installed with Xfce | Works, with OpenGL, sound and network, also after a restart |
| Fedora 45, started from its disc without installing | Works; `glxgears` ran at 175 to 227 frames a second, against 131 without the graphics card |
| Windows 11 for Arm | Installed itself in 11 minutes, up to the desktop, with network, sound and a sharp picture |
| Alpine from my own file | Installed, restarted, shut down, snapshot taken and put back |
| Alpine for Intel processors, imitated | Starts, about a minute to the login |
| A small disk of an old Intel system, from another program | Seen as old, and started that way |
| Quitting Kennel in the middle of a download, twice | The download went on where it was |

On GitHub's computers, at every change: the installers for the three systems are built, and on Linux and Windows a test clicks through the interface to create a real Alpine machine and logs in to it.

| Not tested | |
|---|---|
| A whole installation of macOS | The start, the download link and the settings of the machine are tested |
| Graphics cards on Windows and Linux computers | GitHub's computers have none |
| Windows machines on a computer with Windows or Linux | |
| Copy and paste between the computer and a machine | |
| The other systems in the list | Their links are checked every week, the systems themselves are not |

## Limits

- No shared folders, USB devices, bridged network or sharing a machine over the network yet.
- No Kennel for Macs with Intel processors or for Windows on Arm.
- The AppImage needs `libwebkit2gtk-4.1-0` from your system to show Microsoft's download page, and `libxkbcommon-x11-0` if your desktop runs on X11.
- No automatic updates. Download the new version yourself.
- On a Mac with a Retina screen, Linux is drawn at normal sharpness, so that text has a readable size. Windows uses the full sharpness.
- On Windows and Linux computers a card can show the logo of the system where a Mac shows its live screen.
- Copy and paste between your computer and a Linux machine needs the program `spice-vdagent` inside it. Most desktops have it already.
- 75 of the 370 discs have no strong checksum, because their makers publish none. Kennel says so before you create the machine.

## Build it yourself

You need [Rust](https://rustup.rs) and, on Linux, `libwebkit2gtk-4.1-dev`. On a Mac you also need the macOS 27 SDK, from Xcode or the Command Line Tools.

```sh
cargo install cargo-packager --version 0.11.8 --locked
cd src-tauri
cargo packager --release
```

The engine is a separate download that Kennel gets by itself. [`engine`](engine) has the scripts and patches that build it. [CONTRIBUTING.md](CONTRIBUTING.md) explains the tests.

## Licence and thanks

Kennel is [MIT](LICENSE). Machines run in [QEMU](https://www.qemu.org), a separate program under the GNU GPL, version 2; its source and licences are listed in [engine/SOURCES.md](engine/SOURCES.md). The list of systems and the answers for the Windows setup build on [Quickemu](https://github.com/quickemu-project/quickemu). The window is made with [CPUI](https://github.com/DEEIX-AI/cpui) (Apache-2.0). OpenGL in the Mac window is based on a patch by Miles Buckton. The rest is in [NOTICE](NOTICE).

Kennel is not affiliated with the makers of the systems you can run in it.
