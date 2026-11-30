# weft: rules for agent sessions in this repository

These add to `~/beyond10x/AGENTS.md` and do not loosen it.

## What this repository is

weft is a compute cloud a team deploys itself: a control plane and worker nodes that run confined
workloads (code, images, boxes, models, Compose files, Helm charts, ESS systems, Loom agents) with claims on GPUs, disks,
network and secrets, for tenants and their nested accounts. The design is
[`docs/domain-sketch.md`](docs/domain-sketch.md). It is specification first: no code exists, and
none is written before the specification of what it implements.

## Layout

- `product/<product>/crates/<crate>`: the Rust crates of the root workspace. `product/cloud/` is
  weft's cloud (its operator CLI included); a consumer app, such as the user's management CLI,
  gets `product/<app>/`.
- `product/console/`: the two web consoles. `ui/operator.ui.yaml` (actor ClusterOperator) and
  `ui/account.ui.yaml` (Deployer, AccountAdmin) are ESS UI documents (`ess-ui/1`), with fixtures
  in `ui/fixtures/<app>/` and the host components each app registers in `ui/<app>.hosts`. The
  renderer is weft's own (React, TypeScript, Vite; not ESS's renderer): `build/` parses the
  documents, fixtures and compiled model at build time, `src/renderer/` maps node kinds to
  components, `src/ui/` is the component library, `src/hosts/` the host slot components.
  `tools/check.d/40-console.sh` in `task check` runs `ess ui check --model ess --hosts` on both,
  the type check, the unit tests (`test/`), one build (into the repository's target directory) and Playwright
  (`e2e/`: every page loads, no axe violation, no overflow at 390 px); node work runs with
  `slot --here` (a remote slot node does not sync `node_modules` back). Where ess-ui/1 cannot
  express something, a host slot names it with a `reason`; do not work around it inside a
  document. Page: `website/docs/run/consoles.md`.
- `product/console/ux/`: the fast loop of the UI iteration loop on both consoles, run by `task
  console-ux` (`product/console/ux/run.sh`, the last step of `task check`; config
  `product/console/playwright.ux.config.ts`). `adapter.ts` is the only file that knows the consoles
  (pages from `ui/*.ui.yaml`, detail ids from the fixtures, viewports, themes, the always-visible
  elements, the screen-only user's tasks); a self-test fails when another file of the harness
  imports from the console. L2 (`layout.spec.ts`): every page at 1280x720 and 390x844, light and
  dark: no horizontal page scroll, nothing past its box, text cut off only with its full value in a
  title, a table that scrolls sideways shows a cue and takes a Tab stop, the app header, the
  navigation (or its drawer button) and the account menu fully in view and not covered, axe-core
  (WCAG 2.2 AA tags) with no serious or critical violation; 1440x900 and 768x1024 are recorded, not
  gated. L3 (`tasks.spec.ts`, `bot.ts`): a deterministic user that clicks only controls in view and
  not covered, found by role and name. The ratchet (`ratchet.ts`) holds
  `product/console/ux/baseline.json`: a worse value, an improvement not written in (`node
  ux/ratchet.ts update` after a full run), a missing value, or a value worse than the baseline on
  the main branch of origin without a `decision` id fails. The run writes its output under
  target/console/ux. Each test ends within 60 s, the run within 120 s; a new page or task adds its
  baseline values in the same change. The browser of the ux run and of `product/console/e2e/` sees only the fonts
  committed in `product/console/ux/fonts/` (DejaVu Sans and DejaVu Sans Mono 2.37, the forge
  runner's fallback for the consoles' stacks): `product/console/ux/fonts.ts` writes a fontconfig
  file under target/console that the Playwright configs pass as `FONTCONFIG_FILE`, and a self-test
  fails when a family resolves to any other font. Text widths are then the same on every machine; a
  host font (Inter on a machine that has it installed; the forge has not) no longer hides an
  overflow the forge finds.
- `target/generated/`: the code ESS synthesizes from `ess/`, not committed; `tools/synth.sh`
  writes `target/generated/`, cached by the digest of its sources. Crates use it through path dependencies, so a cargo
  command in the root workspace fails with "failed to read
  `.../target/generated/crates/<crate>/Cargo.toml`" until `tools/synth.sh` has run once;
  `task test` runs it first. A slot build node never receives the build directory (cargo build directories are
  not synced), so a node job that runs cargo runs the hook in the same job:
  `slot sh -c 'tools/test-setup.d/10-generated.sh && cargo …'`, or a `task` target that runs it.
  Read a job's exit code from slot itself: a `| tail` or `; echo` after it reports its own code.
- `ess/`: the ESS domain model. `system.yaml`, `ess-inputs.yaml`, `components.yaml`,
  `<layer>/<name>.yaml` (one bounded context per file, one directory per layer, `docs/layers.md`).
  Every file under `ess/cloud/` is vendored (§ Vendored blocks): all of it is one layer below
  layer 0, and only `task vendor-update` changes it. A file of weft's own names only its own
  layer, a lower one or the vendored layer; a vendored file names no file of weft's own. A domain
  may be split over a vendored file and one of weft's own (`weft.workloads`); the layer check
  takes each file's part of the domain on its own. Between domains a file declares the relation
  (`references`), from the integration pass on (2026-11-26).
- `protocols/node-channel.yaml`: session between `weft-control` and the node agent (`weft-agent`), `ess-protospec/1`.
- `protocols/exec-channel.yaml`: exec, attach, logs and port forward into an instance,
  `ess-protospec/1`.
- `tools/check-domain.sh <name>`: validates one domain with `weft.shared`, the vendored files,
  the actors' grants of their commands and the conversions of `ess/components.yaml`; fails for a
  domain with relations to another domain of weft's own files (use check-overlay).
- `tools/check-overlay.sh`: validates the whole system from a frozen snapshot with only named
  files from the working tree, for parallel edits (`--freeze` takes the snapshot, the vendored
  files with it); refuses a vendored path (under `ess/cloud/`).
- `tools/check-layers.sh [--graph]`: fails on a reference to a higher layer, and on a vendored
  file that refers to a file of weft's own (`task layers`).
- `tools/gen-domain-map.sh [--block]`: the domain map of `ess/` (layers, domains, references) as a Mermaid block; `tools/check.d/30-domain-map.sh` in `task check` fails when the block between the `domain-map` markers of `website/docs/specification/layers.md` differs from it; `tools/check.d/31-domain-map-selftest.sh` runs `tools/test-domain-map.sh` (every awk found, bad markers, checks 2 and 3 on fixture trees, the layer rule of `tools/check-layers.sh` on probe files).
- `tools/check-stamped-time.sh [--inventory | --negative]`: fails when a command with a
  `weft.shared.StampedAt` input is granted outside `tools/stamped-time-actors` (`task stamped-time`).
- `tools/check-spec-diff.sh [--acknowledge | --negative]`: classifies the change of `ess/` since
  the newest release tag (`ess verify diff --fail-on breaking-or-unknown`) and fails on a breaking
  or unknown change that the acknowledgements file does not name; `--acknowledge` writes
  `quality/spec-diff-acknowledgements.json` (and removes it when there is nothing to
  acknowledge). A change to `ess/` makes that file stale: review the change, then acknowledge
  again. Run by
  `tools/check.d/50-spec-diff` in `task check` (hardening pass 3).
- The simulator is `cloudspec-sim`, a crate of cloudspec
  ([crates/cloudspec-sim](https://github.com/beyond10x/cloudspec/tree/2ed72c2866bbd165da2de75250b2bfcb340a96ae/crates/cloudspec-sim));
  it was weft-sim in this repository until 2026-11-28, and cloudspec tests it. `task sim-install`
  installs it at the revision `CLOUDSPEC_REV` of `Taskfile.yml` (the one place of the pin) under
  target/cloudspec-sim; the `sim-*` tasks depend on it and pass `--spec ess` (its default is
  `blocks`). It fetches from GitHub, so `task check` never runs it. weft keeps its inputs:
  `sim/experiments/` (format `weft-sim-experiment/1`, which cloudspec-sim reads) and
  `sim/relations/`.
- `tools/sim-relations.sh [spec dir]` (`task sim-relations`): the metamorphic relations of
  hardening pass 3, `cloudspec-sim relate` from the full setup; steps in `sim/relations/`.
  Measures, so it runs without `slot`.
- `tools/kpis.sh` (`task kpis`): prints the KPIs of `design:quality-kpis` measured on this
  machine, one line each with its value, unit and command, from the hooks of `tools/kpis.d/`
  (contract in its `README.md`). Measures, so it runs without `slot`; its hooks put the prefix on
  the builds and tests inside them. Never part of `task check` (test
  `ratchet::check_runs_no_kpi_hook`).
- `quality/ratchet.yaml`: the KPIs as a `ratchet/1` plan, with assessor declarations in
  `quality/assessors/` and accepted values in `ratchet/references/<requirement>.json`
  (`ratchet-reference/1`, written by hand until `ratchet reference adopt` runs). The test
  `ratchet::the_ratchet_file_is_consistent` in `task test` holds the three together; a new KPI
  adds a measurement, its requirement, its record when it is a ratchet, and a test of its own in
  `product/cloud/crates/weft-testkit/tests/ratchet/mod.rs`.
- `tools/synth-domain.sh [--snapshot] <name> [paths]`: synthesizes the conformance suite of one
  domain on the subset of domains it needs (about 80 s; the whole system takes 451 s) and runs it
  against the interpreted target. Every `ess` call of the script goes through `slot`, synthesis with `--jobs 2`, one run at a time
  (2026-11-26: a synthesis held 22 GB and the host ran out of memory). Start each run under
  `systemd-run --user --scope -p MemoryMax=12G timeout 900 tools/synth-domain.sh <name>`, one at a
  time (2026-11-29: a run of the scheduling subset on ess 0.99.19 held 7.3 GB after 58 minutes
  and the host fell to 2 GB available, which stopped another repository's gate). The scope bounds
  only a run outside the pool: a synthesis the script starts through `slot` runs in the pool's
  service, which the scope's MemoryMax does not reach (2026-11-30: the node subset grew to 13.7 GB
  under `slot --here` inside a 12G scope). The remote build node's `ess` differs from the pinned
  one and the script's PATH does not reach it, so a node run there fails at once. On ess 0.99.23
  the node subset held 3.8 GB when the pool stopped it at 15 minutes, unfinished (2026-11-30,
  reported to ess).
- `docs/domain-sketch.md`: the design every specification file follows.
- `website/`: the public documentation site (Docusaurus 3.10.2, `@beyond10x/docs-system`, setup
  copied from spindle), published at `https://beyond10x.github.io/weft/` by
  `.github/workflows/pages.yml` (builds on pull requests and `main`, uploads on `main`) and
  `b10x-docs-site.yml` (deploys). Build and check it as the forge's job "Build documentation"
  does: `slot --tokens 7 --timeout 15m task docs-site` (`tools/docs-site.sh`: npm ci, the
  Playwright browser, the build, the ux run of `website/ux/` with its baseline ratchet, the
  typecheck). Outside CI the ux run starts 6 workers (`UX_WORKERS`, read by
  `website/playwright.config.ts`; the forge's job keeps 2), so the job holds 7 slots: one per
  worker, one for the build, the server and the browser (§ Rules for the specification, the gate
  command).
  Its install lives in the target directory, and `tools/docs-site.sh` writes
  `website/node_modules` as a link to it: a slot build node keeps the job's target directory
  between jobs and removes the other ignored paths of the checkout, so npm ci runs only when its
  inputs changed (`tools/test-docs-site-install.sh`).
  `task check` runs it through `tools/check.d/45-docs-site.sh` when `website/` changed. The
  forge's npm 10 fetches the git dependency `@beyond10x/docs-system` without a setting; npm 12
  refuses it unless `website/.npmrc` (`allow-git=root`) allows it. Never change the user's or the
  machine's npm configuration for it. The site is public: it names no person, session, private repository or
  host. A page about something not built carries a `:::caution[Planned]` banner.
  `tools/planning-only.sh` lets a `website/`-only change skip the code gate; `--docs` is the
  docs build's filter, where a `website/` path builds.
- `tools/check-docs.sh` (`task docs-check`, part of `task check`, and the step after the
  checkout in `.github/workflows/pages.yml`, which runs on every pull request): holds
  `docs.dead-repo-links`, `docs.planned-without-banner`, `repo.agents-md-dead-paths` and
  `docs.status-claims-false` at 0 with the hooks of `tools/docs-check.d/` (contract in its
  `README.md`); every hook runs and prints `<kpi-id> <count>` last. Every `shipped` item of
  `website/data/status.json` and every `shipped` feature of `website/product.json` names a file
  or a command that proves it in
  `website/data/status-proofs.json`, which also computes the counts the site states (domains,
  layers, components, specification files); `website/docs/status.md` renders `status.json` and
  has no table of its own. `tools/test-docs-check.sh` runs every hook on its `pass` and
  `fail` trees in `tools/docs-check-fixture/`. A path named in this file is committed (or new
  and not ignored), is written by a tool its bullet names (`tools/synth.sh` writes
  `target/generated/`), or stands under a heading that says Planned.

### Planned: named here, not in the tree yet

- `surfaces/http/weft-api.yaml`: the user API, `ess-http/1`. No document exists yet; the site
  says so on `/docs/specification/read#the-files`.
- `surfaces/cli/weft.yaml`: the CLI presentation, `ess-cli/2`. No document exists yet.
- `ess/scenarios/`: the ESS scenarios of the domain model. None is written
  (`scenarios: []` in `ess/ess-inputs.yaml`).

## Rules for the specification

- One domain file has one owner at a time. A session that writes `ess/<layer>/<name>.yaml` edits
  no other domain file. No session edits a file under `ess/cloud/`: only `task vendor-update`
  changes them.
- `ess/0-foundation/shared.yaml` holds every entity identifier and the value types more than one
  domain of weft's own files uses; the vendored ones are in `ess/cloud/0-protocols/shared.yaml`.
  A domain refers to another domain's entity through its identifier, as a field, and declares the
  relation (`references`) on its own entity; the target is in its own or a lower layer, or in the
  vendored layer (`tools/check-layers.sh`).
- Actors live only in `ess/9-actors/actors.yaml` (domain `weft.actors`); no other domain file has
  an `actors:` block. Components and bindings (the reconciliation loops, sketch § 14) live only in
  `ess/components.yaml`.
- A domain that needs a new shared identifier or type reports it; the integrator adds it.
- Every command, view and entity names the line of `docs/domain-sketch.md` it comes from in a
  comment. What the sketch does not decide is written as `# OPEN:` with the question.
- Isolation, secrets and identity default to deny: a guard refuses, never a silent fallback.
- A time weft-control decides on from its own clock (a receipt, a decision, its clock plus a
  length) is a command input of type `weft.shared.StampedAt`, and only the actors in
  `tools/stamped-time-actors` (weft-control's: ControlPlane, Scheduler, ReleaseController) are
  granted such a command; a node's or a user's request carries no such time, and an instant a
  user chooses stays `Timestamp`. `tools/check-stamped-time.sh` holds it in `task check` (a node
  that names its own `received_at` postpones its own loss, hardening pass 5).
- `ess specify validate --path ess --strict-requires` is the gate, run as `slot task check` (the
  slot hook refuses a bare `task check`). `tools/check-domain.sh` calls `ess` directly and runs
  without `slot`.
- A change under `website/` or to `tools/docs-site.sh` makes the gate run the docs site
  (`tools/check.d/45-docs-site.sh`), whose ux run starts 6 Playwright workers and Chromium. Run
  that gate as `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6;
  tools/test-setup.d/10-generated.sh && task check'`. The step cannot claim the slots itself: a `slot` call inside a running slot job starts
  no job and claims no slot, it runs on the outer job's slots (`SLOT_JOB` unchanged, measured on
  slot 0.45.0). A job's slot count bounds no CPU on a build node (no cgroup limit per job); the
  workers are what made the run fast. Measured 2026-11-29 on a build node at load 47 of 32 CPUs:
  2 workers took 96 s with `--tokens 1` and 104 s with `--tokens 4` (over the run's 105 s
  limit), 4 workers 67 to 73 s, 6 workers 51 to 52 s. `--tokens 7` tells the pool what the run
  uses: one slot per worker, one for the build, the server and the browser.
  `tools/check.d/46-docs-site-tokens.sh` fails when a documented `--tokens` differs from the
  workers plus one. CI has no slot: `pages.yml` runs the ux run with the config's 2 workers.
- A red step of the local gate is investigated before any rerun: read its failing lines and name
  the cause first (story screen-only-ratchet-flake: a docs-site ratchet failure that passed on a
  rerun of the same tree hid a harness wait that ended on time instead of on the page's state).
- The root workspace's tests wait more than they compute (2026-11-30: about 33 s of CPU in about
  125 s of summed test time on a quiet build node, 280 to 365 s summed on a loaded host). slot
  sets their width (`NEXTEST_TEST_THREADS`), 1 on a loaded node, and at 1 they ran one after
  another and the step stopped at 120 s. `tools/test-step.sh` keeps that width; only a caller that
  holds the slots names another with `TEST_STEP_THREADS`: the gate command above sets 6 beside
  `--tokens 7`, and `46-docs-site-tokens.sh` fails when the two differ. A bare `slot task test`
  runs on the width slot gave. The step prints the summed test time beside the wall time and
  their quotient: a quotient near 1 is a
  run held to one thread, not a slow test. The control hosts of the tests tick every
  `weft_testkit::TICK_MS` (50 ms, the binary's default is 200 ms) and an in-process node agent
  passes every 20 ms (`weft_agent::agent::Options::pass`); a case that needs the binary's timing
  names `--tick-ms` itself. The other product timers the tests wait on are lowered by the harness
  in the test build only, with the product default unchanged (story test-step-timer-waits): the
  control host's providers reload (`--provider-reload-ms`, taken only with feature
  `test-callers`; `weft_testkit::PROVIDER_RELOAD_MS`), the `weft-agent` binary's pass and redial
  delay (`WEFT_AGENT_TEST_PASS_MS`, `WEFT_AGENT_TEST_REDIAL_MS`, read only with debug assertions;
  `weft_testkit::node_agent`), and the model gateway's second of `idle_seconds` and
  `resume_seconds` and its pod tick (`WEFT_GATEWAY_TEST_SECOND_MS`,
  `WEFT_GATEWAY_TEST_POD_TICK_MS`, same rule). A case that waits on a product value no harness
  can lower (substrate's least lease of 1 s, a workload's least delay or period of 1 s) says so
  in its comment. The substrate daemon of the tests keeps its state file on the tmpfs beside its
  socket: substrate commits with `synchronous=FULL`.
- No Python in anything committed (`~/beyond10x/AGENTS.md`). Tools are POSIX sh or Rust.

## Vendored blocks

The domain files under `ess/cloud/` are a copy of cloudspec's blocks at the commit `CLOUDSPEC_REV`
of `Taskfile.yml`, made by cloudspec's vendor script (`vendor.sh`, renaming `cloud.` to `weft.`),
with its lock `ess/cloud/cloud.lock` (format `cloudspec-vendor/2`). The copy leaves out the
blocks' actors file and their `components.yaml` (decision D-a of epic `cloud-blocks`): weft keeps
its own actors and components.

- Never edit a file under `ess/cloud/`. Change cloudspec, then `task vendor-update REV=<commit>`:
  it fetches cloudspec at that commit into the build directory, copies the blocks with the
  excludes of D-a, removes files the new lock no longer lists and sets `CLOUDSPEC_REV`. A new
  file of the copy is added to `ess/ess-inputs.yaml` by hand.
- `tools/check-vendor-lock.sh` checks the copy offline (no git, no network) in `task check`
  (`tools/check.d/15-vendor-lock.sh`, after its self-test `tools/test-vendor-lock.sh` on
  `tools/fixtures/vendor-lock/`): format, system `weft`, commit equal to `CLOUDSPEC_REV`, the
  excludes of D-a, the digest of every listed file, no unlisted YAML under `ess/cloud/`, every
  listed file in `ess/ess-inputs.yaml`.
- `tools/slow.d/20-vendor-fresh.sh` (task `slow`, and the CI job `vendor-fresh` of
  `.github/workflows/gate.yml` when `ess/cloud/` or `CLOUDSPEC_REV` changed) fetches cloudspec at
  the pin and runs its `vendor.sh --check`: a fresh copy from source gives the same bytes. It
  fetches from GitHub, so it is never part of `task check`.

## Gates and bot commits

weft is enrolled in the organization's Gates policy (baseline `fc11f840`, the owner's order of
2026-11-26). Every commit after the baseline is a bot commit; the hooks (`b10x-gates install`) and
the `Shared source gates` workflow refuse any other author.

- Commit: `b10x-gates bot --repository beyond10x/weft -- commit -F <file>`, with the policy file the
  operator names in `B10X_GATES_POLICY` (or `--policy <file>`).
- Push: the same with `-- push …`. Pull requests: `b10x-gates api --method POST --path /repos/beyond10x/weft/pulls …`.
- `cherry-pick` and `rebase` re-create commits under another author: use `merge` or a new bot commit.

## Ecosystem specs

Other specification formats of the ecosystem enter only as deployable workloads: an ESS
`system.yaml`, a `loom.agent/1` document, an agenticspec deployment, a Docker Compose file, a Helm
chart, Kubernetes manifests, later a ModelSpec program. Since 2026-11-28 (decision D5) cloudspec
translates them into a cloudspec architecture and weft runs only that; weft writes no translator
(`docs/domain-sketch.md`, last section). The `deployments` domain still holds the translator
records until a later specification change. weft's own domains reuse none of these formats.
