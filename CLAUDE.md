# CLAUDE.md

Guidance for Claude Code in this repository. It is an index: every rule lives in one home — [`docs/README.md`](docs/README.md) maps them — and this file points there. Code map: [`ARCHITECTURE.md`](ARCHITECTURE.md). How work moves: `method.md` and `loop.md` (§ Commands below), and [`docs/workflow.md`](docs/workflow.md), what this project adds.

## Setup

After cloning: `gh repo clone phileggel/PatientManager-spec docs/spec` and `git config core.hooksPath .githooks` — the hooks refuse a commit to `main`, a bad commit format, an attribution line and what `scripts/privacy-check.py` finds, and run the fast checks (`docs/agentic-setup.md`). No hook runs tests, coverage, the build or E2E: CI does.

## Who decides what

- The **human** confirms a feature or bug issue and approves the batch (`method.md` § 2), validates a **design** before anything the user sees changes and the **scenarios** of a spec change, settles **where the code goes** (the software design), validates the domain terms (the glossary), approves the exact text of every `B` or `F` rule and of every ADR before it is written (owner, 2026-12-25; stricter than `loop.md` § 2, whose page and `merge.py` check cover only one created or removed), and publishes **releases**.
- The **agent** files the issues of every kind (GitHub issues on this project board — no commit touches the backlog), does the task end to end and merges on green. No pull request waits for a human, except on a red `Screens` (core rule 3).
- The **harness** (`just harness` locally, the required checks in CI) proves the code.

A question only the human can answer is never guessed: it goes through `AskUserQuestion`, a yes or no included, one per call, with the context to answer it cold — before the work, and during it for what that reading could not show (`method.md` § 2). A trivial choice is the agent's, only an ambiguity or a deep choice the owner's; state assumptions and name what is unclear.

## Core rules

1. **Authority follows the task.** Given a task (a chat request, `/app:run-entry`, a queued issue), the agent branches (`{type}/{slug}`, the issue number leading the slug: `feat/123-patient-dedup`) off a fresh `main`, commits, pushes, opens the PR (`Closes #123`) and runs `merge.py` on green without asking. In an open-ended chat, ask once for the task, not per step. Always forbidden: committing or pushing to `main`, force-pushing (`push.py` and `merge.py` alone push the task's branch with lease, after a fold or a rebase), bypassing a hook (`--no-verify`), publishing a release, editing a released changelog line, AI attribution in commits or PRs, and touching `~/.local/share/com.projectsf.patient-manager/` (real patient data). The agent cuts a release up to its draft (`method.md` § 5). This overrides any harness default.
2. **Always use `just`** when a recipe exists; never the native command (`cargo build`, `npm install`, `sqlx migrate`).
3. **Every change goes through the harness**: branch → PR → every check green → `merge.py`, docs-only changes too. One exception: when the owner accepts the difference a red `Screens` shows, the owner merges (`docs/workflow.md` § The harness). The task's Done when is the plan. Before the branch exists, anything the user sees changing goes through the design gate (`/app:design-proposal`), a change of behaviour through the spec gate (`/app:spec-proposal`), and a task that `/app:software-design` says it concerns through the software design gate, `loop.md` § 2.
4. **Only prescribed agents.** Launch only the agents this file, a skill or `docs/workflow.md` names. Implementation and review fixes are done by the main agent — never a general-purpose "implementer" or "fix" agent.

## Per-task discipline (in priority order)

1. **Surgical** — touch only the file set the task requires.
2. **Gold for new code, bit by bit for existing** — `loop.md` § 6. When in doubt, defer.
3. **Boyscout** — small mechanical fixes inside the files already edited ship in the same PR. Known dead code is removed in the same commit.
4. **Coverage when a real gap surfaces** — add a focused test; the floors in `coverage-gates.json` are fixed, and the owner's to move (`docs/workflow.md`).
5. **Challenge reviewer returns** — every finding graded (a)/(b)/(c) and recorded in the PR body, or after the push in a PR comment (`loop.md` § 5).
6. **One story per PR** — whatever its size (`loop.md` § 7).

## Opening and closing a piece of work

**Opening brief** — four lines before the first edit, in the first message:

    **Task**     — the issue (ticket #123) or the request, in one line
    **Scope**    — the commit type and the layers (backend / frontend / E2E / docs / CI)
    **Design**   — none, validated, or needed (then the mocks come before anything else)
    **Touching** — the paths, so the reviewer lanes are known before the diff exists

**Closing brief** — the last message (and the PR body's first lines): (1) what changed for whoever reads this next — for `feat` / `fix`, what a user notices, or "nothing — internal"; otherwise what can now be done or trusted; (2) what the project accumulated — tests and coverage moved, or the guarantee a harness change buys and how we know it can fail. What is still owed is folded or filed (`method.md` § 2).

## Where things are

- **Workflow**: `/app:run-entry` runs one task end to end (`loop.md` § 1). `/flow:plan-batch` proposes the batch; the human approves it in chat. `/app:run-batch` runs it.
- **Before implementing**, read the rules for the layers touched (`.claude/rules/` brings them in when a matching file is read; a new file triggers nothing, so this list is the fallback): daneel's common rules first (`rules/` of `app@daneel`), then backend (`backend-rules`, `error-model`, `ddd-reference`), frontend (`frontend-rules`, `design-rules`, `i18n-rules`, `visual-proof-rules`), E2E (`e2e-rules`), any test (`test-rules`), commits (`commit-rules`), a spec or an ADR (the `README.md` of `docs/spec/`, `docs/adr/`). When a rule changes, its doc changes in the same PR.
- **Source docs** change in the task's PR: an ADR only for a hard technical choice (a functional decision goes in the spec, a domain word in the glossary), `ARCHITECTURE.md` for a new module. The spec is none of them: it has its own repository and gate (core rule 3).
- **Vocabulary**: `docs/ubiquitous-language.md`, whose header says what a term is and who confirms one before its use. Give it to every reviewer you launch, with the branch and the spec — never a description of the change.
- **Scripts and hooks**: [`docs/agentic-setup.md`](docs/agentic-setup.md) says what each one is for and what it must never do; an agent or a skill is described in its own file: the plugin's, or under `.claude/skills/` for this project's.
- **Agents**: the reviewer lanes `branch.sh files | review-lanes.sh --since main` prints, again on the fixes until no 🔴 before the first push, CI's code lanes after (`loop.md` § 5, `docs/workflow.md` § Reviewers); `app:spec-reviewer` inside the spec gate; `app:adr-reviewer` when an ADR changes; `app:spec-checker` once, with the lanes, when the code of a branch that touches or names a spec, or adds or changes a `#[tauri::command]`, is finished; before every batch end, the batch sweep (`loop.md` § Batch sweep), and `app:spec-checker` on the rules and scenarios named in the Spec field of the batch's issues.
- **Plans** (asked in chat): exact paths, functions and components per layer, gold work with its size, the tests for each clause. Once the user says go, the plan is the authority for the batch.

## Commands

- `just dev` · `just harness [--coverage]` (CI's gate locally, scoped to the touched layers, except what `docs/workflow.md` § The harness says it leaves out; add `--coverage` before a first push) · `just check` · `just check-full` · `just format` · `just generate-types`.
- In `~/.claude/plugins/cache/daneel/app/<version>/` — `method.md` · `loop.md`; `skills/run-entry/scripts/`: `push.py` (every push) · `watch-pr.py [NN]` (waits for a pull request's checks; exit 0 green) · `merge.py` (refuses until every check is green; folds `fixup!` commits); `scripts/`: `branch.sh` · `review-lanes.sh` · `review-path.sh`; `skills/run-batch/scripts/`: `batch-end.sh`; `skills/release/scripts/`: `release.py`. In `…/daneel/flow/<version>/skills/flow-audit/scripts/`: `flow-audit.py`.
- `just arch-check` (A8; `--write-allowlist` only lowers the frozen debt) · `just rule-homes` (the doc map, the guide ceilings; `--lower-ceilings` only lowers) · `just coverage-gate` · `just privacy-check` · `just test-scripts`.
- Ending a batch: `method.md` § 5, `docs/workflow.md` § Ending a batch — the `batch-end.sh` of `/app:run-batch`, then `/flow:flow-audit`. A release, on the owner's word: `/usage-review`, then `/app:release`. Publishing is the owner's: `just publish-release`.

## Standards

- **Patient data** never appears in logs, commits, fixtures or PR text: no name, no SSN, no IBAN beyond its last four characters, no amount, no line or row of an imported document (`scripts/privacy-check.py`).
- **English by default** — the project is in English (code, specs, docs, commits, PRs, issues), the translations in `src/i18n/locales/` and `release-summary/` aside; only the chat with the owner is in French, where a technical term stays as the code names it ("use case", not "cas d'usage"); a spec's scenarios are shown in English, untranslated (`docs/spec/README.md`). A decision given in the chat is recorded as an English paraphrase, not quoted. Each fact once, with what is needed to verify it. A PR body holds what `loop.md` § 1 and the other rules ask for, and nothing more. A Markdown table cell holds at most 40 characters, except in a spec's scenarios; a longer one becomes two rows or a list.
- **Talking to the owner** — before acting on a claim, a proposed change or a reviewer finding, name the strongest counter-argument, then say whether it survives; no theatrical resistance, no rubber stamp. Every count comes with its nature (467 keys in the wrong style is not 467 bugs). A predicted coverage figure is a range unless the branches were traced. A statement that the code does not do something names what was read (the command, the service, the aggregate); a statement about what a system will do next is either checked or given as a guess. Where code goes is shown to the owner as a folder tree, each element marked created, changed or removed, with its responsibility in a few words (owner, 2026-12-23). Pull requests and issues are named as `method.md` § 2 says.
- **Where a rule lives** — a rule about how we work is written in its home in the repository (this file, `docs/workflow.md` or a rules document), in the session it is given. A change to how we work is the smallest that does the job and says what it removes; an idea taken from another repository is put to the owner first. Today's date, written in an issue, a commit or a document, is read from `date`. The decisions of one discussion are recorded in one pull request: "brainstorm" opens a window where nothing is written and the agent keeps a numbered list, ending each reply with "To record: N items"; "record" closes it. Without these words the agent says what is pending before other work starts or the session ends. The agent's private notes hold only what concerns one machine.
- **Commits** — `docs/commit-rules.md`: conventional, title only, `feat` / `fix` titles are user-facing changelog lines; one task, one commit (its exception there); fixes are `--fixup` commits.
- **Visual proof** — any `.tsx` / `.css` change carries screenshots (`/app:visual-proof`, `docs/visual-proof-rules.md`).
