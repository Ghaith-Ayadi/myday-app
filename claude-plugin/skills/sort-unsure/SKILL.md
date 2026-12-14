---
name: sort-unsure
description: Help the person sort time MyDay was unsure about and suggest labeling rules. Use when they ask to fix, sort or label unsure time, or when a review shows unsure blocks.
---

# Sort unsure time

1. Call `list_unsure` for the date (default today, or yesterday early in the morning). Each item has the app or site, minutes, the current label and the likeliest options.
2. Show the items as a short list, largest first, each with its likeliest answer. Ask the person to confirm or correct them in one reply. Never decide for them.
3. For each answer they give:
   - If it holds every time (this site is always Work for project X), offer a rule. Call `list_rules` first so you don't add a duplicate, then `add_rule` with the narrowest condition that fits (a domain or app beats a title).
   - If it was only this once, use `relabel` with that item's `start` and `end`.
4. The write tools work only when the person has turned on "Let Claude change rules and fix time" in MyDay › Settings › Claude. If a call says so, tell them where the switch is and stop. Don't retry.
5. Say what you changed in one line. Every change can be undone in MyDay › Settings › Claude.
