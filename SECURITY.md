# Security policy

## Reporting a vulnerability

Please report security problems privately, not in a public issue.

Use GitHub's private reporting form: <https://github.com/Gitguy268/kennel/security/advisories/new>

Say what you found and how to reproduce it. You should get a reply within a week. Please give the fix time to ship before you publish details.

## What Kennel promises

- Downloads use HTTPS. If the makers of a system publish a SHA-256 or SHA-512 checksum, the disc is checked against it before it is used. If they don't, the app says so before you create the machine.
- The engine and the Windows drivers are pinned by checksum in the source code.
- The sockets that control machines are in a folder only your account can open.
- Microsoft's download page opens in a window that can't call anything in Kennel, and only an `.iso` from microsoft.com is accepted from it.
- There is no telemetry. Kennel only connects to the site a disc comes from, and to GitHub for its engine and the list of systems.

A way around any of these is the most useful report. A way out of a machine is a problem in QEMU: please report it [there](https://www.qemu.org/contribute/security-process/) too.

## Supported versions

Only the latest release is supported.
