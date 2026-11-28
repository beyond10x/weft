#!/bin/sh
# Slow hook: the workloads port on a real substrate-daemon's host processes
# (story:ports-node-workloads-local, acceptance 2). Never part of task check: the test step starts
# no daemon of the host-process family and talks to a fake /v1/processes server instead.
#
# Usage: tools/slow.d/40-host-processes.sh
#
#   0. The daemon and the test must run on one machine: outside a slot job (SLOT_JOB unset) the
#      hook runs itself again as one job, `slot --timeout 20m`, with WEFT_HOST_PROCESS_DAEMON
#      added to SLOT_ENV, as `slot task check` runs the setup hook's daemon and the tests in one
#      job. Without slot (CI) it runs in place.
#   1. The daemon: $WEFT_HOST_PROCESS_DAEMON (a path relative to the repository root is taken
#      from there), else substrate-daemon from PATH, on the machine the job runs on. It must
#      serve host processes (ADR 0036, substrate-wire 0.30.0): its machine facts publish
#      process.host. Without the variable and without one on PATH, the hook downloads substrate
#      0.29.0 (the x86_64 musl daemon, checked against the digest in this file) into
#      target/host-processes/release.
#   2. It runs as a transient unit of the user's systemd manager with Delegate=yes, as the setup
#      hook tools/test-setup.d/20-substrate.sh starts its daemon: the unit's cgroup is the
#      delegated root (--cgroup-root), the daemon itself moves into its child daemon/, and the
#      root's path is written to target/host-processes/cgroup-root. The socket is in a short
#      directory under $XDG_RUNTIME_DIR. The hook waits at most 30 s for the socket and fails when
#      GET /v1/machine does not publish "process.host":true, printing the daemon's log.
#   3. It runs the ignored test host_workloads::slow_lane of weft-platform with
#      WEFT_HOST_PROCESS_SOCKET and WEFT_HOST_PROCESS_CGROUP_ROOT: a sleep process starts through
#      HostWorkloads, is observed Running with its pid in processes, and ends Stopped after stop.
#      cargo runs inside the hook's own job.
#   4. The unit is stopped and the socket directory removed on every exit.
#
# Runs when the adapter or this hook changed: a run that passed writes the digest of the
# adapter's sources, this file and the daemon binary to target/host-processes/passed, and the next
# run with the same digest skips. Exits 2 when no daemon is found, 1 when the daemon serves no
# host process or the test fails.
set -u
LC_ALL=C
export LC_ALL

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root" || exit 2
say() { echo "host-processes: $*"; }
fail() { echo "host-processes: $*" >&2; exit "${2:-1}"; }

if [ -z "${SLOT_JOB:-}" ] && command -v slot > /dev/null 2>&1; then
  SLOT_ENV=${SLOT_ENV:+$SLOT_ENV,}WEFT_HOST_PROCESS_DAEMON
  export SLOT_ENV
  exec slot --timeout 20m "$root/tools/slow.d/40-host-processes.sh"
fi

dir=$root/target/host-processes
mkdir -p "$dir"

# The release this lane runs against when WEFT_HOST_PROCESS_DAEMON names no daemon: substrate
# 0.29.0 serves the host-process routes when its only listener is the unix socket and its
# delegated cgroup root opens. The archive is checked against the digest written here, not only
# against the release's own SHA256SUMS.
release=0.29.0
asset=substrate-daemon-$release-x86_64-unknown-linux-musl
asset_sha256=163b214aba056950c2be1519eb947371497916997b53de6e8363fcaa1ac95bd4
fetch_release() {
  out=$dir/release/$asset
  if [ -x "$out/substrate-daemon" ]; then
    echo "$out/substrate-daemon"
    return 0
  fi
  mkdir -p "$dir/release"
  archive=$dir/release/$asset.tar.gz
  curl -fsSL --max-time 120 -o "$archive" \
    "https://github.com/beyond10x/substrate/releases/download/$release/$asset.tar.gz" ||
    fail "could not download substrate $release ($asset.tar.gz)" 2
  got=$(sha256sum < "$archive" | cut -d' ' -f1)
  [ "$got" = "$asset_sha256" ] ||
    fail "$asset.tar.gz has sha256 $got, not $asset_sha256" 1
  tar -xzf "$archive" -C "$dir/release" || fail "could not unpack $asset.tar.gz" 1
  rm -f "$archive"
  echo "$out/substrate-daemon"
}

daemon=${WEFT_HOST_PROCESS_DAEMON:-$(command -v substrate-daemon 2> /dev/null || true)}
case $daemon in /* | '') ;; *) daemon=$root/$daemon ;; esac
if [ -z "$daemon" ]; then
  daemon=$(fetch_release) || exit $?
fi
[ -x "$daemon" ] ||
  fail "no substrate-daemon at $daemon: set WEFT_HOST_PROCESS_DAEMON to a daemon that serves host processes" 2

stamp=$dir/passed
mkdir -p "$dir"
sources="product/cloud/crates/weft-platform/src/local/host_process.rs product/cloud/crates/weft-platform/src/local/workloads.rs product/cloud/crates/weft-platform/tests/host_workloads.rs tools/slow.d/40-host-processes.sh"
# shellcheck disable=SC2086
digest=$({ sha256sum $sources; sha256sum < "$daemon"; } | sha256sum | cut -d' ' -f1)
if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$digest" ]; then
  say "unchanged since a run that passed ($stamp); skipped"
  exit 0
fi
rm -f "$stamp"

uid=$(id -u)
XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$uid}
DBUS_SESSION_BUS_ADDRESS=${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}
export XDG_RUNTIME_DIR DBUS_SESSION_BUS_ADDRESS
key=$(printf %s "$root" | sha256sum | cut -c1-12)
short=$XDG_RUNTIME_DIR/weft-hp-$key
socket=$short/sock
unit=weft-host-processes-$key
pidfile=$dir/daemon.pid
log=$dir/daemon.log
rootfile=$dir/cgroup-root
run=$dir/run

[ ! -L "$short" ] || fail "$short is a link, not a directory of this user"
cleanup() {
  systemctl --user stop "$unit.service" > /dev/null 2>&1 || true
  systemctl --user reset-failed "$unit.service" > /dev/null 2>&1 || true
  rm -rf "$short"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
cleanup
mkdir -p "$short" "$run/workspaces"
chmod 700 "$short" "$run"
rm -f "$pidfile" "$rootfile"
: > "$log"

# systemd expands $$ and ${...} in a unit's command line: the script uses neither.
# shellcheck disable=SC2016
inner='set -eu
pidfile=$1 log=$2 rootfile=$3
shift 3
read -r pid _ < /proc/self/stat
cg=$(sed -n "s/^0:://p" /proc/self/cgroup)
top=/sys/fs/cgroup$cg
mkdir "$top/daemon"
echo 0 > "$top/daemon/cgroup.procs"
echo "+cpu +memory +pids" > "$top/cgroup.subtree_control"
echo "$top" > "$rootfile"
echo "$pid" > "$pidfile"
exec "$@" --cgroup-root "$top" >> "$log" 2>&1'

systemd-run --user --quiet --collect --unit "$unit" -p Delegate=yes -p RuntimeMaxSec=600 \
  -- /bin/sh -c "$inner" sh "$pidfile" "$log" "$rootfile" \
  "$daemon" --socket "$socket" --state "$run/state.db" --workspaces "$run/workspaces" \
  --deployment personal --allow-uid "$uid" ||
  fail "systemd-run could not start the daemon as a delegated user unit"

i=0
while [ ! -S "$socket" ]; do
  i=$((i + 1))
  if [ "$i" -gt 300 ]; then
    tail -n 40 "$log" >&2
    fail "no socket at $socket after 30 s"
  fi
  sleep 0.1
done
machine=$(curl -fsS --max-time 10 --unix-socket "$socket" http://localhost/v1/machine 2>&1) || {
  tail -n 40 "$log" >&2
  fail "the daemon does not answer GET /v1/machine: $machine"
}
case $machine in
  *'"process.host":true'*) ;;
  *)
    tail -n 40 "$log" >&2
    fail "$("$daemon" --version 2>&1) at $daemon serves no host process (no \"process.host\":true in its machine facts)"
    ;;
esac
say "$("$daemon" --version 2>&1) serves host processes on $socket, cgroup root $(cat "$rootfile")"

tools/test-setup.d/10-generated.sh > /dev/null || fail "the generated code could not be made"
if WEFT_HOST_PROCESS_SOCKET=$socket WEFT_HOST_PROCESS_CGROUP_ROOT=$(cat "$rootfile") \
  cargo nextest run -p weft-platform --run-ignored ignored-only -E 'test(/host_workloads::slow_lane::/)'; then
  printf '%s\n' "$digest" > "$stamp"
  say "passed"
else
  tail -n 40 "$log" >&2
  fail "the lane's test failed"
fi
