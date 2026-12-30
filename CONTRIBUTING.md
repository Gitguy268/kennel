# Contributing

By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md). Report security problems privately: see [SECURITY.md](SECURITY.md).

## Problems and ideas

Open an [issue](https://github.com/Gitguy268/kennel/issues/new/choose) with your system, the version of Kennel and the system inside the machine.

A system that is missing from the list: it comes from [quickget](https://github.com/quickemu-project/quickemu), so add it there, or to `arm` in `scripts/catalogue.mjs` if only the Arm version is missing.

## Making a change

1. Fork the repository and create a branch from `main`.
2. Install [Rust](https://rustup.rs). On Linux also install `libwebkit2gtk-4.1-dev` and QEMU, as the README says.
3. Start the app:

   ```sh
   cd src-tauri
   cargo build --workspace
   cargo run
   ```

4. Run the checks:

   ```sh
   cargo clippy --workspace --all-targets
   cargo test
   cargo test a_real_machine -- --ignored
   ```

   The last one downloads Alpine Linux (about 100 MB) and runs a real machine.

5. Open a pull request with the template filled in.

## Where things are

| Folder | What is in it |
|---|---|
| `src-tauri/src/machine.rs` | Everything that happens to a machine |
| `src-tauri/src/qemu.rs` | The command line for QEMU per host and guest |
| `src-tauri/src/windows.rs` | How Windows sets itself up |
| `src-tauri/src/ui.rs` | The interface, made with [CPUI](https://github.com/DEEIX-AI/cpui) |
| `src-tauri/page` | The small program that shows Microsoft's download page |
| `helper` | The Swift program that runs macOS |
| `engine` | How QEMU is built, with the patches |
| `scripts/catalogue.mjs` | Makes the list of systems; needs Node.js and `npm ci` |

## Ground rules

- A disk is never started twice, shrunk or overwritten.
- Deleting goes to the bin.
- An error says what to do next.
- After adding or updating a dependency, run `node scripts/licences.mjs` and check that its licence allows this use.
