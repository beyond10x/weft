---
format: aep.planning-md/3
id: story:control-host-serves-docs-site
kind: story
status: implemented
title: A deployed control host serves the whole documentation site under /docs
relations:
- decomposes: epic:docs-fidelity
- serves: vision:weft
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: product/cloud/crates/weft-bin/src/
- confidence: cited
  path: product/cloud/crates/weft-bin/tests/
- confidence: cited
  path: website/docusaurus.config.ts
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T21:21:05Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T21:21:05Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T22:04:45Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The control host answers `/docs` with the markdown of its two generated API documents
(`product/cloud/crates/weft-bin/src/contract.rs`: `/docs`, `/docs/weft-api`, `/docs/weft-control`).
The documentation site (`website/`, published at https://beyond10x.github.io/weft/) is not served
by a deployed weft. The owner asked (2026-11-28) that `/docs` on a deployed weft holds all of it.

## Outcome

1. The control host serves the built documentation site under `/docs/` from a directory named in
   its configuration (`--docs-dir`): `index.html`, the pages, assets and search, with content types
   by extension; a path that leaves the directory is answered 404.
2. The site is built for that base path (`baseUrl` `/docs/` in a build for the control host, beside
   the GitHub Pages build at `/weft/`), and the build lands in a directory the release packaging can
   ship.
3. The API documents stay reachable: `/docs/weft-api` and `/docs/weft-control` (markdown) and the
   OpenAPI routes keep their answers; the site links to them.
4. Without `--docs-dir` the host answers `/docs` as today.

## Scope

`product/cloud/crates/weft-bin/src/` (contract.rs, the configuration, a static file answer),
`product/cloud/crates/weft-bin/tests/`, `website/docusaurus.config.ts`, `Taskfile.yml`.

## Acceptance

1. A weft-bin test starts a control host with `--docs-dir` on a fixture site of three files and
   reads `/docs/` (HTML), a page, an asset with its content type, `/docs/weft-api` (markdown) and a
   404 for `/docs/../Cargo.toml`.
2. A test starts the host without `--docs-dir` and reads `/docs` as today.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
