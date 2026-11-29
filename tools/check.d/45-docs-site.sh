#!/bin/sh
# Check hook: the documentation site as the forge's docs job builds and checks it
# (tools/docs-site.sh: npm ci, build, the ux run with its baseline ratchet, typecheck), when the
# change touches website/ or tools/docs-site.sh (tools/docs-site.sh --changed). The change is every
# path that differs from the base, committed or not, and every untracked path that is not ignored.
# The base is PLANNING_ONLY_BASE (a revision), else the merge base of HEAD with origin/main; a base
# that cannot be read runs the site. In GitHub Actions it does nothing: the job "Build
# documentation" of .github/workflows/pages.yml runs the same commands on every pull request that
# touches website/. Budget: the step ends within 120 s; it prints each part and its total
# (npm ci runs only when its inputs changed, the ux run is killed at 120 s).
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
if [ "${GITHUB_ACTIONS:-}" = true ]; then
  echo "45-docs-site: skipped in GitHub Actions, where pages.yml builds and checks the site"
  exit 0
fi
base=${PLANNING_ONLY_BASE:-}
[ -n "$base" ] || base=$(git merge-base HEAD origin/main 2> /dev/null) || base=
if [ -z "$base" ] || ! git rev-parse -q --verify "$base^{commit}" > /dev/null 2>&1; then
  echo "45-docs-site: no base revision to compare with, so the site is checked"
  exec tools/docs-site.sh
fi
if { git diff --name-only "$base" --; git ls-files --others --exclude-standard; } | tools/docs-site.sh --changed; then
  exec tools/docs-site.sh
fi
echo "45-docs-site: skipped, nothing under website/ changed since $base"
