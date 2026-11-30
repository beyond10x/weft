# Further gate steps

`task check` runs every executable file of this directory in name order (`tools/run-hooks.sh`)
after the tests (task `test`) and the gate self-test (task `gate-budget`); the first that fails
fails the gate. The CI Gate job reaches them through `task check`. Examples: the self-test of the
generated-code cache, the conformance run.

Contract of a hook:

- Runs from the repository root, without arguments, locally under `slot task check` and in CI.
- A check that builds or tests stays inside the pool job of `slot task check`; it ends within the
  gate's budget (`~/beyond10x/AGENTS.md` "Tests stay fast"). It makes no model call and no call to
  a real API.
- A hook cannot claim more slots: a `slot` call inside the gate's job runs on that job's slots.
  A hook that runs more than one worker names its slots in the gate's documented command
  (`45-docs-site.sh`: `slot --tokens 7`, `AGENTS.md`, held by `46-docs-site-tokens.sh`).
- It may download or install what it needs; it writes its files under `target/` and is idempotent.
- Regeneration from sources is not a check: it goes in `tools/slow.d/`.
- POSIX sh or a Rust binary; no Python.
