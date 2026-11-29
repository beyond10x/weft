---
format: aep.planning-md/3
id: story:docs-site-step-budget
kind: story
status: implemented
title: The docs-site step of the local gate ends within 120 s and runs npm ci only when its inputs change
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: tools/check.d/45-docs-site.sh
- confidence: cited
  path: tools/docs-site.sh
- confidence: cited
  path: website/playwright.config.ts
- confidence: cited
  path: website/ux/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T23:42:57Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T23:42:57Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T00:56:43Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The docs-site step of the local gate (`tools/check.d/45-docs-site.sh` -> `tools/docs-site.sh`) ran
113 s, 95 s and 123 s in three gates of 2026-11-28 (integration batches 17, 18, 19); 123 s is over
the 120 s step budget. Each run did `npm ci` (21 s, 21 s, 26 s) although package.json, the
lockfile and .npmrc did not change: the gate runs as a plain `slot` job, which may run on a build
node, and after the job neither `website/node_modules` nor `target/website/npm-ci.sha256` is in the
checkout, so the skip in docs-site.sh never applies. The ux run took 80 s, 65 s and 83 s for 116
tests.

## Outcome

1. The docs-site step ends within 120 s in the local gate as the gate runs it (a plain `slot` job),
   and prints its parts.
2. `npm ci` runs only when its inputs changed, also when the job runs on a build node: the install
   or the stamp lives where a job keeps state between runs (the job's target directory), or the
   step is otherwise made to keep it.
3. The ux run stays under its share of the budget: its worker count and the slowest tests are
   printed, and no ux test exceeds 60 s.

## Scope

`tools/docs-site.sh`, `tools/check.d/45-docs-site.sh`, `website/playwright.config.ts`,
`website/ux/`.

## Acceptance

1. Two gates in a row as `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'`
   with a website/ change: the second prints `npm ci skipped`, and both docs-site totals are under
   120 s.
2. A changed `website/package-lock.json` runs `npm ci` again.
