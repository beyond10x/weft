#!/bin/sh
# The fast loop of the UI iteration loop on both consoles (task console-ux, part of task check):
# the type check of the harness, one build into target/console/dist, then the Playwright run of
# ux/ (layout contract, screen-only user, baseline ratchet). Budget: each test 60 s (Playwright
# timeout); the ux step (the Playwright run) is killed at 120 s. npm ci runs only when
# package-lock.json changed (the stamp tools/check.d/40-console.sh keeps); in CI the browser is
# installed first.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
console=$root/product/console
stamp=$root/target/console/npm-ci.sha256
cd "$root"

command -v node > /dev/null 2>&1 || { echo "console-ux: node is not on PATH (node 22 or later)" >&2; exit 1; }
mkdir -p target/console
want=$(sha256sum "$console/package-lock.json" | cut -d' ' -f1)
have=$(cat "$stamp" 2> /dev/null || true)
if [ ! -d "$console/node_modules" ] || [ "$want" != "$have" ]; then
  npm --prefix "$console" ci --no-audit --no-fund
  echo "$want" > "$stamp"
fi
if [ "${CI:-}" = true ]; then
  (cd "$console" && npx playwright install --with-deps --only-shell chromium)
else
  (cd "$console" && npx playwright install --only-shell chromium)
fi

cd "$console"
npm run --silent ux:typecheck
npm run --silent build > /dev/null
start=$(date +%s)
npm run --silent ux || {
  rc=$?
  [ "$rc" = 124 ] && echo "console-ux: the ux step ran over 120 s" >&2
  exit "$rc"
}
echo "console-ux: ux step $(( $(date +%s) - start )) s"
