---
format: aep.planning-md/3
id: story:local-gate-builds-docs-site
kind: story
status: implemented
title: The local gate builds the documentation site and runs its checks the way the forge does
relations:
- decomposes: epic:docs-fidelity
- serves: vision:weft
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: tools/
- confidence: cited
  path: website/package.json
- confidence: cited
  path: website/ux/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T22:00:24Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T22:00:25Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T23:21:49Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

weft#45 (first head 595c65e) went red in the forge's Documentation validation (the phone-width
reader scenario ess-version) after a green local gate. The local gate does not build the
documentation site: on this machine `npm ci` in `website/` refuses the git dependency
`@beyond10x/docs-system` (EALLOWGIT), so the layout, accessibility and screen-only checks of
`website/ux/` run only in the forge. This breaks "the local gate equals the forge". Accepted as a
story by the operator.

## Outcome

1. The way the forge's docs job installs and builds the site (the shared workflow
   `beyond10x/website/.github/workflows/project-site.yml` at the pinned revision: how it fetches the
   git dependency, its Node version, its build and check commands) is written in this repository
   and used by the local gate, through a task or script of its own; nothing changes the machine-wide
   npm configuration.
2. The local gate builds the site and runs the same docs checks as the forge (the ux scenarios with
   their baseline ratchet), within the test budget of the gate, or as a docs step named in the gate
   that runs when `website/` changed.
3. A docs change that fails the forge's check fails the local gate the same way.

## Scope

`Taskfile.yml`, `tools/`, `website/package.json`, `website/.npmrc` (repository-level only),
`website/ux/`.

## Acceptance

1. With the getting-started intro of 595c65e restored on a scratch branch, the local docs step fails
   in scenario ess-version at 390x844; with the current intro it passes.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0 and runs
   the docs step when `website/` changed.
3. No change to the user's or machine's npm configuration (`npm config get allow-git` reads the
   same before and after).
