# Recon map: Windows Task Manager (Windows 11 desktop, 24H2/25H2 layout)

Scope: every page of the Windows 11 Task Manager (all tabs and the actions on them), rebuilt in Rust.
For: the user's own use (a personal tool, not a product to sell yet).
Date: 2026-12-18
Working name for the clone: **Taskscope** (it must never ship as "Task Manager" or use Microsoft's icons).

## Sources

| # | source | URL | notes |
| --- | --- | --- | --- |
| 1 | the app as installed on the user's own PC | `taskmgr.exe` (local) | the real thing, every page; used by hand as a normal user |
| 2 | Win32 process APIs (public docs) | https://learn.microsoft.com/en-us/windows/win32/procthread/processes-and-threads | priority, affinity, terminate, efficiency mode (SetProcessInformation) |
| 3 | Service Control Manager (public docs) | https://learn.microsoft.com/en-us/windows/win32/services/services | EnumServicesStatusEx, Start/ControlService |
| 4 | Performance Data Helper (public docs) | https://learn.microsoft.com/en-us/windows/win32/perfctrs/using-the-pdh-functions-to-consume-counter-data | GPU Engine, PhysicalDisk % idle, network counters |
| 5 | Remote Desktop Services API (public docs) | https://learn.microsoft.com/en-us/windows/win32/termserv/terminal-services-api-reference | WTSEnumerateSessions, disconnect / log off |
| 6 | Microsoft support article on Task Manager | (URL to verify) | feature list in Microsoft's words. Not checked in this pass |

No code, binaries or resources of taskmgr.exe were read, decompiled or copied. All behaviour comes from using the app and from public API docs.

## Core loop

Spot what is slowing the PC down (sort the process list by CPU, memory, disk or GPU) and end it.

## Screens

| ID | screen | how to reach | purpose | key components | states seen |
| --- | --- | --- | --- | --- | --- |
| S01 | Processes | default page, nav rail | everything running, grouped, with live usage | search box, command bar (Run new task, End task, Efficiency mode, View), grouped tree table (Apps / Background processes / Windows processes), heat-shaded usage cells, column totals in headers, context menu | filled, filtered (search), empty search result, access denied on end task, paused updates |
| S02 | Performance | nav rail | live graphs per resource | resource list with sparklines (CPU, Memory, each Disk, each network adapter, each GPU), large 60-second graph, stats grid, "Run new task", "Copy" | CPU overall vs per-logical-processor graph, no GPU, adapter disconnected, summary (graph-only) view |
| S03 | App history | nav rail | cumulative CPU time and network per app | table, "Delete usage history", "since" date | empty (fresh history), filled |
| S04 | Startup apps | nav rail | what runs at sign-in, enable/disable | table (Name, Publisher, Status, Startup impact), Enable/Disable button, "Last BIOS time" | enabled, disabled, no permission (machine-wide entries without admin) |
| S05 | Users | nav rail | signed-in users and their usage | expandable user rows with process children, Disconnect, Sign off | one user, several users, can't sign off self without confirm |
| S06 | Details | nav rail | classic per-process table | table (Name, PID, Status, User name, CPU, Memory, Architecture, Description, + optional columns), context menu: End task, End process tree, Efficiency mode, Set priority, Set affinity, Create dump file, Open file location, Search online, Properties, Go to service(s) | filled, access denied, critical process warning |
| S07 | Services | nav rail | Windows services | table (Name, PID, Description, Status, Group), Start / Stop / Restart, Open Services | running, stopped, needs admin |
| S08 | Settings | nav rail (bottom) | app preferences | theme, default start page, real-time update speed (High / Normal / Low / Paused), always on top, minimize on use, hide when minimized, show full account name, show history for all processes, ask before efficiency mode | defaults, changed |
| S09 | Run new task | command bar | launch a program | text field, Browse, "Create this task with administrative privileges", OK / Cancel | empty, bad path error |
| S10 | Set affinity | Details context menu | pin a process to CPUs | one checkbox per logical processor, "All processors" | all set, some set, none set (refused) |
| S11 | End critical process confirm | ending a system process | stop the user killing Windows by accident | warning text, checkbox "Abandon unsaved data and shut down", buttons | shown for csrss, wininit, etc. |
| S12 | Properties | context menu | the file's Explorer properties sheet | shell properties dialog (handed to Windows) | |

## Flows

```
F01 End a frozen or heavy app
    S01 select row -> End task
    happy path clicks: 2
    edge: process already gone, access denied (elevated / protected), critical process (S11), app with many child processes

F02 Find what is using CPU / memory / disk / GPU
    S01 click column header to sort
    happy path clicks: 1
    edge: tie values, values change while sorted (rows reorder)

F03 Check overall performance
    S02 pick resource in list -> read graph and stats
    happy path clicks: 2
    edge: no GPU, several disks, adapter with no traffic, per-logical-processor view

F04 Disable a startup app
    S04 select -> Disable
    happy path clicks: 2
    edge: machine-wide entry needs admin, entry pointing at a missing file

F05 Start / stop / restart a service
    S07 right-click -> Restart
    happy path clicks: 2
    edge: needs admin, service can't stop (dependencies), service stops slowly

F06 Change priority / affinity
    S06 right-click -> Set priority -> level -> confirm
    happy path clicks: 4
    edge: realtime needs admin, access denied

F07 Run a new task
    S01 Run new task -> type -> OK
    happy path clicks: 2 + typing
    edge: not found, run as admin (UAC prompt)

F08 Search for a process
    S01 type in search box
    happy path clicks: 1 + typing
    edge: no matches, search by PID or publisher

F09 Put a process in efficiency mode
    S01 select -> Efficiency mode -> confirm
    happy path clicks: 3
    edge: Windows process (refused), already in efficiency mode (toggle off)

F10 Sign off / disconnect a user
    S05 select user -> Sign off -> confirm
    edge: self, needs admin for others
```

## Components

| component | variants | states | used on |
| --- | --- | --- | --- |
| Nav rail | expanded (icon + label), collapsed (icon) | selected, hover | all |
| Command bar | page-specific buttons | enabled, disabled (no selection) | S01–S07 |
| Search box | | empty, typing, no results | title bar, all table pages |
| Sortable table | flat (S03, S04, S06, S07), tree (S01, S05) | sorted asc / desc, row selected, row hover | S01, S03–S07 |
| Heat cell | usage % shaded light → strong | 0, low, medium, high, very high | S01, S05 |
| Column header with total | "CPU 23%" over the label | | S01, S05 |
| Context menu | per page | items disabled when not allowed | S01, S04–S07 |
| Line graph | large (60 s), sparkline | filled area, grid, multi-series (disk read/write, net send/recv) | S02 |
| Stats grid | label / value pairs | | S02 |
| Composition bar | memory: in use / modified / standby / free | | S02 memory |
| Modal dialog | run, affinity, confirm | | S09–S11 |

## Inferred data model (in-memory, refreshed every tick; no database)

```
Process   pid, parent_pid, name, exe_path, description, publisher, user, session_id,
          status (running | suspended | efficiency | not responding), cpu_pct,
          mem_private_ws, disk_bytes_per_s, net_bytes_per_s (needs ETW), gpu_pct,
          threads, handles, priority, affinity_mask, arch, start_time, cpu_time
          evidence: S01 + S06 columns          confidence: high
App       group of processes owning a visible top-level window, keyed by root exe
          evidence: S01 "Apps" group           confidence: medium (exact grouping rule is a guess)
Resource  CPU | Memory | Disk(n) | Adapter(n) | GPU(n), each with a 60-sample ring buffer + static facts
          evidence: S02                        confidence: high
StartupEntry  name, command, location (HKCU Run | HKLM Run | Startup folder), publisher, enabled, impact
          evidence: S04; enable flag lives in the StartupApproved registry keys   confidence: high
Service   name, display_name, pid, status, start_type, group, description
          evidence: S07                        confidence: high
Session/User  session_id, user, state; aggregates of its processes
          evidence: S05                        confidence: high
AppUsage  app, cpu_time, network bytes, since
          evidence: S03 (Windows keeps this in the SRUM database)  confidence: medium
Settings  theme, start_page, update_speed, always_on_top, ... (persisted to a JSON file)
```

## Feature matrix

See `features.csv`. Must: 30, should: 22, could: 9, skip: 4.

## Out of scope (cannot or should not be cloned)

- Microsoft's name, icons, artwork and exact wording. The clone is "Taskscope", with open icons and its own words.
- "Provide feedback" (Microsoft's Feedback Hub is their service).
- The App history numbers Windows itself collected before Taskscope was installed (they live in the system SRUM database). Taskscope keeps its own history from its first run.
- Registering as the system's Ctrl+Shift+Esc handler. That replaces part of Windows and needs a registry change by the user.

## Size

Screens 12, flows 10, entities 8. Hard parts:
1. Per-process **network** usage: Windows only exposes it through ETW kernel tracing, which needs admin.
2. Per-process **GPU** usage: PDH "GPU Engine" counters, matched to processes by PID.
3. Grouping processes into **Apps / Background / Windows processes** the way Task Manager does.

Size: **L** for full parity, including the polish. A working build of every page with the core actions is a solid **M**, and that is what this pass builds.
