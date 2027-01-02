# Workflow — what this project adds

The rules of how work moves are the method (`method.md` of the `flow` plugin: ownership,
issues, the Project, the backlog, budget and stop rules, the batch end, the audit) and the
loop (`loop.md` of the `app` plugin: one task to `main`, the gates before the code, reviewers, gold,
pull request size). `CLAUDE.md` § Commands says where they are. This document holds only
what is this project's; where it and they disagree on what they state, they are the rule. Three exceptions, where this document wins: a red `Screens` (§ The harness), over `method.md` § 1 and § 7 and `loop.md` § 1 and § 3; the milestone before the priority (§ Issues and the Project), over `method.md` § 2, What enters and Sized by its work; a finding of `/usage-review`, a bug included, is filed on the owner's yes alone (ticket #1258), over `method.md` § 2 and § 3. The plugins' newest version is read from the remote tags (`git ls-remote --tags https://github.com/phileggel/daneel.git`), never from the plugin cache.

## Issues and the Project

- **This project board** — never "project 4"; "the PatientManager board" beside another board (owner, 2026-11-01, #578) — is github.com/users/phileggel/projects/4; `4` is only the `gh` identifier: `gh project item-add 4 --owner phileggel --url <url>`. An old `TODO-NNN`, `DEBT-NNN` or `FLOW-NNN` is found by `Migrated from <id>`.
- **Its own labels**, beside a kind, never in its place (owner, 2026-10-18): `spec`, a `task` on a spec,
  glossary, ADR or `ARCHITECTURE.md` (drift met during a task gets no issue: that
  task settles it, `loop.md` § 6); `mock`, a Design needing a mock.
- **Priority**, one label each, by gravity whatever the issue's kind (owner, 2026-12-27): `P1` data lost or
  wrong; `P2` work blocked; `P3` a nuisance or a risk; `P4` cleanup. The agent proposes it when it files or
  refines the issue, the owner changes it at will. The milestone, then the priority, decides what enters a batch; the priority does not set its order (`method.md` § 2).
- **Milestone** (owner, 2027-01-01): the version the issue is for; GitHub alone lists them. The agent proposes it, the owner decides; a `task` has one only when shipping without it would be a mistake.
  A batch takes the issues of the next version first. An issue with no milestone enters beside an issue on the same code; a batch also takes at most two others, `size:S` or `size:M`.
- **No expiry** (owner, 2026-11-07, ticket #575): an open issue is never closed for its age.

## Spec and design

The spec, its model in its README, lives in `phileggel/PatientManager-spec`, private (`spec-proposal.repo` of
`.claude/daneel.json`); mocks in `phileggel/PatientManager-design` (`design-proposal.repo`): a view's current
mock in `views/`, an older one through its issue, which links it. A design proposal names the existing screens
that do the same thing and takes their pattern (controls, wording, list behaviour); it asks the owner only where
it chooses to differ (owner, 2026-11-21, #724). Its mock shows the application's whole window, a modal over its
screen (owner, 2026-12-27); the panel-only pattern of `visual-proof-rules.md` is for visual proofs.

## Ending a batch

`/app:run-batch` ends it. The agent offers a release (`/app:release`) when a `feat` or a `fix` waits and the last release is a week old,
at once for a hotfix; the owner says go (owner, 2026-12-13). The last batch end must have its audit first. The owner may
declare an emergency release in chat: the next batch's audit covers it and says so (owner, 2026-11-22, #749). No release, an emergency one included, is cut before `/usage-review` has played the version about to ship and the owner has read its report (ticket #1258). Each version also has a summary, shown by the update banner: `release-summary/<version>/fr.txt` and `en.txt`. The owner validates their text, and they are committed before the release; `scripts/tests/test_release_summary.py` holds their format.

## The harness

`just harness` runs it locally, scoped to the touched layers; on a backend change clippy also
reads the tests behind `dev-fixtures`. `--coverage` runs them and adds the floors of `coverage-gates.json`, before a first push. CI runs through `phileggel/tauri-ci` and the `ci-*` recipes. **`just harness` leaves out**: the E2E and the packaged application's build, `Screens`, a layer the change does not touch (CI runs the frontend and the backend on any change of code), `Common rules`, the reviewer lanes, the pull request's description, the audit of a changed lockfile, the check that `src-tauri/src/bin/` is empty, and the codec gate. Beside the loop's checks:

- **Lint, format, types, build** — `scripts/check.py`, every PR. `src/bindings.ts` as the Rust types give it — a Rust test, `specta_builder.rs`.
- **Screens** — a PR fails when a key screen (`e2e/shell/screens.test.ts`) differs from `main`'s, or is no longer captured, and no `Screens:` line of its description names it (`Screens: screens/funds.png, screens/patients.png`). The agent writes that line when it opens the PR, for the screens its task changes on purpose, never to turn a red check green. On a red: a regression to fix, except in two cases. The comment says the runner image moved: re-run after `main`'s next green run. A change the PR makes on purpose, which its `Screens:` line did not name, explains it: `python3 scripts/screens-page.py PR` opens the screens side by side, then `AskUserQuestion` names each screen and its cause. On a yes, every other check green, the findings graded, the owner squash-merges on GitHub, the one merge without `merge.py`; so the check is in `required-checks.json`, never in the ruleset of `main` (owner, 2026-12-22, #842).
- **Core without the desktop shell** (B47) — `scripts/core-without-tauri.sh`, locally when the backend changes, in CI on any change of code.
- **Dependency licences** — `scripts/licence-check.py`, every PR: a shipped dependency outside `licence-allowlist.json` fails; the list is the owner's (owner, 2026-12-14, #557).
- **Architecture rule A8**, this project's own — `scripts/arch-check.py`; **the common rules a script decides** — daneel's `checks` action (job `Common rules`), its settings in `.claude/daneel.json`; locally `push.py` runs it before every push, no hook does.
- **Doc map and rule homes** — `scripts/rule-homes.py`: every Markdown file in a
  location of `docs/README.md`, every rule ID defined once.
- **Guide ceilings** (owner, 2026-10-11) — the guides are `CLAUDE.md`, this document,
  `docs/agentic-setup.md`, the rules docs and `.claude/rules/`. The same script fails when one grows past
  the length `guide-ceilings.json` records for it. A ceiling is lowered as its guide
  shrinks (`just rule-homes --lower-ceilings`); raising one is the owner's yes, named in
  the pull request.
- **Coverage floors** — fixed, and the owner's to move (owner, 2026-12-13, #892). A gap is closed with
  tests on real branches; an honest lower figure on untested pass-through code is accepted. A log call is no logic, so not counted (owner, 2026-11-14, #674).
- **Patient data** — `scripts/privacy-check.py`: no SSN or IBAN with valid check digits,
  no private value in a log call (amounts and other names: the backend reviewer lane), no real data file; in the
  hooks, on the tree, the commit messages and the PR description (`pr-description.yml`).
- **Codec gate** — `codec-gate.yml`, when the import codecs, the fixtures, the Cargo manifests or the toolchain change.

## The golds

- The backend layout (daneel's BE-1), the frontend layout (FE-1, with
  `frontend-rules.md` F0; reference feature `bank-account`), the error model
  (`error-model.md`).

## Reviewers

- The lanes `adr` and `guides` run locally before the first push, never in CI whatever `loop.md` § 5 says; the batch sweep reads the batch's documents (owner, 2026-11-14, #677).
- Of the other documents, only a spec (its reviewer, in its gate) and `.githooks/README.md` (`infra`) are reviewed. In CI a lane reviews
  a PR once (`loop.md` § 5; owner, 2026-11-16, #691).
- A "not a finding" rule, and a rule for what CI found and the local run missed, go in the
  lane's rules document (`review.rules` of `.claude/daneel.json`), at the gate of `loop.md` § 2: the
  reviewer prompts are daneel's, pinned, not this repository's (phileggel/daneel#15).

## The usage log

A new script logs itself (`usage_log.start()` in Python, `. scripts/usage-log.sh` in shell;
a script that only CI runs does not); a recipe that runs no script depends on
`(_used "<recipe>")`.

## Shell calls

A command whose text names the installed application's identifier is refused by the deny
list, even a `grep`: search for it with the search tool, and read paths and log formats from
the source. A setting the agent may not change (`.claude/settings.json`, the ruleset of `main`, the plugin marketplace) goes to the owner as one script to run, which says what it changes and reads the result back.

## Infra review

`app:reviewer-infra` adds these to its own checks (`.claude/daneel.json` names this document),
and the files `guide-ceilings.json`, `licence-allowlist.json` (an entry added without the owner's yes 🔴), `.claude/rules/*.md` and `.claude/hooks/*.sh`:

- a ceiling in `guide-ceilings.json` raised without the owner's yes 🔴; the deny list losing a prohibition of `CLAUDE.md` § Core rules 1 🔴;
- an allow line that runs any code or any GitHub write (`python3 -c *`, `python3 - *`, `npx *`, `gh api *`, `find *`, `awk *`) back without the owner's yes 🔴 (owner, 2027-01-02, #1259); another spelling
  slipping past a deny rule is no finding, the list is a net under the rule (owner, 2026-10-11);
- a source scanner (`arch-check.py`, `privacy-check.py`, `rule-homes.py`) stripping
  comments differently across its rules 🟡; local and CI running different checks for one
  scope (`scoped-checks.sh`, `harness.sh`, the `ci-*` recipes) 🟡, 🔴 when no hook runs a check CI requires. The 🔴 does not count the tests, the coverage, `check.py`'s full run and what `just harness` leaves out;
- a GNU-only flag or format in `scripts/` or `.githooks/` (`sed -i` with no suffix,
  `grep -P`, `date +%N`, `xargs -r`) 🟡 — a finding here, unlike the plugin's own lane (owner, 2026-10-26).
