#!/usr/bin/env python3
"""prune-caches.py — keeps the newest generation of each Actions cache of `main` (#1065).

  prune-caches.py [--dry-run]

A cache is never written over: each lockfile or toolchain change saves a new generation
beside the last, and GitHub's default limit is 10 GB for the repository. A generation's
key ends with its hashes (`v0-rust-backend-Linux-x64-55590f80-4f2578e0`,
`node-cache-Linux-x64-npm-0e57…`): what precedes them names the cache. The generation
saved last is kept, the others are deleted. A cache whose key ends with no hash, or of
another ref than `main`, is left alone.

Run once a day by cache-prune.yml; `GH_REPO` names the repository. Prints each
cache deleted, then the total kept. Exit codes: 0 done; 1 GitHub refused a call; 2 usage error.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys

MAIN = "refs/heads/main"
HASHES = re.compile(r"(-[0-9a-f]{8,})+$")


def superseded(caches: list[dict]) -> list[dict]:
    """The caches of `main` a later one of the same name replaces, as GitHub lists them."""
    newest: dict[str, dict] = {}
    old = []
    for cache in sorted(caches, key=lambda c: c["created_at"], reverse=True):
        if cache["ref"] != MAIN or not HASHES.search(cache["key"]):
            continue
        name = HASHES.sub("", cache["key"])
        if name in newest:
            old.append(cache)
        else:
            newest[name] = cache
    return old


def gh(*args: str) -> str:
    return subprocess.run(["gh", "api", *args], check=True, capture_output=True, text=True, encoding="utf-8").stdout


def main() -> int:
    parser = argparse.ArgumentParser(description="Keep the newest generation of each Actions cache of main.")
    parser.add_argument("--dry-run", action="store_true", help="print what would be deleted, delete nothing")
    args = parser.parse_args()
    try:
        pages = json.loads(gh("--paginate", "--slurp", "repos/{owner}/{repo}/actions/caches?per_page=100"))
        caches = [cache for page in pages for cache in page["actions_caches"]]
        old = superseded(caches)
        for cache in old:
            if not args.dry_run:
                gh("--method", "DELETE", f"repos/{{owner}}/{{repo}}/actions/caches/{cache['id']}")
            print(f"{'would delete' if args.dry_run else 'deleted'} {cache['key']}")
    except subprocess.CalledProcessError as error:
        print(f"GitHub refused: {error.stderr.strip()}", file=sys.stderr)
        return 1
    gone = {cache["id"] for cache in old}
    kept = sum(cache["size_in_bytes"] for cache in caches if cache["id"] not in gone)
    print(f"kept {len(caches) - len(old)} caches, {kept / 1e9:.1f} GB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
