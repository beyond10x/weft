#!/bin/sh
# One local weft on this machine: a substrate daemon, the control host and one node agent, each a
# transient unit of the user's systemd manager, so they outlive the shell that started them.
#
# Usage: tools/local-weft.sh up|down|status
#
#   up      1. Exits 0 when the three units already run, after the gpu class of step 6.
#           2. Stops what is left of an earlier run and fails when anything else listens on the
#              port.
#           3. Builds the test build of the control host (weft-bin, feature test-callers) and the
#              node agent in one slot job, the generated code first (tools/test-setup.d/
#              10-generated.sh, a cache hit when target/generated is current); the job fetches
#              both binaries back from a build node. It copies them into the state directory, so
#              the units do not depend on this checkout.
#           4. The substrate daemon of release $version (from PATH when it answers that version,
#              else the release archive checked against the SHA-256 below), as unit
#              weft-local-substrate with Delegate=yes, as tools/test-setup.d/20-substrate.sh
#              starts it: its first command moves itself into the child group daemon/ and enables
#              cpu, memory and pids for the children; the unit's cgroup is the daemon's
#              --cgroup-root. Ready when GET /v1/machine publishes the exec floor.
#           5. The control host as unit weft-local-control on 127.0.0.1:$WEFT_LOCAL_PORT,
#              placement Hosts, over the state file weft.db.
#           6. On a new state file, the operator steps of weft-testkit's steps.rs as
#              ClusterOperator: CreateCloud, ConfigureCloud, DeclareZone z1,
#              DefinePriorityClass, CreateNodePool, ProvisionPoolNode (the join token expires in
#              an hour). The node and its token are written to node.env. A state file without
#              node.env (steps that did not finish) is moved aside to weft.db.incomplete-<time>.
#              On every up, before the agent starts: DefineResourceClass of the class gpu
#              (Compute, Count, not divisible, Exclusive, NodeLocal, lifetime Instance; inputs of
#              the vendored inventory domain), so the agent's ReportDevice of a host GPU finds
#              its class; exists, from an earlier up, counts as done.
#           7. The node agent as unit weft-local-agent with that node and token, the daemon's
#              socket and --host-processes on the daemon's cgroup root, as this user. A restart on
#              a node that joined before answers token-used and goes on. Ready at its first
#              opened hello in agent.jsonl.
#   down    Stops the three units and keeps the state directory.
#   status  Prints each unit's state, the control host's address and the nodes of
#           GET /weft/views/Nodes. Exits 0 when the three units run and the control host
#           answers, else 3.
#
# Environment: WEFT_LOCAL_DIR, the state directory (default $HOME/.local/state/weft-local);
# WEFT_LOCAL_PORT, the control host's port on 127.0.0.1 (default 7480). The daemon's socket is in
# $XDG_RUNTIME_DIR/weft-local/. A bad argument exits 2, a failed step 1.
set -u
LC_ALL=C
export LC_ALL

usage() {
  echo "usage: tools/local-weft.sh up|down|status"
  echo "  up      build, start the substrate daemon, the control host and a node agent as user units"
  echo "  down    stop the units, keep the state"
  echo "  status  print the units, the control host's address and its nodes"
}
bad() {
  echo "local-weft: $*" >&2
  usage >&2
  exit 2
}
say() { echo "local-weft: $*"; }
fail() {
  echo "local-weft: $*" >&2
  exit 1
}

[ $# -eq 1 ] || bad "expected one argument, got $#"
case $1 in
  up | down | status) action=$1 ;;
  help | -h | --help)
    usage
    exit 0
    ;;
  *) bad "unknown argument '$1'" ;;
esac

port=${WEFT_LOCAL_PORT:-7480}
case $port in '' | *[!0-9]*) bad "WEFT_LOCAL_PORT '$port' is not a port" ;; esac
{ [ "${#port}" -le 5 ] && [ "$port" -ge 1 ] && [ "$port" -le 65535 ]; } ||
  bad "WEFT_LOCAL_PORT '$port' is not a port"

root=$(cd "$(dirname "$0")/.." && pwd)
dir=${WEFT_LOCAL_DIR:-$HOME/.local/state/weft-local}
url=http://127.0.0.1:$port
uid=$(id -u)
XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$uid}
DBUS_SESSION_BUS_ADDRESS=${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}
export XDG_RUNTIME_DIR DBUS_SESSION_BUS_ADDRESS
runtime=$XDG_RUNTIME_DIR/weft-local
socket=$runtime/sock
units="weft-local-substrate weft-local-control weft-local-agent"
operator='X-Weft-Caller: {"actor": "weft.actors.ClusterOperator", "caller": {}}'

version=0.29.0
asset=substrate-daemon-$version-x86_64-unknown-linux-musl
sha256=163b214aba056950c2be1519eb947371497916997b53de6e8363fcaa1ac95bd4
release_url=https://github.com/beyond10x/substrate/releases/download/$version/$asset.tar.gz
wait_limit=30

unit_state() {
  s=$(systemctl --user show -p ActiveState --value "$1.service" 2> /dev/null) || s=unknown
  echo "${s:-unknown}"
}

all_active() {
  for u in $units; do
    [ "$(unit_state "$u")" = active ] || return 1
  done
}

stop_units() {
  for u in weft-local-agent weft-local-control weft-local-substrate; do
    systemctl --user stop "$u.service" > /dev/null 2>&1 || true
    systemctl --user reset-failed "$u.service" > /dev/null 2>&1 || true
  done
}

# The nodes of the Nodes view, one line each, or the body as it came when jq is missing.
print_nodes() {
  if command -v jq > /dev/null 2>&1; then
    printf '%s\n' "$1" | jq -r '.rows[] | "node \(.node_id) \(.name) zone \(.zone): \(.state)"' 2> /dev/null ||
      printf '%s\n' "$1"
  else
    printf '%s\n' "$1"
  fi
}

status() {
  code=0
  for u in $units; do
    s=$(unit_state "$u")
    echo "$u.service: $s"
    [ "$s" = active ] || code=3
  done
  echo "control host: $url"
  echo "state: $dir"
  if nodes=$(curl -fsS --max-time 5 "$url/weft/views/Nodes" 2> /dev/null); then
    echo "nodes (GET $url/weft/views/Nodes):"
    print_nodes "$nodes" | sed 's/^/  /'
  else
    echo "control host: $url does not answer"
    code=3
  fi
  return "$code"
}

journal() {
  echo "--- journal of $1" >&2
  journalctl --user -u "$1.service" -n 40 --no-pager >&2 2> /dev/null || true
}

# The first value of the string member $1 in the JSON text $2.
field() {
  printf '%s' "$2" | tr ',{}[]' '\n\n\n\n\n' |
    sed -n "s/^[[:space:]]*\"$1\"[[:space:]]*:[[:space:]]*\"\([^\"]*\)\".*/\1/p" | head -n 1
}

# command_as_operator <Command> <input> <outcome>[|<outcome>...]: sends the command as
# ClusterOperator and fails unless it answers one of the outcomes; the answer in $answer.
command_as_operator() {
  answer=$(curl -sS --max-time 10 -X POST "$url/weft/commands/$1" \
    -H 'Content-Type: application/json' -H "$operator" -d "$2" 2>&1) ||
    fail "$1: the control host did not answer: $answer"
  wanted=$3
  while [ -n "$wanted" ]; do
    one=${wanted%%|*}
    case $answer in
      *"\"outcome\":\"$one\""* | *"\"outcome\": \"$one\""*)
        say "$1: $one"
        return 0
        ;;
    esac
    case $wanted in *'|'*) wanted=${wanted#*|} ;; *) wanted= ;; esac
  done
  fail "$1: expected outcome $3, the control host answered: $answer"
}

# The resource class gpu, which the agent's ReportDevice of a host GPU needs (unknown-class
# without it): a whole device, one claim at a time, on its node, released with its instance.
# Sent on every up before the agent starts, so a state file made before this step gets it too.
define_gpu_class() {
  command_as_operator DefineResourceClass \
    '{"class_name": "gpu", "category": "Compute", "unit": "Count", "divisible": false, "sharing": ["Exclusive"], "scope": "NodeLocal", "lifetime": "Instance"}' \
    'defined|exists'
}

down() {
  stop_units
  rm -rf "$runtime"
  say "stopped $units; the state stays in $dir"
}

build() {
  say "building weft (test-callers) and weft-agent"
  steps='tools/test-setup.d/10-generated.sh && cargo build -p weft-bin --features test-callers && cargo build -p weft-agent'
  if command -v slot > /dev/null 2>&1; then
    (cd "$root" && slot --timeout 30m --fetch target/debug/weft --fetch target/debug/weft-agent \
      sh -c "$steps") || fail "the build failed"
  else
    (cd "$root" && sh -c "$steps") || fail "the build failed"
  fi
  mkdir -p "$dir/bin"
  for bin in weft weft-agent; do
    [ -x "$root/target/debug/$bin" ] || fail "no $root/target/debug/$bin after the build"
    install -m 0755 "$root/target/debug/$bin" "$dir/bin/$bin.new"
    mv -f "$dir/bin/$bin.new" "$dir/bin/$bin"
  done
  say "copied weft and weft-agent to $dir/bin"
}

substrate_daemon() {
  if command -v substrate-daemon > /dev/null 2>&1 &&
    [ "$(substrate-daemon --version 2> /dev/null)" = "substrate-daemon $version" ]; then
    daemon=$(command -v substrate-daemon)
    return 0
  fi
  daemon=$dir/substrate/$version/substrate-daemon
  if [ -x "$daemon" ] && [ "$("$daemon" --version 2> /dev/null)" = "substrate-daemon $version" ]; then
    return 0
  fi
  say "installing $asset"
  down_dir=$dir/substrate/download
  rm -rf "$down_dir"
  mkdir -p "$down_dir"
  curl -fsSL --retry 3 --max-time 60 -o "$down_dir/$asset.tar.gz" "$release_url" ||
    fail "the download of $release_url failed"
  echo "$sha256  $down_dir/$asset.tar.gz" | sha256sum -c - > /dev/null ||
    fail "$asset.tar.gz does not have the pinned SHA-256 $sha256"
  tar -xzf "$down_dir/$asset.tar.gz" -C "$down_dir" || fail "could not unpack $asset.tar.gz"
  mkdir -p "$dir/substrate/$version"
  install -m 0755 "$down_dir/$asset/substrate-daemon" "$daemon"
  rm -rf "$down_dir"
}

start_substrate() {
  substrate_daemon
  say "$("$daemon" --version) at $daemon"
  sub=$dir/substrate
  pidfile=$sub/daemon.pid
  rootfile=$sub/cgroup-root
  log=$sub/daemon.log
  [ ! -L "$runtime" ] || fail "$runtime is a link, not a directory of this user"
  rm -rf "$runtime"
  mkdir -p "$runtime" "$sub/workspaces"
  chmod 700 "$runtime" "$sub"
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
  systemd-run --user --quiet --collect --unit weft-local-substrate -p Delegate=yes \
    -- /bin/sh -c "$inner" sh "$pidfile" "$log" "$rootfile" \
    "$daemon" --socket "$socket" --state "$sub/state.db" --workspaces "$sub/workspaces" \
    --deployment personal --allow-uid "$uid" ||
    fail "systemd-run could not start the daemon as a delegated user unit"
  i=0
  while [ ! -S "$socket" ]; do
    i=$((i + 1))
    if [ "$i" -gt $((wait_limit * 10)) ] || [ "$(unit_state weft-local-substrate)" != active ]; then
      tail -n 40 "$log" >&2
      journal weft-local-substrate
      fail "substrate-daemon serves no socket at $socket (unit $(unit_state weft-local-substrate))"
    fi
    sleep 0.1
  done
  machine=$(curl -fsS --max-time 10 --unix-socket "$socket" http://localhost/v1/machine 2>&1) || {
    tail -n 40 "$log" >&2
    fail "the daemon does not answer GET /v1/machine on $socket: $machine"
  }
  for fact in '"exec.namespaces":{' '"exec.no-egress":true' '"exec.read-only-files":{'; do
    case $machine in
      *"$fact"*) ;;
      *)
        tail -n 40 "$log" >&2
        fail "the daemon cannot run a confined exec: its probe withheld $fact"
        ;;
    esac
  done
  case $machine in
    *'"process.host":true'*) hosts="host processes served" ;;
    *) hosts='no host processes ("process.host":true missing); the agent runs exec-only' ;;
  esac
  say "substrate-daemon serves $socket, cgroup root $(cat "$rootfile"), $hosts"
}

start_control() {
  if [ -f "$dir/weft.db" ] && [ ! -f "$dir/node.env" ]; then
    aside=$dir/weft.db.incomplete-$(date -u +%Y%m%dT%H%M%SZ)
    mv "$dir/weft.db" "$aside"
    say "the operator steps of $dir/weft.db did not finish; moved it to $aside"
  fi
  [ -f "$dir/weft.db" ] || rm -f "$dir/node.env"
  systemd-run --user --quiet --collect --unit weft-local-control \
    -- "$dir/bin/weft" --state "$dir/weft.db" --placement Hosts --log "$dir/weft.log" \
    --listen 127.0.0.1 --port "$port" ||
    fail "systemd-run could not start the control host"
  i=0
  until curl -fsS --max-time 2 -o /dev/null "$url/openapi.json" 2> /dev/null; do
    i=$((i + 1))
    if [ "$i" -gt $((wait_limit * 10)) ] || [ "$(unit_state weft-local-control)" != active ]; then
      journal weft-local-control
      fail "the control host does not answer on $url (unit $(unit_state weft-local-control))"
    fi
    sleep 0.1
  done
  say "the control host answers on $url"
}

operator_steps() {
  if [ -f "$dir/node.env" ]; then
    say "the operator steps ran before ($dir/node.env)"
    return 0
  fi
  command_as_operator CreateCloud \
    '{"name": "local", "placement": "Hosts", "policy": {"minimum_isolation": "Container"}}' created
  cloud_id=$(field cloud_id "$answer")
  [ -n "$cloud_id" ] || fail "CreateCloud answered no cloud_id: $answer"
  command_as_operator ConfigureCloud \
    "{\"cloud_id\": \"$cloud_id\", \"access_mode\": \"Federated\", \"control_plane\": {\"replicas\": 1}}" configured
  command_as_operator DeclareZone "{\"zone\": \"z1\", \"cloud_id\": \"$cloud_id\"}" declared
  command_as_operator DefinePriorityClass \
    '{"name": "standard", "value": 100, "preempts": false, "preemptible": true, "grace_seconds": 30}' defined
  command_as_operator CreateNodePool \
    "{\"name\": \"local\", \"cloud_id\": \"$cloud_id\", \"zones\": [\"z1\"], \"autoscaled\": false, \"instance_families\": [], \"arch\": \"Amd64\", \"taints\": [], \"machine_type\": \"m1\", \"image\": \"weft-node\", \"min_size\": 0, \"max_size\": 8}" created
  node_pool_id=$(field node_pool_id "$answer")
  [ -n "$node_pool_id" ] || fail "CreateNodePool answered no node_pool_id: $answer"
  expires=$(date -u -d '+1 hour' +%Y-%m-%dT%H:%M:%SZ) || fail "date cannot compute an hour from now"
  command_as_operator ProvisionPoolNode \
    "{\"node_pool_id\": \"$node_pool_id\", \"name\": \"local-1\", \"zone\": \"z1\", \"join_token_expires_at\": \"$expires\"}" provisioned
  node_id=$(field node_id "$answer")
  join_token=$(field join_token "$answer")
  { [ -n "$node_id" ] && [ -n "$join_token" ]; } ||
    fail "ProvisionPoolNode answered no node_id or join_token: $answer"
  (
    umask 077
    printf 'cloud_id=%s\nnode_pool_id=%s\nnode_id=%s\njoin_token=%s\n' \
      "$cloud_id" "$node_pool_id" "$node_id" "$join_token" > "$dir/node.env.new"
  )
  mv -f "$dir/node.env.new" "$dir/node.env"
  say "provisioned node $node_id"
}

start_agent() {
  node_id=$(sed -n 's/^node_id=//p' "$dir/node.env")
  join_token=$(sed -n 's/^join_token=//p' "$dir/node.env")
  report=$dir/agent.jsonl
  : > "$report"
  systemd-run --user --quiet --collect --unit weft-local-agent \
    -- "$dir/bin/weft-agent" --control "$url" --node-id "$node_id" --join-token "$join_token" \
    --substrate "$socket" --report "$report" --host-processes "$(cat "$dir/substrate/cgroup-root")" ||
    fail "systemd-run could not start the node agent"
  i=0
  until grep -Eq '"hello" ?: ?"opened"' "$report" 2> /dev/null; do
    i=$((i + 1))
    if [ "$i" -gt $((wait_limit * 10)) ] || [ "$(unit_state weft-local-agent)" != active ]; then
      tail -n 20 "$report" >&2
      journal weft-local-agent
      fail "the node agent opened no session within ${wait_limit}s (unit $(unit_state weft-local-agent))"
    fi
    sleep 0.1
  done
  say "the node agent of $node_id opened its session"
}

up() {
  if all_active; then
    say "already running at $url"
    define_gpu_class
    status
    exit 0
  fi
  stop_units
  if [ -n "$(ss -Hltn "sport = :$port" 2> /dev/null)" ]; then
    fail "something listens on port $port already: set WEFT_LOCAL_PORT to a free port"
  fi
  for tool in systemd-run systemctl curl ss sha256sum /usr/bin/bwrap /usr/bin/socat; do
    command -v "$tool" > /dev/null 2>&1 || fail "$tool is missing"
  done
  mkdir -p "$dir"
  chmod 700 "$dir"
  build
  start_substrate
  start_control
  operator_steps
  define_gpu_class
  start_agent
  status
}

case $action in
  up) up ;;
  down) down ;;
  status) status ;;
esac
