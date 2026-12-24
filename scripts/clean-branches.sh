#!/usr/bin/env bash
set -euo pipefail

# Deletes each local branch whose remote branch is gone. A branch checked out, here or
# in a worktree, stays: git refuses to delete it.
# Never: touches a branch that never had a remote one.

. "$(dirname "${BASH_SOURCE[0]}")/usage-log.sh"

git fetch --quiet --prune

# The upstream's state is asked as a field: a commit title can hold ": gone]" too.
git for-each-ref refs/heads \
  --format='%(if)%(worktreepath)%(then)%(else)%(refname:short) %(upstream:track)%(end)' |
  {
    failed=0
    while read -r branch track; do
      if [[ $track == "[gone]" ]]; then
        git branch -D -- "$branch" || failed=1 # the others are still deleted
      fi
    done
    exit "$failed"
  }
