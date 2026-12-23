"""When scripts/scoped-checks.sh runs the licence check — run with `just test-scripts`.

It runs in a scratch repository, every check it calls replaced by a stub that logs its name.
"""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REAL = ("scoped-checks.sh", "usage-log.sh", "usage_log.py", "changed-scope.sh")
STUBS = ("licence-check.py", "arch-check.py", "check.py", "rule-homes.py")
STUB = 'import os, sys; open(os.environ["CALLS"], "a", encoding="utf-8").write(sys.argv[0].split("/")[-1] + "\\n")\n'


class LicenceOnLockfile(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        self.calls = self.repo / "calls.log"
        scripts = self.repo / "scripts"
        scripts.mkdir()
        for name in REAL:
            shutil.copy(ROOT / "scripts" / name, scripts / name)
        for name in STUBS:
            (scripts / name).write_text(STUB, encoding="utf-8")
        (scripts / "core-without-tauri.sh").write_text("", encoding="utf-8")
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env.update(CALLS=str(self.calls), USAGE_LOG="off", NO_COLOR="1")
        subprocess.run(["git", "init", "-q"], cwd=self.repo, env=self.env, check=True)

    def checks(self, changed):
        self.calls.write_text("", encoding="utf-8")
        subprocess.run(
            ["bash", "scripts/scoped-checks.sh"],
            cwd=self.repo, env=self.env, input=changed + "\n", text=True, check=True, capture_output=True,
        )
        return self.calls.read_text(encoding="utf-8").split()

    def test_a_lockfile_or_the_list_runs_the_licence_check(self):
        for path in ("package-lock.json", "src-tauri/Cargo.lock", "licence-allowlist.json"):
            with self.subTest(path=path):
                self.assertIn("licence-check.py", self.checks(path))

    def test_another_file_does_not(self):
        self.assertNotIn("licence-check.py", self.checks("src/App.tsx"))


if __name__ == "__main__":
    unittest.main()
