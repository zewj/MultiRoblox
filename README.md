<p align="center">
  <img src="assets/icon.png" width="96" alt="MultiRoblox icon">
</p>

<h1 align="center">MultiRoblox</h1>

<p align="center">
  Run as many Roblox windows as you like, from one small switchboard.<br>
  Native Windows app, single <code>.exe</code>, no installer, no runtime to install.
</p>

## What it does

Roblox only lets one client run per Windows session: the first instance takes a
named kernel lock and every later launch just focuses that window. MultiRoblox
takes that lock first and keeps it for as long as it runs, so every launch opens
a brand-new window. That is the whole trick, and it is the same one every
multi-instance tool uses. Around it there is a window manager built as a
switchboard: the list of open windows is the main page, with one bar to launch
and one to join.

- **Launch** the Roblox app with one click, or several instances at once with a
  configurable delay between them.
- **Join a game** straight from a place ID, a `roblox.com/games/...` link, a
  specific-server link, a private-server link or a raw `roblox://` deep link.
- **Windows page**: numbered rows with window title, memory, CPU and uptime,
  **Focus** / **Close** buttons per window, a two-step **Close all**, and a
  **note** field per window ("alt farm", "trading") that lasts as long as that
  window does.
- **Games page**: save places by name, rename them, join in one click, and see
  the last eight games you joined. The list shows "place 123 · private
  server", not the code, but the Join box and the Log still contain the full
  link, so trim them before pasting a log into an issue.
- **Presets**: named recipes such as "4 windows, 3 s apart, into this game, then
  tile". Run one from the Presets page or from the chips on the Windows page.
- **Tile windows**: one click arranges every Roblox window in a grid on your
  monitor.
- **Optional window numbering**: rename windows to `Roblox #1`, `Roblox #2`, …
  so you can tell them apart in the taskbar.
- **Lower priority of background instances** (optional): the window you're
  playing keeps normal CPU priority, the rest drop to below normal until you
  switch to them.
- **Tray icon** with a menu (open, launch, close all, quit). Closing the window
  hides to the tray so the lock stays held.
- **Start with Windows**, start minimised, always-on-top, and
  **quit automatically when the last Roblox closes**.
- **Bootstrapper friendly**: joins go through whatever handles `roblox://`
  links on your PC (Bloxstrap, Fishstrap, vanilla), and the launcher finds
  `RobloxPlayerBeta.exe` in the vanilla and bootstrapper install folders.
- **Takes over automatically**: if Roblox is already running when you start the
  tool, it waits and grabs the lock the moment the last Roblox window closes.
- **Activity log** with timestamps and a level word on every line, copy and
  clear.
- Only one copy of the tool runs at a time; launching it again just brings the
  existing window to the front.

## Download

- **Releases**: the `MultiRoblox.exe` attached to the
  [latest release](https://github.com/zewj/MultiRoblox/releases/latest) is
  built by GitHub Actions from the tagged source.
- **Every push**: the `build` workflow uploads `MultiRoblox-windows-x64` as an
  artifact on each run.
- **Quick start**: `dist/MultiRoblox.exe` is the older v1.0.0 build (before the
  switchboard redesign). Use a release or a CI artifact for the current UI.

Windows SmartScreen will warn about an unsigned executable the first time; click
*More info* → *Run anyway*. Some antivirus heuristics dislike programs that
hold mutexes and enumerate processes; the full source is here if you would
rather build it yourself.

## Usage

1. Close any Roblox window that is already open (or let the tool close them
   from the notice at the top of the window).
2. Start `MultiRoblox.exe`. The lock readout in the top bar turns lime:
   **Lock held**.
3. Launch Roblox however you like: the **Launch window** button, the **Join**
   box, the Roblox website, or your bootstrapper. Each launch is a new window.
4. Leave MultiRoblox running (hidden in the tray is fine). When it exits, the
   lock is released and Roblox goes back to single-instance behaviour.

Command line flags:

```
MultiRoblox.exe [--minimized] [--tab windows|games|presets|settings|log]
MultiRoblox.exe --doctor
```

`--doctor` runs a ten-second check without the GUI (lock, Roblox processes,
client location, `roblox://` handlers, autostart, settings) and opens the
report in Notepad. Paste that report into an issue if something doesn't work.

Settings, saved games, recents and presets live in
`%APPDATA%\MultiRoblox\settings.json`. If that file ever fails to parse, it is
renamed to `settings.json.bad` instead of being overwritten. **Reset options**
in Settings keeps your games and presets.

## Building

Requirements: a stable Rust toolchain (1.95 or newer).

```bash
cargo build --release
```

The binary is `target/release/MultiRoblox.exe`. On Linux or macOS the same
command builds a **preview** of the UI with simulated Roblox instances, which
is how CI runs the lint and tests.

Cross-compiling from Linux:

```bash
sudo apt install gcc-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

Checks that CI runs:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## How it works, in a little more detail

- `src/platform/windows.rs` creates the `ROBLOX_singletonMutex` mutex (and the
  older `ROBLOX_singletonEvent`) with initial ownership. If the mutex already
  exists, somebody else owns it and the monitor retries once a second.
- The monitor thread lists `RobloxPlayerBeta.exe` (and the Microsoft Store
  build) with ToolHelp, reads memory and CPU time with limited-query process
  handles, and matches top-level windows to processes for titles and focus.
- Launching runs `RobloxPlayerBeta.exe --app` for a plain instance, or hands a
  `roblox://placeId=…` deep link to the registered protocol handler for joins.
- The UI is [egui](https://github.com/emilk/egui) with
  [IBM Plex](https://www.ibm.com/plex/) Sans and Mono (SIL OFL, see
  `assets/fonts`). Mono is for the columns that have to line up.
- Everything Windows-specific is isolated behind `src/platform/`, with a mock
  backend for other platforms.

## Notes

- MultiRoblox never touches your account, cookies or the Roblox client files.
  It only holds a lock, watches processes and starts the client.
- Using several accounts at once may still be against Roblox's rules for some
  activities; that part is on you.
- Not affiliated with, endorsed by or associated with Roblox Corporation.

## License

MIT, see [LICENSE](LICENSE).
