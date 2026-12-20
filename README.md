<p align="center">
  <img src="assets/taskscope.png" width="96" alt="Taskscope icon">
</p>

<h1 align="center">Taskscope</h1>

<p align="center">
  A fast process and performance monitor for Windows, written in Rust.
</p>

<p align="center">
  <a href="https://github.com/Tannervibecodes/task-manager-rust-rebuild/actions/workflows/ci.yml"><img src="https://github.com/Tannervibecodes/task-manager-rust-rebuild/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/Tannervibecodes/task-manager-rust-rebuild/releases/latest"><img src="https://img.shields.io/github/v/release/Tannervibecodes/task-manager-rust-rebuild" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078d4" alt="Windows 10 and 11">
</p>

Taskscope is a clean-room rebuild of the features of the Windows Task Manager, with its own name, look and code. It's a single small exe with no runtime to install.

Not affiliated with or endorsed by Microsoft.

## Install

Download the latest version from the [Releases page](https://github.com/Tannervibecodes/task-manager-rust-rebuild/releases/latest):

- **Taskscope-x.y.z-setup-x64.exe**: the installer. Choose "Install for me only" if you don't have administrator rights. Adds a Start menu entry and an uninstaller.
- **Taskscope-x.y.z-portable-x64.zip**: no install. Unzip anywhere and run `taskscope.exe`.

The downloads aren't code-signed yet, so Windows SmartScreen may warn you the first time. Choose **More info → Run anyway**. Each release includes `SHA256SUMS.txt` so you can check the files.

Requires 64-bit Windows 10 or 11.

## Features

- **Processes**: live CPU, memory, disk and GPU per process, grouped into Apps, Background processes and Windows processes. End task, efficiency mode, switch to, open file location, properties, search online.
- **Performance**: 60-second graphs for CPU (overall or per logical processor), memory (with composition), each disk, each network adapter and each GPU, plus a compact summary view.
- **App history**: CPU time per app, recorded while Taskscope runs.
- **Startup apps**: enable or disable registry and Startup-folder entries.
- **Users**: per-session usage, disconnect and sign off.
- **Details**: PID, user, threads, handles, priority and architecture. End process tree, set priority, set affinity.
- **Services**: start, stop and restart, and jump to the hosting process.
- **Settings**: light or dark theme, start page, update speed, always on top, restart as administrator.

Keyboard: **Ctrl+F** search, **F5** refresh, **Delete** end the selected task.

Some actions, such as ending system processes or changing services, need administrator rights. Use **Settings → Restart as administrator**.

### Not included yet

- Per-process network usage. Windows only exposes it through ETW kernel tracing, which needs administrator rights.
- Startup impact, dump files, wait chain analysis and a tray icon.

## Build from source

Needs a stable [Rust](https://rustup.rs) toolchain. Both the MSVC and GNU Windows targets work.

```powershell
git clone https://github.com/Tannervibecodes/task-manager-rust-rebuild.git
cd task-manager-rust-rebuild
cargo build --release
```

The exe is `target\release\taskscope.exe`. The icon is only embedded in the exe on the MSVC target. The GNU build still shows it on the window and taskbar.

To build the installer, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run:

```powershell
iscc installer\taskscope.iss
```

Build notes:

- The crate versions in `Cargo.toml` are pinned on purpose. Newer releases of `eframe`, `windows` and related crates link DLLs through `raw-dylib`, which on the GNU target needs MinGW's `dlltool` and `as` on the PATH. The pinned versions use prebuilt import libraries instead.
- `build.rs` writes an empty `libshlwapi.a` placeholder for the GNU target, because the rustup MinGW libraries don't include one.
- If the project sits in a very long folder path, set `CARGO_TARGET_DIR` to a short path to stay under Windows' 260-character limit.

## Tests

```powershell
cargo test
```

Some tests read live system data (services, sessions, CPU, memory, a full snapshot), so run them on Windows.

## Your data

Taskscope doesn't connect to the internet, except to open a web search when you choose **Search online**. Settings and app history are stored in `%APPDATA%\Taskscope\`. The uninstaller leaves that folder in place; delete it to remove them.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). To report a security problem, see [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE)
