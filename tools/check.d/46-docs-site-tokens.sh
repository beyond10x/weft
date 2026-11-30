#!/bin/sh
# Check hook: the slots a gate names for the docs site match the workers its ux run starts. Outside
# CI tools/docs-site.sh runs the ux run with UX_WORKERS workers (website/playwright.config.ts reads
# it; the forge's job keeps the config's 2). A slot call inside a running slot job claims no slot
# of its own (it runs on the outer job's slots, SLOT_JOB unchanged), so the step cannot claim them
# itself: the documented commands carry --tokens <workers + 1> (one per worker, one for the build,
# the server and the browser). Fails when a documented --tokens differs, when AGENTS.md or the
# docs-site task names none, or when the config does not read UX_WORKERS. Files only, no network.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
fail=0
workers=$(sed -n 's/.*UX_WORKERS:=\([0-9][0-9]*\).*/\1/p' tools/docs-site.sh)
case "$workers" in
  '' | *[!0-9]*) echo "46-docs-site-tokens: tools/docs-site.sh sets no single default UX_WORKERS (: \"\${UX_WORKERS:=N}\")" >&2; exit 1 ;;
esac
tokens=$((workers + 1))
grep -q 'process.env.UX_WORKERS' website/playwright.config.ts || { echo "46-docs-site-tokens: website/playwright.config.ts does not read UX_WORKERS" >&2; fail=1; }
for f in AGENTS.md Taskfile.yml tools/docs-site.sh tools/check.d/README.md docs/implementation.md; do
  for k in $(grep -o 'slot --tokens [0-9]*' "$f" | sed 's/.* //'); do
    [ "$k" = "$tokens" ] || { echo "46-docs-site-tokens: $f names slot --tokens $k; the docs site's ux run uses $workers workers, so $tokens" >&2; fail=1; }
  done
done
grep -q "slot --tokens $tokens --timeout 30m sh -c 'export TEST_STEP_THREADS=$workers;" AGENTS.md || { echo "46-docs-site-tokens: AGENTS.md names no gate command slot --tokens $tokens --timeout 30m sh -c 'export TEST_STEP_THREADS=$workers; ...' (the test step's width is the ux run's workers, within the slots the gate holds)" >&2; fail=1; }
grep -q "slot --tokens $tokens --timeout 15m task docs-site" Taskfile.yml || { echo "46-docs-site-tokens: the docs-site task of Taskfile.yml names no slot --tokens $tokens --timeout 15m task docs-site" >&2; fail=1; }
[ "$fail" = 0 ] && echo "46-docs-site-tokens: ok, $workers ux workers, documented --tokens $tokens"
exit "$fail"
