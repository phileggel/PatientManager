# Commit Policy & Versioning

Conventional commits, checked by `scripts/commit-message-check.py` in the `commit-msg` hook,
`just harness` and CI. A bot's commit is held to the format alone.

## Format

```
type: description
```

**Title only.** No body: the pull request carries the context and the proof. At most
72 characters, lowercase, imperative mood, no trailing period, no `Co-Authored-By` or
any AI attribution. No SSN, IBAN or patient name: the check refuses
an SSN or an IBAN with valid check digits; nothing catches a name.

## Choosing the type

| Type       | Touches                                |
| ---------- | -------------------------------------- |
| `feat`     | something a user can now do or see     |
| `fix`      | something a user saw go wrong          |
| `refactor` | production code, no change a user sees |
| `chore`    | build, dependencies, tooling, scripts  |
| `ci`       | workflows, hooks, the harness          |
| `docs`     | documentation and records only         |
| `test`     | tests only                             |

- `feat` and `fix` are the only types that reach `CHANGELOG.md`, so they are reserved
  for a change a user notices, and their titles describe it in the user's words: no
  layer tags, rule ids, code identifiers or abbreviations.
- Pick the other types by **what the change touches**, not by how large it feels. A
  change to production code is never `chore`; a change to none is never `refactor`.
  Removing dead production code is `refactor`; removing only tests, mocks or fixtures
  is `test`.
- A change whose whole point is to make wrong behaviour right is a `fix`, however rare
  the case and however small the diff. It never rides a `refactor` branch or sweep: it
  gets its own pull request, and its changelog line.

## One task, one commit

A task (an issue, or a request) lands on `main` as **one** commit: review fixes, coverage
top-ups and closure edits belong inside it. One exception: the moves and splits that change
no behaviour go first, in commits of their own.

- A fix is `git commit --fixup <sha>`: the first `push.py` folds those made before it,
  `merge.py` the later ones; a commit on the remote is never rewritten by hand.
- The check accepts `fixup! <valid title>`; never `squash!` / `amend!`.

## One changelog line per user-visible change

It wins over "one task, one commit": an issue, even under way, or a chat request holding several
changes a user would tell apart is split, one pull request each (their issues: `method.md` § 2).
A bug found on the way gets its own too, in any file; only a bug the branch brought is fixed in it.

A `feat` / `fix` commit adds user-visible value of its own. One that does not (the second
layer of a feature another commit announced) is folded into it or takes another type.

## Semantic versioning

The release computes the bump from the titles merged since the last tag:

| Titles since the last tag    | Bump  |
| ---------------------------- | ----- |
| a breaking change (`type!:`) | major |
| at least one `feat`          | minor |
| at least one `fix`           | patch |
| none of those                | none  |

## Examples

- ✅ `feat: search patients by name or social security number`
- ✅ `fix: the fund list keeps its order after an import`
- ✅ `ci: run the end-to-end suite on every pull request`
- ❌ `feat(FE): add PatientSearch component` — layer tag, code identifier
- ❌ `Fixed the bug.` — no type, past tense, trailing period
