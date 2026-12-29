#!/usr/bin/env bash
# Says "already=yes" when the merge at HEAD holds exactly the files that passed
# the Test workflow on its pull request. Anything unclear is a no.
set -euo pipefail
cd "$(dirname "$0")/.."
no() { echo "$1" >&2; echo "already=no"; exit 0; }

git rev-parse -q --verify "HEAD^2" >/dev/null || no "not a merge"
# The pull request had all of main in it, so its files are the merged files.
[ "$(git rev-parse "HEAD^{tree}")" = "$(git rev-parse "HEAD^2^{tree}")" ] || no "main had moved on"
git diff --quiet "HEAD^1" HEAD -- Cargo.lock Cargo.toml smriti/Cargo.toml ui/package-lock.json .github/workflows/test.yml \
  || no "what is cached has changed"
# New branches start from what main has cached. GitHub drops it after a week
# without use, and only a whole run on main puts it back.
for job in app browser; do
  kept="$(gh api "repos/$GITHUB_REPOSITORY/actions/caches?ref=refs/heads/main&key=v0-rust-$job-" --jq .total_count)" \
    || no "couldn't ask GitHub"
  [ "$kept" -gt 0 ] || no "nothing is cached for $job"
done
passed="$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/test.yml/runs?event=pull_request&status=success&head_sha=$(git rev-parse "HEAD^2")" \
  --jq .total_count)" || no "couldn't ask GitHub"
[ "$passed" -gt 0 ] || no "the pull request has no passed test"
echo "tested on the pull request, as $(git rev-parse --short "HEAD^2")" >&2
echo "already=yes"
