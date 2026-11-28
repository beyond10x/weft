#!/bin/sh
# Both sides of tools/docs-site.sh --changed, the filter of the gate's docs step
# (tools/check.d/45-docs-site.sh): a change under website/ or to tools/docs-site.sh checks the site,
# any other change does not.
here=$(dirname "$0")
fail=0
cases=0
expect() {
  want=$1
  shift
  cases=$((cases + 1))
  printf '%s\n' "$@" | "$here/docs-site.sh" --changed > /dev/null
  got=$?
  if [ "$got" != "$want" ]; then echo "FAIL: want $want got $got for: $*"; fail=1; fi
}
expect 0 website/docs/getting-started.md
expect 0 README.md website/.npmrc
expect 0 website/ux/baseline.json
expect 0 tools/docs-site.sh
expect 0 ess/5-runtime/nodes.yaml website/package-lock.json Taskfile.yml
expect 1 README.md
expect 1 product/console/e2e/pages.spec.ts
expect 1 docs/website/notes.md
expect 1 tools/docs-site.shx
expect 1 web/site.md xwebsite/index.md
expect 1 ""
"$here/docs-site.sh" --bogus < /dev/null > /dev/null 2>&1
rc=$?
cases=$((cases + 1))
[ "$rc" = 2 ] || { echo "FAIL: want 2 got $rc for an unknown flag"; fail=1; }
[ "$fail" = 0 ] && echo "docs-site paths: $cases cases pass"
exit "$fail"
