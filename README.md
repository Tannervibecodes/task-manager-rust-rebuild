# Taskscope

A process and performance monitor for Windows, written in Rust. It's a clean-room rebuild of the features of the Windows Task Manager, under its own name and look.

Not affiliated with or endorsed by Microsoft.

## Features

- **Processes**: live CPU, memory, disk and GPU per process, grouped into Apps, Background processes and Windows processes. End task, efficiency mode, switch to, open file location, properties, search.
- **Performance**: 60-second graphs for CPU (overall or per logical processor), memory (with composition), each disk, each network adapter and each GPU, plus a summary view.
- **App history**: CPU time per app, recorded while Taskscope runs.
- **Startup apps**: enable or disable registry and Startup-folder entries.
- **Users**: per-session usage, disconnect and sign off.
- **Details**: PID, user, threads, handles, priority, architecture. End process tree, set priority, set affinity.
- **Services**: start, stop and restart, go to the hosting process.
- **Settings**: theme, start page, update speed, always on top, restart as administrator.

Per-process network usage isn't included. Windows only exposes it through ETW kernel tracing, which needs administrator rights.

## Build

Needs a stable Rust toolchain. Builds with the stock rustup `x86_64-pc-windows-gnu` install; MSVC works too.

```powershell
cargo build --release
```

The exe is `target\release\taskscope.exe`.

- The crate versions in `Cargo.toml` are pinned on purpose. Newer releases of `eframe`, `windows` and related crates link DLLs through `raw-dylib`, which needs MinGW's `dlltool` and `as` on the PATH. The pinned versions use prebuilt import libraries instead.
- `build.rs` writes an empty `libshlwapi.a` placeholder for the GNU target, because the rustup MinGW libraries don't include one. The function needed is already in the `windows` import library.
- If the project sits in a very long folder path, set `CARGO_TARGET_DIR` to a short path to stay under Windows' 260-character limit.

## Tests

```powershell
cargo test
```

Some tests read live system data (services, sessions, CPU, memory, a full snapshot), so run them on Windows.

## Data

Settings and app history live in `%APPDATA%\Taskscope\`.
