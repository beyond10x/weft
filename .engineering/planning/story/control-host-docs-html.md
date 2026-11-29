---
format: aep.planning-md/3
id: story:control-host-docs-html
kind: story
status: implemented
title: The control host's /docs renders HTML in a browser and keeps Markdown for tools
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/
- confidence: cited
  path: website/docs/run/control-host-and-node.md
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T04:05:38Z", actor: "human:operator", revision: 4}
- {from: "proposed", to: "active", at: "2026-11-29T04:05:38Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T05:00:22Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner opened the control host's `/docs` in a browser on 2026-11-29 (relayed by cloudspec) and
saw raw text. `/docs` answers the generated Markdown of the specification with `Content-Type:
application/json`, so a browser shows it as raw text. Its relative links (`../index.md`) resolve to
nothing.

## Outcome

1. `GET /docs`, `/docs/weft-api` and `/docs/weft-control` answer HTML when the request accepts
   `text/html`. The HTML is rendered from the same Markdown, and each relative link resolves to
   another docs route of the control host.
2. Without `text/html` in Accept, or with `Accept: text/markdown`, the same routes answer the
   Markdown with `Content-Type: text/markdown; charset=utf-8`.
3. The HTML page loads no script and no style from outside the control host.

## Scope

`product/cloud/crates/weft-bin/`, `website/docs/run/control-host-and-node.md`.

## Acceptance

1. A test requests `/docs` with `Accept: text/html` and reads `Content-Type: text/html`, an `<h1>`,
   and a link that answers 200 when followed.
2. A test requests `/docs` with `Accept: text/markdown` and reads `text/markdown` and the Markdown
   body.
3. The gate `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
