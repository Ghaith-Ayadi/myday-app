# How MyDay works

> Also on the website, with pictures: **[trymyday.com/how-it-works](https://trymyday.com/how-it-works.html)**

What MyDay looks at, who gets the final say, and how sure it is. This is the model behind the
labels and blocks you see in the app. Examples use two made-up clients, **Northwind** and **Fernhill**.

## Contents

- [The model in eight lines](#the-model-in-eight-lines)
- [From a sample every two seconds to your day](#from-a-sample-every-two-seconds-to-your-day)
- [Four facets of a segment](#four-facets-of-a-segment)
- [Work or Life](#work-or-life)
- [Two ladders: who decides](#two-ladders-who-decides)
- [Accounts and words](#accounts-and-words)
- [Shipped rules](#shipped-rules)
- [The Why? sheet](#the-why-sheet)
- [Confidence and Quick check](#confidence-and-quick-check)
- [Fixing things](#fixing-things)
- [Blocks: sessions, breaks and detours](#blocks-sessions-breaks-and-detours)
- [Not in 1.0](#not-in-10)
- [Credits](#credits)

## The model in eight lines

1. **Two jobs, scored apart.** Labeling says what each segment is. Merging says what you were doing. A bad merge can hide behind good labels, and the other way round, so they're tested separately.
2. **Work or Life.** Every minute is Work for a project, or Life: Play, Learning or Admin. Calls and chats add People on top.
3. **Ship the rules where days happen.** Browsers, Slack, code, design and note tools hold most of a working day. MyDay ships explicit rules for them and guesses only at the edges.
4. **The account says for whom.** A Chrome profile, Slack or Notion workspace, or Claude account that serves one client picks the project. It never says what something is: shopping in the client's profile is still shopping.
5. **Words can object, and win with backup.** When a tab title or repo names another project than the account, MyDay checks the work around it. If that work agrees with the words, the words win. Either way it asks you once.
6. **You before MyDay. Narrow before broad.** Your edit beats everything. A rule about a title, site or repo beats MyDay's guesses. A rule about a whole app or folder is a default. No rule "always wins".
7. **Precedence picks, agreement says how sure.** The first rung that answers decides. Rungs that agree make MyDay sure. A strong rung that disagrees makes it ask.
8. **Detours belong to blocks.** The same 8 minutes of Instagram is a distraction inside a session and part of a break between two. The label stays Life · Play either way, and fixing the block doesn't change it.

## From a sample every two seconds to your day

| Stage | When | Job |
|---|---|---|
| 1. Sample | every 2 s | What's in focus: app, window title, URL, account, folder, idle or locked, what's playing. |
| 2. Segment | a run | A run of identical samples: one window in focus. The thing MyDay labels. |
| 3. **Label** | per segment | Activity class, then Work or Life, then project, with confidence and the Why? trace. |
| 4. **Block** | by intent | Segments merge into blocks: sessions, Life sessions, breaks, off. Detours stay inside sessions. |
| 5. Day | 24 h | Totals from segments, the story from blocks, People on top, Sleep from Apple Health. |

Only stages 3 and 4 make judgment calls, and each has its own score. Everything runs on your Mac.

**Segment vs block vs session.** A *segment* is what MyDay sees: one window in focus. A *block* is what MyDay tells you: a stretch of the day that reads as one thing, and every minute sits in exactly one block. A *session* is one kind of block, where Work for one project holds the clock. A *detour* is a short stretch inside a session that leaves and comes back.

## Four facets of a segment

The hardest segment of a typical afternoon: a Fernhill page, open in the Chrome profile that belongs to Northwind.

| Facet | Value | Answers |
|---|---|---|
| App | Google Chrome | How to read the rest. A container says nothing on its own. |
| Place | `localhost:5173` | What it is: a dev server, so building. |
| Words | "Fernhill · Menu builder" | What, and for whom. Tab title, URL path, thread, channel, page or file name. |
| Account | Chrome profile "Northwind" (dedicated) | For whom. |

**Answer: Work · Fernhill.** The title names Fernhill and the Fernhill work around it backs it up, so the words beat the account. MyDay still asks once.

Three kinds of apps:

| Kind | Examples | The app says | The words do |
|---|---|---|---|
| Direct app | Figma, Cursor, Steam, WhatsApp, Netflix | The activity | Pick the project |
| Container | Chrome, Safari, Arc, Claude, Ghostty, Finder | Nothing | Pick the class and the project |
| Workspace | Slack, Notion, Linear, Google Workspace | The activity, and the account is the project | Object when a channel or page names another project |

## Work or Life

Every Work minute has a project; if nothing names one, MyDay asks. Life has three kinds, Play, Learning and Admin, and no project. Nothing about Life is wasted and none of it is graded: MyDay isn't a productivity score.

People rides on top of both (calls, and chats of 5 minutes or more). Sleep comes from Apple Health or is estimated. Away is idle or locked.

MyDay asks three questions per segment, in order:

| Question | Answered by | Never by |
|---|---|---|
| What is it? (an activity class) | The place, shipped rules, class words like "cart" or "1080p" | The account |
| Work or Life? | Your edits and rules, the class, and for Lean classes a project named in it | An account, except for places nothing else knows |
| For whom? (only for Work) | Your rules, a dedicated account, then the repo and the words, which can object | A shared account on its own |

### Activity classes

Each class counts as Work or as one kind of Life, and has a firmness. MyDay's catalog of about 700 apps and sites maps onto these.

| Class | Examples | Counts as | Firmness |
|---|---|---|---|
| Building | Claude Code, Cursor, Ghostty, Xcode, localhost, GitHub, Vercel | Work | Firm |
| Making | Figma, Framer, Notion, Google Docs, Keep | Work | Lean |
| Asking AI | Claude, ChatGPT, Perplexity chats | By the chat title | Open |
| Email | Gmail, Outlook, Mail | By the subject | Open |
| Managing | Calendar, HubSpot, Linear, Stripe | Work | Lean |
| Work chat | Slack | Work | Lean |
| Calls | Meet, Zoom, huddles, FaceTime, WhatsApp calls | By app or contact, + People | Firm |
| Messaging | WhatsApp, Messages, Messenger, Telegram | Play | Lean |
| Watching | YouTube, Twitch, Vimeo, a video playing on any site | Play | Lean |
| Streaming | Netflix, Prime Video, VLC, IINA, the TV | Play | Firm |
| Scrolling | Instagram, X, Reddit, LinkedIn, TikTok | Play | Lean |
| Reading | Substack, Medium, Hacker News | Play | Lean |
| Listening | Spotify, Music, Podcasts | Play | Lean |
| Shopping | Amazon, IKEA, any "cart" or "checkout" | Play | Firm |
| Gaming | Steam, chess.com | Play | Firm |
| Fitness | Strava, Garmin Connect, Intervals.icu | Play | Firm |
| Learning | Courses, Wikipedia, docs read for no project | Learning | Lean |
| Admin | Banking, bills, taxes, health portals, travel booking | Admin | Firm |
| Supporting | 1Password, Calculator, System Settings, a new tab | Whatever is around it | Inherits |
| Open | An unknown site, Finder | No lean | Open |

- **Firm:** only your edit or your rule changes it. No guess and no account can turn Amazon into Work.
- **Lean:** a project named in it, a repo, or a rule of yours can tip it. "Event sourcing deep dive · Northwind" on YouTube becomes Work · Northwind.
- **Open:** anything may decide. If nothing does, it's unsure and goes to Quick check.

## Two ladders: who decides

One ladder decides Work or Life, the other decides the project. The first rung that answers wins. MyDay sorts your rules itself: inside each strength the more specific rule wins, and only a tie falls back to the newer one.

**Work or Life**

| # | Rung | Who | |
|---|---|---|---|
| 1 | Your edit | You | Nothing overrides it. |
| 2 | Your narrow rules | You | A title keyword, exact site, repo folder, Claude project, channel or direct app. A rule naming a project makes it Work, unless the class is Firm Life. |
| 3 | Your fix of this exact segment | You | Same app, title, site, folder and account. |
| 4 | Calls and contacts | Fact | A marked contact decides; otherwise by app. Every call is also People. |
| 5 | Firm class | MyDay | Building is Work. Shopping, gaming, fitness, streaming are Play. Banking and bills are Admin. Supporting apps inherit. |
| 6 | Lean class, tipped by work evidence | MyDay | A project named in it, a repo, or your rule naming a project. |
| 7 | Lean class default | MyDay | YouTube, X, Substack lean Life. Notion, Docs, Slack lean Work. AI chats and email: the title decides. |
| 8 | Broad rules and dedicated accounts | You | Only for places nothing above knows. |
| ✕ | An account deciding what something is | Never | A profile can't make shopping or Instagram into Work. |
| 9 | Classifier from your fixes | Model | At least three fixes at this place, 80% agreeing. |
| 10 | Local model, while you're away | Model | A small model, run only when the screen is locked or idle. Its answer expires when your rules change. |
| 11 | Unsure | Ask | Shown with its block's intent, asked in Quick check. |

**Project**

| # | Rung | Who | |
|---|---|---|---|
| 1 | Your edit | You | |
| 2 | Your narrow rules | You | `localhost:5173 → Fernhill`, `~/code/fernhill-web → Fernhill` |
| 3 | Your fix of this exact segment | You | |
| 4 | Dedicated account | You | A client's Chrome profile, Slack or Notion workspace, Figma team or Claude account. Most work is decided here. |
| 5 | Where the work happens (can object) | Fact | The repo a Code session edits, an editor's folder, the Claude project on screen. Strong, but only engineers have one. |
| 6 | What it names (can object) | MyDay | A project or alias in the title, URL, thread, channel, page or file. |
| 7 | Broad rules | You | A folder of several repos, a whole container app. |
| 8 | The block it sits in | MyDay | Breaks ties, backs up words in a conflict, labels supporting apps. |
| 9 | Classifier from your fixes | Model | |
| 10 | Shared account's usual project, or your default | Ask | Marked unsure. |

**When the words disagree with the account:** if the work around the segment agrees with the words, the words win (fairly sure, asked once). If nothing backs them, the account wins and Quick check asks. Either way the Why? sheet shows both choices, and after three answers the same way MyDay offers the narrowest rule that covers them.

## Accounts and words

- **Dedicated account** (project rung 4): one account, one project. Work in it belongs to that project unless words object, and an unknown site in it counts as Work.
- **Shared account** (project rung 10): one account, many projects. A hint at the bottom of the ladder, marked unsure, and never a category.
- **New account:** asked once: "New Chrome profile 'Studio'. One project, or several?" Until you answer, it counts as shared.

Three kinds of words:

- **Project words:** a project's name, aliases, repo names and domains. Editable per project. They answer "for whom", tip a Lean class to Work, and raise conflicts.
- **Class words:** shipped with MyDay. "cart", "checkout", "panier" mean shopping; "1080p", ".mkv" mean streaming; "Pull request" means building.
- **Taught words:** words your fixes keep pointing at. Evidence, not a rule: they tip Lean classes, never Firm ones.

Guardrails: whole words of four letters or more; exactly one project per text ("Northwind vs Fernhill" decides nothing); generic words never count (Personal, Home, Inbox, Dashboard); a title that is only the app's name carries no words. When a title says nothing at all, MyDay reads the text on screen from its own screenshots, on the Mac, with Apple's on-device text recognition. That text picks a label and is never stored or sent.

## Shipped rules

Most of a working day happens in a handful of tool families. In eight days on our founder's Mac (58.5 hours), 92% of the time was in a browser, an AI app or Slack, and the top 50 sites held 94% of browser time out of 205. So MyDay ships explicit rules for these families, and the model only guesses at the edges.

| Family | What MyDay reads | What it ships | What you set once |
|---|---|---|---|
| Browsers | Profile, site, URL path, tab title | A class for every common site. localhost and preview hosts are building. `github.com/owner/repo` names a repo. For a few sites, one named part of the URL (for example the property Search Console shows), listed in Settings › Privacy. | Which profile serves which project |
| Slack | Workspace, channel or DM name, huddle | Work chat; huddles are Work calls with People; channel names can object | Workspace to project |
| Code | Repo or folder, file name | Building, Firm. The deepest repo names the project. | A repo to a project |
| Design | File name, team | Making, leaning Work. The team is the account. | Team to project |
| Knowledge | Workspace, teamspace, page title | Making, leaning Work. Notion workspaces are dedicated. | Workspace to project |
| AI apps | Account, project on screen, chat title, a Code session's folder | Asking AI, class from the chat title. A Code session is building. | Claude project to project |
| Supporting apps | Nothing of their own | Take the label of the work around them | Nothing |
| Calls and messages | App, call window, contact name where shown | Call defaults by app, People on top. A chat of 5 minutes or more is People · Chat. | Work or life contacts |
| Anything new | The app's name | One question: "All of this app is…?" Fitness apps ship as Play. | One tap |

```
site       youtube.com
class      Watching · Lean · counts as Life · Play
words      tab title, channel name
tipped by  a project named in the title → Work
account    never decides the class
```

Shipped rules update with the app. Your rules always sit above them, so an update can never undo a fix of yours.

## The Why? sheet

Tap any segment or block and ask why. The sheet shows the answer, how sure MyDay is, and every rung that spoke: the one that decided, those that agreed, objected or lost. Every line opens what it names (the rule, the account). "This is wrong" saves the whole trace to a feedback log on your Mac.

```
Why?                                   13:46–14:20
Chrome · "Fernhill · Menu builder"
localhost:5173 · profile Northwind

Work · Fernhill                        Fairly sure
The Northwind profile says Northwind. The title and the
work around it say Fernhill.     [ Fernhill ] [ Northwind ]

WORK OR LIFE
  Decided    localhost is a dev server: Building, Firm.   rung 5
PROJECT
  Decided    "Fernhill" in the tab title names it.        rung 6
  Agrees     The work before and after is Fernhill.       rung 8
  Overruled  The profile is dedicated to Northwind.       rung 4
```

## Confidence and Quick check

The rung that answered sets a starting confidence; each independent rung that agrees raises it; a strong rung that disagrees caps it; a conflict makes it unsure.

| Level | Share of minutes* | What happens |
|---|---|---|
| Sure | 73% | Never asked |
| Fairly sure | 19% | Asked only when 20 minutes or more are at stake |
| Unsure | 8% | Asked in Quick check, most minutes first |

\* Eight days on the founder's Mac. In a 50-card check against his own calls, every card marked sure was right, and 9 of the 10 misses were already unsure.

**Quick check:** mornings for yesterday, evenings for today, at most 12 cards. Swipe between the two likeliest answers, S to skip, E for something else, +People. An answer is an edit plus a lesson, never a rule by itself. After three answers the same way, MyDay offers the narrowest rule that covers them, with its reach.

## Fixing things

Every fix starts small and grows only when you say so. Each scope option shows what it really catches, in items and hours over the last 30 days, before anything is saved.

| Option | Scope | Example reach |
|---|---|---|
| Just this time (default) | An edit, plus a lesson | 14 min |
| This video, whenever it plays | Exact title on one site | 3 · 23 min |
| YouTube titles with "Northwind" | Keyword on one site | 6 · 1 h 12 m |
| Any title with "Northwind" | Keyword everywhere | 19 · 3 h 40 m |
| All of YouTube | The whole site | ⚠ 31 h 40 m, second tap |

A second tap is needed for rules over 5 hours or 20 items, that change a Firm class, or that override a call default. A title that equals the app's name is shown as "All of WhatsApp", never as a title rule. Rules remember where they came from and apply when time is shown, so deleting one re-sorts history at once.

| You do | MyDay saves | It reaches |
|---|---|---|
| Fix a segment | An edit plus a lesson | That segment, bound to its id |
| Fix a whole block | An edit on the block's intent | Its segments, except Life detours inside it |
| Fix, then pick a wider scope | A rule at that scope | Everything it matches, past and future |
| Answer a Quick check card | The same as a fix | That segment or block |
| Answer the same way three times | Nothing yet; MyDay offers the rule | Only if you accept |
| Answer "one project or several?" | The account's kind and project | The whole account |
| Mark a contact | Work contact for a project, or life contact | Every call with them |
| Add an alias to a project | A project word | Everywhere, and conflicts |
| Change a threshold | A setting under Blocks | How every day is merged |
| Tap "This is wrong" | A feedback item with the full trace | A log on your Mac |

## Blocks: sessions, breaks and detours

Merging is MyDay's opinion. It judges intent over half-hours, never single windows. A distraction and a switch are counted apart: one is rest stealing from work, the other is work stealing from work.

| Kind | Rule | Example |
|---|---|---|
| Session | Work for one project holds 60% of 30 min. Ends after 20 min away, 20 min of another project, or a rabbit hole. | Fernhill, 13:00 to 14:50 |
| Distraction | Any Life (Play, Learning, Admin) under 15 min inside a session, work back within 10 min | 4 min of Instagram |
| Switch | Another project for under 20 min inside a session. Counts toward switching rate. | 6 min in Northwind's Slack |
| Ping | A message or short call under 5 min | 2 min of WhatsApp |
| Pause | Away under 20 min inside a session | Coffee |
| Rabbit hole | Life of 15 min or more. Ends the session; the break is flagged | 30 min of YouTube |
| Break | Life and away between two sessions, merged | 45 min: 30 YouTube, 15 away |
| Life session | 45 min or more of Life you chose | An evening of Netflix |
| Off | Away 2 h or more | Lunch out |
| Glance | Under 1 min; smoothed in the story, still counted | 20 s of Slack |

Every threshold is a setting. Distraction, session end and Life session are on Settings › Blocks; the rest sit under Advanced, collapsed by default.

## Not in 1.0

- **Work split three ways:** Make, Manage and Connect.
- **Posting colors the scroll:** posting about a project on X makes the reading around it count as that project. For now, scrolling is Play.
- **Two monitors:** MyDay reads the focused window only.
- **Work contacts everywhere:** a WhatsApp call with a client counts as Work without a relabel.
- **Distractions while AI works:** time elsewhere while a Claude Code session you started is still running. Noted quietly from 1.0 (file times only), shown later.
- **Focus coach:** MyDay 3.0, for teams.

## Credits

This model came from a person, an AI, an older codebase and other people's research.

**Ghaith Ayadi, founder.** The product calls and the ground truth from his own days: the pitch (set it up like Apple Health, see where each minute went); merging as MyDay's opinion, judged over parts of the day; scoring labeling and merging apart; the local model only while locked or idle; calls as People; Quick check; an activity-class layer first; a project in the tab title beating the profile; Work or Life with Life as Play, Learning and Admin; account first, repo for engineers, conflicts when words disagree, no rule that always wins; shipped rules for the main tool families; Switch; configurable thresholds; the trace as the app's Why? sheet; this credits section; and a 50-card check of the model against his own days, with the rules it taught (the work around a segment settles conflicts, AI chats and email by title, supporting apps, read the screen when the title is empty).

**Claude (Anthropic's Claude Opus),** which drafted the model with him over three versions on 25 Nov 2026: the two ladders with the activity class in front; Firm, Lean and Open; narrow and broad rules sorted by specificity; dedicated and shared accounts; "precedence picks, agreement says how sure"; the scope ladder with reach in hours; typed detours and the rabbit hole; block fixes that leave Life detours alone; the 50-card check, the numbers, and this document. Every source below was checked on 25 Nov 2026.

**Code it stands on.** MyDay's own first engine gave the catalog of about 700 apps and sites. Apple's Vision framework reads screen text on-device.

**Prior art.** Recalled by Claude from its training, then opened on 25 Nov 2026 to confirm each says what we say. No Wikipedia article was used.

- [Specificity](https://developer.mozilla.org/en-US/docs/Web/CSS/Specificity), MDN Web Docs. The more specific CSS selector wins and order is the last tie-break: "narrow before broad".
- [Create rules to filter your emails](https://support.google.com/mail/answer/6579), Gmail Help. Search, check what matches, then make the filter: the reach preview.
- [Snorkel: Rapid Training Data Creation with Weak Supervision](https://arxiv.org/abs/1711.10160), Ratner, Bach, Ehrenberg, Fries, Wu, Ré, VLDB 2017. Many noisy labeling rules combined into one label; "agreement says how sure" is a far simpler cousin.
- [Active Learning Literature Survey](https://research.cs.wisc.edu/techreports/2009/TR1648.pdf), Burr Settles, UW–Madison TR 1648, 2009. Uncertainty sampling: Quick check asks about what MyDay is least sure of, weighted by minutes.
- [No Task Left Behind? Examining the Nature of Fragmented Work](https://www.interruptions.net/literature/Mark-CHI05-p321-mark.pdf), Mark, Gonzalez, Harris, CHI 2005. Work is fragmented and interrupted work is resumed: detours live inside sessions.
- [The Cost of Interrupted Work: More Speed and Stress](https://www.interruptions.net/literature/Mark-CHI08.pdf), Mark, Gudith, Klocke, CHI 2008. People make up for interruptions by working faster, at a cost in stress: pings get their own count.
- [Why is it so hard to do my work? The challenge of attention residue when switching between work tasks](https://ideas.repec.org/a/eee/jobhdp/v109y2009i2p168-181.html), Sophie Leroy, OBHDP 2009. Attention stays on the task you left: a switch is counted apart from a distraction.
- [ActivityWatch: Categorization](https://docs.activitywatch.net/en/latest/features/categorization.html). Regex rules on app and title, in nested categories, written by you. MyDay ships the rules instead.
- [Timing: Rules In-Depth](https://timingapp.com/help/rules). Project rules on app, title, path and URL. MyDay drops ordering rules by hand.
- [RescueTime: categories and productivity scores](https://help.rescuetime.com/article/456-managing-your-activities-categories-and-productivity-levels). A contrast: every activity gets a productivity level. MyDay doesn't grade.
- [Dayflow](https://github.com/JerryZLiu/Dayflow) (MIT). An AI model reads screen captures and writes the day as cards. MyDay goes rules first, AI only at the edges.
