#!/usr/bin/env python3
"""Adds a matcher v3 `class` field to every entry of crates/myday-core/data/catalog.jsonl.
Re-runnable: it overwrites `class`. usage: python3 scripts/classify_catalog.py"""
import json, re, pathlib

P = pathlib.Path(__file__).resolve().parent.parent / "crates/myday-core/data/catalog.jsonl"

def words(s):
    return set(s.split())

CLASSES = {
 "asking_ai": "claude chatgpt perplexity gemini notebooklm grok microsoft-copilot deepseek poe mistral anthropic openai",
 "building": """cursor vscode vscode-insiders windsurf zed xcode simulator instruments android-studio intellij-idea pycharm webstorm goland clion rider phpstorm rubymine datagrip rustrover fleet jetbrains-toolbox sublime-text sublime-merge nova bbedit textmate textedit script-editor automator console terminal iterm2 warp ghostty kitty alacritty wezterm hyper termius docker-desktop orbstack postman insomnia tableplus sequel-ace mongodb-compass github-desktop tower fork sourcetree gitkraken proxyman charles wireshark dash transmit cyberduck filezilla utm parallels-desktop vmware-fusion microsoft-remote-desktop anydesk teamviewer unity-hub godot blender ollama tailscale
 github github-gist gitlab bitbucket stack-overflow stack-exchange vercel netlify cloudflare cloudflare-dashboard aws-console aws google-cloud-console google-cloud azure-portal microsoft-azure heroku render fly-io railway digitalocean hetzner supabase firebase neon planetscale mongodb redis sentry datadog grafana posthog npm pypi crates-io docs-rs rust go python node-js mdn apple-developer app-store-connect android-developers react next-js tailwind-css vite typescript docker docker-hub kubernetes terraform devdocs regex101 codepen codesandbox stackblitz jsfiddle swagger ngrok expo v0 lovable bolt replit hugging-face openrouter together-ai groq replicate fal modal weights-biases langchain langsmith google-colab anthropic-console anthropic-docs openai-platform google-ai-studio cursor read-the-docs gitbook w3schools""",
 "email": "gmail outlook outlook-com mail spark-mail superhuman mimestream microsoft-outlook",
 "managing": "calendar notion-calendar google-calendar reminders things todoist fantastical linear asana trello clickup monday-com atlassian-jira-confluence stripe calendly cal-com google-analytics google-search-console google-ads",
 "work_chat": "slack microsoft-teams",
 "calls": "zoom webex skype google-meet facetime",
 "messaging": "whatsapp messenger telegram signal messages line wechat whatsapp-web telegram-web discord character-ai",
 "watching": "youtube vimeo twitch kick dailymotion",
 "streaming": "netflix prime-video disney hulu max apple-tv peacock paramount crunchyroll vlc iina plex infuse stremio france24 google-tv inputs-tcl quicktime-player transmission qbittorrent utorrent",
 "listening": "spotify apple-music apple-podcasts youtube-music soundcloud audible garageband",
 "scrolling": "instagram x-twitter x reddit linkedin tiktok facebook snapchat pinterest tumblr 9gag imgur bluesky mastodon threads quora tinder bumble hinge yahoo product-hunt",
 "reading": "substack medium hacker-news y-combinator lobsters goodreads imdb letterboxd rotten-tomatoes myanimelist fandom apple-news apple-books hashnode dev-community",
 "gaming": "steam epic-games-launcher openemu chess steam-store steam-community epic-games gog itch-io roblox minecraft playstation xbox nintendo ea blizzard riot-games league-of-legends ign gamespot kotaku polygon pc-gamer geoguessr poki crazygames chess-com lichess crossover humble-bundle",
 "fitness": "strava myfitnesspal headspace calm intervals-icu garmin-connect",
 "learning": "wikipedia microsoft-learn leetcode hackerrank kaggle arxiv google-scholar",
 "shopping": """amazon ebay temu aliexpress alibaba etsy walmart target best-buy shein ikea zalando costco the-home-depot wayfair apple bol-com otto cdiscount fnac asos nike uniqlo zara h-m newegg b-h-photo rakuten mercado-libre wish vinted depop craigslist leboncoin kleinanzeigen marktplaats coolblue google-play app-store uber-eats doordash grubhub seamless deliveroo just-eat thuisbezorgd lieferando wolt glovo instacart hellofresh too-good-to-go""",
 "admin": """paypal wise revolut chase bank-of-america wells-fargo citi capital-one american-express hsbc barclays monzo n26 ing charles-schwab fidelity vanguard robinhood coinbase binance ynab venmo cash-app klarna turbotax credit-karma stocks
 booking-com airbnb expedia kayak skyscanner tripadvisor hotels-com agoda trivago vrbo hostelworld ryanair easyjet united-airlines delta american-airlines british-airways lufthansa klm air-france emirates qatar-airways turkish-airlines trainline sncf-connect deutsche-bahn ns amtrak uber lyft flightradar24 opentable yelp
 webmd mayo-clinic zocdoc doctolib nhs cvs walgreens goodrx healthline one-medical
 usa-gov irs social-security uscis us-travel-state-dept gov-uk service-public impots-gouv ameli bund-de belastingdienst digid mijnoverheid canada-ca europa google-account icloud""",
 "supporting": """1password bitwarden passwords calculator system-settings control-center spotlight dock raycast alfred rectangle magnet bartender alttab activity-monitor archive-utility installer securityagent coreautha disk-utility keychain-access screenshot screen-capture-ui time-machine system-information preview contacts weather home find-my photos photo-booth shortcuts google-photos google-contacts google-translate usernotificationcenter notification-center systemuiserver screensaverengine maps google-maps""",
 "open": "finder loginwindow safari safari-technology-preview google-chrome google-chrome-canary chromium arc dia firefox firefox-developer-edition brave microsoft-edge opera vivaldi orion zen comet google-search bing duckduckgo kagi",
 "making": """figma sketch adobe-photoshop adobe-illustrator adobe-indesign affinity-designer-2 affinity-photo-2 affinity-publisher-2 pixelmator-pro final-cut-pro logic-pro davinci-resolve audacity obs-studio cleanshot-x loom keynote pages numbers microsoft-word microsoft-excel microsoft-powerpoint microsoft-onenote notion obsidian logseq bear craft typora ia-writer ulysses zotero miro freeform notes google-docs google-sheets google-slides google-drive google-keep google-forms canva framer webflow dribbble behance excalidraw tldraw draw-io mermaid-live deepl grammarly overleaf airtable coda dropbox box onedrive sharepoint microsoft-365 midjourney elevenlabs imovie font-book""",
}
IOS = {"whatsapp": "messaging", "messenger": "messaging", "telegram": "messaging", "slack": "work_chat", "claude": "asking_ai",
       "gmail": "email", "mail": "email", "calendar": "managing", "linkedin": "scrolling", "keep": "making",
       "chrome": "open", "safari": "open", "maps": "supporting", "settings": "supporting", "phone": "calls", "photos": "supporting", "camera": "supporting"}
lookup = {}
for cls, text in CLASSES.items():
    for w in text.split():
        lookup.setdefault(w, cls)

def classify(r):
    kind, _, slug = r["id"].partition(":")
    if kind == "ios":
        return IOS.get(slug, "open")
    # news and sport sites are "reading"
    if slug in lookup:
        return lookup[slug]
    return {"work": "making", "play": "reading", "other": "open"}[r["default"]]

rows = [json.loads(l) for l in P.read_text().splitlines() if l.strip()]
counts = {}
out = []
for r in rows:
    r.pop("class", None)
    r["class"] = classify(r)
    counts[r["class"]] = counts.get(r["class"], 0) + 1
    out.append(json.dumps(r, ensure_ascii=False))
P.write_text("\n".join(out) + "\n")
print(len(rows), counts)
