# How MultiRoblox is built

One Rust program with two halves. The interface draws and takes input, and never waits for anything.
A worker thread does everything that can be slow: Windows calls, timers and files. They only talk
through two bounded channels.

```
 views/  ──UiCommand──▶  worker  ──▶  Engine  ──▶  Backend  ──▶  Windows
   ▲                                    │             └───────▶  MockBackend (tests, scenes)
   └── Ui::poll ◀──────UiEvent──────────┘
```

The interface is built on [Rune](https://github.com/anomalyco/rune). Rune has no stable release yet,
so `Cargo.toml` pins it to `fe9b5cfd5409a32d66958d3ecad4645197ae2c75`.

## Threads

| Thread | Does | Never does |
| --- | --- | --- |
| Interface | Draws, handles input, reads events in `Ui::poll` | Windows calls, timers, files |
| `worker` | Owns the `Engine` and the `Backend`. The Roblox lock belongs to the thread that made it, so the backend is created here | Touches the interface |
| Tray | Turns clicks on the icon into commands | Changes clients itself |
| Show listener | Opens the window when MultiRoblox is started a second time | |

## State

`Ui` in `src/state.rs` is all the interface knows. `view` functions only read it. It changes in
three places: input handlers, timers and `Ui::poll`.

| Part of `Ui` | What it holds |
| --- | --- |
| `config`, `rules` | The settings, and what is being typed into the rule fields |
| `rows` | The clients, already searched, filtered and sorted |
| `lock`, `watching`, `audit`, `player` | What the worker last reported about the system |
| `batch`, `held` | The launches on the queue page, and how many wait for "Start queue" |
| `page`, `drawer`, `modal`, `open_menu`, `toasts`, `log` | What is on screen |

## Commands and events

`Link::send` puts a `UiCommand` in a channel for 64 of them and returns at once. If it is full, the
interface says so instead of waiting. A cancel also raises an `AtomicBool`, because the worker may be
inside a slow Windows call.

| `UiCommand` | |
| --- | --- |
| Launching | `Launch`, `StartQueue`, `CancelQueue`, `Restart` |
| Clients | `Focus`, `Stop`, `KillAll`, `Dismiss`, `Rename`, `Tile` |
| Watching | `Refresh`, `SetWatching`, `SetLock` |
| Files | `Configure`, `Export`, `OpenConfigFolder` |
| Ending | `Settle` (save now, because Windows is signing out), `Shutdown` |

`UiEvent`s come back through a channel for 256: `Elevated`, `Player`, `Snapshot`, `Audit`, `Log`,
`Notice`, `Autostart`, `QuitRequested` and `Settled`. The engine keeps what doesn't fit and sends it later.

## The life of a client

`InstanceState` in `src/instance.rs` only changes through `next(Step)`, which refuses every step that
isn't in this table.

| From | What happens | To |
| --- | --- | --- |
| `Idle`, `Exited`, `Failed` | It is queued | `Queued` |
| `Queued` | Its turn comes | `PreparingLock` |
| `Queued`, `PreparingLock` | The queue is cancelled | `Idle` |
| `PreparingLock` | The lock is ready, and Roblox is started | `Spawning` |
| `Spawning` | Its window opens | `Running` |
| `PreparingLock`, `Spawning` | The launch goes wrong | `Failed` |
| `Spawning`, `Running` | It is asked to close | `Stopping` |
| `Stopping` | Windows won't let us close it | `Running` |
| `Spawning`, `Running`, `Stopping` | Its process ends | `Exited` |

Clients that were already open are adopted: they start out as `Running`, and are never started twice.

## The Roblox lock

Every Roblox client waits for the mutex `ROBLOX_singletonMutex` and keeps setting the event
`ROBLOX_singletonEvent`. The client that owns the mutex closes itself when it sees that, which is why
Roblox normally keeps to one window. MultiRoblox takes the mutex first, so no client ever owns it.

- When MultiRoblox lets go of the lock, one client gets it and Roblox closes the others. Quitting and
  releasing the lock ask first if that would happen.
- When a client got the lock before MultiRoblox did, another launch would close that client. The launch
  fails instead and says why. `owner` in `src/platform/lock.rs` asks Windows whose lock it is.
- When another program has the lock, launches go ahead.

## Where things are

| | |
| --- | --- |
| `main.rs`, `cli.rs`, `tray.rs` | Starting, quitting, options, the tray icon |
| `app.rs`, `state.rs`, `views/`, `components/` | The interface |
| `theme.rs`, `motion.rs` | Every color, size and font, and every spring |
| `worker.rs`, `backend.rs` | The channels and the thread, and the trait both backends implement |
| `engine/` | Launching, watching and stopping clients |
| `queue.rs`, `instance.rs` | Whose turn it is, and the state machine |
| `platform/` | Every Win32 call, one file per job |
| `mock_backend.rs`, `scenes.rs` | A simulated Windows, and named scenes played out on it |
| `config.rs` | Settings: versions, migration from version 1, and saving in one step |
| `logging.rs`, `redact.rs`, `diagnostics.rs` | The log, and what is taken out of it before anyone sees it |

What became of the files in version 1:

| Version 1 | Now |
| --- | --- |
| `app.rs`, `widgets.rs` | `app.rs`, `state.rs`, `views/`, `components/` |
| `monitor.rs` | `engine/`, `worker.rs`, `logging.rs` |
| `platform/windows.rs` | `platform/` |
| `platform/mock.rs` | `mock_backend.rs` |
| `settings.rs` | `config.rs`, which still reads version 1 files |
| `doctor.rs` | `diagnostics.rs` |

## Decisions worth knowing

- **Colors.** `#64748B` text only reaches 3.4 to 4.1:1 on these surfaces, so muted text is `#8290A6`.
  White on the accent reaches 3.7:1, so labels on it are dark.
- **Status dots** breathe in a loop instead of on a spring, because a spring always comes to rest.
- **Exported reports** are JSON only and leave out client names, because people name clients after
  their accounts.
- **Crashes.** Roblox doesn't document its exit codes, so any code other than 0 counts as a crash.

## Looking at the interface without opening it

Built with `--features scenes`, MultiRoblox can draw any scene to a file. The normal program leaves
this out.

```
cargo run --features scenes -- --list-scenes
cargo run --features scenes -- --snap queue.png --scene queue_active --settle --size 1180x760
cargo run --features scenes -- --tree queue.json --scene queue_active --settle
```
