<p align="center">
  <img width="88" alt="MyDay" src="brand/dome/mark/dome-mark-orange.svg">
</p>

<h1 align="center">MyDay</h1>

<p align="center"><b>Like bookkeeping, but for your time.</b><br>
Like time tracking, but it happens on its own.</p>

<p align="center">
  <a href="https://trymyday.com"><b>Download for Mac</b></a> ·
  <a href="https://trymyday.com/privacy">Privacy</a> ·
  <a href="#build-it-yourself">Build it yourself</a> ·
  <a href="docs/how-it-works.md">How it works</a>
</p>

<p align="center">
  <img alt="macOS 13+" src="https://img.shields.io/badge/macOS-13%2B-1f1f1f?logo=apple">
  <img alt="iOS 16+" src="https://img.shields.io/badge/iOS-16%2B-1f1f1f?logo=apple">
  <img alt="MIT License" src="https://img.shields.io/badge/license-MIT-FF6A1A">
  <img alt="100% local" src="https://img.shields.io/badge/your%20data-stays%20on%20your%20devices-1f1f1f">
</p>

<p align="center">
  <img alt="MyDay's home: a day told as one band, with Work, Play, People, Sleep and projects" src="docs/screenshots/home-dark.png" width="900">
</p>

**How did you spend the last 24 hours?** Most of us can't say. MyDay can. You set it up once on
your Mac and iPhone, like Apple Health, and from then on it quietly tells you where each minute
went: which projects, which apps, how much was work, play, people, sleep and moving around. No
timers to start, no forms to fill.

## What you get

- **Your day as one band.** Sleep, work sessions, breaks and calls, from midnight to now, each block named by what you were actually doing.
- **Projects, found for you.** MyDay reads the repo, the Chrome profile, the Slack or Notion workspace, the tab title, and puts each minute on the right project or client.
- **Work, Play, People, Sleep, Move.** Calls count as People. Sleep, steps and workouts come from Apple Health, so any watch or ring that writes there works.
- **Your iPhone and TV too.** iPhone app time shows up on the Mac. An Android or Google TV on your network gets its own lane.
- **Quick check, not homework.** When MyDay isn't sure, it asks about a few blocks at the start or end of the day. Answer with the arrow keys; turn an answer into a rule in one tap.
- **Ask Claude about your day.** An optional local MCP server lets Claude answer "where did my Tuesday go?" from your Mac. Nothing goes anywhere until you connect it.

<p align="center">
  <img alt="Quick check: one unsure block, with Right, Wrong and Skip" src="docs/screenshots/quick-check-dark.png" width="49%">
  <img alt="The menu bar glance: today's band and totals" src="docs/screenshots/menu-bar-dark.png" width="25%">
</p>

## Get MyDay

| | |
|---|---|
| **Mac** (macOS 13 or later) | Download the signed, notarized app from **[trymyday.com](https://trymyday.com)**. It updates itself. |
| **iPhone** (iOS 16 or later) | Public beta on TestFlight, linked from [trymyday.com](https://trymyday.com). Optional: it adds sleep, steps and workouts from Apple Health. |
| **From source** | Free, always. See [Build it yourself](#build-it-yourself). |

MyDay is free during the beta.

### What MyDay asks for, and why

The onboarding walks you through each one. Every ask has a "Learn more" link.

| Permission | In plain words | Why |
|---|---|---|
| Accessibility | See what's on your screen | Which app and window are in front, so a minute can be named. [Learn more](https://trymyday.com/privacy#accessibility) |
| Full Disk Access | Your activity on iPhone and this computer | iPhone app time and past days, read from macOS's own records on this Mac. [Learn more](https://trymyday.com/privacy#full-disk-access) |
| Apple Health (iPhone) | Sleep, steps, workouts | So the night and the gym count too. [Learn more](https://trymyday.com/privacy#permissions) |

## Privacy

Privacy is kind of the whole point.

- **Your day lives on your Mac,** in one SQLite file. There's no MyDay account and no MyDay server. We can't see your day.
- **Your iPhone syncs over your own Wi-Fi,** end-to-end encrypted, straight to your Mac.
- **Screen text never leaves the device.** It's kept 30 days so you can clean up past days, then deleted.
- **Telemetry is opt-in and off by default.** If you turn it on, it's about MyDay's quality (how often it was sure, how often you corrected it), never your numbers, titles or names. Settings shows exactly what would be sent.
- **Every time the app goes online is listed** at [trymyday.com/privacy](https://trymyday.com/privacy#online): update checks (you can switch them off), site icons (off unless you turn them on), and nothing else.

Don't take our word for it: the code is right here. Point your favorite AI at this repo and ask it to audit what leaves your device.

## How it works

Every two seconds MyDay notes what's in focus: the app, the window title, the site, the account,
the folder. Runs of the same thing become segments; each segment gets a label (Work for a project,
or Play, and People for calls) from a ladder of rules: yours first, then a shipped catalog of over
1,300 apps and sites, then what it learned from your fixes. Segments merge into the blocks
you see, by what you were doing, not by the clock. When the rules disagree, MyDay says it isn't
sure and asks.

The whole model, in plain words and with a worked example: [docs/how-it-works.md](docs/how-it-works.md).

## Build it yourself

You need a Mac on macOS 13 or later.

1. Install the tools once:
   ```bash
   xcode-select --install                                          # Apple's compilers, incl. Swift
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust
   brew install node                                                # Node 20 or later
   ```
2. Get the code and build:
   ```bash
   git clone https://github.com/Ghaith-Ayadi/myday-app.git
   cd myday-app
   npm ci
   scripts/install-mac.sh
   ```
   The first build takes a few minutes. The script runs the tests, builds `MyDay.app`, signs it ad hoc, puts it in `/Applications` and opens it.
3. If macOS says the app can't be checked, open **System Settings › Privacy & Security** and click **Open Anyway**.
4. Follow the onboarding.

A copy you build doesn't update itself: `git pull` and run `scripts/install-mac.sh` again. Why, and how official copies are signed: [docs/signing.md](docs/signing.md).

### Develop

```bash
npm run dev          # the UI in a browser with sample data, at localhost:1420
npm run app:dev      # the real app, with hot reload
cargo test           # the Rust core and app, from the root
npm test             # UI tests
```

Tauri 2: a Rust core (`crates/myday-core`) and capture layer (`src-tauri`), a React UI (`src`), and an iPhone companion (`crates/tauri-plugin-phone`). More in [CONTRIBUTING.md](CONTRIBUTING.md).

## Where it's going

Mac and iPhone today. Windows capture exists in the code but isn't supported yet; Android isn't
started. What changed in each release: [trymyday.com/changelog](https://trymyday.com/changelog.html).

## Contributing

Bug reports, catalog additions and focused pull requests are welcome: read [CONTRIBUTING.md](CONTRIBUTING.md) first. Found a security problem? See [SECURITY.md](SECURITY.md). Everyone here follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

[MIT](LICENSE), © 2026 Pedantic Design LLC. Third-party notices and the trademark line: [NOTICE.md](NOTICE.md).

Made by [Ayadi](https://ayadighaith.com).
