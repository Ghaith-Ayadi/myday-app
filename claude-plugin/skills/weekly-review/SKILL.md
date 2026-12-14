---
name: weekly-review
description: Review a week or any stretch of days from MyDay. Use when the person asks about this week, last week, a month, the last N days, a project's time, or how much time went to an app or site.
---

# Weekly review

1. Choose the tool:
   - One week (Monday to Sunday): `get_week` with any date in it.
   - Any other stretch (a month, the last 30 days): `get_range` with `start` and `end`, at most 62 days per call. For longer stretches, call it once per month and add the results up.
   - Projects: `list_projects` (with `days`) for hours and the last day each was worked on.
   - One app or site ("how much YouTube", "when did I last open Figma"): `find_time` with a short query.
2. Lead with the totals and the average per day (`per_day`), then the projects, largest first.
3. Compare with the stretch before it only when they ask, or when one call more makes the answer clearer (the same tool for the previous stretch).
4. Name the days that stand out, high or low, from `by_day` (set `by_day: true` on `get_range`) or the week's days.

Report times as MyDay gives them. Untracked time is time with no data (the Mac asleep, the phone not synced yet), not idle time. Don't present it as wasted.
