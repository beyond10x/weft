---
format: aep.planning-md/3
id: story:docs-cloudspec-submission-current
kind: story
status: implemented
title: The cloudspec submission page describes the goldens at 84663ec and architecture/2
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: website/docs/run/cloudspec-submission.md
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T01:05:31Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-29T01:05:32Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T01:31:11Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

`website/docs/run/cloudspec-submission.md` describes the goldens at cloudspec a76f807 and the format
`cloudspec-architecture/1` (lines 26, 36, 88, 98-107). Since then the goldens moved to 0319367,
5aa070f, 08fb5d0 and 84663ec (`cloudspec-architecture/2`, parts by kind only), and the counts of
the table changed: snippet 4 mapped / 0 with loss / 0 refused; workstation 4/0/34; host-daemon
32/2/7; process 46/2/0; workload-config 5/0/15.

## Outcome

1. The page names `cloudspec-architecture/2`, the goldens' commit 84663ec, and each golden's
   current counts and what weft does with it, read from `tests/fixtures/cloudspec/` and the golden
   tests; parts are told by `kind`.
2. Statements of what is refused or not served match the current coverage (the stop rule, the
   `port_not_served` entries, kill main refused).

## Scope

`website/docs/run/cloudspec-submission.md`.

## Acceptance

1. Every count, commit and format on the page equals the goldens on the branch.
2. `task docs-check` and `task docs-site` exit 0.
