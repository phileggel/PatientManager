# Documentation map

Each kind of document has one location, and each location holds only that kind. Other
documents link to the home and never restate it. `scripts/rule-homes.py` fails when a
Markdown file sits outside this map, when a path below no longer exists, when a rule
ID is defined twice, or when a guide grows past its ceiling (`workflow.md` § The harness).

- **Domain** — the spec, a private repository cloned in `docs/spec` (its README holds the
  model, the numbering and the formats), and `ubiquitous-language.md`: how the application
  behaves and what the domain words mean.
- **Rules** — `backend-rules.md` (B), `frontend-rules.md` (F), `e2e-rules.md` (E),
  `design-rules.md` (DS), `i18n-rules.md`, `test-rules.md`, `commit-rules.md`,
  `visual-proof-rules.md`: how code, screens, tests, strings, commits and visual proofs are
  written. The backend, frontend, test and E2E ones add to the common rules of `app@daneel`
  (the plugin's own files), and win where the two differ.
- **Rule examples** — `error-model.md`, `reconciliation-ux-pattern.md`: worked shapes for
  rules already stated in the rules docs.
- **Decisions** — `adr/`: technical choices costly to reverse, never domain ones; its
  `README.md` holds the gate and the format.
- **Contracts** — `contracts/`: the wire record of each command; its `README.md` holds the
  rules and the format.
- **Workflow** — `workflow.md`: what this project adds to the plugins' method and loop; the backlog itself
  is on GitHub (issues and this project board), never in the repository.
- **External terms** — `external-dependencies.md`: the terms of the services the application
  calls and of the files it embeds.
- **Records** — `../CHANGELOG.md`: what was shipped.
- **Reference** — `ddd-reference.md`: background an agent reads when a task needs it.
- **Map** — `../ARCHITECTURE.md`: where code lives.
- **Index** — `../CLAUDE.md`: authority, forbidden actions, and pointers to all of the
  above. `../.claude/rules/` loads the matching rules doc when a file of that layer is
  touched.
- **Agents** — the `flow@daneel` and `app@daneel` plugins: reviewer and skill prompts.
  They apply the rules docs and link to them; they never restate a rule.
  `agentic-setup.md` gives each script and hook its responsibility
  in one line; the same script fails when one exists without its line.
- **Onboarding** — `../README.md`, `../CONTRIBUTING.md`, `../.githooks/README.md`,
  `../.github/pull_request_template.md`: first steps for a human.

## When two documents disagree

The home wins: the spec over anything about behaviour, the code included, a rules doc over anything
about how code is written, an ADR over the code it guards. The copy is removed, not
reconciled.

## Where a new statement goes

- A behaviour → a scenario, or a rule where the spec's README asks for one (and the
  vocabulary if a new word appears).
- What a screen shows → its validated mock; what it does that no picture shows → its screen spec.
- How to write code, tests, strings or commits → the matching `*-rules.md`, with an ID
  where it can be checked.
- A technical choice costly to reverse → an ADR with its guard; code organisation is
  never an ADR.
- Anything else an agent needs every turn → `CLAUDE.md`, as one line and a pointer.
