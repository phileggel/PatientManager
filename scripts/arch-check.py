#!/usr/bin/env python3
"""Enforce the architecture rules that can be checked mechanically.

    python3 scripts/arch-check.py                    # check, exit 1 on any violation
    python3 scripts/arch-check.py --write-allowlist  # shrink arch-allowlist.json to today's state

Rules (frontend under `src/`, backend under `src-tauri/src/`), each one a rule
the project docs already state (CLAUDE.md, docs/frontend-rules.md):

  A1  only a gateway calls the Tauri bindings — `commands.` appears only in
      files named `*gateway.ts` (frontend-rules F3)
  A2  a feature never imports a sibling feature; `features/shell/` is the
      composition root and may host any feature (F26)
  A3  a bounded context never reaches into another (`crate::context::<other>`)
      outside its test modules (CLAUDE.md: no cross-context imports)
  A4  a Tauri command never returns `Result<_, String>` — errors are typed
      (docs/error-model.md)
  A5  feature code renders no raw interactive element; buttons, inputs and
      links come from `ui/` so the stable-id and a11y rules hold in one place
  A6  every interactive `ui/` component a feature renders carries an `id` (F25)
  A7  feature code carries no literal user-facing attribute text
      (`aria-label`, `placeholder`, `title`, `label`) — strings come from i18n (F24)
  A8  business logic lives in Rust; the frontend renders (TODO-016). A feature
      `.ts` file that is not a hook, a gateway, a store, a types file, a
      presenter or a style file is a logic file: no new one may appear.
      Sorting a list by a clicked column and filtering it by a search box are
      display state and stay in hooks (owner, 2026-10-05)
  A9  a submit button outside its `<form>` names it with `form=`, or a click
      submits nothing (frontend-rules F32, #808)
  A10 a test mocks the gateway and the snackbar store, never a rendered `ui/`
      component: a stand-in hid #807 and #808 (test-rules, #820)
  B18 a use case never imports another use case (`crate::use_cases::<other>`)
      outside its test modules (docs/backend-rules.md)
  B24 a use case names no sqlx type outside its test modules; its unit of work
      file, `sqlx_uow.rs`, is the one exception (B26)

A1, A2, A6, A7, A8, B18 and B24 have debt today: it is frozen per file in the allowlist.
A3, A4, A5, A9 and A10 hold everywhere and fail on the first violation.

Known blind spots (line-based matching): a `Result<…, String>` wrapped over
several lines (A4); a test gate other than a bare `#[cfg(test)]` line, e.g.
`#[cfg(any(test, …))]` (A3, B18, B24); logic written inside a hook, a presenter or a
types file, which no file name reveals (A8: each feature's audit covers it); a use case reached through `super::super::`
rather than its `crate::` path (B18); a tag carrying a spread `{...props}` (A6); an
apostrophe in JSX text or a Rust lifetime (`'a`) opens a false quote, so a `//`
comment later on that line is kept rather than stripped (errs towards counting). A5 and
A7 read string literals on purpose (A7 flags their text); a `<button` inside a
string would be flagged by A5. The composition root is `features/shell/`, the
current layout — moving `shell/` to the top-level bucket (F0) must update
`COMPOSITION_ROOT` in the same change. A9 reads the file's text: a submit button
built in a variable or another component and rendered inside a form is flagged (name
its form, or write it in place); one a portal renders outside the form it is written
in is not; a `<form>` closes at the first `</form>` after it.
A10 reads `vi.mock("@/ui/components…")` only: a `vi.doMock` or a relative path into
`ui/` passes unseen.

The allowlist is a ratchet: a count above its recorded value fails, a count
below it fails too until `--write-allowlist` lowers the record. Nothing is
ever added by the script.
"""

import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALLOWLIST = ROOT / "arch-allowlist.json"
FRONTEND = ROOT / "src"
FEATURES = FRONTEND / "features"
BACKEND = ROOT / "src-tauri" / "src"
CONTEXTS = BACKEND / "context"
USE_CASES = BACKEND / "use_cases"
UNIT_OF_WORK_FILE = "sqlx_uow.rs"

COMPOSITION_ROOT = "shell"
# F25 names buttons, inputs and dialogs.
INTERACTIVE_COMPONENTS = (
    "Button", "IconButton", "FAB",
    "AmountField", "ComboboxField", "CompactSelectField", "DateField", "SearchField", "SelectField", "TextField",
    "Dialog", "ConfirmationDialog", "FormModal", "ListModal", "SelectionModal", "TabModal",
)
RAW_INTERACTIVE = re.compile(r"<(button|input|select|textarea|a)[\s>/]")
# Attributes that carry text a user reads. `aria-labelledby` / `aria-describedby`
# are absent on purpose: they hold element ids, not text. `label` is the ui/
# components' visible-label prop.
LITERAL_ATTRIBUTE = re.compile(r'(?<![\w-])(aria-label|placeholder|title|label)="[^"]*[A-Za-z]{3,}')
# A9 — the tags that can submit a form, and their submit type.
SUBMIT_CAPABLE = ("Button", "IconButton", "button")
SUBMIT = re.compile(r"""\btype=(?:"submit"|\{\s*"submit"\s*\})""")
# A10 — a `vi.mock` of a `ui/` module; the snackbar store is a side-effect sink, not a rendered component.
MOCKED_UI = re.compile(r"""vi\.mock\(\s*["'](@/ui/components[^"']*)["']""")
UI_MOCKS_ALLOWED = ("@/ui/components/snackbar",)
IMPORT = re.compile(r'(?:from\s+|import\()\s*"([^"]+)"')
# A8 — the kinds of feature `.ts` file that render, hold UI state or talk to the backend.
DISPLAY_FILE = re.compile(r"^(index|gateway|types)\.ts$|[sS]tore\.ts$|\.types\.ts$|\.styles\.ts$|[pP]resenter\.ts$")


def without_comments(line: str) -> str:
    """Drop a trailing `//` comment and whole-line block-comment continuations.

    A `//` inside a string literal (a URL in a `title="…"`) is not a comment:
    the line is scanned quote by quote, so what follows the string stays.
    """
    stripped = line.lstrip()
    if stripped.startswith(("//", "/*", "*")):
        return ""
    quote = None
    index = 0
    while index < len(line):
        char = line[index]
        if quote:
            if char == "\\":
                index += 2
                continue
            if char == quote:
                quote = None
        elif char in "\"'`":
            quote = char
        elif line.startswith("//", index):
            return line[:index]
        index += 1
    return line


def without_strings(line: str) -> str:
    """Blank the contents of string literals so their characters are not counted."""
    return re.sub(r'"(?:[^"\\]|\\.)*"|\'(?:[^\'\\]|\\.)*\'|`(?:[^`\\]|\\.)*`', '""', line)


def code_only(source: str) -> str:
    """The source with `//` and block-comment lines blanked, line count kept.

    A2 and A6 read whole files through this; the other rules call
    `without_comments` per line. Either way a commented-out import, tag or path
    never counts. String literals stay: import paths and attribute texts live
    in them.
    """
    return "\n".join(without_comments(line) for line in source.splitlines())


def rel(path: Path) -> str:
    return path.relative_to(ROOT).as_posix()


def is_test(path: Path) -> bool:
    return ".test." in path.name or ".spec." in path.name or "__preview__" in path.parts


def frontend_sources(base: Path):
    for path in sorted(base.rglob("*.ts*")):
        if path.suffix in (".ts", ".tsx") and not is_test(path) and path.name != "bindings.ts":
            yield path


def rust_sources(base: Path):
    """The Rust files that are not a file's sibling tests (`<file>_tests.rs`)."""
    for path in sorted(base.rglob("*.rs")):
        if not path.name.endswith("_tests.rs"):
            yield path


def feature_of(path: Path) -> str | None:
    try:
        return path.relative_to(FEATURES).parts[0]
    except ValueError:
        return None


def production_lines(rust: str):
    """Yield (line_number, line) for everything outside `#[cfg(test)]` items.

    A `#[cfg(test)]` before `mod … {` hides the whole block (braces counted);
    before any other item it hides that item alone.
    """
    lines = rust.splitlines()
    index = 0
    while index < len(lines):
        line = lines[index]
        if line.strip() == "#[cfg(test)]":
            index += 1
            if index < len(lines) and lines[index].lstrip().startswith("mod "):
                depth = 0
                while index < len(lines):
                    code = without_strings(without_comments(lines[index]))
                    depth += code.count("{") - code.count("}")
                    index += 1
                    if depth <= 0:
                        break
            else:
                index += 1
            continue
        yield index + 1, line
        index += 1


# --- rules -----------------------------------------------------------------


def a1_gateway_only() -> dict[str, int]:
    """Count `commands.` calls outside a gateway, per file."""
    counts: dict[str, int] = {}
    for path in frontend_sources(FRONTEND):
        if path.name.lower().endswith("gateway.ts"):
            continue
        for line in path.read_text(encoding="utf-8").splitlines():
            if "commands." in without_strings(without_comments(line)):
                counts[rel(path)] = counts.get(rel(path), 0) + 1
    return counts


def a2_cross_feature() -> list[dict]:
    """Return every sibling-feature import; the allowlist decides which are frozen."""
    crossings = []
    for path in frontend_sources(FEATURES):
        feature = feature_of(path)
        if feature == COMPOSITION_ROOT:
            continue
        for target in IMPORT.findall(code_only(path.read_text(encoding="utf-8"))):
            other = None
            if target.startswith("@/features/"):
                other = target.split("/")[2]
            elif target.startswith("."):
                resolved = (path.parent / target).resolve()
                try:
                    other = resolved.relative_to(FEATURES).parts[0]
                except ValueError:
                    other = None
            if other and other != feature:
                crossings.append({"from": rel(path), "to": target})
    return crossings


def a3_cross_context() -> list[str]:
    hits = []
    for path in rust_sources(CONTEXTS):
        context = path.relative_to(CONTEXTS).parts[0]
        for number, line in production_lines(path.read_text(encoding="utf-8")):
            for other in re.findall(r"crate::context::(\w+)", without_comments(line)):
                if other != context:
                    hits.append(f"A3 {rel(path)}:{number}: reaches into context `{other}`")
    return hits


def b18_use_case_imports() -> dict[str, int]:
    """Count the production lines of a use case that name another use case, per file."""
    counts: dict[str, int] = {}
    for path in rust_sources(USE_CASES):
        use_case = path.relative_to(USE_CASES).parts[0]
        for _, line in production_lines(path.read_text(encoding="utf-8")):
            others = re.findall(r"crate::use_cases::(\w+)", without_strings(without_comments(line)))
            if any(other != use_case for other in others):
                counts[rel(path)] = counts.get(rel(path), 0) + 1
    return counts


def b24_sqlx_in_use_cases() -> dict[str, int]:
    """Count the production lines of a use case that name sqlx, per file; its unit of work file is exempt."""
    counts: dict[str, int] = {}
    for path in rust_sources(USE_CASES):
        if path.name == UNIT_OF_WORK_FILE:
            continue
        for _, line in production_lines(path.read_text(encoding="utf-8")):
            if re.search(r"\bsqlx\b", without_strings(without_comments(line))):
                counts[rel(path)] = counts.get(rel(path), 0) + 1
    return counts


def returns_string_error(line: str) -> bool:
    """True when a `Result<…>` on the line has `String` as its outermost error type."""
    for match in re.finditer(r"\bResult<", line):
        depth = 1
        index = match.end()
        last_comma = None
        while index < len(line) and depth > 0:
            char = line[index]
            if char == "<":
                depth += 1
            elif char == ">":
                depth -= 1
            elif char == "," and depth == 1:
                last_comma = index
            index += 1
        if depth == 0 and last_comma is not None:
            if line[last_comma + 1 : index - 1].strip() == "String":
                return True
    return False


def a4_typed_wire_errors() -> list[str]:
    hits = []
    for path in sorted(BACKEND.rglob("api.rs")):
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if returns_string_error(without_comments(line)):
                hits.append(f"A4 {rel(path)}:{number}: command returns `Result<_, String>`")
    return hits


def a5_no_raw_interactive() -> list[str]:
    hits = []
    for path in frontend_sources(FEATURES):
        if path.suffix != ".tsx":
            continue
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            match = RAW_INTERACTIVE.search(without_comments(line))
            if match:
                hits.append(f"A5 {rel(path)}:{number}: raw `<{match.group(1)}>` — use the ui/ component")
    return hits


def tag_spans(source: str, names: tuple[str, ...]):
    """Yield (start, end, component) for each JSX opening tag of `names`, `end` past its `>`."""
    pattern = re.compile(r"<(%s)\b" % "|".join(names))
    for match in pattern.finditer(source):
        index = match.end()
        depth = 0
        while index < len(source):
            char = source[index]
            if char == "{":
                depth += 1
            elif char == "}":
                depth -= 1
            elif char == ">" and depth == 0:
                break
            index += 1
        yield match.start(), index + 1, match.group(1)


def opening_tags(source: str, names: tuple[str, ...]):
    """Yield (line_number, component, tag_text) for each JSX opening tag of `names`."""
    for start, end, name in tag_spans(source, names):
        yield source.count("\n", 0, start) + 1, name, source[start:end]


def a6_missing_ids() -> dict[str, int]:
    """Count interactive `ui/` tags without `id=` per file.

    A tag carrying a spread (`{...props}`) is not counted: the id may arrive
    through the spread, and the check cannot see it — a known blind spot.
    """
    counts: dict[str, int] = {}
    for path in frontend_sources(FEATURES):
        if path.suffix != ".tsx":
            continue
        source = code_only(path.read_text(encoding="utf-8"))
        for _, _, tag in opening_tags(source, INTERACTIVE_COMPONENTS):
            if not re.search(r"\bid=", tag) and "{..." not in tag:
                counts[rel(path)] = counts.get(rel(path), 0) + 1
    return counts


def submits_outside_form(source: str) -> list[int]:
    """Lines of the submit buttons that sit in no `<form>` element and carry no `form=` (A9)."""
    source = code_only(source)
    forms = [(match.start(), source.find("</form>", match.start())) for match in re.finditer(r"<form\b", source)]
    forms = [(start, len(source) if end < 0 else end) for start, end in forms]
    lines = []
    for start, end, _ in tag_spans(source, SUBMIT_CAPABLE):
        tag = source[start:end]
        if not SUBMIT.search(tag) or re.search(r"\bform=", tag):
            continue
        if not any(form_start < start < form_end for form_start, form_end in forms):
            lines.append(source.count("\n", 0, start) + 1)
    return lines


def a9_submit_names_its_form() -> list[str]:
    hits = []
    for path in frontend_sources(FEATURES):
        if path.suffix != ".tsx":
            continue
        for number in submits_outside_form(path.read_text(encoding="utf-8")):
            hits.append(f"A9 {rel(path)}:{number}: a submit button outside its <form> — name it with form= (F32)")
    return hits


def mocked_ui_components(source: str) -> list[int]:
    """Lines of the `vi.mock` calls that replace a rendered `ui/` component (A10)."""
    source = code_only(source)
    return [
        source.count("\n", 0, match.start()) + 1
        for match in MOCKED_UI.finditer(source)
        if match.group(1) not in UI_MOCKS_ALLOWED
    ]


def a10_tests_render_the_real_ui() -> list[str]:
    hits = []
    for path in sorted(FRONTEND.rglob("*.ts*")):
        if path.suffix not in (".ts", ".tsx") or not is_test(path) or "node_modules" in path.parts:
            continue
        for number in mocked_ui_components(path.read_text(encoding="utf-8")):
            hits.append(f"A10 {rel(path)}:{number}: a test replaces a rendered ui/ component — render the real one (#820)")
    return hits


def is_logic_file(path: Path) -> bool:
    """True for a feature `.ts` file that is none of the display kinds (A8)."""
    if path.suffix != ".ts" or is_test(path) or "__fixtures__" in path.parts:
        return False
    if path.name.startswith("use"):
        return False  # a hook holds UI state, column sorting and search filtering included
    return not DISPLAY_FILE.search(path.name)


def a8_frontend_logic_files() -> list[str]:
    """The feature files that hold logic by their kind; the allowlist freezes the list."""
    return sorted(rel(path) for path in FEATURES.rglob("*.ts") if is_logic_file(path))


def a7_literal_attributes() -> dict[str, int]:
    """Count literal user-facing attribute texts per file."""
    counts: dict[str, int] = {}
    for path in frontend_sources(FEATURES):
        if path.suffix != ".tsx":
            continue
        for line in path.read_text(encoding="utf-8").splitlines():
            if LITERAL_ATTRIBUTE.search(without_comments(line)):
                counts[rel(path)] = counts.get(rel(path), 0) + 1
    return counts


# --- allowlist ratchet -----------------------------------------------------

COUNTED_SECTIONS = ("commands_outside_gateways", "missing_ids", "literal_attributes", "use_case_imports", "sqlx_in_use_cases")


def ratchet_counts(rule: str, label: str, actual: dict[str, int], recorded: dict[str, int]) -> list[str]:
    hits = []
    for file, count in sorted(actual.items()):
        allowed = recorded.get(file, 0)
        if count > allowed:
            hits.append(f"{rule} {file}: {count} {label} (allowlist records {allowed})")
        elif count < allowed:
            hits.append(f"{rule} {file}: {count} {label}, allowlist records {allowed} — run --write-allowlist")
    for file in sorted(set(recorded) - set(actual)):
        hits.append(f"{rule} {file}: no {label} left, allowlist still records {recorded[file]} — run --write-allowlist")
    return hits


def ratchet_files(rule: str, actual: list[str], recorded: list[str]) -> list[str]:
    hits = [f"{rule} {file}: a new logic file in the frontend — logic lives in Rust" for file in sorted(set(actual) - set(recorded))]
    hits += [
        f"{rule} {file}: no longer a frontend logic file, allowlist still records it — run --write-allowlist"
        for file in sorted(set(recorded) - set(actual))
    ]
    return hits


def ratchet_pairs(actual: list[dict], recorded: list[dict]) -> list[str]:
    key = lambda item: (item["from"], item["to"])
    actual_keys = {key(item) for item in actual}
    recorded_keys = {key(item) for item in recorded}
    hits = [f"A2 {f}: imports sibling feature `{t}`" for f, t in sorted(actual_keys - recorded_keys)]
    hits += [
        f"A2 {f}: no longer imports `{t}`, allowlist still records it — run --write-allowlist"
        for f, t in sorted(recorded_keys - actual_keys)
    ]
    return hits


def current_state() -> dict:
    crossings = a2_cross_feature()
    return {
        "commands_outside_gateways": dict(sorted(a1_gateway_only().items())),
        "cross_feature_imports": sorted(crossings, key=lambda item: (item["from"], item["to"])),
        "missing_ids": dict(sorted(a6_missing_ids().items())),
        "literal_attributes": dict(sorted(a7_literal_attributes().items())),
        "use_case_imports": dict(sorted(b18_use_case_imports().items())),
        "sqlx_in_use_cases": dict(sorted(b24_sqlx_in_use_cases().items())),
        "frontend_logic_files": a8_frontend_logic_files(),
    }


def write_allowlist(state: dict, recorded: dict) -> int:
    if not ALLOWLIST.exists():
        recorded = state  # first run freezes today's state; the ratchet starts here
    grew = []
    pair = lambda item: (item["from"], item["to"])
    known = {pair(item) for item in recorded.get("cross_feature_imports", [])}
    grew += [f"{f} → {t}" for f, t in sorted({pair(i) for i in state["cross_feature_imports"]} - known)]
    grew += sorted(set(state["frontend_logic_files"]) - set(recorded.get("frontend_logic_files", [])))
    for section in COUNTED_SECTIONS:
        for file, count in state[section].items():
            if count > recorded.get(section, {}).get(file, 0):
                grew.append(f"{file} ({section}: {count})")
    if grew:
        print("❌ refusing to write, these would grow — fix the code instead:")
        for item in grew:
            print(f"   {item}")
        return 1
    ALLOWLIST.write_text(json.dumps(state, indent=2) + "\n", encoding="utf-8")
    print(f"✅ {ALLOWLIST.name} rewritten to today's state")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--write-allowlist",
        action="store_true",
        help="lower arch-allowlist.json to the current state (never raises it)",
    )
    args = parser.parse_args()

    recorded = json.loads(ALLOWLIST.read_text(encoding="utf-8")) if ALLOWLIST.exists() else {}
    state = current_state()
    if args.write_allowlist:
        return write_allowlist(state, recorded)

    hits = []
    hits += ratchet_counts(
        "A1", "`commands.` calls outside a gateway",
        state["commands_outside_gateways"], recorded.get("commands_outside_gateways", {}),
    )
    hits += ratchet_pairs(state["cross_feature_imports"], recorded.get("cross_feature_imports", []))
    hits += a3_cross_context()
    hits += a4_typed_wire_errors()
    hits += a5_no_raw_interactive()
    hits += ratchet_counts("A6", "id-less interactive tags", state["missing_ids"], recorded.get("missing_ids", {}))
    hits += ratchet_counts(
        "A7", "literal attribute texts", state["literal_attributes"], recorded.get("literal_attributes", {})
    )
    hits += ratchet_files("A8", state["frontend_logic_files"], recorded.get("frontend_logic_files", []))
    hits += a9_submit_names_its_form()
    hits += a10_tests_render_the_real_ui()
    hits += ratchet_counts(
        "B18", "lines importing another use case", state["use_case_imports"], recorded.get("use_case_imports", {})
    )
    hits += ratchet_counts(
        "B24", "lines naming sqlx outside a unit of work", state["sqlx_in_use_cases"], recorded.get("sqlx_in_use_cases", {})
    )

    if hits:
        print(f"❌ architecture check: {len(hits)} violation(s)")
        for hit in hits:
            print(f"   {hit}")
        return 1
    print(
        "✅ architecture check: A1–A10, B18 and B24 hold (frozen debt: "
        f"{sum(recorded.get('commands_outside_gateways', {}).values())} gateway bypasses, "
        f"{len(recorded.get('cross_feature_imports', []))} cross-feature imports, "
        f"{sum(recorded.get('missing_ids', {}).values())} id-less tags, "
        f"{sum(recorded.get('literal_attributes', {}).values())} literal attribute texts, "
        f"{len(recorded.get('frontend_logic_files', []))} frontend logic files, "
        f"{sum(recorded.get('use_case_imports', {}).values())} use-case imports, "
        f"{sum(recorded.get('sqlx_in_use_cases', {}).values())} sqlx lines in use cases)"
    )
    return 0


if __name__ == "__main__":
    import usage_log

    usage_log.start()
    sys.exit(main())
