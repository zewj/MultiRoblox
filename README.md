<p align="center">
  <img src="assets/icon.png" width="96" alt="">
</p>

<h1 align="center">MultiRoblox</h1>

<p align="center">Open several Roblox windows at once, and manage them from one place.</p>

![MultiRoblox with six Roblox clients in its list](docs/screenshots/instances.png)

## Get started

1. Download `MultiRoblox.exe` from the [releases page](https://github.com/zewj/MultiRoblox/releases).
   There is nothing to install.
2. Close Roblox if it's open, then start MultiRoblox.
3. Open Roblox the way you always do. Every launch now gets its own window.

Windows warns you the first time, because the app isn't signed. Choose **More info**, then
**Run anyway**.

Keep MultiRoblox running while you play. Closing its window only hides it: it stays in the tray,
next to the clock.

## What you can do with it

- **Launch** up to 10 windows in one go, on the Roblox home screen or in a game. Paste a place ID,
  a game link or a private server link.
- **Save profiles** for launches you repeat.
- **Watch every client**: how long it has been open, how much memory it uses, and whether it
  crashed. Focus, restart or close it from the list.
- **Restart crashed clients** automatically.
- **Arrange the windows** in a grid, in a cascade or side by side.

## Questions

**Roblox still opens only one window.** Roblox was probably open before MultiRoblox was. Close every
Roblox window, and check that the top bar says **Mutex active**.

**What happens when I quit MultiRoblox?** Roblox goes back to one window and closes the others.
MultiRoblox asks before it does that.

**Does it touch my account?** No. It never reads your password or cookies, and it doesn't change
Roblox itself.

**Is this allowed?** MultiRoblox is a community tool and isn't affiliated with Roblox. Using several
accounts at once can break the rules of some games, so check first.

**Something doesn't work.** Open **Diagnostics & logs**, press **Export diagnostics** and attach the
file to an [issue](https://github.com/zewj/MultiRoblox/issues). Names, links and server codes are
left out.

## Build it yourself

With [Rust](https://rustup.rs) installed:

```
cargo build --release
```

The app is then in `target/release`. [How MultiRoblox is built](docs/architecture.md) explains the
code.

## License

[MIT](LICENSE)
