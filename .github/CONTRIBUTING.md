# Contributing to MyDay

Thanks for looking. MyDay is a small project run by one person, so a short, focused change with a
clear reason goes a long way.

## Before you start

- **Bugs:** open an issue with the bug template. Say what you expected, what you saw, and your
  macOS (or iOS) and MyDay versions.
- **Ideas and bigger changes:** open an issue first and describe the problem, so we can agree on
  the shape before you spend a weekend on it.
- **Security:** see [SECURITY.md](SECURITY.md). Don't open a public issue.
- **Wrong labels:** "MyDay called my Figma time Play" is useful. Paste the app, the site or a
  made-up title in the same shape, never a real window title you'd rather keep private.

## Set up

You need a Mac on macOS 13 or later, Xcode command line tools, Rust (stable) and Node 20 or later.

```bash
git clone https://github.com/Ghaith-Ayadi/myday-app.git
cd myday-app/app
npm install
npm run dev            # the UI in a browser with sample data, at localhost:1420
npm run app:dev        # the real app, with hot reload
```

Preview pages with sample data, no Rust needed:

- `http://localhost:1420/` the menu bar popover
- `http://localhost:1420/previews/home.html` the main window
- `http://localhost:1420/previews/phone.html` the iPhone app

## Before you open a pull request

```bash
cargo test             # Rust: the core (app/crates/myday-core) and the app (app/src-tauri), from app/
npm test               # UI tests
npm run build          # type check and bundle
```

- Keep pull requests to one change. Say why in the description, and add a screenshot for UI work.
- Add or update a test when you change how something is labeled or merged. Classification code
  lives in `app/crates/myday-core` and has no Mac dependencies, so its tests run anywhere.
- Rules for MyDay's own copy: the name is written **MyDay**. Plain words, short sentences, no
  jargon in the UI.
- Never commit real usage data: no database copies, exports or screenshots of your own day.
  `*.sqlite` and dumps are ignored for a reason. Test fixtures use made-up names (Acme, Northwind,
  Fernhill).

## Privacy is a feature

Pull requests that send anything off the device by default won't be merged. If a change needs the
network, it is off until the person turns it on, and it gets a line on
[trymyday.com/privacy](https://trymyday.com/privacy#online). Say so in the pull request.

## Where things are

| Path | What |
|---|---|
| `app/crates/myday-core/` | Pure Rust core: catalog, rules, matcher, merging blocks, Quick check, sync format |
| `app/crates/myday-core/data/catalog.jsonl` | The shipped catalog of apps and sites (additions welcome) |
| `app/src-tauri/src/capture/` | What the Mac samples every two seconds |
| `app/src-tauri/src/` | The app: storage, sync, MCP server, telemetry, updater |
| `app/crates/tauri-plugin-phone/` | iPhone: Health, places, sync |
| `app/src/` | The React UI (Mac and iPhone) |
| `docs/how-it-works.md` | The labeling and merging model, in plain words |
| `docs/signing.md` | How copies are signed and updated |

## License

By contributing you agree that your contribution is released under the [MIT License](../LICENSE).
