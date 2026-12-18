# MyDay for Claude

Ask Claude where your day went. Like a step counter, but for your time.

[MyDay](https://trymyday.com) is a Mac app (with an iPhone companion) that sees where each minute of your day goes: work per project, play, sleep, movement, calls. It sorts your time into work and play, and the work into projects, without you manually tracking time. Everything stays on your devices. This plugin lets Claude read it, on your Mac, so you can ask things like:

- "Where did yesterday go?"
- "How much client work did I do this week?"
- "How much YouTube this month?"
- "Which projects did I drop in the last 30 days?"
- "Sort my unsure time from today."

## What you need

- A Mac with [MyDay](https://trymyday.com) installed in `/Applications`.
- Claude Code, or Cowork running on your Mac. The plugin starts MyDay's local server on your computer, so it doesn't run in Claude on the web or on your phone.

## Install

From the Claude directory, or in Claude Code:

```
/plugin marketplace add Ghaith-Ayadi/myday-app
/plugin install myday@myday
```

If you already connected MyDay to Claude from MyDay › Settings › Claude, you don't need both. Keep one, or Claude sees every tool twice.

## What it includes

**The MyDay MCP server**, which runs on your Mac from the MyDay app (`bin/myday-mcp.sh` starts `/Applications/MyDay.app/Contents/MacOS/myday --mcp`). Its tools:

| Tool | Reads or writes | What it does |
| --- | --- | --- |
| `get_day` | Reads | Minutes per category and project for one day, with its sessions, breaks and distractions |
| `get_week` | Reads | Totals per category and project for each day of a week |
| `get_range` | Reads | Totals and averages over any stretch of days (up to 62 per call) |
| `list_projects` | Reads | Each project with its hours, days worked and the last day it was worked on |
| `find_time` | Reads | Time spent in one app or site, per day (app and site names only, never window titles) |
| `list_unsure` | Reads | Time MyDay wasn't sure how to label, with its best guesses |
| `list_rules` | Reads | Your labeling rules |
| `get_categories` | Reads | Your categories |
| `add_rule` | Writes | Adds a labeling rule |
| `remove_rule` | Writes | Removes a rule |
| `relabel` | Writes | Fixes the label of a stretch of time |

The write tools are off until you turn on "Let Claude change rules and fix time" in MyDay › Settings › Claude. Every change Claude makes can be undone there too.

**Three skills:** Daily review, Weekly review (any stretch of days, projects, one app or site), and Sort unsure time.

## Privacy Policy

The full policy for MyDay is at [trymyday.com/privacy](https://trymyday.com/privacy). For this plugin:

- **Data collection:** the plugin collects nothing itself. When Claude calls a tool, the MyDay app on your Mac reads its own local database and answers.
- **What Claude gets:** categories, times, project names, and app and site names. Never screenshots, screen text, window contents or message contents. Before an answer leaves the MyDay app, it is scrubbed on your Mac: emails, phone numbers, card numbers, secrets, file paths and web addresses past the site name are removed, and the names of people you chat with are replaced with "[person]".
- **Usage and storage:** MyDay's data stays in its database on your Mac. The server runs only while Claude uses it, talks to Claude only over stdin and stdout, and opens no network connection. MyDay keeps a short list of Claude's last 20 calls (the tool and its date, never the answer) in Settings › Claude so you can see and undo them.
- **Third-party sharing:** none by MyDay or Pedantic Design LLC. There is no MyDay server, and nothing is sent to us. The answers Claude reads become part of your conversation with Claude, and Anthropic handles them under its own privacy policy.
- **Data retention:** the plugin keeps nothing. MyDay's own data stays on your Mac until you delete it in the app or remove the app.
- **Contact:** hello@trymyday.com, Pedantic Design LLC.

## Support

Write to hello@trymyday.com, or open an issue at [github.com/Ghaith-Ayadi/myday-app](https://github.com/Ghaith-Ayadi/myday-app/issues).

## License

MIT
