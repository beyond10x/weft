---
format: aep.planning-md/3
id: story:claude-provider-via-cli
kind: story
status: implemented
title: The claude provider calls a model through the Claude Code CLI; opus, sonnet and haiku; members from a local file
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:provider-members-in-pool
scope:
- confidence: cited
  path: .gitignore
- confidence: cited
  path: deploy/local/
- confidence: cited
  path: docs/
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: tools/check.d/
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/
revision: 12
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T14:54:54Z", actor: "human:operator", revision: 10}
- {from: "proposed", to: "active", at: "2026-11-29T14:54:54Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T16:26:59Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The local weft's claude members hold Claude subscription setup-tokens. The gateway sends them to
the Messages API over HTTP, and the provider answers every call 429 rate_limit_error (both members,
2026-11-29, with most of the window left). The owner said (2026-11-29, typed in the coordinating
session): these keys are to be used through the Claude Code CLI, not by direct HTTP to the API.

## Outcome

1. The claude provider calls a model by running the Claude Code CLI headless (`claude -p`) with the
   member's token in the CLI's own token variable, the prompt on standard input, a model flag, JSON
   output, no tools, no session persistence, no MCP servers and no user settings, in an empty
   working directory of its own; it reads the answer text and the input and output tokens from the
   JSON. No system prompt of weft's own is added.
2. A CLI that exits non-zero or reports an error maps to the gateway's existing answers: a refused
   credential to Rejected, a limit to Limited (RecordLimit and one retry), anything else to
   provider_failed, with the error kind logged and never the token or the output.
3. The claude provider's models are claude-opus-5-5, claude-sonnet-5-5 and claude-haiku-5-5; a
   member lists the models it serves, and /models lists each.
4. The member list (secret name per account, models, cap) is read from a local file that is not
   committed, so account names stay out of the repository; the committed providers file keeps an
   example.

## Scope

`product/cloud/crates/weft-testkit/`, `product/cloud/crates/weft-platform/src/providers/`,
`tools/local-weft.sh`, `tools/check.d/`, `deploy/local/`, `docs/`, `website/docs/`, `.gitignore`.

## Acceptance

1. A test runs the gateway with a stand-in `claude` program on PATH that records its arguments,
   environment variable names and standard input, and answers the CLI's JSON; the gateway answers
   200 with that text and those token counts, and the stand-in saw the member's token variable and
   the model flag and no tool.
2. A stand-in that reports a rate limit makes the gateway record the limit and retry on another
   member; one that reports an invalid token makes the member Rejected.
3. /models lists the three claude models for a member that serves them.
4. tools/local-weft.sh reads members from the local file when present, else the committed example.
5. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
