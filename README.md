<p align="center">
  <img width="88" alt="MyDay" src="docs/brand/dome/mark/dome-mark-orange.svg">
</p>

<h1 align="center">MyDay</h1>

<p align="center"><b>Like bookkeeping, but for your time.</b><br>
Like time tracking, but without you manually tracking time.</p>

<p align="center">
  <a href="https://trymyday.com"><b>Download for Mac</b></a> ·
  <a href="https://trymyday.com/privacy">Privacy</a> ·
  <a href="#build-it-yourself">Build it yourself</a> ·
  <a href="docs/how-it-works.md">How it works</a>
</p>

<p align="center">
  <img alt="Beta" src="https://img.shields.io/badge/beta-FF6A1A">
  <img alt="macOS 13+" src="https://img.shields.io/badge/macOS-13%2B-1f1f1f?logo=apple">
  <img alt="iOS 16+" src="https://img.shields.io/badge/iOS-16%2B-1f1f1f?logo=apple">
  <img alt="MIT License" src="https://img.shields.io/badge/license-MIT-FF6A1A">
  <img alt="100% local" src="https://img.shields.io/badge/your%20data-stays%20on%20your%20devices-1f1f1f">
</p>

<p align="center">
  <img alt="MyDay's home: a day told as one band, with Work, Play, People, Sleep and projects" src="docs/screenshots/home-dark.png" width="900">
</p>

I could never figure out where my day went. It feels terrible because even when I have a very productive day, I just don't remember all the things that got done and I would just feel lazy. I started tracking on [toggl](https://toggl.com/), and that was great. But it was also a chore. It's very difficult to do, especially when you're juggling multiple personal and client projects at the same time. So I built MyDay for myself, and now I'm trying to figure out if it's just me.

## How is it different from the 12 zillion focus/tracking apps

It's much more like a step counter or like transaction sorting on your banking app… Btw - I did try [dayflow](https://www.dayflow.so/), and I'm aware of [cronushq](http://cronushq.com/) and a few more. They're awesome so shoutout to those guys but there's a few key upgrades:

- ⏰ It tracks the entire <ins>24 hours.</ins> So work, physical activity, sleep, the whole thing in one timeline. Even gets your Android TV usage… neat, huh?
- 🔒 It's <ins>100% local</ins> (even sync) so your data stays on your devices.
- 🤖 Does <ins>not</ins> rely on AI for categorization or labeling. So it's lighter, faster, and more deterministic. You can MCP to Claude if you trust Dario that much. But you don't have to.
- ✨ UX is a little nicer imo… more lively…

## What it does

MyDay draws your day as one band, from midnight to now, split into Work, Play, People, Sleep and Move. It finds your projects from the repo, the Chrome profile, the Slack or Notion workspace and the tab title. Sleep, steps and workouts come from Apple Health, so any watch or ring that writes there works. Your iPhone's app time shows up on the Mac, and an Android or Google TV gets a lane of its own (yes, it does TV too. I was surprised it's possible).

When MyDay isn't sure about a block, it asks at the start or end of the day. One tap turns your answer into a rule. If you use Claude, you can let it set up your rules for you. Even if you do use Claude, it only sees your time logs, not the source material.

<p align="center">
  <img alt="Two Mac desktops: the MyDay window with the whole day, and the menu bar glance with today's band and totals" src="docs/screenshots/desktops.png" width="900">
</p>

## Gallery

Click into any part of your day and a side panel shows what's in it: every app and site, when, and for which project.

<p align="center">
  <img alt="Three side panels: Work for the whole day, one project (Acme), and Play for the whole day" src="docs/screenshots/gallery-panels.png" width="900">
</p>

The Calendar puts your week and your month side by side. Click any day to open it.

<p align="center">
  <img alt="The Calendar page: this week as stacked bars on the left, December as a month grid on the right" src="docs/screenshots/gallery-calendar.png" width="900">
</p>

During onboarding, MyDay reads your last 4 weeks on this Mac and suggests your projects and clients. You keep, rename, merge or toss each one.

<p align="center">
  <img alt="Onboarding: Who are you working for? Project cards found from Chrome profiles, Slack workspaces and git repos" src="docs/screenshots/gallery-onboarding.png" width="900">
</p>

<details>
<summary><b>Settings, all on one page</b> (a tall image, click to open)</summary>
<p align="center">
  <img alt="The whole Settings page, from General to the changelog" src="docs/screenshots/gallery-settings.png" width="700">
</p>
</details>

## Get it

Download the Mac app beta from [trymyday.com](https://trymyday.com) (macOS 13 or later). The iPhone app (iOS 16 or later) is a TestFlight beta on the same page, and you only need it for Health data. MyDay is free, and building it yourself is free forever. Windows and Android coming up as soon as I can test them.

The onboarding asks for three permissions.

| Permission | In plain words | Why |
|---|---|---|
| Accessibility | See what's on your screen | To name a minute, MyDay needs the app and window in front. [Learn more](https://trymyday.com/privacy#accessibility) |
| ⚠️ Full Disk Access | Your activity on iPhone and this computer. Reminder: my app is fully local. | iPhone app time and past days come from macOS's own records on this Mac. [Learn more](https://trymyday.com/privacy#full-disk-access) |
| Apple Health (iPhone) | Sleep, steps, workouts | The night and the gym count too. [Learn more](https://trymyday.com/privacy#permissions) |

### On your iPhone

The iPhone app adds sleep, steps, workouts and the places you stop at. Open [trymyday.com](https://trymyday.com) on your phone, tap the TestFlight link and install it. Then scan the QR code the Mac app shows you, and the two pair. From then on they sync over your own Wi-Fi, never through the internet.

### In Raycast

If you live in [Raycast](https://raycast.com), get the [MyDay extension](https://raycast.com/ghaith_ayadi/myday). Five widgets sit above Raycast's search and show your day so far: Today, Today and Projects, Projects, Day so Far and This Week. They read from the MyDay app on the same Mac and never go online. Its code is in [raycast/](https://github.com/raycast/extensions/tree/main/extensions/myday) in Raycast's repo.

## Privacy

Your day stays between you and god 🙈… Data lives on your Mac, in one SQLite file. There is no MyDay account and no MyDay server, and I can't see your stuff. Your iPhone syncs to the Mac over your own Wi-Fi, end-to-end encrypted. Screen text never leaves the device and is deleted (after 30 days because rules are applied retroactively too). App reports are on by default, like Firefox and Proton, and one switch in Settings turns them off. They never send your numbers, titles or names ([what's sent](https://trymyday.com/telemetry)). The [privacy page](https://trymyday.com/privacy#online) lists every time the app goes online, and the same text is in [PRIVACY.md](PRIVACY.md).

All the code is here. Read it, point your favorite AI at this repo and ask.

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
   cd myday-app/app
   npm ci
   scripts/install-mac.sh
   ```

   The first build takes a few minutes. The script builds `MyDay.app`, puts it in `/Applications` and opens it.

3. If macOS says it can't check the app, open **System Settings › Privacy & Security** and click **Open Anyway**.
4. Follow the onboarding.

A copy you build doesn't get automatic updates. Run `git pull` and `scripts/install-mac.sh` again.

### Build the iPhone app

iOS makes this the fiddly part. You need the full Xcode from the App Store, signed in with your Apple ID (**Xcode › Settings › Accounts**). Plug in your iPhone and run, from the app folder:

```bash
scripts/ios-setup.sh
```

It builds MyDay and installs it on the phone. A free Apple ID works, but Apple expires apps installed that way after 7 days, so you rebuild once a week (sorry, nothing I can do about that 🫤). A paid Apple Developer account makes it last a year. Then pair the phone with your Mac as above.

### Develop

```bash
npm run dev          # the UI in a browser with sample data, at localhost:1420
npm run app:dev      # the real app, with hot reload
cargo test           # the Rust core and app, from app/
npm test             # UI tests
```

MyDay is a Tauri 2 app with a Rust core and a React UI. More in [CONTRIBUTING.md](.github/CONTRIBUTING.md).

## Contributing

<p align="center">
  <img alt="Two ways to help: tell everyone what you found in the code on GitHub, or press Share in the app and post your day" src="docs/screenshots/contributing.png" width="900">
</p>

- 👨🏼‍💻 If you're an engineer, read the code, and if it keeps our privacy commitments, say so [in this thread](https://github.com/Ghaith-Ayadi/myday-app/discussions/1). Note which commit you checked and what you looked at. If it breaks one, open an issue.
- 📢 If you're enjoying the app, tell the world. Press **Share** in the app's top bar and MyDay draws your day as an image, with categories and times only, on your Mac. It comes with a ready post for X, LinkedIn, Instagram or Reddit. Or tell your local newspaper. Tips are on [trymyday.com/share](https://trymyday.com/share).
- ⭐ Star the repo 🥹

I'm a product designer who only knows a little JS. I'm making this 100% in Claude and I never looked at the code. It shows, I know. I had 2 engineers review it for security issues only. So if you find a breach of privacy, please do report it and I will (well… Opus will…) fix it immediately.

Bug reports, catalog additions and focused pull requests are welcome. Read [CONTRIBUTING.md](.github/CONTRIBUTING.md) first, and send security problems through [SECURITY.md](.github/SECURITY.md).

## Future

MyDay is a beta. I've been running it with a few of my friends. I'm trying to figure out if anyone else wants this. Next steps are Windows, Linux and Android. The app will remain free and MIT till thy kingdom come. No funny business. I'm committed to making this free path the default and to take every step to make it as easy as possible. Mobile app setup is always gonna be tricky with iOS unfortunately, but I will make guides to help with that too.

Anyone that can't be bothered to spend a few minutes on Claude setting it up can get a full build with a small subscription fee tbd later.

## License

[MIT](LICENSE), © 2026 Pedantic Design LLC. Third-party notices and the trademark line are in [NOTICE.md](docs/NOTICE.md).

Made by [Ayadi](https://ayadighaith.com).
