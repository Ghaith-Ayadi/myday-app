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

How did you spend the last 24 hours? MyDay tells you. You set it up once on your Mac and iPhone, the way you set up Apple Health, and it shows where each minute went. There are no timers to start and nothing to fill in.

## What it does

MyDay draws your day as one band, from midnight to now, split into Work, Play, People, Sleep and Move. It finds your projects from the repo, the Chrome profile, the Slack or Notion workspace and the tab title. Sleep, steps and workouts come from Apple Health, so any watch or ring that writes there works. Your iPhone's app time shows up on the Mac, and an Android or Google TV gets a lane of its own.

When MyDay isn't sure about a block, it asks at the start or end of the day. One tap turns your answer into a rule. If you use Claude, an optional local MCP server lets it answer "where did my Tuesday go?" from your Mac.

<p align="center">
  <img alt="Quick check: one unsure block, with Right, Wrong and Skip" src="docs/screenshots/quick-check-dark.png" width="49%">
  <img alt="The menu bar glance: today's band and totals" src="docs/screenshots/menu-bar-dark.png" width="25%">
</p>

## Get it

Download the Mac app from [trymyday.com](https://trymyday.com) (macOS 13 or later). It updates itself. The iPhone app (iOS 16 or later) is a TestFlight beta on the same page, and you only need it for Health data. MyDay is free during the beta, and building it yourself is free forever. There is no Windows or Android version yet.

The onboarding asks for three permissions.

| Permission | In plain words | Why |
|---|---|---|
| Accessibility | See what's on your screen | To name a minute, MyDay needs the app and window in front. [Learn more](https://trymyday.com/privacy#accessibility) |
| Full Disk Access | Your activity on iPhone and this computer | iPhone app time and past days come from macOS's own records on this Mac. [Learn more](https://trymyday.com/privacy#full-disk-access) |
| Apple Health (iPhone) | Sleep, steps, workouts | The night and the gym count too. [Learn more](https://trymyday.com/privacy#permissions) |

## Privacy

Privacy is kind of the whole point. Your day lives on your Mac, in one SQLite file. There is no MyDay account and no MyDay server, and we can't see your day. Your iPhone syncs to the Mac over your own Wi-Fi, end-to-end encrypted. Screen text never leaves the device and is deleted after 30 days. Telemetry stays off unless you turn it on, and even then it never sends your numbers, titles or names. The [privacy page](https://trymyday.com/privacy#online) lists every time the app goes online.

All the code is here. Point your favorite AI at this repo and ask it what leaves your device. The whole privacy page, permission by permission, is in [PRIVACY.md](PRIVACY.md).

## How it works

Every two seconds MyDay notes the app, window, site and account in focus. Your own rules label it first, then a catalog of over 1,300 apps and sites, then what MyDay learned from your fixes. When the rules disagree, it asks you. The full model is in [docs/how-it-works.md](docs/how-it-works.md).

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
   The first build takes a few minutes. The script builds `MyDay.app`, puts it in `/Applications` and opens it.
3. If macOS says it can't check the app, open **System Settings › Privacy & Security** and click **Open Anyway**.
4. Follow the onboarding.

A copy you build doesn't update itself. Run `git pull` and `scripts/install-mac.sh` again.

### Develop

```bash
npm run dev          # the UI in a browser with sample data, at localhost:1420
npm run app:dev      # the real app, with hot reload
cargo test           # the Rust core and app, from the root
npm test             # UI tests
```

MyDay is a Tauri 2 app with a Rust core and a React UI. More in [CONTRIBUTING.md](CONTRIBUTING.md).

## Contributing

Bug reports, catalog additions and focused pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first, and send security problems through [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE), © 2026 Pedantic Design LLC. Third-party notices and the trademark line are in [NOTICE.md](NOTICE.md).

Made by [Ayadi](https://ayadighaith.com).
