#!/usr/bin/env python3
"""Drives the real application as a person does, for the usage review of a release.

The application runs on a virtual screen, in a home folder, a session bus and a runtime
folder of its own: nothing of the owner's session, data or settings is reachable. Nothing
here reads the page's code: what the tester gets is a picture and the controls in sight,
numbered; what they give is a click, a key, a text.

Use: python3 scripts/usage-review.py <run> <command>, <run> a folder that holds one run.

  start --app <binary>     a first start, in an empty home
  look                     a picture, and the controls in sight
  click <n> | click <x> <y>   a control of the last look, or a point
  type <text> | key <name>    the keyboard, where the cursor is
  fill <n> <text> | choose <n> <label>   a field, a list
  hover <n>                the mouse stays on a control: look, then
  scroll <n> <pixels>      the wheel, at a control
  window <width> <height>  the size a person would give it
  reopen                   closes the application and opens it again
  pick <file>              the file the next file dialog will give, an .xlsx or a .pdf
  stop                     closes everything; the pictures stay

For who runs the review, <run> being its folder:

  build                    the application in French and in English, <run>/app-fr and <run>/app-en
  check <report>           whether the report covers every journey
"""

import argparse
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
JOURNEYS = ROOT / ".claude/skills/usage-review/journeys.md"
BUILT = ROOT / "src-tauri/target/debug/patient_manager_app"
DRIVER = Path.home() / ".cargo/bin/tauri-driver"
# The programs a run needs; `import` is ImageMagick's.
PROGRAMS = ("dbus-run-session", "xvfb-run", "WebKitWebDriver", "localedef", "import",
            "findmnt", "fusermount3", str(DRIVER))
SCREEN = "1600x1000x24"
# Leaves the screen's name and key in the file given first, then runs the rest.
NOTE_SCREEN = 'printf "%s\\n%s" "$DISPLAY" "$XAUTHORITY" > "$1"; shift; exec "$@"'
LANGUAGES = {"fr": "fr_FR", "en": "en_US"}
# The window's file dialogs, and what the E2E build gives in their place (docs/e2e-rules.md, E12).
DIALOGS = {".xlsx": ["pickExcelFilePath"], ".pdf": ["pickPdfFilePath", "pickStatementToCopyPath"]}
KEYS = {
    "Enter": "\ue007", "Tab": "\ue004", "Escape": "\ue00c", "Backspace": "\ue003",
    "Delete": "\ue017", "Up": "\ue013", "Down": "\ue015", "Left": "\ue012",
    "Right": "\ue014", "Home": "\ue011", "End": "\ue010", "Space": " ",
}
CONTROL = "\ue009"
ELEMENT = "element-6066-11e4-a52e-4f735466cecf"

# The controls a person could reach now: in the window, and not under something else.
CONTROLS = r"""
const wanted = 'a[href],button,input,select,textarea,summary,[role=button],[role=tab],' +
  '[role=menuitem],[role=option],[role=checkbox],[role=switch],[role=combobox],' +
  '[tabindex]:not([tabindex="-1"])';
const text = (s) => (s || '').replace(/\s+/g, ' ').trim().slice(0, 90);
return [...document.querySelectorAll(wanted)].flatMap((el) => {
  const box = el.getBoundingClientRect();
  const x = box.left + box.width / 2, y = box.top + box.height / 2;
  if (!box.width || !box.height || x < 0 || y < 0 || x > innerWidth || y > innerHeight) return [];
  const top = document.elementFromPoint(x, y);
  if (!top || !(el.contains(top) || top.contains(el) || top.closest('label')?.contains(el))) return [];
  const shown = text(el.innerText) || text(el.labels?.[0]?.innerText) || text(el.placeholder);
  const name = shown ? '"' + shown + '"'
    : el.title ? 'icon, "' + text(el.title) + '" on hover'
    : 'no text on screen (read aloud: "' + text(el.getAttribute('aria-label')) + '")';
  const kind = el.getAttribute('role') || (el.tagName === 'INPUT' ? el.type : el.tagName.toLowerCase());
  const value = 'checked' in el && /checkbox|radio/.test(el.type) ? (el.checked ? ' [ticked]' : ' [not ticked]')
    : el.tagName === 'SELECT' ? ' = "' + text(el.selectedOptions[0]?.text) + '" among ' +
        [...el.options].slice(0, 25).map((o) => text(o.text)).join(' | ')
    : 'value' in el && el.value && el.tagName !== 'BUTTON' ? ' = "' + text(el.value) + '"' : '';
  const off = el.disabled || el.getAttribute('aria-disabled') === 'true' ? ' (disabled)' : '';
  return [{ el, at: [Math.round(x), Math.round(y)], line: kind + ' ' + name + value + off + ' at ' + Math.round(x) + ',' + Math.round(y) }];
});
"""


class Refused(Exception):
    """What the tester asked cannot be done; the message says why."""


class Run:
    """One run: its folder, and what the next command needs to go on."""

    def __init__(self, folder: Path):
        self.folder = folder
        self.file = folder / "run.json"
        self.state = json.loads(self.file.read_text(encoding="utf-8")) if self.file.exists() else {}

    def save(self) -> None:
        self.file.write_text(json.dumps(self.state, indent=1), encoding="utf-8")

    def request(self, method: str, path: str, body: dict | None = None):
        url = f"http://127.0.0.1:{self.state['port']}{path}"
        data = json.dumps(body or {}).encode() if method == "POST" else None
        request = urllib.request.Request(
            url, data=data, method=method, headers={"Content-Type": "application/json"}
        )
        try:
            with urllib.request.urlopen(request, timeout=60) as answer:
                return json.load(answer)["value"]
        except urllib.error.HTTPError as error:
            told = json.load(error)["value"]
            raise Refused(f"{told['error']}: {told['message'].partition(chr(10))[0]}") from None

    def session(self, method: str, path: str, body: dict | None = None):
        if "session" not in self.state:
            raise Refused("the application is not running: start it first")
        return self.request(method, f"/session/{self.state['session']}{path}", body)

    def run_script(self, script: str, *given):
        return self.session("POST", "/execute/sync", {"script": script, "args": list(given)})

    def control(self, number: str) -> dict:
        controls = self.state.get("controls", [])
        if not number.isdigit() or not 1 <= int(number) <= len(controls):
            raise Refused(f"no control {number} in the last look, which had {len(controls)}")
        return controls[int(number) - 1]

    def resize(self, width: int, height: int) -> None:
        self.session("POST", "/window/rect", {"x": 0, "y": 0, "width": width, "height": height})

    def open_window(self) -> None:
        wanted = {"alwaysMatch": {"tauri:options": {"application": self.state["app"]}}}
        self.state["session"] = self.request("POST", "/session", {"capabilities": wanted})["sessionId"]
        self.state["controls"] = []
        self.save()
        for _ in range(60):
            if self.run_script(CONTROLS):
                # The E2E build hides the messages a person sees pass (E11).
                self.run_script("window.__e2eSnackbars = true;")
                # In the corner: a point of the picture is then a point of the page.
                self.session("POST", "/window/rect", {"x": 0, "y": 0})
                return
            time.sleep(0.5)
        raise Refused("the window opened with nothing to click: is it built with its screens?")


def isolated_environment(runtime: Path, language: str) -> dict[str, str]:
    """The environment of the run. Only what is named here passes from the owner's session."""
    home = runtime / "home"
    home.mkdir(exist_ok=True)
    locale = f"{LANGUAGES[language]}.UTF-8"
    return {
        "PATH": os.environ["PATH"],
        "USER": os.environ.get("USER", "tester"),
        "HOME": str(home),
        "XDG_DATA_HOME": str(home / ".local/share"),
        "XDG_CONFIG_HOME": str(home / ".config"),
        "XDG_CACHE_HOME": str(home / ".cache"),
        "XDG_STATE_HOME": str(home / ".local/state"),
        "XDG_RUNTIME_DIR": str(runtime),
        "TMPDIR": str(runtime),
        "GDK_BACKEND": "x11",
        "LANG": locale,
        "LC_ALL": locale,
        "LANGUAGE": language,
        "LOCPATH": str(runtime / "locale"),
        # Where a debug build saves, in place of the system's dialog (E12).
        "PATIENT_MANAGER_E2E_BACKUP_FOLDER": str(home),
    }


def make_locale(runtime: Path, language: str) -> None:
    """The run's language, which this computer may not have installed: without it, the
    window falls back to English."""
    folder = runtime / "locale"
    folder.mkdir()
    name = LANGUAGES[language]
    made = ["localedef", "-i", name, "-f", "UTF-8", str(folder / f"{name}.UTF-8")]
    try:
        subprocess.run(made, check=True, capture_output=True)
    except (OSError, subprocess.CalledProcessError) as error:
        raise Refused(f"this computer cannot give the window its language, {name}: {error}") from None


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def build(folder: Path) -> str:
    """The E2E build, whose file dialogs can be answered, once a language: the window's is
    chosen when it is built."""
    folder.mkdir(parents=True, exist_ok=True)
    command = ["npx", "tauri", "build", "--debug", "--no-bundle", "--config", "tauri.e2e.conf.json"]
    for language in LANGUAGES:
        with (folder / f"build-{language}.log").open("w", encoding="utf-8") as log:
            made = subprocess.run(command, cwd=ROOT / "src-tauri", stdout=log, stderr=log,
                                  env={**os.environ, "VITE_LOCALE": language})
        if made.returncode:
            raise Refused(f"the build failed: {folder / f'build-{language}.log'}")
        shutil.copy2(BUILT, folder / f"app-{language}")
    return "\n".join(str(folder / f"app-{language}") for language in LANGUAGES)


def language_of(app: Path) -> str:
    language = app.name.removeprefix("app-")
    if language not in LANGUAGES:
        raise Refused(f"{app} is not an application `build` made")
    return language


def start(run: Run, app: Path) -> None:
    if run.folder.exists() and any(run.folder.iterdir()):
        raise Refused(f"{run.folder} is not empty: a first start needs a folder of its own")
    if not app.is_file():
        raise Refused(f"no application at {app}: build it first")
    language = language_of(app)
    missing = [program for program in PROGRAMS if not shutil.which(program)]
    if missing:
        raise Refused(f"this computer lacks {', '.join(missing)}")
    run.folder.mkdir(parents=True, exist_ok=True)
    try:
        launch(run, app, language)
    except BaseException:
        stop(run)  # No window to drive: nothing it started stays behind.
        raise


def launch(run: Run, app: Path, language: str) -> None:
    # The home and the sockets are here, removed by `stop`: a socket's path has a short
    # limit, which a run's folder may pass.
    runtime = Path(tempfile.mkdtemp(prefix="usage-", dir="/tmp"))
    run.state = {"runtime": str(runtime)}
    run.save()
    make_locale(runtime, language)
    port, native = free_port(), free_port()
    with (run.folder / "driver.log").open("w", encoding="utf-8") as log:
        driver = subprocess.Popen(
            ["dbus-run-session", "--", "xvfb-run", "--auto-servernum", "-s", f"-screen 0 {SCREEN}",
             "sh", "-c", NOTE_SCREEN, "sh", str(runtime / "screen"),
             str(DRIVER), "--port", str(port), "--native-port", str(native)],
            env=isolated_environment(runtime, language),
            stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True,
        )
    run.state = {"app": str(app.resolve()), "port": port, "driver": driver.pid,
                 "runtime": str(runtime), "pictures": 0}
    run.save()
    for _ in range(100):
        try:
            run.request("GET", "/status")
            break
        except OSError:
            time.sleep(0.2)
    else:
        raise Refused(f"the driver did not start: {run.folder / 'driver.log'}")
    run.open_window()


def picture_screen(run: Run, picture: Path) -> None:
    """The whole screen: the page's own picture lacks what the system draws over it, a
    field's refusal or an open list."""
    display, key = (Path(run.state["runtime"]) / "screen").read_text(encoding="utf-8").split("\n")
    subprocess.run(
        ["import", "-window", "root", str(picture)], check=True, timeout=30,
        env={"PATH": os.environ["PATH"], "DISPLAY": display, "XAUTHORITY": key},
    )


def look(run: Run) -> str:
    controls = run.run_script(CONTROLS)
    run.state["controls"] = [{"id": c["el"][ELEMENT], "at": c["at"]} for c in controls]
    run.state["pictures"] += 1
    picture = run.folder / f"{run.state['pictures']:03}.png"
    picture_screen(run, picture)
    run.save()
    lines = [f"{n}. {control['line']}" for n, control in enumerate(controls, 1)]
    return "\n".join([f"picture: {picture}", *lines])


def point(run: Run, where: list[str]) -> dict:
    """Where the mouse goes: the place the last look showed the control at, or the given one."""
    x, y = run.control(where[0])["at"] if len(where) == 1 else map(int, where)
    return {"origin": "viewport", "x": x, "y": y}


def click(run: Run, where: list[str]) -> None:
    press = [{"type": "pointerDown", "button": 0}, {"type": "pointerUp", "button": 0}]
    mouse(run, where, press)


def mouse(run: Run, where: list[str], then: list[dict]) -> None:
    move = {"type": "pointerMove", "duration": 50, **point(run, where)}
    act(run, {"type": "pointer", "id": "mouse", "actions": [move, *then]})


def act(run: Run, source: dict) -> None:
    run.session("POST", "/actions", {"actions": [source]})


def press_keys(run: Run, text: str) -> None:
    strokes = [{"type": kind, "value": key} for key in text for kind in ("keyDown", "keyUp")]
    act(run, {"type": "key", "id": "keyboard", "actions": strokes})


def fill(run: Run, number: str, text: str) -> None:
    """The field's text replaced as by hand: a click, everything selected, then the keys."""
    click(run, [number])
    held = [("keyDown", CONTROL), ("keyDown", "a"), ("keyUp", "a"), ("keyUp", CONTROL)]
    act(run, {"type": "key", "id": "keyboard",
              "actions": [{"type": kind, "value": key} for kind, key in held]})
    press_keys(run, KEYS["Backspace"] + text)


def choose(run: Run, number: str, label: str) -> None:
    found = "return [...arguments[0].options].find((o) => o.text.trim() === arguments[1]) ?? null"
    option = run.run_script(found, {ELEMENT: run.control(number)["id"]}, label)
    if option is None:
        raise Refused(f"the list has no {label!r}")
    run.session("POST", f"/element/{option[ELEMENT]}/click")


def scroll(run: Run, number: str, pixels: int) -> None:
    act(run, {"type": "wheel", "id": "wheel",
              "actions": [{"type": "scroll", **point(run, [number]), "deltaX": 0, "deltaY": pixels}]})


def reopen(run: Run) -> None:
    run.session("DELETE", "")
    time.sleep(1)
    run.open_window()


def pick(run: Run, file: Path) -> None:
    """No tool drives the system's file dialog: the file, put in the run's home, is what the
    next one gives."""
    if not file.is_file():
        raise Refused(f"no such file: {file}")
    dialogs = DIALOGS.get(file.suffix.lower())
    if dialogs is None:
        raise Refused(f"no dialog of the application takes {file.name}")
    if "session" not in run.state:
        raise Refused("the application is not running: start it first")
    given = Path(run.state["runtime"]) / "home" / file.name
    shutil.copyfile(file, given)
    answers = {dialog: str(given) for dialog in dialogs}
    run.run_script("window.__e2e = { ...window.__e2e, ...arguments[0] };", answers)


def mounts_in(folder: Path) -> list[str]:
    listed = subprocess.run(["findmnt", "-rno", "TARGET"], capture_output=True, text=True, check=True)
    return [target for target in listed.stdout.splitlines() if target.startswith(f"{folder}/")]


def remove(runtime: Path) -> None:
    """Removes the run's home. The bus's services mount folders in it: each is unmounted
    first, and nothing is deleted through one that stays."""
    for _ in range(20):
        for mounted in mounts_in(runtime):
            subprocess.run(["fusermount3", "-u", "-z", mounted], check=False, capture_output=True)
        if not mounts_in(runtime):
            shutil.rmtree(runtime, ignore_errors=True)
        if not runtime.exists():
            return
        time.sleep(0.25)
    raise Refused(f"{runtime} is still in use: it is left there")


def stop(run: Run) -> None:
    if "session" in run.state:
        try:
            run.session("DELETE", "")
        except (Refused, OSError):
            pass  # A window already gone is what is asked.
    if "driver" in run.state:
        try:
            os.killpg(run.state["driver"], signal.SIGTERM)
        except ProcessLookupError:
            pass
    if "runtime" in run.state:
        remove(Path(run.state["runtime"]))
    run.state = {"pictures": run.state.get("pictures", 0)}
    run.save()


# The report.

def titles(text: str) -> list[str]:
    """A document's second-level headings, in order."""
    return re.findall(r"^## (.+)$", text, re.M)


def report_problems(report: str, titles: list[str], folder: Path) -> list[str]:
    """What keeps the report from being read as a whole review."""
    parts = dict(re.findall(r"^## (.+?)\n(.*?)(?=^## |\Z)", report, re.M | re.S))
    problems = []
    for title in titles:
        ending = re.search(r"^Finished: (yes|no)\b[ —:-]*(.*)$", parts.get(title, ""), re.M)
        if title not in parts:
            problems.append(f"journey missing: {title}")
        elif not ending:
            problems.append(f"journey without its `Finished: yes` or `Finished: no — why`: {title}")
        elif ending[1] == "no" and not ending[2].strip():
            problems.append(f"journey not finished, with no reason: {title}")
    for name in ("Findings", "Leads on ergonomics", "Not covered", "Cost"):
        if not parts.get(name, "").strip():
            problems.append(f"section missing or empty: {name}")
    if len(re.findall(r"^- ", parts.get("Leads on ergonomics", ""), re.M)) > 5:
        problems.append("more than five leads on ergonomics: keep the five that matter")
    for line in re.findall(r"^- .+$", parts.get("Findings", ""), re.M):
        pictures = re.findall(r"[\w./-]+\.png", line)
        if not pictures:
            problems.append(f"finding without a picture: {line}")
        problems += [f"no such picture: {p}" for p in pictures if not (folder / p).is_file()]
    return problems


def check(run: Run, report: Path) -> None:
    journeys = titles(JOURNEYS.read_text(encoding="utf-8"))
    problems = report_problems(report.read_text(encoding="utf-8"), journeys, run.folder)
    if problems:
        raise Refused("the review is not complete\n" + "\n".join(problems))


def arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("run", type=Path)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("start").add_argument("--app", type=Path, required=True)
    for name in ("build", "look", "reopen", "stop"):
        commands.add_parser(name)
    commands.add_parser("click").add_argument("where", nargs="+")
    commands.add_parser("hover").add_argument("number")
    commands.add_parser("type").add_argument("text")
    commands.add_parser("key").add_argument("name", choices=KEYS)
    for name in ("fill", "choose"):
        field = commands.add_parser(name)
        field.add_argument("number")
        field.add_argument("text")
    wheel = commands.add_parser("scroll")
    wheel.add_argument("number")
    wheel.add_argument("pixels", type=int)
    size = commands.add_parser("window")
    size.add_argument("width", type=int)
    size.add_argument("height", type=int)
    commands.add_parser("pick").add_argument("file", type=Path)
    commands.add_parser("check").add_argument("report", type=Path)
    return parser.parse_args()


def main() -> int:
    told = arguments()
    run = Run(told.run.resolve())
    actions = {
        "build": lambda: build(run.folder),
        "start": lambda: start(run, told.app),
        "look": lambda: look(run),
        "click": lambda: click(run, told.where),
        "hover": lambda: mouse(run, [told.number], []),
        "type": lambda: press_keys(run, told.text),
        "key": lambda: press_keys(run, KEYS[told.name]),
        "fill": lambda: fill(run, told.number, told.text),
        "choose": lambda: choose(run, told.number, told.text),
        "scroll": lambda: scroll(run, told.number, told.pixels),
        "window": lambda: run.resize(told.width, told.height),
        "reopen": lambda: reopen(run),
        "pick": lambda: pick(run, told.file),
        "stop": lambda: stop(run),
        "check": lambda: check(run, told.report),
    }
    try:
        print(actions[told.command]() or "done")
    except Refused as refusal:
        print(f"refused: {refusal}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    import usage_log

    usage_log.start()
    sys.exit(main())
