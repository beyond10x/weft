#!/bin/sh
# One local weft on this machine: a substrate daemon, the control host, one node agent and a stub
# model provider, each a transient unit of the user's systemd manager, so they outlive the shell
# that started them; and the apply of a cloudspec architecture with a binding onto it.
#
# Usage: tools/local-weft.sh up|down|status
#        tools/local-weft.sh apply <architecture> <binding>
#        tools/local-weft.sh secret <name>
#
#   up      1. Exits 0 when the four units already run, after the gpu class of step 6.
#           2. Stops what is left of an earlier run and fails when anything else listens on the
#              port.
#           3. Builds the test build of the control host (weft-bin, feature test-callers), the
#              node agent and the programs of weft-testkit (credential-pool, model-gateway,
#              model-provider-stub) in one slot job, the generated code first (tools/test-setup.d/
#              10-generated.sh, a cache hit when target/generated is current); the job fetches
#              the five binaries back from a build node. It copies them into the state
#              directory's bin/, so the units and the parts an apply starts do not depend on this
#              checkout.
#           4. The substrate daemon of release $version (from PATH when it answers that version,
#              else the release archive checked against the SHA-256 below), as unit
#              weft-local-substrate with Delegate=yes, as tools/test-setup.d/20-substrate.sh
#              starts it: its first command moves itself into the child group daemon/ and enables
#              cpu, memory and pids for the children; the unit's cgroup is the daemon's
#              --cgroup-root. Ready when GET /v1/machine publishes the exec floor.
#           5. The control host as unit weft-local-control on 127.0.0.1:$WEFT_LOCAL_PORT,
#              placement Hosts, over the state file weft.db, with its secret store (the backend
#              ClusterStore: an encrypted file and its key of mode 0600 in secrets/) and, once
#              tenant.env names the account's scope, --secret-scope of that scope: the providers'
#              secrets are read there. A control host started before the scope existed reads
#              them after down and up.
#           6. On a new state file, the operator steps of weft-testkit's steps.rs as
#              ClusterOperator: CreateCloud, ConfigureCloud, DeclareZone z1,
#              DefinePriorityClass, CreateNodePool, ProvisionPoolNode of the node named
#              $node_name, the host cloudspec's architectures place a scope on (the join token
#              expires in an hour). The node and its token are written to node.env. A state file without
#              node.env (steps that did not finish) is moved aside to weft.db.incomplete-<time>.
#              On every up, before the agent starts: DefineResourceClass of the class gpu
#              (Compute, Count, not divisible, Exclusive, NodeLocal, lifetime Instance; inputs of
#              the vendored inventory domain), so the agent's ReportDevice of a host GPU finds
#              its class; exists, from an earlier up, counts as done.
#           7. The node agent as unit weft-local-agent with that node and token, the daemon's
#              socket and --host-processes on the daemon's cgroup root, as this user. A restart on
#              a node that joined before answers token-used and goes on. Ready at its first
#              opened hello in agent.jsonl.
#           8. The stub model provider (model-provider-stub) as unit weft-local-provider on
#              127.0.0.1:$provider_port, the provider a binding of the local weft names. No part
#              of an architecture: cloudspec's model-gateway-host names the provider as external.
#              Port 8402 is left to the part local-models, which an apply starts.
#   down    Stops the four units and keeps the state directory. The parts an apply started are
#           host processes of the substrate daemon and end with it.
#   status  Prints each unit's state, the control host's address, the addresses of the gateway and
#           the pool of model-gateway-host, the environment of a console that reads all three
#           (WEFT_CONTROL_URL, WEFT_GATEWAY_URL, WEFT_POOL_URL; website/docs/run/consoles.md),
#           and the nodes of GET /weft/views/Nodes. Exits 0 when the four units run and the
#           control host answers, else 3.
#   apply   <architecture> is a path in cloudspec's tree at weft's pinned CLOUDSPEC_REV
#           (Taskfile.yml), such as architectures/model-gateway-host.yaml; <binding> a binding
#           file, such as deploy/local/model-gateway-host.binding.yaml. Needs the four units
#           (up first) and jq.
#           0. When the binding or a file of its stem names @OLLAMA@ (the local model runtime
#              Ollama), before anything else: the path of ollama on PATH (command -v), else it
#              refuses (exit 1); the model store, $OLLAMA_MODELS or else $HOME/.ollama/models, a
#              directory, else it refuses. No model is pulled.
#           1. cloudspec at CLOUDSPEC_REV: fetched from $CLOUDSPEC_URL (one commit) into the state
#              directory's cloudspec/src, its CLI built there in one slot job and fetched back,
#              kept as cloudspec/<rev>/cloudspec.
#           2. The binding and every file beside it of the same name stem (<stem>.binding.yaml,
#              <stem>.*) are copied into the state directory's apply/, with each
#              @WEFT_LOCAL_DIR@ replaced by the state directory, @OLLAMA@ by the path of step 0,
#              @OLLAMA_MODELS@ by the model store and @HOME@ by $HOME, in a command word and in
#              a value of a program's environment map alike.
#           3. The architecture is used as it is: weft resolves a host placement by the node's
#              name, and the local node is named $node_name (step 6 of up). A scope placed on
#              another host is refused by the apply, UnknownPlacementHost with that name.
#           4. cloudspec generate weft --from <the architecture> --binding <the copied binding>:
#              the submission in apply/. Exit 1 (the coverage refuses an object) goes on.
#           5. Once (tenant.env): CreateDefaultCluster (min_isolation None, zone z1),
#              CreateTenant, CreateAccount, RecordAccountScope, GrantTopQuota (cpu 64); then in
#              the account: CreateFormation, PinFormation to the cluster, CreateEnvironment, the
#              process artifact, the runtime process (isolation None), the resource class egress.
#              Each identity is written to tenant.env as it is made, and a step whose identity is
#              there is not sent again.
#           6. POST /cloudspec/submissions?formation_id=..., PlanFromSource, RecordPlanResult as
#              the ReleaseController, POST /cloudspec/plans/<plan>/apply. Not when the newest
#              release of the environment is Applying, Live or Planned and runs a source of the
#              same digest: its parts are read from its steps, since an apply of the same file
#              would replace that release with an equal one and start every part again. A changed
#              submission is applied: weft replaces the release the environment runs, retiring its
#              workloads and stopping their instances, and each retired workload is printed.
#           7. Prints each workload part as started (its instance runs on the node) or refused,
#              by name: a part the coverage refuses, a refused apply, an instance that failed or
#              was declared unschedulable. A part that did neither within $part_limit s is
#              printed as not started.
#           8. When the architecture is model-gateway-host: GET /models of the gateway on
#              127.0.0.1:8400, then one POST /invoke with each model it lists, and each answer.
#   secret  <name> is a secret name (a DNS label). Prints the one command the operator runs to
#           enter its value: bin/weft secret set <name> --control <url> --scope <the scope of
#           tenant.env>. That command reads the value from standard input (no echo on a
#           terminal), sends AddSecretVersion and prints the name and version only. This script
#           never reads, writes or prints a value. Exits 1 before apply made the scope.
#
# Environment: WEFT_LOCAL_DIR, the state directory (default $HOME/.local/state/weft-local);
# WEFT_LOCAL_PORT, the control host's port on 127.0.0.1 (default 7480); CLOUDSPEC_URL, the
# remote cloudspec is fetched from (default https://github.com/beyond10x/cloudspec). The daemon's
# socket is in $XDG_RUNTIME_DIR/weft-local/. A bad argument exits 2, a failed step 1; apply exits
# 1 when a part did not start or the invoke failed.
set -u
LC_ALL=C
export LC_ALL

usage() {
  echo "usage: tools/local-weft.sh up|down|status"
  echo "       tools/local-weft.sh apply <architecture> <binding>"
  echo "       tools/local-weft.sh secret <name>"
  echo "  up      build, start the substrate daemon, the control host, a node agent and a stub"
  echo "          model provider as user units"
  echo "  down    stop the units, keep the state"
  echo "  status  print the units, the control host's address and its nodes"
  echo "  apply   generate the submission of <architecture> (a path in cloudspec's tree at the"
  echo "          pinned CLOUDSPEC_REV) with <binding>, submit, plan and apply it, print each part"
  echo "          as started or refused"
  echo "  secret  print the command that enters the value of the secret <name> into the"
  echo "          control host's store (read from standard input, never echoed)"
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

[ $# -ge 1 ] || bad "expected an argument, got none"
case $1 in
  up | down | status)
    [ $# -eq 1 ] || bad "$1 takes no argument, got $(($# - 1))"
    action=$1
    ;;
  apply)
    [ $# -eq 3 ] || bad "apply takes two arguments, apply <architecture> <binding>, got $(($# - 1))"
    action=apply
    architecture=$2
    binding=$3
    case $architecture in
      '' | /* | .. | ../* | */.. | */../*)
        bad "the architecture '$architecture' is not a path in cloudspec's tree (relative, without ..)"
        ;;
    esac
    [ -f "$binding" ] || bad "the binding '$binding' is not a file"
    ;;
  secret)
    [ $# -eq 2 ] || bad "secret takes one argument, secret <name>, got $(($# - 1))"
    action=secret
    secret_name=$2
    case $secret_name in
      -* | *- | *[!a-z0-9-]*) bad "the secret name '$secret_name' is not a DNS label (a-z, 0-9, - inside)" ;;
    esac
    [ "${#secret_name}" -ge 1 ] && [ "${#secret_name}" -le 63 ] ||
      bad "the secret name '$secret_name' is not 1 to 63 characters"
    ;;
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
units="weft-local-substrate weft-local-control weft-local-agent weft-local-provider"
operator='X-Weft-Caller: {"actor": "weft.actors.ClusterOperator", "caller": {}}'
provider_port=8403
gateway_url=http://127.0.0.1:8400
pool_url=http://127.0.0.1:8401
node_name=workstation
programs="weft weft-agent credential-pool model-gateway model-provider-stub"
cloudspec_url=${CLOUDSPEC_URL:-https://github.com/beyond10x/cloudspec}
part_limit=120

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
  for u in weft-local-provider weft-local-agent weft-local-control weft-local-substrate; do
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
  echo "gateway: $gateway_url, pool: $pool_url (the parts of model-gateway-host, after apply)"
  echo "console: WEFT_CONTROL_URL=$url WEFT_GATEWAY_URL=$gateway_url WEFT_POOL_URL=$pool_url"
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
  say "building weft (test-callers), weft-agent and the programs of weft-testkit"
  steps='tools/test-setup.d/10-generated.sh && cargo build -p weft-bin --features test-callers && cargo build -p weft-agent && cargo build -p weft-testkit --bins'
  if command -v slot > /dev/null 2>&1; then
    fetches=
    for bin in $programs; do fetches="$fetches --fetch target/debug/$bin"; done
    # shellcheck disable=SC2086 # one word per --fetch and path: no path holds a blank
    (cd "$root" && slot --timeout 30m $fetches sh -c "$steps") || fail "the build failed"
  else
    (cd "$root" && sh -c "$steps") || fail "the build failed"
  fi
  mkdir -p "$dir/bin"
  for bin in $programs; do
    [ -x "$root/target/debug/$bin" ] || fail "no $root/target/debug/$bin after the build"
    install -m 0755 "$root/target/debug/$bin" "$dir/bin/$bin.new"
    mv -f "$dir/bin/$bin.new" "$dir/bin/$bin"
  done
  say "copied $programs to $dir/bin"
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
  [ -f "$dir/weft.db" ] || rm -f "$dir/node.env" "$dir/tenant.env"
  set -- --secret-store "$dir/secrets"
  scope=$(sed -n 's/^scope_id=//p' "$dir/tenant.env" 2> /dev/null)
  [ -z "$scope" ] || set -- "$@" --secret-scope "$scope"
  systemd-run --user --quiet --collect --unit weft-local-control \
    -- "$dir/bin/weft" --state "$dir/weft.db" --placement Hosts --log "$dir/weft.log" \
    --listen 127.0.0.1 --port "$port" "$@" ||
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
    "{\"node_pool_id\": \"$node_pool_id\", \"name\": \"$node_name\", \"zone\": \"z1\", \"join_token_expires_at\": \"$expires\"}" provisioned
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

listens() { [ -n "$(ss -Hltn "sport = :$1" 2> /dev/null)" ]; }

start_provider() {
  listens "$provider_port" &&
    fail "something listens on port $provider_port already, where the stub provider listens"
  systemd-run --user --quiet --collect --unit weft-local-provider \
    -- "$dir/bin/model-provider-stub" --listen "127.0.0.1:$provider_port" ||
    fail "systemd-run could not start the stub provider"
  i=0
  until listens "$provider_port"; do
    i=$((i + 1))
    if [ "$i" -gt $((wait_limit * 10)) ] || [ "$(unit_state weft-local-provider)" != active ]; then
      journal weft-local-provider
      fail "the stub provider does not listen on 127.0.0.1:$provider_port (unit $(unit_state weft-local-provider))"
    fi
    sleep 0.1
  done
  say "the stub provider listens on 127.0.0.1:$provider_port"
}

up() {
  if all_active; then
    say "already running at $url"
    define_gpu_class
    status
    exit 0
  fi
  stop_units
  if listens "$port"; then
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
  start_provider
  status
}

# --- apply -----------------------------------------------------------------------------------

# The CLI of cloudspec at weft's pinned revision: $cloudspec, and its checkout $cloudspec_src at
# that revision.
cloudspec_cli() {
  rev=$(sed -n 's/^  CLOUDSPEC_REV: \([0-9a-f]\{40\}\)$/\1/p' "$root/Taskfile.yml")
  [ -n "$rev" ] || fail "$root/Taskfile.yml names no CLOUDSPEC_REV of 40 hex digits"
  cloudspec_src=$dir/cloudspec/src
  cloudspec=$dir/cloudspec/$rev/cloudspec
  [ -d "$cloudspec_src/.git" ] || { mkdir -p "$cloudspec_src" && git -C "$cloudspec_src" init -q; } ||
    fail "could not make the checkout $cloudspec_src"
  if [ "$(git -C "$cloudspec_src" rev-parse -q --verify HEAD 2> /dev/null)" != "$rev" ]; then
    if ! git -C "$cloudspec_src" cat-file -e "$rev^{commit}" 2> /dev/null; then
      say "fetching cloudspec $rev from $cloudspec_url"
      git -C "$cloudspec_src" fetch -q --depth 1 "$cloudspec_url" "$rev" ||
        fail "could not fetch $cloudspec_url at $rev"
    fi
    git -C "$cloudspec_src" checkout -q --detach "$rev" || fail "could not check out cloudspec $rev"
  fi
  [ -x "$cloudspec" ] && return 0
  say "building the cloudspec CLI at $rev"
  if command -v slot > /dev/null 2>&1; then
    (cd "$cloudspec_src" && slot --timeout 30m --fetch target/debug/cloudspec \
      cargo build -p cloudspec --bin cloudspec --locked) || fail "the build of cloudspec failed"
  else
    (cd "$cloudspec_src" && cargo build -p cloudspec --bin cloudspec --locked) ||
      fail "the build of cloudspec failed"
  fi
  [ -x "$cloudspec_src/target/debug/cloudspec" ] ||
    fail "no $cloudspec_src/target/debug/cloudspec after the build"
  mkdir -p "$(dirname "$cloudspec")"
  install -m 0755 "$cloudspec_src/target/debug/cloudspec" "$cloudspec"
}

# json <filter> <text>: jq's raw output of the filter over the text, empty when it does not read.
json() { printf '%s' "$2" | jq -r "$1" 2> /dev/null; }

# The member $1 of the first published payload of the answer $2, else of its response.
published() {
  json "[(.published // [])[].payload[\"$1\"]?, .response[\"$1\"]?] | map(select(. != null)) | first // empty" "$2"
}

# send <actor> <caller> <Command> <input> <outcome>[|<outcome>...]: the command as the actor
# with the caller attributes (a JSON object); fails unless it answers one of the outcomes. The
# answer in $answer, its outcome in $outcome.
send() {
  answer=$(curl -sS --max-time 20 -X POST "$url/weft/commands/$3" \
    -H 'Content-Type: application/json' \
    -H "X-Weft-Caller: {\"actor\": \"$1\", \"caller\": $2}" -d "$4" 2>&1) ||
    fail "$3: the control host did not answer: $answer"
  outcome=$(json '.outcome // empty' "$answer")
  case "|$5|" in
    *"|$outcome|"*) [ -n "$outcome" ] && say "$3: $outcome" && return 0 ;;
  esac
  fail "$3: expected outcome $5, the control host answered: $answer"
}

# post_as <actor> <caller> <path> <body file>: the bytes of the file to the path; the body in
# $answer, the status in $code.
post_as() {
  answer=$(curl -sS --max-time 30 -X POST "$url$3" -H 'Content-Type: application/json' \
    -H "X-Weft-Caller: {\"actor\": \"$1\", \"caller\": $2}" --data-binary "@$4" \
    -w '\n%{http_code}' 2>&1) || fail "POST $3: the control host did not answer: $answer"
  code=$(printf '%s\n' "$answer" | tail -n 1)
  answer=$(printf '%s\n' "$answer" | sed '$d')
}

tenant_file() { echo "$dir/tenant.env"; }
have() { sed -n "s/^$1=//p" "$(tenant_file)" 2> /dev/null | tail -n 1; }
keep() {
  (umask 077 && printf '%s=%s\n' "$1" "$2" >> "$(tenant_file)")
}

# The tenant, account, scope and quota steps and the formation steps, each once: tenant.env.
tenant_steps() {
  cloud_id=$(sed -n 's/^cloud_id=//p' "$dir/node.env")
  [ -n "$cloud_id" ] || fail "$dir/node.env names no cloud_id: run tools/local-weft.sh up"
  none='{}'
  [ -z "$(have egress_class)" ] || say "the tenant and formation steps ran before ($(tenant_file))"
  if [ -z "$(have cluster_id)" ]; then
    send weft.actors.ClusterOperator "$none" CreateDefaultCluster \
      "{\"cloud_id\": \"$cloud_id\", \"name\": \"default\", \"min_isolation\": \"None\", \"zones\": [\"z1\"]}" created
    keep cluster_id "$(published cluster_id "$answer")"
  fi
  if [ -z "$(have tenant_id)" ]; then
    send weft.actors.ClusterOperator "$none" CreateTenant '{"name": "local"}' created
    keep tenant_id "$(published tenant_id "$answer")"
  fi
  tenant_id=$(have tenant_id)
  if [ -z "$(have account_id)" ]; then
    send weft.actors.TenantOwner "{\"tenant_id\": \"$tenant_id\"}" CreateAccount \
      "{\"tenant_id\": \"$tenant_id\", \"name\": \"local\"}" created
    keep account_id "$(published account_id "$answer")"
  fi
  account_id=$(have account_id)
  if [ -z "$(have scope_id)" ]; then
    scopes=$(curl -fsS --max-time 10 "$url/weft/views/Scopes") || fail "the Scopes view does not answer"
    scope_id=$(json ".rows[] | select(.name == \"$account_id\" and .state == \"Open\") | .scope_id" "$scopes" | head -n 1)
    [ -n "$scope_id" ] || fail "no open scope named $account_id (account-opens-scope): $scopes"
    send weft.actors.ControlPlane "$none" RecordAccountScope \
      "{\"account_id\": \"$account_id\", \"scope_id\": \"$scope_id\"}" recorded
    keep scope_id "$scope_id"
  fi
  scope_id=$(have scope_id)
  if [ -z "$(have quota_id)" ]; then
    send weft.actors.ClusterOperator "$none" GrantTopQuota \
      "{\"account_id\": \"$account_id\", \"resource_class\": \"cpu\", \"limit\": 64}" granted
    keep quota_id "$(published quota_id "$answer")"
  fi
  [ -n "$(have principal_id)" ] || keep principal_id "$(cat /proc/sys/kernel/random/uuid)"
  caller="{\"tenant_id\": \"$tenant_id\", \"account_id\": \"$account_id\", \"scope_id\": \"$scope_id\", \"principal_id\": \"$(have principal_id)\"}"
  if [ -z "$(have formation_id)" ]; then
    send weft.actors.AccountAdmin "$caller" CreateFormation \
      "{\"scope_id\": \"$scope_id\", \"name\": \"local\", \"zones\": [\"z1\"], \"parity\": [], \"journeys\": []}" created
    keep formation_id "$(published formation_id "$answer")"
  fi
  formation_id=$(have formation_id)
  if [ -z "$(have pinned)" ]; then
    send weft.actors.AccountAdmin "$caller" PinFormation \
      "{\"scope_id\": \"$scope_id\", \"cluster_id\": \"$(have cluster_id)\", \"formation_id\": \"$formation_id\"}" pinned
    keep pinned "$(have cluster_id)"
  fi
  if [ -z "$(have environment_id)" ]; then
    send weft.actors.AccountAdmin "$caller" CreateEnvironment \
      "{\"formation_id\": \"$formation_id\", \"scope_id\": \"$scope_id\", \"name\": \"local\", \"protected\": false}" created
    keep environment_id "$(published environment_id "$answer")"
  fi
  environment_id=$(have environment_id)
  if [ -z "$(have artifact)" ]; then
    send weft.actors.Deployer "$caller" RegisterArtifact \
      "{\"artifact_digest\": \"sha256:weft-skeleton-process\", \"scope_id\": \"$scope_id\", \"kind\": \"Process\", \"size_bytes\": 1, \"signature\": \"sig\", \"signer_key_id\": \"k1\", \"built_from\": null}" registered
    keep artifact sha256:weft-skeleton-process
  fi
  if [ -z "$(have runtime_id)" ]; then
    send weft.actors.ClusterOperator "$none" RegisterRuntime \
      '{"name": "process", "version": "1", "package_kinds": ["Process"], "minimum_isolation": "None"}' registered
    keep runtime_id "$(published runtime_id "$answer")"
  fi
  if [ -z "$(have egress_class)" ]; then
    send weft.actors.ClusterOperator "$none" DefineResourceClass \
      '{"class_name": "egress", "category": "Network", "unit": "Count", "divisible": false, "sharing": ["Exclusive"], "scope": "Cluster", "lifetime": "Independent"}' 'defined|exists'
    keep egress_class egress
  fi
}

# The state of the instances of a part's workload, one word: started, refused <why>, or waiting
# <state>. Started: an instance Running on a node. Refused: a Failed instance, or its scheduling
# request declared unschedulable.
part_state() {
  ids=$(curl -fsS --max-time 10 "$url/weft/views/InstanceList?workload_id=$1" 2> /dev/null |
    jq -r '.rows[].instance_id' 2> /dev/null)
  [ -n "$ids" ] || { echo "waiting no-instance"; return 0; }
  all=$(curl -fsS --max-time 10 "$url/weft/views/Instances" 2> /dev/null) || {
    echo "waiting no-answer"
    return 0
  }
  requests=$(curl -fsS --max-time 10 "$url/weft/views/SchedulingRequests" 2> /dev/null) || requests='{"rows": []}'
  for id in $ids; do
    row=$(json ".rows[] | select(.instance_id == \"$id\")" "$all")
    state=$(json '.state // empty' "$row")
    case $state in
      Running)
        echo "started $id $(json '.node_id // empty' "$row") $(json '.health // empty' "$row")"
        return 0
        ;;
      Failed)
        echo "refused instance $id Failed"
        return 0
        ;;
    esac
    why=$(json ".rows[] | select(.instance_id == \"$id\") | select(.unschedulable_reason != null) | \"\(.unschedulable_reason) \(.unschedulable_detail // \"\")\"" "$requests" | head -n 1)
    [ -z "$why" ] || { echo "refused unschedulable: $why"; return 0; }
  done
  echo "waiting ${state:-unknown}"
}

# Step 0 of apply: when a file of the binding's stem names @OLLAMA@, the path of ollama on PATH in
# $ollama and the model store in $ollama_models; refuses when either is missing. Neither is
# committed in a binding: each host has its own.
local_runtime() {
  ollama= ollama_models=
  for f in "$bdir/$stem".*; do
    [ -f "$f" ] && grep -q '@OLLAMA@' "$f" && ollama=wanted
  done
  [ -n "$ollama" ] || return 0
  ollama=$(command -v ollama 2> /dev/null) || ollama=
  case $ollama in
    /*) ;;
    *) fail "the binding $base runs the local model runtime Ollama (@OLLAMA@) and no ollama is on PATH: install Ollama, or put its directory on PATH" ;;
  esac
  ollama_models=${OLLAMA_MODELS:-$HOME/.ollama/models}
  [ -d "$ollama_models" ] ||
    fail "the model store of Ollama, $ollama_models (OLLAMA_MODELS, else \$HOME/.ollama/models), is no directory; apply pulls no model"
}

apply() {
  bdir=$(cd "$(dirname "$binding")" && pwd)
  base=$(basename "$binding")
  stem=${base%.binding.yaml}
  [ "$stem" != "$base" ] || stem=${base%.*}
  local_runtime
  all_active || fail "the local weft does not run (units: $(for u in $units; do printf '%s ' "$u=$(unit_state "$u")"; done)): run tools/local-weft.sh up first"
  command -v jq > /dev/null 2>&1 || fail "apply needs jq"
  [ -f "$dir/node.env" ] || fail "no $dir/node.env: run tools/local-weft.sh up"
  node_id=$(sed -n 's/^node_id=//p' "$dir/node.env")
  nodes=$(curl -fsS --max-time 10 "$url/weft/views/Nodes") || fail "the Nodes view does not answer"
  node_name=$(json ".rows[] | select(.node_id == \"$node_id\") | .name" "$nodes")
  [ -n "$node_name" ] || fail "the control host holds no node $node_id: $nodes"

  cloudspec_cli
  arch=$cloudspec_src/$architecture
  [ -f "$arch" ] || fail "cloudspec $rev has no file $architecture"

  work=$dir/apply
  mkdir -p "$work"
  chmod 700 "$work"
  for f in "$bdir/$stem".*; do
    [ -f "$f" ] || continue
    sed -e "s|@WEFT_LOCAL_DIR@|$dir|g" -e "s|@OLLAMA@|$ollama|g" \
      -e "s|@OLLAMA_MODELS@|$ollama_models|g" -e "s|@HOME@|$HOME|g" "$f" > "$work/$(basename "$f")" ||
      fail "could not copy $f"
    say "copied $(basename "$f") to $work"
  done
  [ -z "$ollama" ] || say "the local model runtime: $ollama serve, model store $ollama_models"
  filled=$work/$base

  name=$(basename "$architecture" .yaml)
  say "the local node is $node_name ($node_id): a scope placed on host $node_name runs there"

  submission=$work/$name.submission.json
  rm -f "$submission"
  (cd "$cloudspec_src" && "$cloudspec" generate weft --from "$arch" --binding "$filled" \
    --out "$submission") > "$work/generate.log" 2>&1
  generated=$?
  [ -f "$submission" ] && [ "$generated" -le 1 ] || {
    cat "$work/generate.log" >&2
    fail "cloudspec generate weft exited $generated and wrote no submission"
  }
  say "cloudspec generate weft --from $architecture --binding $base: exit $generated, $(sha256sum "$submission" | cut -d' ' -f1)"
  submitted=$(cat "$submission")
  parts=$(json '.architecture.parts | to_entries[] | select(.value.kind == "process" or .value.kind == "snippet") | .key' "$submitted" | sort)
  [ -n "$parts" ] || fail "the architecture $architecture has no process or snippet part"

  tenant_steps
  digest=sha256:$(sha256sum "$submission" | cut -d' ' -f1)
  if applied_before "$digest"; then
    say "applied before: release $release_id ($release_state) of source $source_id runs this submission; not submitted again"
  else
    submit_and_apply
  fi

  code=0
  pending=
  for part in $parts; do
    workload=$(json ".parts[] | select(.part == \"$part\") | .workload_id" "$applied")
    if [ -z "$workload" ]; then
      rule=$(json ".coverage.steps[-1].entries[] | select(.object == \"parts.$part\") | \"\(.rule // .note // .status)\"" "$submitted")
      echo "part $part: refused (coverage: ${rule:-not applied})"
      code=1
    else
      pending="$pending $part=$workload"
    fi
  done
  wait_parts

  if [ "$name" = model-gateway-host ]; then
    invoke || code=1
  fi
  return "$code"
}

# applied_before <source digest>: the newest release of the formation in the environment (by
# created_at) is Applying, Live or Planned and runs the source of that digest: $release_id,
# $release_state, $source_id, and in $applied its parts with their workloads, from its steps, as
# the apply answers them. Another apply of the same file would replace that release with an equal
# one. An older release of that source was replaced by a newer one, so the file is applied again.
applied_before() {
  sources=$(curl -fsS --max-time 10 "$url/weft/views/DeploymentSources?scope_id=$scope_id") || return 1
  plans=$(curl -fsS --max-time 10 "$url/weft/views/Plans?environment_id=$environment_id") || return 1
  releases=$(curl -fsS --max-time 10 "$url/weft/views/Releases?environment_id=$environment_id") || return 1
  found=$(printf '%s\n%s\n%s\n' "$sources" "$plans" "$releases" | jq -rs --arg d "$1" --arg f "$formation_id" '
    ([.[0].rows[] | select(.source_digest == $d and .formation_id == $f) | .source_id]) as $s
    | ([.[1].rows[] | select(.source_id as $id | $s | any(.[]; . == $id)) | {plan_id, source_id}]) as $p
    | [.[2].rows[] | select(.formation_id == $f)] | sort_by(.created_at) | last // empty
    | select(.state == "Applying" or .state == "Live" or .state == "Planned")
    | . as $r | ($p[] | select(.plan_id == $r.plan_id)) as $q
    | "\($r.release_id) \($r.state) \($q.source_id)"' 2> /dev/null)
  [ -n "$found" ] || return 1
  set -- $found
  release_id=$1 release_state=$2 source_id=$3
  steps=$(curl -fsS --max-time 10 "$url/weft/views/ReleaseSteps?release_id=$release_id") || return 1
  applied=$(json "{release_id: \"$release_id\", parts: [.rows[] | {part: .component, workload_id}]}" "$steps")
}

# The submission's source, plan, its result and the apply: the apply's answer in $applied. A
# refused apply prints each part refused with the refusal and fails.
submit_and_apply() {
  deployer=weft.actors.Deployer
  post_as "$deployer" "$caller" "/cloudspec/submissions?formation_id=$formation_id" "$submission"
  [ "$code" = 202 ] || fail "the submission was refused, $code: $answer"
  source_id=$(published source_id "$answer")
  say "submitted: source $source_id"
  send "$deployer" "$caller" PlanFromSource \
    "{\"source_id\": \"$source_id\", \"scope_id\": \"$scope_id\", \"environment_id\": \"$environment_id\"}" planned
  plan_id=$(published plan_id "$answer")
  added=$(printf '%s\n' "$parts" | jq -R . | jq -s -c .)
  send weft.actors.ReleaseController "$caller" RecordPlanResult \
    "{\"plan_id\": \"$plan_id\", \"live_release_id\": null, \"diff\": {\"added\": $added, \"changed\": [], \"removed\": []}, \"simulation\": {\"reachability\": [], \"violations\": []}}" passed
  printf '{"strategy": "Replace"}' > "$work/apply.json"
  post_as "$deployer" "$caller" "/cloudspec/plans/$plan_id/apply" "$work/apply.json"
  applied=$answer
  if [ "$code" != 202 ]; then
    why=$(json '.refusal // .outcome // .error // empty' "$applied")
    for part in $parts; do
      echo "part $part: refused (apply $code ${why:-$applied})"
    done
    fail "the apply was refused, $code: $applied"
  fi
  say "applied: release $(json '.release_id' "$applied")"
  json '.retired[]? | "replaced: workload \(.workload_id) of part \(.component) retired"' "$applied" |
    while IFS= read -r line; do say "$line"; done
}

# Waits for each part=workload of $pending until it started or was refused, and prints it; a
# part that did neither within $part_limit s is printed as not started. Sets $code to 1 when a
# part did not start.
wait_parts() {
  i=0
  while [ -n "$pending" ]; do
    left=
    for entry in $pending; do
      part=${entry%%=*}
      workload=${entry#*=}
      set -- $(part_state "$workload")
      case $1 in
        started)
          echo "part $part: started on node $node_name (instance $2, health ${4:-unknown})"
          ;;
        refused)
          shift
          echo "part $part: refused ($*)"
          code=1
          ;;
        *)
          left="$left $entry"
          ;;
      esac
    done
    pending=$left
    [ -n "$pending" ] || break
    i=$((i + 1))
    if [ "$i" -gt "$part_limit" ]; then
      for entry in $pending; do
        part=${entry%%=*}
        set -- $(part_state "${entry#*=}")
        shift
        echo "part $part: not started within ${part_limit}s ($*)"
      done
      code=1
      break
    fi
    sleep 1
  done
}

# One invoke through the gateway on 127.0.0.1:8400 with each model of its list, a local one and
# a remote one alike. The GET carries Content-Length: 0. A local model's first answer loads the
# model, so each invoke may take up to 150 s; the binding gives the gateway 120 s.
invoke() {
  gateway=$gateway_url
  i=0
  until models=$(curl -fsS --max-time 5 -H 'Content-Length: 0' "$gateway/models" 2> /dev/null); do
    i=$((i + 1))
    [ "$i" -le "$wait_limit" ] || { echo "invoke: the gateway does not answer GET $gateway/models"; return 1; }
    sleep 1
  done
  echo "GET $gateway/models: $models"
  listed=$(json '.models[] | "\(.name)@\(.version)"' "$models")
  [ -n "$listed" ] || { echo "invoke: the gateway lists no model"; return 1; }
  invoked=0
  for entry in $listed; do
    model=${entry%@*}
    model_version=${entry##*@}
    body="{\"model\": \"$model\", \"version\": \"$model_version\", \"input\": \"Say hello to the local weft in one short sentence.\"}"
    echo "POST $gateway/invoke $body"
    answer=$(curl -sS --max-time 150 -X POST "$gateway/invoke" -H 'Content-Type: application/json' \
      -d "$body" -w '\n%{http_code}' 2>&1) || {
      echo "invoke: no answer: $answer"
      invoked=1
      continue
    }
    status_code=$(printf '%s\n' "$answer" | tail -n 1)
    echo "answer $status_code: $(printf '%s\n' "$answer" | sed '$d')"
    [ "$status_code" = 200 ] || invoked=1
  done
  return "$invoked"
}

# The command that enters a value of the secret $secret_name in the account's scope; run by the
# operator, who types or pipes the value: this script never sees it.
secret() {
  scope=$(sed -n 's/^scope_id=//p' "$dir/tenant.env" 2> /dev/null)
  [ -n "$scope" ] || fail "$dir/tenant.env names no scope_id: run tools/local-weft.sh apply first"
  say "enter the value of $secret_name with (it reads standard input; a terminal does not echo):"
  echo "$dir/bin/weft secret set $secret_name --control $url --scope $scope"
  say "it prints the secret's name and version only; a provider of --secret-scope $scope reads it"
}

case $action in
  up) up ;;
  down) down ;;
  status) status ;;
  apply) apply ;;
  secret) secret ;;
esac
