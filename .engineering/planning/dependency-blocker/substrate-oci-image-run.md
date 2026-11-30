---
format: aep.planning-md/3
id: dependency-blocker:substrate-oci-image-run
kind: dependency-blocker
status: open
title: Waits on a substrate release whose SDK receives image blobs by digest and runs an OCI workload rootless, pinned by weft
relations:
- blocks: story:container-runtime-adapter
withholds: test_result
revision: 1
---
## The dependency

`story:container-runtime-adapter` runs an OCI image by digest, rootless, under substrate's own
confinement (`decision-blocker:container-runtime-choice`, cleared). weft reaches substrate only
through `b10x-substrate-sdk`, pinned at 1a10a30
(`product/cloud/crates/weft-platform/Cargo.toml:24`), and that SDK has no image or
root-filesystem call: no route receives image blobs, and no workload route runs an OCI image.

substrate has filed the work as its epic `oci-image-runs-rootless-on-the-host-driver`, with the
stories `oci-image-received-as-blobs-by-digest`, `sdk-drives-workload-routes`,
`oci-workload-takes-the-image-config`, `oci-run-writes-to-a-private-top-removed-at-its-end`,
`per-run-secret-value-at-a-file-path`, `a-port-reached-only-by-the-runs-it-allows` and
`machine-proves-a-rootless-oci-run` (substrate repository, planning branch, not merged).

Until a release carries them, no test of the adapter can be written against routes that exist,
and the `slow` hook of the story has no daemon to run on.

## Clears when

substrate ships a release whose SDK receives image blobs by digest and runs an OCI workload
rootless, and whose machine facts prove such a run, and
`product/cloud/crates/weft-platform/Cargo.toml` pins that release's `b10x-substrate-sdk`.
