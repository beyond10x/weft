#!/bin/sh
# One local weft on this machine: a substrate daemon, the control host, one node agent and a stub
# model provider, each a transient unit of the user's systemd manager, so they outlive the shell
# that started them; and the apply of a cloudspec architecture with a binding onto it.
#
# Usage: tools/local-weft.sh up|down|status|catalog
#        tools/local-weft.sh apply <architecture> <binding>
#        tools/local-weft.sh secret <name> [<key>]
#        tools/local-weft.sh probe [<name>@<version>]
#
#   up      1. Exits 0 when the four units already run, after the gpu class and the catalog of
#              step 6.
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
#              ClusterStore: an encrypted file and its key of mode 0600 in secrets/), the
#              providers of the state directory's providers.json (on every up the providers
#              file is copied there, or the file there kept: see Environment), which the
#              control host reads again every second; --providers). The providers' secrets are read as the Platform secrets of the open
#              scope marked as the platform's (step 5 of apply opens it; cloudspec 7cc0c24).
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
#              Then the catalog seed of catalog below, on every up too.
#           7. The node agent as unit weft-local-agent with that node and token, the daemon's
#              socket and --host-processes on the daemon's cgroup root, as this user. A restart on
#              a node that joined before answers token-used and goes on. Ready at its first
#              opened hello in agent.jsonl.
#           8. The stub model provider (model-provider-stub) as unit weft-local-provider on
#              127.0.0.1:$provider_port, the provider a binding of the local weft names. No part
#              of an architecture: cloudspec's model-gateway-host names the provider as external.
#              Port 8402 is left to the part local-models, which an apply starts.
#   catalog Seeds the catalog on the running control host (also a step of up, 6): the engine
#           cortex (github.com/beyond10x/cortex, release $cortex_version) registered for the
#           offering kind knowledge (RegisterEngine as ClusterOperator), unless EngineList holds a
#           Registered cortex that serves knowledge; the offering knowledge published on it
#           (PublishOffering; the control host files it under the category ai of its kind and
#           answers published-ai, cloudspec 9b2cd64), unless OfferingEngines holds an offering of
#           that name (name-taken counts as done). Then prints each offering of OfferingCatalog
#           with its kind, its category (none on an offering published before 9b2cd64) and its
#           engine. Needs jq; exits 1 when the control host does not answer.
#   down    Stops the four units and keeps the state directory. The parts an apply started are
#           host processes of the substrate daemon and end with it; after the next up the node
#           agent records their instances failed when its session opens, and the next apply of
#           the same file starts them again.
#   status  Prints each unit's state, the control host's address, the addresses of the gateway and
#           the pool of model-gateway-host, the environment of a console that reads all three
#           (WEFT_CONTROL_URL, WEFT_GATEWAY_URL, WEFT_POOL_URL; website/docs/run/consoles.md),
#           the nodes of GET /weft/views/Nodes and, when the control host answers, each provider
#           of GET /weft/providers (as ClusterOperator) with its state, its reason and its
#           secret's name, and each member of a provider with its state, its reason and its
#           secret's name; names only, never a value. Exits 0 when the four units run and the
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
#              CreateTenant, CreateAccount; the platform's scope (OpenScope {name: platform,
#              platform: true} as ClusterOperator, or the open scope already marked) recorded as
#              the account's scope (RecordAccountScope), so the account's parts are parts of the
#              platform, which a Platform secret may be granted to; GrantTopQuota (cpu 64); then
#              in the account: CreateFormation, PinFormation to the cluster, CreateEnvironment,
#              the process artifact, the runtime process (isolation None), the resource class
#              egress. Each identity is written to tenant.env as it is made, and a step whose
#              identity is there is not sent again.
#           6. Once (tenant.env, trust_domain_id): CreateTrustDomain weft.local of the cloud as
#              ClusterOperator, under which the control host issues the identity document of a
#              start that gets secrets. "cluster-has-trust-domain" counts as done.
#           7. When a file of the binding's stem is <stem>.members.json (the members of the
#              credential pool): first the providers file is copied again to the state
#              directory's providers.json, or the file there kept, as up does (see
#              Environment; which the binding gives pool and gateway with
#              --providers), and each member of a provider there that contributes credentials
#              is added to the copied members file, once per model it serves, with its
#              provider_id (the provider's name), member_id (its secret; with models,
#              <secret>.<model> for each), secret (claude-<account> for a member named by
#              account), model and cap, and printed; the pool
#              adds the file's members at its start (AddMember). When the providers file names a
#              pod in a runpod entry's settings.pods, the entry's secret is added to the
#              submission as a grant to $secret_reader as the variable the gateway reads it from
#              (runpod-api-key as RUNPOD_API_KEY), unless that part has a grant of it already,
#              and so is each pod's key_secret, the key of its vLLM server (pod-a-vllm-key as
#              POD_A_VLLM_KEY); with no pod named the submission stays as generated. Then each secret the submission
#              grants (cloudspec 7cc0c24: generate weft writes a variable of a host process from a
#              secret as a grant on its part, such as model-credential-a as MODEL_CREDENTIAL_A of
#              gateway in cloudspec's fixtures/weft/model-gateway-host-secrets.yaml), a DNS label,
#              is made in the platform's scope without a value as a Platform secret when the scope
#              has none of that name (CreateSecret, backend cluster-store); its identity is
#              written to tenant.env (secret_<name>, - as _) and not sent again. The apply grants
#              it from the submission: this script sends no GrantSecret. Each grant is printed
#              with the key it asks for (cloudspec 48a2311: the key the grant names, such as
#              MODEL_CREDENTIAL_A; value when it names none) and the command that enters a value
#              under that key, tools/local-weft.sh secret <name> <key>. A member's secret is
#              granted by the control host itself (story claude-member-secrets: weft-control's
#              GrantPlatformSecret to the part $secret_reader once the platform's scope holds the
#              secret, which it makes for a member named by account): it is printed with the
#              Active grant it holds, whose new value starts the part again like a granted
#              secret's, or as not granted yet (the control host grants it once the secret exists
#              and $secret_reader is defined; the next apply starts $secret_reader with it).
#              This script sends no grant of it. Then the first environment
#              file of each granted part (the architecture's, with ${home} as $HOME) must not
#              exist: weft writes the granted values into a file it makes, mode 0600, for each
#              start, and removes it after; an existing file is refused (exit 1) and named.
#           8. POST /cloudspec/submissions?formation_id=..., PlanFromSource, RecordPlanResult as
#              the ReleaseController, POST /cloudspec/plans/<plan>/apply. Not when the newest
#              release of the environment is Applying, Live or Planned and runs a source of the
#              same digest, and the Enabled versions of the granted secrets (ids only, from GET
#              /weft/views/SecretVersions) are those of the last apply (apply/<name>.versions):
#              its parts are read from its steps, since an apply of the same file would replace
#              that release with an equal one and start every part again. A part of that release
#              that does not run (its instance Failed, Exited or Evicted, or declared
#              unschedulable: after down and up the node agent records the instances it no longer
#              runs failed) applies the same file again, so it starts again. A value entered since
#              the last apply applies the same file again, so the part granted it starts again
#              and gets it. A changed submission is applied: weft replaces the release the
#              environment runs, retiring its workloads and stopping their instances, and each
#              retired workload is printed.
#           9. Prints each workload part as started (its instance runs on the node) or refused,
#              by name: a part the coverage refuses, a refused apply, an instance that failed or
#              was declared unschedulable. A part that did neither within $part_limit s is
#              printed as not started.
#          10. When the architecture is named model-gateway-host (its `architecture:`, as the
#              secrets fixture of cloudspec names it too): GET /models of the gateway on
#              127.0.0.1:8400, then one POST /invoke with each model it lists, and each answer.
#   secret  <name> is a secret name (a DNS label), <key> the key a grant of it asks for (letters,
#           digits, -, _ and ., 1 to 253, not . or ..; apply prints it for each grant). Prints the
#           one command the operator runs to enter its value: bin/weft secret set <name>
#           [--key <key>] --control <url> --scope <the scope of tenant.env, the platform's>.
#           That command reads the value from standard input (no echo on a terminal), makes a
#           Platform secret of that name when the scope has none, sends AddSecretVersion with the
#           value under <key> (value without one) and prints the name and version only. A
#           provider reads it at once; a secret the submission grants reaches its part at the
#           next apply.
#           This script never reads, writes or prints a value. Exits 1 before apply made the
#           scope.
#   probe   A smoke test of the gateway on 127.0.0.1:8400: POST /probe for each model of its GET
#           /models, or for the one model <name>@<version> given; the gateway sends its fixed short
#           input through the model's route. Prints one line per model with the status, the route
#           (or no route), the member (hosted), the duration and the refusal or error. Exits 0
#           when every probe answered 2xx, 1 when one did not or the gateway does not answer.
#
# Environment: WEFT_LOCAL_DIR, the state directory (default $HOME/.local/state/weft-local);
# WEFT_LOCAL_PORT, the control host's port on 127.0.0.1 (default 7480); CLOUDSPEC_URL, the
# remote cloudspec is fetched from (default https://github.com/beyond10x/cloudspec);
# WEFT_LOCAL_PROVIDERS, the providers file copied to the state directory's providers.json by up
# and apply (default deploy/local/providers.local.json when it exists, which is not committed and
# holds the operator's own members; with neither, the state directory's providers.json is kept,
# and only a state directory without one gets the committed example deploy/local/providers.json;
# the output names the file taken and why). The daemon's socket is in $XDG_RUNTIME_DIR/weft-local/. A
# bad argument exits 2, a failed step 1; apply exits 1 when a part did not start or the invoke
# failed.
set -u
LC_ALL=C
export LC_ALL

usage() {
  echo "usage: tools/local-weft.sh up|down|status|catalog"
  echo "       tools/local-weft.sh apply <architecture> <binding>"
  echo "       tools/local-weft.sh secret <name> [<key>]"
  echo "       tools/local-weft.sh probe [<name>@<version>]"
  echo "  up      build, start the substrate daemon, the control host, a node agent and a stub"
  echo "          model provider as user units"
  echo "  down    stop the units, keep the state"
  echo "  status  print the units, the control host's address and its nodes"
  echo "  catalog register the engine cortex and publish the offering knowledge (category ai) on"
  echo "          the running control host, once; print the offerings with category and engine"
  echo "  apply   generate the submission of <architecture> (a path in cloudspec's tree at the"
  echo "          pinned CLOUDSPEC_REV) with <binding>, submit, plan and apply it, print each part"
  echo "          as started or refused"
  echo "  secret  print the command that enters the value of the secret <name> into the"
  echo "          control host's store under <key> (default value), the key apply names for"
  echo "          each grant (read from standard input, never echoed)"
  echo "  probe   send the gateway's probe for each model (or the one given), print the route,"
  echo "          status, member and duration; exit 0 when every probe answered 2xx"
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
  up | down | status | catalog)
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
    [ $# -eq 2 ] || [ $# -eq 3 ] || bad "secret takes one or two arguments, secret <name> [<key>], got $(($# - 1))"
    action=secret
    secret_name=$2
    secret_key=${3-}
    case $secret_name in
      -* | *- | *[!a-z0-9-]*) bad "the secret name '$secret_name' is not a DNS label (a-z, 0-9, - inside)" ;;
    esac
    [ "${#secret_name}" -ge 1 ] && [ "${#secret_name}" -le 63 ] ||
      bad "the secret name '$secret_name' is not 1 to 63 characters"
    if [ $# -eq 3 ]; then
      case $secret_key in
        '' | . | .. | *[!A-Za-z0-9._-]*) bad "the key '$secret_key' is not 1 to 253 letters, digits, -, _ and . (not . or ..)" ;;
      esac
      [ "${#secret_key}" -le 253 ] || bad "the key '$secret_key' is longer than 253 characters"
    fi
    ;;
  probe)
    [ $# -le 2 ] || bad "probe takes at most one argument, probe [<name>@<version>], got $(($# - 1))"
    action=probe
    probe_model=${2:-}
    case $probe_model in
      '') ;;
      @* | *@ | *[!A-Za-z0-9@._:-]*) bad "the model '$probe_model' is not <name>@<version>" ;;
      *@*) ;;
      *) bad "the model '$probe_model' is not <name>@<version>" ;;
    esac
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
# The part that calls the provider with a member's credential (cloudspec's model-gateway-host gives
# it the environment file and the egress): a member's secret no grant of the submission names does
# not reach it.
secret_reader=gateway

version=0.29.0
asset=substrate-daemon-$version-x86_64-unknown-linux-musl
sha256=163b214aba056950c2be1519eb947371497916997b53de6e8363fcaa1ac95bd4
release_url=https://github.com/beyond10x/substrate/releases/download/$version/$asset.tar.gz
wait_limit=30
# The engine of the offering knowledge (seed_catalog): a release of cortex.
cortex_version=0.9.1
knowledge_summary="A knowledge store: one EKR store per instance, fed on a schedule by the sources its spec connects."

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
    if providers=$(curl -fsS --max-time 5 -H "$operator" "$url/weft/providers" 2> /dev/null); then
      echo "providers (GET $url/weft/providers):"
      print_providers "$providers" | sed 's/^/  /'
    fi
  else
    echo "control host: $url does not answer"
    code=3
  fi
  return "$code"
}

# Each provider of a GET /weft/providers body, one line with its state, reason and secret's name,
# then a line for each of its members; the body as it came when jq is missing. The route names no
# value.
print_providers() {
  if command -v jq > /dev/null 2>&1; then
    printf '%s\n' "$1" | jq -r '
      def said: "\(.state)\(if .reason then ", " + .reason else "" end)";
      .rows[] | "provider \(.name) (\(.adapter)): \(said)\(if .secret then ", secret " + .secret else "" end)",
        (.members[]? | "  member \(.member_id): \(said), secret \(.secret)")' 2> /dev/null ||
      printf '%s\n' "$1"
  else
    printf '%s\n' "$1"
  fi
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
  providers_file
  set -- --secret-store "$dir/secrets" --providers "$dir/providers.json"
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

# The providers file providers.json in the state directory, which the control host reads
# (--providers) and reads again every second: names of secrets only, never a value. Copied from
# $WEFT_LOCAL_PROVIDERS when set, else from deploy/local/providers.local.json when it exists (not
# committed: the operator's own members, so their account names stay out of the repository). With
# neither, the state directory's providers.json is kept as it is (story
# local-weft-providers-source: a tree without the local file must not replace the providers of a
# running local weft), and only a state directory without one gets the committed example
# deploy/local/providers.json. Prints which file it took and why; once for each run of this script.
providers_file() {
  [ -z "${providers_copied:-}" ] || return 0
  providers_copied=1
  if [ -n "${WEFT_LOCAL_PROVIDERS:-}" ]; then
    source_file=$WEFT_LOCAL_PROVIDERS
    why="(WEFT_LOCAL_PROVIDERS)"
  elif [ -f "$root/deploy/local/providers.local.json" ]; then
    source_file=$root/deploy/local/providers.local.json
    why="(it exists)"
  elif [ -f "$dir/providers.json" ]; then
    say "providers: $dir/providers.json kept: no WEFT_LOCAL_PROVIDERS and no $root/deploy/local/providers.local.json"
    return 0
  else
    source_file=$root/deploy/local/providers.json
    why="(the committed example: no WEFT_LOCAL_PROVIDERS, no $root/deploy/local/providers.local.json and no $dir/providers.json yet)"
  fi
  install -m 0600 "$source_file" "$dir/providers.json.new" &&
    mv -f "$dir/providers.json.new" "$dir/providers.json" ||
    fail "could not copy $source_file to $dir/providers.json"
  say "providers: $source_file $why copied to $dir/providers.json"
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

# The catalog of the local weft (story managed-catalog-ai): the engine cortex
# (https://github.com/beyond10x/cortex, release $cortex_version: knowledge instances, each one EKR
# store) for the offering kind knowledge, and the offering knowledge on it. The control host files
# it under the category of its kind, ai (PublishOffering answers published-ai, cloudspec 9b2cd64).
# Sent on every up after the operator steps and by catalog. An engine cortex that is Registered and
# serves knowledge (EngineList) is used again; an offering named knowledge (OfferingEngines) is not
# published again, and name-taken counts as done. Then each offering of OfferingCatalog is
# printed with its category (none on an offering published before cloudspec 9b2cd64) and engine.
seed_catalog() {
  command -v jq > /dev/null 2>&1 || fail "jq is missing: the catalog seed reads the views with it"
  engines=$(curl -fsS --max-time 10 -H "$operator" "$url/weft/views/EngineList" 2>&1) ||
    fail "the control host does not answer GET $url/weft/views/EngineList: $engines"
  engine_id=$(json '[.rows[] | select(.name == "cortex" and .state == "Registered"
    and ((.kinds // []) | index("knowledge")))][0].engine_id // empty' "$engines")
  if [ -n "$engine_id" ]; then
    say "engine cortex: registered before ($engine_id)"
  else
    command_as_operator RegisterEngine \
      "{\"name\": \"cortex\", \"version\": \"$cortex_version\", \"kinds\": [\"knowledge\"]}" registered
    engine_id=$(published engine_id "$answer")
    [ -n "$engine_id" ] || fail "RegisterEngine answered no engine_id: $answer"
    say "engine cortex: registered ($engine_id)"
  fi
  offerings=$(curl -fsS --max-time 10 -H "$operator" "$url/weft/views/OfferingEngines" 2>&1) ||
    fail "the control host does not answer GET $url/weft/views/OfferingEngines: $offerings"
  if [ -n "$(json '[.rows[] | select(.name == "knowledge")][0].offering_id // empty' "$offerings")" ]; then
    say "offering knowledge: published before"
  else
    command_as_operator PublishOffering \
      "{\"name\": \"knowledge\", \"kind\": \"knowledge\", \"summary\": \"$knowledge_summary\", \"engine_id\": \"$engine_id\"}" \
      'published-ai|name-taken'
    offerings=$(curl -fsS --max-time 10 -H "$operator" "$url/weft/views/OfferingEngines" 2>&1) ||
      fail "the control host does not answer GET $url/weft/views/OfferingEngines: $offerings"
  fi
  engines=$(curl -fsS --max-time 10 -H "$operator" "$url/weft/views/EngineList" 2>&1) ||
    fail "the control host does not answer GET $url/weft/views/EngineList: $engines"
  catalog=$(curl -fsS --max-time 10 -H "$operator" "$url/weft/views/OfferingCatalog" 2>&1) ||
    fail "the control host does not answer GET $url/weft/views/OfferingCatalog: $catalog"
  listed=$(jq -rn --argjson c "$catalog" --argjson o "$offerings" --argjson e "$engines" '
    ($e.rows | map({key: .engine_id, value: "\(.name) \(.version)"}) | from_entries) as $engine
    | ($o.rows | map({key: .offering_id, value: .engine_id}) | from_entries) as $on
    | $c.rows[] | "offering \(.name) (kind \(.kind)): category \(.category // "none"), engine \($engine[$on[.offering_id] // ""] // "unknown")"
  ' 2>&1) || fail "the views of the catalog do not read: $listed"
  printf '%s\n' "$listed" | while IFS= read -r line; do [ -z "$line" ] || say "$line"; done
}

# catalog: the seed on a control host that answers, the units' state aside.
catalog() {
  curl -fsS --max-time 5 -o /dev/null "$url/openapi.json" 2> /dev/null ||
    fail "the control host does not answer on $url: run tools/local-weft.sh up first"
  seed_catalog
}

up() {
  if all_active; then
    say "already running at $url"
    providers_file
    define_gpu_class
    seed_catalog
    status
    exit 0
  fi
  stop_units
  if listens "$port"; then
    fail "something listens on port $port already: set WEFT_LOCAL_PORT to a free port"
  fi
  for tool in systemd-run systemctl curl jq ss sha256sum /usr/bin/bwrap /usr/bin/socat; do
    command -v "$tool" > /dev/null 2>&1 || fail "$tool is missing"
  done
  mkdir -p "$dir"
  chmod 700 "$dir"
  build
  start_substrate
  start_control
  operator_steps
  define_gpu_class
  seed_catalog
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
    scope_id=$(json '.rows[] | select(.platform == true and .state == "Open") | .scope_id' "$scopes" | head -n 1)
    if [ -z "$scope_id" ]; then
      send weft.actors.ClusterOperator "$none" OpenScope \
        '{"name": "platform", "placement": null, "platform": true}' opened
      scope_id=$(published scope_id "$answer")
    fi
    [ -n "$scope_id" ] || fail "no open scope marked as the platform's: $scopes"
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

# The parts of $applied (an earlier release's, from applied_before) that do not run, by name, one
# line each: an instance Failed, Exited or Evicted, or declared unschedulable (part_state). A part
# still on its way (Pending, Scheduled, Starting) counts as running.
stopped_parts() {
  json '.parts[] | "\(.part)=\(.workload_id)"' "$applied" | while IFS= read -r entry; do
    part=${entry%%=*}
    set -- $(part_state "${entry#*=}")
    case "$1 ${2:-}" in
      refused* | "waiting Failed" | "waiting Exited" | "waiting Evicted") echo "$part" ;;
    esac
  done
}

# Step 6 of apply: the trust domain of the cloud, once (tenant.env).
trust_domain_step() {
  [ -z "$(have trust_domain_id)" ] || return 0
  send weft.actors.ClusterOperator "$none" CreateTrustDomain \
    "{\"cloud_id\": \"$cloud_id\", \"name\": \"weft.local\", \"signing_key_ref\": \"local-key-1\", \"document_ttl_seconds\": 600}" \
    'created|cluster-has-trust-domain'
  id=$(published trust_domain_id "$answer")
  keep trust_domain_id "${id:-existing}"
}

# Step 7 of apply, first: when the binding has a members file, the providers file (providers_file)
# copied again to providers.json in the state directory, or the file there kept, and each member of a provider there that
# contributes credentials added to the copied members file, once for each model it serves:
# member_id the member's secret (with models, <secret>.<model> for each), secret the member's
# secret, the model and cap, provider_id the provider's name, unless the file names that member
# already. The pool adds the members of that file at its start (AddMember), with their
# provider_id, so a pool that starts again holds them again; the control host grants their
# secrets.
provider_members() {
  members=$work/$stem.members.json
  [ -f "$members" ] || return 0
  providers_file
  added=$(jq -c --slurpfile p "$dir/providers.json" '(map(.member_id)) as $ids
    | [$p[0][] | select(any(.contributes[]?; . == "credentials")) | .name as $id
      | (.settings.members // [])[] | . as $m
      | ($m.secret // "claude-\($m.account)") as $secret
      | (if has("models") then .models[] | {member_id: "\($secret).\(.)", model: .}
         else {member_id: $secret, model} end)
      | select(.member_id as $s | $ids | index($s) | not)
      | {member_id, secret: $secret, model, cap: $m.cap, remaining: 100000000, resets_at: 0, provider_id: $id}]' \
    "$members" 2> /dev/null) || fail "$members or $dir/providers.json is no JSON list"
  [ "$added" != '[]' ] || return 0
  jq -c --argjson a "$added" '. + $a' "$members" > "$members.new" && mv -f "$members.new" "$members" ||
    fail "could not add the providers' members to $members"
  json '.[] | "provider \(.provider_id): member \(.member_id) (model \(.model), cap \(.cap)) added to the members of the pool"' "$added" |
    while IFS= read -r line; do say "$line"; done
}

# Step 7 of apply, then (story runpod-key-to-gateway): when the submission has the process part
# $secret_reader and the providers file (providers_file) names a pod in a runpod entry's
# settings.pods, the entry's secret is added to that part's grants in the submission as the
# variable the gateway reads it from, its name in capitals with - as _ (runpod-api-key as
# RUNPOD_API_KEY): {secret, mode EnvVar, target, pin Latest}, the grant cloudspec writes for a
# variable of a host process from a secret. A part that has a grant of that secret already keeps
# it. With no pod named the submission stays as cloudspec wrote it. Each pod that names key_secret
# (story runpod-pod-command: the secret of its vLLM server's API key, which the gateway sends to
# the pod) gives that secret the same way (pod-a-vllm-key as POD_A_VLLM_KEY). Names only:
# grant_steps makes the secret, the apply grants it (an Active grant of the same secret, identity
# and variable from an earlier build is kept), and its value stays in the secret store.
pod_grants() {
  [ "$(json ".architecture.parts[\"$secret_reader\"].kind // empty" "$submitted")" = process ] || return 0
  providers_file
  # One line per secret, tab-separated, the secret last: <provider> entry <pods> <secret> for the
  # entry's own, <provider> pod <pod id> <key_secret> for each pod's key.
  pods=$(jq -r '.[] | select(.adapter == "runpod" and ((.settings.pods // []) | length) > 0) | .name as $n
    | (if (.secret | type) == "string" then "\($n)\tentry\t\(.settings.pods | length)\t\(.secret)" else empty end),
      (.settings.pods[] | select(has("key_secret") and .key_secret != null) | "\($n)\tpod\t\(.id)\t\(.key_secret)")' \
    "$dir/providers.json" 2> /dev/null) ||
    fail "$dir/providers.json is no JSON list"
  tab=$(printf '\t')
  while IFS=$tab read -r provider kind detail secret; do
    [ -n "$secret" ] || continue
    case $kind:$secret in
      pod:-* | pod:*- | pod:*[!a-z0-9-]*) fail "the runpod provider $provider: pod $detail names the secret '$secret' as key_secret, and it is not a DNS label (a-z, 0-9, - inside)" ;;
      *:-* | *:*- | *:*[!a-z0-9-]*) fail "the runpod provider $provider names the secret '$secret', and it is not a DNS label (a-z, 0-9, - inside)" ;;
    esac
    target=$(printf '%s' "$secret" | tr 'a-z-' 'A-Z_')
    if [ "$kind" = pod ]; then
      say "provider $provider: pod $detail names its key's secret $secret: the gateway reads it as $target"
    else
      say "provider $provider names $detail pod(s): the gateway reads its secret $secret as $target"
    fi
    [ "$(json "any((.architecture.parts[\"$secret_reader\"].grants // [])[]; .secret == \"$secret\")" "$submitted")" = false ] ||
      continue
    jq -c --arg p "$secret_reader" --arg s "$secret" --arg t "$target" \
      '.architecture.parts[$p].grants = ((.architecture.parts[$p].grants // []) + [{secret: $s, mode: "EnvVar", target: $t, pin: "Latest"}])' \
      "$submission" > "$submission.new" && mv -f "$submission.new" "$submission" ||
      fail "could not add the grant of $secret to $secret_reader to $submission"
    # The control host refuses a submission whose digests.architecture is not the SHA-256 of the
    # architecture's canonical JSON (keys sorted, no white space: jq -S -c), so the added grant
    # writes the digest again.
    arch_digest=sha256:$(jq -S -c -j '.architecture' "$submission" | sha256sum | cut -d' ' -f1)
    jq -c --arg d "$arch_digest" '.digests.architecture = $d' "$submission" > "$submission.new" &&
      mv -f "$submission.new" "$submission" ||
      fail "could not write the architecture digest of $submission"
    submitted=$(cat "$submission")
  done <<EOF
$pods
EOF
}

# Step 7 of apply: the secrets the submission grants (cloudspec 7cc0c24: generate weft writes a
# variable of a host process from a secret as a grant on its part, {secret, mode, target, pin}),
# each made once without a value as a Platform secret of the platform's scope (tenant.env); the
# apply grants them (weft-bin's cloudspec_apply), so this script sends no GrantSecret. Then the
# first environment file of each granted part must not exist. A member's secret of the members
# file that no part of the submission is granted is the control host's to grant (weft-control's
# GrantPlatformSecret, story claude-member-secrets): named with the Active grant it holds, and
# counted as granted, or as not granted yet. The secrets in $granted, the granted parts in
# $granted_parts.
grant_steps() {
  granted= granted_parts=
  grants=$(json '.architecture.parts | to_entries[] | .key as $part | (.value.grants // [])[] | "\($part) \(.secret) \(.target) \(.key // "value")"' "$submitted")
  backend_id=
  while IFS=' ' read -r part secret target secret_key; do
    [ -n "$secret" ] || continue
    case $secret in
      -* | *- | *[!a-z0-9-]*) fail "the submission grants '$secret' to $part, and it is not a DNS label (a-z, 0-9, - inside)" ;;
    esac
    key=$(printf '%s' "$secret" | tr '-' '_')
    case " $granted " in *" $secret "*) ;; *) granted="$granted $secret" ;; esac
    case " $granted_parts " in *" $part "*) ;; *) granted_parts="$granted_parts $part" ;; esac
    if [ -z "$(have "secret_$key")" ]; then
      listed=$(curl -fsS --max-time 10 "$url/weft/views/Secrets?scope_id=$scope_id") ||
        fail "the Secrets view does not answer"
      secret_id=$(json ".rows[] | select(.name == \"$secret\" and .scope == \"Platform\" and .state != \"Deleted\") | .secret_id" "$listed" | head -n 1)
      if [ -z "$secret_id" ]; then
        if [ -z "$backend_id" ]; then
          backends=$(curl -fsS --max-time 10 "$url/weft/views/SecretBackends") ||
            fail "the SecretBackends view does not answer"
          backend_id=$(json '.rows[] | select(.name == "cluster-store") | .backend_id' "$backends" | head -n 1)
          [ -n "$backend_id" ] || fail "the control host has no backend cluster-store (--secret-store): $backends"
        fi
        send weft.actors.AccountAdmin "$caller" CreateSecret \
          "{\"scope_id\": \"$scope_id\", \"scope\": \"Platform\", \"path\": null, \"name\": \"$secret\", \"backend_id\": \"$backend_id\"}" created
        secret_id=$(published secret_id "$answer")
      fi
      [ -n "$secret_id" ] || fail "no secret_id for the secret $secret: $answer"
      keep "secret_$key" "$secret_id"
    fi
    say "secret $secret: the submission grants it to $part as $target, key $secret_key; enter its value with tools/local-weft.sh secret $secret $secret_key"
  done <<EOF
$grants
EOF
  members=$work/$stem.members.json
  if [ -f "$members" ]; then
    listed=
    # Each secret once: the members of one secret's models share it.
    for secret in $(jq -r '.[].secret' "$members" 2> /dev/null | awk '!seen[$0]++'); do
      case " $granted " in *" $secret "*) continue ;; esac
      [ -n "$listed" ] || listed=$(curl -fsS --max-time 10 "$url/weft/views/Secrets?scope_id=$scope_id") ||
        fail "the Secrets view does not answer"
      secret_id=$(json ".rows[] | select(.name == \"$secret\" and .scope == \"Platform\" and .state != \"Deleted\") | .secret_id" "$listed" | head -n 1)
      kept=
      if [ -n "$secret_id" ]; then
        member_grants=$(curl -fsS --max-time 10 "$url/weft/views/SecretGrants?secret_id=$secret_id") ||
          fail "the SecretGrants view does not answer"
        kept=$(json '.rows[] | select(.state == "Active") | "\(.identity) as \(.target)"' "$member_grants" | head -n 1)
      fi
      if [ -n "$kept" ]; then
        key=$(printf '%s' "$secret" | tr '-' '_')
        [ "$(have "secret_$key")" = "$secret_id" ] || keep "secret_$key" "$secret_id"
        granted="$granted $secret"
        say "member secret $secret: granted to $kept"
      else
        say "member secret $secret: not granted yet: the control host grants it to $secret_reader once the platform's scope holds it and $secret_reader is defined, and the next apply starts $secret_reader with it"
      fi
    done
  fi
  for part in $granted_parts; do
    file=$(json ".architecture.parts[\"$part\"].environment_files[0].path // empty" "$submitted")
    file=$(printf '%s' "$file" | sed -e "s|\${home}|$HOME|g" -e "s|\${runtime_dir}|$XDG_RUNTIME_DIR|g")
    if [ -n "$file" ] && [ -e "$file" ]; then
      fail "$file exists: weft writes the secrets granted to $part into this file for each start (mode 0600) and removes it after, and leaves a file it did not make alone; move it aside and apply again"
    fi
  done
}

# The Enabled versions of each granted secret that has one, a line "<secret> <version ids>": ids
# only, never a value. Another set than at the last apply starts the granted part again.
secret_versions() {
  for secret in $granted; do
    key=$(printf '%s' "$secret" | tr '-' '_')
    listed=$(curl -fsS --max-time 10 "$url/weft/views/SecretVersions?secret_id=$(have "secret_$key")") ||
      fail "the SecretVersions view does not answer"
    ids=$(json '[.rows[] | select(.state == "Enabled") | .version_id] | sort | join(",")' "$listed")
    [ -z "$ids" ] || printf '%s %s\n' "$secret" "$ids"
  done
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
  trust_domain_step
  provider_members
  pod_grants
  grant_steps
  digest=sha256:$(sha256sum "$submission" | cut -d' ' -f1)
  versions=$(secret_versions) || exit 1
  recorded=$(cat "$work/$name.versions" 2> /dev/null)
  if applied_before "$digest"; then
    stopped=$(stopped_parts | tr '\n' ' ')
    if [ -n "$stopped" ]; then
      say "applied before: release $release_id ($release_state) runs this submission, and its parts ${stopped% } do not run: applied again, so they start again"
      submit_and_apply
    elif [ "$versions" = "$recorded" ]; then
      say "applied before: release $release_id ($release_state) of source $source_id runs this submission; not submitted again"
    else
      say "applied before: release $release_id ($release_state) runs this submission; a granted secret has another value since: applied again, so the parts granted it (${granted_parts# }) start again with it"
      submit_and_apply
    fi
  else
    submit_and_apply
  fi
  printf '%s\n' "$versions" > "$work/$name.versions"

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

  if [ "$(json '.architecture.architecture // empty' "$submitted")" = model-gateway-host ]; then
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

# The command that enters a value of the secret $secret_name in the platform's scope (the account's,
# tenant.env), as a Platform secret; run by the operator, who types or pipes the value: this script
# never sees it.
secret() {
  scope=$(sed -n 's/^scope_id=//p' "$dir/tenant.env" 2> /dev/null)
  [ -n "$scope" ] || fail "$dir/tenant.env names no scope_id: run tools/local-weft.sh apply first"
  say "enter the value of $secret_name${secret_key:+ under the key $secret_key} with (it reads standard input; a terminal does not echo):"
  echo "$dir/bin/weft secret set $secret_name${secret_key:+ --key $secret_key} --control $url --scope $scope"
  say "it prints the secret's name and version only; a provider reads it at once, a secret the submission grants reaches its part at the next apply"
}

# The gateway's probe (POST /probe) for each model of its GET /models, or for $probe_model; one line
# per model. A model's name and version are a word each, without quotes or backslashes, as the case
# above and the gateway's list give them.
probe() {
  if [ -n "$probe_model" ]; then
    listed=$probe_model
  else
    models=$(curl -fsS --max-time 5 -H 'Content-Length: 0' "$gateway_url/models" 2> /dev/null) ||
      fail "probe: the gateway does not answer GET $gateway_url/models"
    listed=$(json '.models[] | "\(.name)@\(.version)"' "$models")
    [ -n "$listed" ] || fail "probe: the gateway lists no model"
  fi
  probed=0
  for entry in $listed; do
    body="{\"model\": \"${entry%@*}\", \"version\": \"${entry##*@}\"}"
    answer=$(curl -sS --max-time 150 -X POST "$gateway_url/probe" -H 'Content-Type: application/json' \
      -d "$body" -w '\n%{http_code}' 2>&1) || {
      echo "probe $entry: no answer: $answer"
      probed=1
      continue
    }
    status_code=$(printf '%s\n' "$answer" | tail -n 1)
    text=$(printf '%s\n' "$answer" | sed '$d')
    line=$(json '"status \(.status), " + (if .route then "route \(.route)" else "no route" end)
      + (if .member then ", member \(.member)" else "" end)
      + (if .duration_ms then ", \(.duration_ms) ms" else "" end)
      + (if (.refusal // .error) then ", \(.refusal // .error)" else "" end)' "$text")
    echo "probe $entry: ${line:-status $status_code, $text}"
    case $status_code in 2??) ;; *) probed=1 ;; esac
  done
  return "$probed"
}

case $action in
  up) up ;;
  down) down ;;
  status) status ;;
  apply) apply ;;
  secret) secret ;;
  probe) probe ;;
  catalog) catalog ;;
esac
