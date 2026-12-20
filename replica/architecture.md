# Architecture: Taskscope (a rebuild of Task Manager's features, in Rust)

A native Windows desktop app. There is no server, database or API, so the replica-architect
web template is adapted: "schema" becomes the in-memory snapshot model, and "routes" become pages and actions.

## Stack

| layer | choice | why |
| --- | --- | --- |
| language | Rust 2024, stable `x86_64-pc-windows-gnu` | the user's installed toolchain |
| UI | eframe / egui 0.29 (glow renderer) + egui_extras tables | immediate mode makes live-updating tables and graphs simple. Virtualized tables handle 500+ rows |
| system data | sysinfo 0.32 | processes, per-core CPU, memory, disks, networks, users, in one tested crate |
| Windows-only data and actions | `windows` 0.58 (Win32) | priority, affinity, efficiency mode, services, registry, WTS sessions, PDH counters, shell |
| storage | plain text files in `%APPDATA%\Taskscope\` | settings and app history. No serde needed |

Pinned versions: newer releases of these crates link through `raw-dylib`, which needs MinGW `dlltool` + `as`.
The pinned set uses prebuilt import libraries, so it builds with a stock rustup GNU install.
Long paths: build with `CARGO_TARGET_DIR` set to a short path when the project folder path is long (MAX_PATH).

## Model (refreshed on a background thread every tick: 0.5 s / 1 s / 4 s / paused)

```
Snapshot
  procs: Vec<ProcInfo>      pid, ppid, name, exe, user, session, cpu %, mem (working set), disk B/s,
                            gpu %, threads, handles, priority, arch, status, critical, efficiency, window
  cpu:   total %, per-core %, speed GHz, procs/threads/handles totals, uptime
  mem:   total, in use, available, committed/limit, cached, paged/non-paged pool, composition
  disks: per physical disk: active %, read/write B/s, avg response ms + volumes, capacity
  nets:  per adapter: send/recv B/s
  gpus:  per adapter: engine %, dedicated/shared memory
  history: 60-sample ring buffers per resource (+ per core)
Static (once): CPU name, base speed, sockets, cores, logical processors, cache sizes, virtualization
On demand (own refresh): services, startup entries, sessions
Persisted: settings, app usage (cpu seconds per app)
```

## Pages and actions

| page | actions |
| --- | --- |
| Processes | sort, search, expand groups, End task, Efficiency mode, Switch to, Open file location, Properties, Search online, Go to details |
| Performance | resource list, 60 s graphs, per-core view, summary view, Copy, Run new task, Open Resource Monitor |
| App history | table since first run, Delete usage history |
| Startup apps | Enable, Disable, Open file location, Properties, Search online |
| Users | expand to processes, Disconnect, Sign off (confirm) |
| Details | End task, End process tree, Efficiency mode, Set priority, Set affinity, Open file location, Properties, Go to service(s) |
| Services | Start, Stop, Restart, Open Services, Go to details, Search online |
| Settings | theme, start page, update speed, always on top, minimize on use, confirm efficiency mode, restart as admin |

## The parts that bite

- **Permissions**: many actions fail on other users' or elevated processes. Every action reports its error in a status bar, and Settings has "Restart as administrator".
- **Critical processes**: `IsProcessCritical`, plus a name list, triggers a confirmation before ending.
- **PIDs are reused**: actions re-check that the PID still has the same name before acting.
- **Per-process network**: needs ETW kernel tracing (admin). Not in this pass. The column is left out, not faked.
- **GPU**: PDH `GPU Engine(*)\Utilization Percentage`, summed per PID per engine type, max across engines (the same way Task Manager reports it).

## Build order

1. Vertical slice: window, nav rail, collector thread, Processes page with End task.
2. Must-haves: Performance, Startup, Details, Services, Users, Run new task, update speed.
3. Should-haves: GPU, efficiency mode, affinity, app history, settings.
4. Could-haves as time allows.
