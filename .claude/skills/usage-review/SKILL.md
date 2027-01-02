---
name: usage-review
description: Has agents that know nothing of the code use the built application as a new user would, and gives the owner their report. Use before a release is cut, on the version about to ship, or when the owner asks for it.
argument-hint: "[journey ...]"
---

# Skill — `usage-review`

The built application is used, not read: by clicks and typing, from an empty folder, on Linux
only (owner, 2026-12-28). **Every patient, number and amount is invented; the installed
application's data is never opened.**

`{review}` is a scratchpad folder, new for each review.

## Step 1 — Build

On a fresh `main`, in the background:

    python3 scripts/usage-review.py {review} build

It leaves `{review}/app-fr` and `{review}/app-en`. Exit 1: the review did not take place; say so.

## Step 2 — Send the testers

One `general-purpose` agent for each `##` of [`journeys.md`](journeys.md), all of them unless
the owner named some, up to three at once, each with a run folder of its own named after the
journey, in lowercase, its words joined by hyphens, with no punctuation
(`{review}/a-first-day-in-english`). It gets the brief below, its journey's text and its files,
by their absolute paths. When that text refers to another journey, give that one's text too; the
binary stays the one its own section names. For each `feat` of `release.py --preview` that a
journey can meet, add one sentence to that journey's text in the brief, not in the file: what
the person wants, never the feature's name. The tester is told nothing else: no ticket, no known
defect, no other file of the repository.

> You try a desktop application you have never seen, on behalf of someone who runs a small
> medical practice and has just installed it. You drive it only with this command, whose
> `--help` says what it can do:
>
>     python3 scripts/usage-review.py {run folder} ...
>
> Begin with `start --app {binary}`, look after each action and read the picture: what you do
> not see there, that person does not either. End with `stop`.
>
> Never read the application's code, documents, logs, data files or tickets, nor search for
> them: not knowing is what makes you useful. Every name and amount is invented. Write
> nothing outside your run folder: others are at work beside you.
>
> Note a finding each time something blocks you, is lost, misleads you, takes a guess to
> understand, is not translated, or is cut off. Say what you tried, what you expected and what
> happened. Go on by another way when one is blocked, as that person would, and say so. Being
> unsure is a finding; do not explain the application's behaviour for it.
>
> Hand back: `Finished: yes`, or `Finished: no — <why>`; your findings, the blocking ones
> first, one line each: `- <blocking | annoying | minor> — <screen>: <what you tried, what
happened> (<picture>.png)`; then what you could not try, and why. Last, three answers, a
> line each: what did you see on screen and never use? Where did you hesitate, or click in the
> wrong place? What did you have to look for?

## Step 3 — The report

`{review}/report.md`, in this order:

- `## <journey's title>`, one for each journey, with its `Finished:` line; one that was not
  played reads `Finished: no — <why>`;
- `## Findings`: every finding, the blocking ones first, the same one told twice kept once, its
  picture as `<run folder's name>/<picture>.png`. Look at its pictures before keeping it: one
  they contradict goes to `## Not covered`, with why. When an open issue, or one closed as not
  planned, already tells a finding, one sentence with its number replaces the list item;
- `## Leads on ergonomics`: the last three answers, five lines at most, each with its screen;
- `## Not covered`: what was not tried, and always what is particular to Windows;
- `## Cost`: the runs, their minutes and tokens.

A section with nothing to list says `None.`. Then:

    python3 scripts/usage-review.py {review} check {review}/report.md

Exit 1: fix what it lists; a journey that cannot be played reads `Finished: no — <why>`.

## Step 4 — The owner

Say first which journey was not finished, and why: the review is then not complete, and never
reads as "nothing found". Then the report's path and its findings. The leads are opinions: none
holds a release, and the review never says that the ergonomics were checked. The agent files
nothing by itself: the owner says which findings are filed, and whether one of them, or a
journey not finished, holds the release. `/app:release` waits for that answer. Once what holds
it is fixed on `main`, the review is played again from Step 1, in a new `{review}`.
