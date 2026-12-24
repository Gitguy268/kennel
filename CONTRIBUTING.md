# Contributing

By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md). Report security problems privately: see [SECURITY.md](SECURITY.md).

## Problems and ideas

Open an [issue](https://github.com/Gitguy268/kennel/issues/new/choose) with your system, the version of Kennel and the system inside the machine.

A system that is missing from the list: it comes from [quickget](https://github.com/quickemu-project/quickemu), so add it there, or to `arm` in `scripts/catalogue.mjs` if only the Arm version is missing.

## Making a change

1. Fork the repository and create a branch from `main`.
2. Install [Node.js 22 or newer](https://nodejs.org), [Rust](https://rustup.rs) and the [system packages Tauri needs](https://tauri.app/start/prerequisites/). On Linux also install QEMU, as the README says.
3. Start the app:

   ```sh
   npm ci
   npm run tauri dev
   ```

4. Run the checks:

   ```sh
   npm run check
   npm test
   cargo test --manifest-path src-tauri/Cargo.toml
   npx playwright install webkit
   npm run build && npm run test:ui
   npm run tauri -- build --debug --no-bundle --features e2e
   npm run test:app -- src-tauri/target/debug/kennel
   ```

   The last one downloads Alpine Linux (about 100 MB) and runs a real machine.

5. Open a pull request with the template filled in.

## Where things are

| Folder | What is in it |
|---|---|
| `src-tauri/src/machine.rs` | Everything that happens to a machine |
| `src-tauri/src/qemu.rs` | The command line for QEMU per host and guest |
| `src-tauri/src/windows.rs` | How Windows sets itself up |
| `src` | The interface |
| `helper` | The Swift program that runs macOS |
| `engine` | How QEMU is built, with the patches |
| `scripts/catalogue.mjs` | Makes the list of systems |

## Ground rules

- A disk is never started twice, shrunk or overwritten.
- Deleting goes to the bin.
- An error says what to do next.
- After adding or updating a dependency, run `node scripts/licences.mjs` and check that its licence allows this use.
