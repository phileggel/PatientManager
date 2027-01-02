# The agentic setup

What each piece of the setup that this repository holds is for, in one line, and what it must never do.

`/flow:flow-audit` reads each generic piece against its line. A piece is a list item
opened by its path.

## Generic — written to read the same in every repository

### Documents

- `CLAUDE.md` — the index the agent reads every turn: authority, forbidden actions,
  pointers. Never: states a rule that has a home elsewhere.
- `docs/README.md` — the map: one location per kind of document. Never: holds a rule.
- `docs/workflow.md` — what this project adds to the plugins' method and loop. Never: restates
  them, nor says how code is written.
- `docs/commit-rules.md` — the commit format and what each type means. Never: restated
  in a hook's message beyond the line that failed.
- `docs/ubiquitous-language.md` — what the domain words mean, validated by the owner.
  Never: extended by the agent without a question.
- `ARCHITECTURE.md` — where code lives. Never: why a choice was made (an ADR does).
- `.claude/rules/` — loads the rules document of a layer, or a document folder's
  `README.md`, when one of its files is read. Never: states the rule itself.
- `.claude/settings.json` — what the agent may run without asking, and what it may
  never run. Never: allows what `CLAUDE.md` forbids.
- `justfile` — the one entry point to every command. Never: holds logic a script
  should own and test.
- `coverage-gates.json` — the coverage floors. Never: moved without the owner.
- `arch-allowlist.json` — the frozen architecture debt. Never: raised.
- `guide-ceilings.json` — the length each guide may not exceed. Never: raised without
  the owner's decision.

### Plugins

- The pinned `flow@daneel` and `app@daneel` hold every reviewer prompt, flow script and generic skill,
  each saying in its own file what it must never do; `.claude/daneel.json` holds this project's settings.

### Scripts

- `scripts/changed-scope.sh` — the checks each changed path needs. Never: runs a check.
- `scripts/scoped-checks.sh` — the fast checks of a change, for the hooks. Never: tests, coverage or a build.
- `scripts/check.py` — the quality checks of each layer, fast or full. Never: fixes what it reports unless asked to format.
- `scripts/harness.sh` — the merge gate of CI, locally, except what `docs/workflow.md` § The harness says it leaves out, scoped to what moved; coverage with `--coverage`. Never: a gate CI does not have.
- `scripts/screens-page.py` — the screens a pull request moved, beside `main`'s, for the owner. Never: accepts a difference.
- `scripts/coverage-gate.py` — fails when the coverage of logic drops under its floor. Never: moves a floor.
- `scripts/arch-check.py` — enforces this project's own architecture rule (A8); the common ones are daneel's `checks` action.
  Never: lets the allowlist grow.
- `scripts/rule-homes.py` — one location per document, one home per rule, one line
  here per piece, one ceiling per guide. Never: judges what a document says.
- `scripts/privacy-check.py` — keeps private data out of logs, files and commit
  messages. Never: prints the data it found.
- `scripts/commit-message-check.py` — the commit rules, for the hook, `just harness` and CI. Never: prints the message.
- `scripts/clean-branches.sh` — deletes the local branches whose remote one is gone. Never: a branch checked out or never pushed.
- `scripts/licence-check.py` — refuses a shipped dependency whose licence is outside
  `licence-allowlist.json`. Never: extends the list, which is the owner's.
- `scripts/usage_log.py` — one line per run of a tool, locally. Never: in CI, nor the data.
- `scripts/usage-log.sh` — the same line for a shell script. Never: changes its exit code.

### Git hooks

- `.githooks/pre-commit` — refuses a commit on the main branch or holding private
  data, then runs the fast checks of the staged files. Never: tests.
- `.githooks/commit-msg` — runs `scripts/commit-message-check.py` on the message. Never: rewrites it.
- `.githooks/pre-push` — the fast checks of the pushed commits. Never: what CI owns.
- `.githooks/pre-merge-commit` — refuses a merge commit. Never: blocks a fast-forward.

## This project

- `.claude/hooks/session-start.sh` — installs a web session's toolchain. Never: the app's data.
- `.claude/skills/usage-review/` — before a release, the application used by agents that do not know it, and their report. Never: files an issue, nor clears a release.
- `scripts/usage-review.py` — builds the application for that review, drives it on a screen and in a home of its own, and checks the report. Never: reaches the owner's session or data.
- `scripts/start-app.sh` — starts the application in development mode. Never: touches the installed application's data.
- `scripts/publish-release.sh` — the owner publishes the newest draft, its tag and run checked, on a yes. Never: run by the agent, or without a terminal.
- `scripts/update-daneel.py` — the owner takes the newest daneel: its version pinned in the two files that name it, the plugins updated, then checked. Never: run by the agent, nor commits.
- `scripts/prune-caches.py` — keeps the newest generation of each Actions cache of `main`, for `cache-prune.yml`. Never: deletes a cache nothing replaced.
- `scripts/core-without-tauri.sh` — proves the core builds without the desktop shell (B47). Never: builds the shell.
- `scripts/fixture-drift.sh` — fails when the regenerated codec fixtures are not the committed ones. Never: regenerates or commits one.
- `scripts/coverage-strip-tests.py` — takes test modules and log calls out of a coverage report. Never: a line of logic.
