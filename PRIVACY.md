# Your day never leaves your devices.

> Also on the website, easier to read: **[trymyday.com/privacy](https://trymyday.com/privacy)**

We don't see anything at all. All your data remains on your devices. No AI reads your day unless you connect Claude yourself, and your phone syncs with your Mac over your own Wi-Fi, never through the internet. Sync is encrypted, the code is open source, and if you come visit me in Lisbon, I'll buy you a cookie. Satisfied?

_Ghaith Ayadi, who made MyDay. Updated 7 Dec 2026._

## Don't take our word for it. Verify.

MyDay is open source and proud MIT 💪🏼, so you don't have to trust a privacy page. Not even this one. Hand the code to your AI and ask it what we do with your data. Or skip us entirely and build the app yourself.

### Have your AI check it

1. Clone the code from [GitHub](https://github.com/Ghaith-Ayadi/myday-app).
2. Open the folder in Claude Code, Cursor, or whatever coding agent you trust.
3. Paste this prompt and let it read everything.

```text
Audit this repository for privacy. List every network request the app can make, where it goes and what it sends. List every file, database and system API it reads. Tell me if any personal data, window titles, screenshots, health data or location can leave this device, and under which settings. Flag anything that contradicts this privacy page. Quote the code for each finding.
```

Ask it follow-ups. Ask it to be mean. If it finds something, open an issue and we'll fix it in public.

### Paranoid? Build it yourself.

You'll need a Mac with Xcode Command Line Tools, Rust and Node 20 or newer.

```bash
# get the code
git clone https://github.com/Ghaith-Ayadi/myday-app.git
cd myday-app
# read anything you like, then build
npm install
npm run app:build
```

You get a MyDay.app built from code you can read, with nothing from us in between. Then turn off your Wi-Fi and use it for a day. It keeps working.

Want to watch it live? Run a network monitor like LuLu or Little Snitch. Left alone, the only connections are to your own devices, your TV, our update check and app reports.

## What "never leaves your devices" means, line by line.

### 1. We don't see anything at all.

All your data remains on your devices. MyDay reads what macOS and iOS already record about you, and keeps your day in a database on your Mac. There is no MyDay server that holds your timeline, so there's nothing for us to look at, sell or leak. The app does report how it's running, following the standard set by Mozilla and Proton, two privacy-first companies. [Here's exactly what it sends](https://trymyday.com/telemetry).

### 2. No AI reads your day. Unless you ask.

MyDay sorts your day with rules on your Mac. There's no model to feed and no cloud to guess with. If you want to ask questions about your day, you can add MyDay's local MCP server to Claude, and then Claude reads what it needs to answer you. MyDay is 100% private until you connect Claude. Once you do, Claude sees your day's blocks, projects, and app and site names, which can include parts of window titles, with names, emails and paths scrubbed out. More on that [below](#the-one-door-out-and-you-open-it).

### 3. Your phone syncs over your Wi-Fi.

Phone and Mac pair once with a QR code, then talk directly over your home network. Nothing goes through the internet. No relay, no account, no cloud of ours in the middle. Screenshots never leave the Mac that took them.

### 4. Sync is encrypted.

What syncs between your devices is encrypted on the way out with keys that live on them. Anyone who intercepts it, us included, gets noise. On your Mac, MyDay's data is protected by your Mac's own disk encryption (FileVault), so keep FileVault on.

### 5. It's open source. All of it.

MIT licensed. The capture code, the rules, the sync, the MCP server, the app. If a claim on this page isn't in the code, the code wins. [Read the code on GitHub →](https://github.com/Ghaith-Ayadi/myday-app)

### 6. What this website tracks: visits, clicks, downloads, and waitlist emails.

This website works differently from the app. It uses PostHog analytics to see which pages you open, what you click, which country you are in, and which site or campaign link sent you here. It uses a cookie and records your visit (scrolls and clicks; anything you type is masked). That's the same for everyone, wherever you are. Don’t want any of it? [Opt out](https://trymyday.com/privacy) and this browser stops sending anything beyond an anonymous count. Your browser also remembers which site sent you, in the open tab only, so a download can be counted with where your visit started. If you join the Windows or Android waitlist, we keep your email and which platform you picked, in a private store on the server that runs this website. We never use that email for tracking, and there is no newsletter. We write once, when your platform ships, and never share or sell it. Want it deleted? Write to <hello@trymyday.com>.

### 7. The cookie offer stands.

Come to Lisbon, say you read the code, and the cookie is on me.

## Not everything needs to be tracked.

Sometimes you're being naughty on the interwebs and you need some privacy. Nobody needs to know about your waifu fan-fiction obsession. We know. We got you 💪🏼

![A MyDay character in the shower, covered in bubbles, peeking out from behind the curtain](https://trymyday.com/cast/private.svg)

### 🕶️ Private browsing is untracked.

While a private or incognito window is in front, MyDay stores how long, and nothing else. No title, no address, no screenshot, no screen text. In [14 browsers](https://trymyday.com/privacy#private-browsers), Safari, Chrome, Arc and Firefox included.

### 💘 Exclude any app.

Add an app to **Settings › Not recorded** and MyDay ignores it completely: no time, no title, no screenshot. Dating apps are a popular pick.

### 🙈 Exclude any website.

The same list, for sites. Add one and MyDay skips it even in a normal window.

### ⏸️ Pause tracking.

One click in the menu bar and nothing is recorded for the next hour. It picks up again on its own, and you can resume early.

## MyDay asks for a lot of permissions.

We won't pretend otherwise. Your day happens in a lot of places, and each permission opens one of them. Here's every one, what MyDay reads with it, and what it never does. You can turn any of them off.

| Permission | What MyDay reads | What it never does |
|---|---|---|
| None | The app in front, idle, lock and sleep. | Anything inside the apps. |
| Automation (per browser) | The URL of the tab you're on. | Page contents, form fields, passwords. |
| Screen Recording | Window titles, and a screenshot every 10 seconds that your Mac reads with on-device text recognition. Screenshots are deleted after 3 days. | Send a screenshot anywhere. Ever. |
| Accessibility | **See what's on your screen.** Today's Screen Time totals for your other Apple devices, and which Slack or Claude project you're in. [Learn more](https://trymyday.com/privacy#accessibility) | Log keystrokes or click anything for you. |
| Full Disk Access | **Your activity on iPhone and this computer.** [Learn more](https://trymyday.com/privacy#full-disk-access) | Read a single message, email or document. |
| Apple Health (iPhone app) | Sleep, workouts, steps and mindful minutes. Nothing else. | Read your cycle, sexual activity, heart data or medical records. Or write anything to Health. |
| Location, Always (iPhone app) | The places you stopped at, so a block can say "Home" or "Place A". You name them; MyDay never looks them up. | Record a continuous GPS trail, or share where you are. |
| Local network (Mac and iPhone) | Finds your phone and your Google TV or Android TV on your Wi-Fi, to sync and to read which TV app was on. | Talk to anything outside your home network. |
| Calendar | Event names and times, signed in on your device. | Create, edit or accept anything. |
| Private windows | How long a private or incognito window was in front. That's it. | Read its title or address, take a screenshot, or pass on anything but the minutes. |

**Never opened**

- Your messages
- Your mail
- Attachments
- Keystrokes
- Audio
- Your files' contents
- Your cycle and anything intimate
- A continuous GPS trail

Text that happens to be on your screen, a chat or an email included, is read on your Mac to label the window. It stays there 30 days so you can clean it, and is never sent. [More](https://trymyday.com/privacy#screen-text)

## The one door out, and you open it.

MyDay can run a small MCP server on your Mac, so Claude Desktop, Claude Code or any MCP app can answer questions about your day and fix labels for you. Nothing is set up until you connect it yourself. Then Claude reads your day only when you ask, under your own Claude account and Anthropic's terms. It never passes through us.

### Here's what Claude gets when you ask about a day

```text
get_day · Thu 19 Nov
Work 6h 50m · Play 4h 12m · Sleep 7h 38m
projects  Northwind 3h 10m · Fernhill 2h 00m · Newsletter 1h 40m
15:35–15:58  Break · Reddit
20:14–20:38  Private browsing · time only
```

No screenshots, no screen text, no message content. Private windows show up as minutes and nothing else. [See a real answer, from our founder's own day →](https://trymyday.com/what-claude-sees.html)

1. **You ask Claude** "Where did Tuesday go?" in Claude Desktop or Claude Code, signed in as you. Only when you ask.
2. **MyDay's MCP server, on your Mac,** reads the same database as the app and answers with totals, projects and sessions.
3. **Anthropic:** Claude reads the answer to reply to you, under your own Claude account. We're not in this loop at all.
4. **What it can't do:** Claude can add a rule or fix a label. Deleting time or giving MyDay more permissions still takes a tap on the Mac.

## Questions

### Which browsers keep private windows untracked?

14 browsers, by name. While a private window is in front, MyDay keeps how long and nothing else.

- **Chrome** (and Beta, Dev, Canary), **Brave**, **Edge**, **Vivaldi**, **Chromium**: MyDay asks the browser whether the window is incognito, before it reads anything else.
- **Arc**, **Opera**, **Opera GX**: the same question where the browser answers it, otherwise the window's title.
- **Safari** (and Technology Preview): the window's own private marker. As a second check, about 20 minutes later MyDay compares with Safari's history. A page Safari didn't keep was private, so its title, address, screenshots and screen text are deleted.
- **Firefox** (and Developer Edition, Nightly), **Zen**, **Orion**: the "Private Browsing" label in the window title.
- **Tor Browser**, **Mullvad Browser**: every window counts as private.

**Other browsers** get the same checks for an "Incognito", "InPrivate" or "Private" label. A browser that marks its private windows nowhere MyDay can see is recorded like a normal window. If that's yours, add the whole browser to Settings › Privacy › Never recorded.

**Private AI chats are not private windows.** ChatGPT's Temporary Chat, Claude's incognito chats and the like are private on the AI company's side. On your Mac they're an ordinary window, so MyDay records them like any other, on your Mac only. To keep one out, open it in a private window, or add the site or the app to Never recorded.

### When does MyDay go online?

Nothing about your day ever goes out. MyDay only goes online for a few small things, and none of them carry your data:

- Update checks: every few hours it asks GitHub if there's a new version. You can switch this off in Settings › Updates, and then it only checks when you press Check now.
- Site icons, only if you turn them on: icons for about 1,500 well-known sites come built into the app, and other sites show a letter. Switch on "Fetch icons for other sites" in Settings › Privacy and MyDay asks each new site (and Slack, for workspace logos) for its little icon once.
- Claude, only if you connect it, and only when you ask it something.
- App reports: how MyDay is running, never what you did. We follow the standard set by Mozilla and Proton. Switch it off any time in Settings › Privacy. [Here's exactly what's sent](https://trymyday.com/telemetry).

### What happens to the text on my screen?

MyDay reads it on your Mac with Apple's on-device text recognition, to pick the right label. The text stays on your Mac for 30 days, so you can go back and clean anything you don't want kept. It is never sent anywhere. Screenshots are deleted after 3 days.

### What does Accessibility let MyDay see?

Accessibility lets MyDay see what's on your screen, the way a screen reader does. MyDay uses it for two things:

- Today's Screen Time totals for your other Apple devices, so your iPhone shows up the same day.
- Which Slack workspace or Claude project you're in, and the file path of the document in front, so the time lands on the right project.

It never logs keystrokes, never clicks anything for you, and none of it leaves your Mac. You can switch it off any time in System Settings › Privacy & Security › Accessibility.

### What does Full Disk Access let MyDay read?

Your Mac already keeps a record of what you do on it, and Full Disk Access lets MyDay read that record. MyDay uses:

- Screen Time: which apps you used and for how long, on every device signed in to your Apple ID, your iPhone included.
- Your browsers' history: which sites, and when. It's how MyDay fills in the four weeks before you installed it.
- Your calendar: event names and times.
- Your Sleep Focus, what's playing, and which Bluetooth devices are connected.

It doesn't open a message, an email or a document, and none of it leaves your Mac. You can switch it off any time in System Settings › Privacy & Security › Full Disk Access. MyDay keeps working, with less detail.

### What else does MyDay look at on my Mac?

A few small things, so work lands on the right project. All of it stays on your Mac:

- Notion: page titles and workspace names.
- Slack: workspace names.
- Git, in the projects you work on: commit times, the author email and where the repo lives, so commits count toward the right project.
- Claude Code: the folder paths from recent tool calls in its session files, so a session counts toward the right project. Never the messages.
- The file path of the document in the front window.

## Still not satisfied? Good. Read the code.

Then come to Lisbon. The cookie is real.

[Back to the README](README.md)
