#!/bin/sh
# The documentation site (website/) as the forge's docs job builds and checks it: the job "Build
# documentation" of .github/workflows/pages.yml (Documentation validation), whose artifact
# b10x-docs-site.yml deploys unchanged. Same Node major (22), same commands in the same order:
#
#   npm --prefix website ci
#   npx playwright install --only-shell chromium        (in CI with --with-deps)
#   npm --prefix website run build                      (baseUrl /weft/: WEFT_DOCS_BASE_URL unset)
#   npm --prefix website run ux                         (layout, accessibility, screen-only user,
#                                                        baseline ratchet; killed at 120 s)
#   npm --prefix website run typecheck
#
# The git dependency @beyond10x/docs-system: the forge's npm (10, bundled with Node 22) fetches git
# dependencies without a setting. npm 12 refuses them by default (EALLOWGIT); website/.npmrc sets
# allow-git=root for this project only (npm 10 ignores the key). No user or machine npm setting is
# read or changed here.
#
#   tools/docs-site.sh            install, build, ux, typecheck; exits with the first failure
#   tools/docs-site.sh --install  the install only (npm ci or its skip); the self-test
#                                 tools/test-docs-site-install.sh runs it
#   tools/docs-site.sh --changed  reads changed paths on stdin, one per line; exits 0 when one of
#                                 them is under website/ or is this script (the site must be
#                                 checked), 1 otherwise
#
# npm ci runs only when target/website/node_modules is missing or the digest of package.json,
# package-lock.json, .npmrc and the node and npm versions changed (target/website/npm-ci.sha256).
# The install lives in target/website/node_modules and website/node_modules is a link to it: a
# slot job may run on a build node, which keeps the job's target directory between jobs but
# removes every ignored path of the checkout outside it (website/node_modules among them) before
# the next job, so an install in website/ never survived and npm ci ran in every gate. Runs the
# builds and tests itself, so it runs under slot (`slot --tokens 7 --timeout 15m task docs-site`, or inside
# the gate, `slot --tokens 7 --timeout 30m sh -c '... task check'`).
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)

case "${1:-}" in
  "" | --install) ;;
  --changed)
    while IFS= read -r path; do
      case "$path" in
        website/* | tools/docs-site.sh) echo "docs site changed: $path"; exit 0 ;;
      esac
    done
    echo "docs site unchanged"
    exit 1 ;;
  *) echo "usage: tools/docs-site.sh [--install | --changed < paths]" >&2; exit 2 ;;
esac

cd "$root"
site=website
modules=target/website/node_modules
stamp=target/website/npm-ci.sha256
unset WEFT_DOCS_BASE_URL

command -v node > /dev/null 2>&1 || { echo "docs-site: node is not on PATH (node 22, as the forge)" >&2; exit 1; }
major=$(node -p 'process.versions.node.split(".")[0]')
[ "$major" = 22 ] || echo "docs-site: node $(node --version); the forge runs node 22" >&2

step() {
  name=$1
  shift
  t0=$(date +%s)
  "$@" || { rc=$?; echo "docs-site: $name failed with exit $rc after $(( $(date +%s) - t0 )) s" >&2; exit "$rc"; }
  echo "docs-site: $name $(( $(date +%s) - t0 )) s"
}

start=$(date +%s)
mkdir -p target/website
want=$( { cat "$site/package.json" "$site/package-lock.json" "$site/.npmrc"; node --version; npm --version; } | sha256sum | cut -d' ' -f1)
have=$(cat "$stamp" 2> /dev/null || true)
# website/node_modules is only the link to the install; a directory there is an install of the
# layout before (or of a run of npm by hand) and is replaced.
if [ -L "$site/node_modules" ]; then rm -f "$site/node_modules"; else rm -rf "$site/node_modules"; fi
if [ ! -d "$modules" ] || [ "$want" != "$have" ]; then
  rm -f "$stamp"
  rm -rf "$modules"
  step "npm ci" npm --prefix "$site" ci --no-audit --no-fund
  mv "$site/node_modules" "$modules"
  echo "$want" > "$stamp"
else
  echo "docs-site: npm ci skipped, $modules matches $stamp"
fi
ln -s ../"$modules" "$site/node_modules"
[ "${1:-}" = --install ] && exit 0
if [ "${CI:-}" = true ]; then
  step "playwright install" sh -c "cd '$site' && npx playwright install --with-deps --only-shell chromium"
else
  step "playwright install" sh -c "cd '$site' && npx playwright install --only-shell chromium"
fi
step build npm --prefix "$site" run build
# The ux run serves the build on UX_PORT (default 4327) and its theme adversary on UX_PORT + 71. A
# forge runner runs one job; a build node of the pool runs several, and a second tree's run on the
# fixed port fails at once ("is already used"). So the run takes a free pair, unless UX_PORT is set.
if [ -z "${UX_PORT:-}" ]; then
  UX_PORT=$(node -e '
    const net = require("node:net");
    const free = (p) => new Promise((ok) => {
      const s = net.createServer();
      s.once("error", () => ok(false));
      s.listen(p, "127.0.0.1", () => s.close(() => ok(true)));
    });
    (async () => {
      for (let i = 0; i < 50; i++) {
        const p = 20000 + Math.floor(Math.random() * 20000);
        if ((await free(p)) && (await free(p + 71))) { console.log(p); return; }
      }
      process.exit(1);
    })();') || { echo "docs-site: no free port pair for the ux run" >&2; exit 1; }
  export UX_PORT
fi
echo "docs-site: ux serves on 127.0.0.1:$UX_PORT"
# Workers of the ux run (website/playwright.config.ts). The forge's runner keeps the config's 2. A
# build node of the pool shares its CPUs with every other job and holds no job to its slot count:
# measured 2026-11-29 on a node at load 47 of 32 CPUs, 2 workers took 96 to 104 s against the run's
# 105 s limit (with --tokens 1 and 4 alike), 4 took 67 to 73 s, 6 took 51 to 52 s. The gate holds
# one slot per worker and one for the build, the server and the browser: slot --tokens 7
# (AGENTS.md; tools/check.d/46-docs-site-tokens.sh holds the two numbers together).
if [ "${CI:-}" != true ]; then
  : "${UX_WORKERS:=6}"
  export UX_WORKERS
fi
echo "docs-site: ux runs ${UX_WORKERS:-2} workers"
step ux npm --prefix "$site" run ux
step typecheck npm --prefix "$site" run typecheck
echo "docs-site: total $(( $(date +%s) - start )) s"
