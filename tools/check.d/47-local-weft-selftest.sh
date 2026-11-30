#!/bin/sh
# Check hook: the argument handling of tools/local-weft.sh and weft's binding of the local weft,
# without starting anything. Stubs of systemctl, systemd-run, slot, cargo, curl, ss and git stand
# first on PATH and log every call to target/test-local-weft/calls; the state directory is a
# fixture path under target/. Cases: no argument, an unknown argument, a second argument and a
# port that is no number exit 2 with the usage; help exits 0 with it; status with no unit running
# exits 3, names the four units as inactive, the control host's address, the console's environment
# for the control host, the gateway and the pool, and that the control host does not
# answer. secret <name> prints the command weft secret set with the address and scope, secret
# <name> <key> the same with --key <key> (story secret-set-key); a key that is not admitted and a
# third argument exit 2. apply: without its two arguments, with one, with a third, with an architecture that is
# no path in cloudspec's tree (absolute, or leaving it by ..), and with a binding that does not
# exist exit 2 with the usage; with both arguments and no unit running it exits 1 and says to run
# up first; with no ollama on PATH, or a model store that is no directory, it exits 1 before it
# looks at a unit and names what is missing. No case calls systemd-run, slot, cargo, git or
# ollama, sends a request or makes the state directory. deploy/local/: the binding of
# model-gateway-host names its architecture, gives gateway and pool their programs under the
# placeholder of the state directory, the pool its members file, both the providers file of the
# state directory, the gateway the stub provider on 8403 and the local model runtime on 8402 with
# the local model qwen2.5, and local-models Ollama by placeholder with its environment in the
# binding's map (programs.local-models.environment): Ollama's listen address on loopback 8402, its
# model store and HOME by placeholder, no environment file; no environment file template is beside
# it, and it holds no home directory; the
# members file names the secrets model-credential-a and model-credential-b and no value; the
# committed providers file names Runpod by its key's secret runpod-api-key and Claude's two members
# by their secrets, each serving claude-opus-5-5, claude-sonnet-5-5 and claude-haiku-5-5, and up
# gives the providers file to the control host: deploy/local/providers.local.json when it exists
# (ignored by git), else the state directory's providers.json when there is one, else the
# committed one (stories claude-provider-via-cli and local-weft-providers-source; on a copy of the
# script in a fixture tree), each named with the reason it was taken; apply without
# WEFT_LOCAL_PROVIDERS and without a local file keeps the state's providers.json, and with
# WEFT_LOCAL_PROVIDERS takes that file. The other cases read the fixture providers file of
# WEFT_LOCAL_PROVIDERS, so a local file of this checkout changes none of them. The script names the local node workstation and
# applies the architecture as it is, writing no copy placed on another node; it skips a second
# apply of the same file only while the environment's newest release runs it, and prints each
# workload a replacing apply retired. Then, with the curl stub answering from fixture files
# (story local-weft-secret-delivery): status prints each provider and member with state, reason
# and secret name; apply on a prepared state directory sends CreateTrustDomain once, adds the
# credentials members of the providers file (claude-token-a/b, claude-token-c once for each of
# its two models as claude-token-c.<model>, and claude-acct0 of a member named by account,
# provider_id claude) to the copied members file once, and, for each secret the submission grants
# (model-credential-a/b to gateway, cloudspec 7cc0c24), sends CreateSecret of kind Platform once
# and no GrantSecret (the apply grants them), writing each identity to tenant.env, prints the key
# each grant asks for (its key, value when it names none) with the command secret <name> <key>
# (story secret-set-key), and names each
# member's secret once, as granted with the Active grant it holds or as not granted yet: the
# control host grants it (story claude-member-secrets), and this script sends no grant of it;
# a second apply sends none of them and adds no member again; an Enabled
# version entered since applies the same file again, and one already applied does not; an
# existing environment file of gateway refuses the apply. A providers file whose runpod entry
# names a pod adds the grant of runpod-api-key to gateway as RUNPOD_API_KEY to the submission,
# makes that secret once and applies the changed submission; one with no pod adds none (story
# runpod-key-to-gateway). A pod that names key_secret adds the grant of that secret as its
# variable (pod-a-vllm-key as POD_A_VLLM_KEY) the same way, and a key_secret that is no DNS label
# refuses the apply before it plans (story runpod-pod-command). No apply starts or stops a unit (the
# control host has no --secret-scope since cloudspec 7cc0c24); a part of the applied release whose
# instance failed applies the same file again (story state-upgrade-and-restart). Like the control
# host, the stub refuses a submission whose digests.architecture or digests.binding is not that
# member's digest, and a submission changed with its digest left as it was fails the apply
# (story selftest-stub-checks-digests). probe sends the gateway's POST /probe for each listed model
# or the one given, prints status, route, member and duration, and exits 1 on a probe that is not
# 2xx or a gateway that does not answer. No network, a few seconds.
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
script=$root/tools/local-weft.sh
binding=deploy/local/model-gateway-host.binding.yaml
members=deploy/local/model-gateway-host.members.json
architecture=architectures/model-gateway-host.yaml
fx=$root/target/test-local-weft
fail=0
cases=0

rm -rf "$fx"
mkdir -p "$fx/bin" "$fx/models" "$fx/bare"
# The providers file of every case but the choice of the file: Runpod, and Claude with two members
# of one model each, one member of two models and one member named by account (its secret
# claude-acct0; the label is made up).
printf '%s\n' '[{"name": "runpod", "adapter": "runpod", "contributes": ["machines", "offerings"], "secret": "runpod-api-key"},
 {"name": "claude", "adapter": "claude", "contributes": ["credentials"], "settings": {"members": [
  {"secret": "claude-token-a", "model": "claude-sonnet-5-5", "cap": 4},
  {"secret": "claude-token-b", "model": "claude-sonnet-5-5", "cap": 4},
  {"secret": "claude-token-c", "models": ["claude-opus-5-5", "claude-haiku-5-5"], "cap": 2},
  {"account": "acct0", "model": "claude-sonnet-5-5", "cap": 1}]}}]' > "$fx/providers.json"
local_providers=$fx/providers.json
# A PATH with no ollama: the tools the script runs before step 0 of apply, and nothing else.
for tool in dirname basename id grep cat sed; do
  ln -s "$(command -v "$tool")" "$fx/bare/$tool"
done
# curl answers a URL whose path (and query), with each / ? = & as _, names a file in answers/: its
# bytes, and with -w the status of <file>.status (else 200) on a line of its own; any other URL
# exits 7, as with nothing listening. systemctl answers the unit state in unit-state (else
# inactive), git the revision in rev for rev-parse. POST /cloudspec/submissions answers 422
# {"refusal":"DigestMismatch"} when digests.architecture or digests.binding of the body is not
# "sha256:" and the SHA-256 of that member's canonical JSON (jq -S -c), as the control host does.
mkdir -p "$fx/answers"
for tool in systemctl systemd-run slot cargo curl ss git ollama; do
  cat > "$fx/bin/$tool" << EOF
#!/bin/sh
echo "$tool \$*" >> '$fx/calls'
case "$tool \$*" in
  "systemctl --user show"*) cat '$fx/unit-state' 2> /dev/null || echo inactive ;;
  "git "*rev-parse*) cat '$fx/rev' ;;
  curl*)
    body=
    for word in "\$@"; do
      case \$word in
        http://*) key=\$(printf '/%s' "\${word#http://*/}" | tr '/?=&' '____') ;;
        @*) body=\${word#@} ;;
      esac
    done
    [ -f "$fx/answers/\$key" ] || exit 7
    case \$key in
      _cloudspec_submissions*)
        for member in architecture binding; do
          want=sha256:\$(jq -S -c -j ".\$member" "\$body" | sha256sum | cut -d' ' -f1)
          [ "\$(jq -r ".digests.\$member" "\$body")" = "\$want" ] && continue
          printf '{"refusal":"DigestMismatch"}'
          case "\$*" in *http_code*) printf '\n422' ;; esac
          exit 0
        done
        ;;
    esac
    cat "$fx/answers/\$key"
    case "\$*" in *http_code*) printf '\n%s' "\$(cat "$fx/answers/\$key.status" 2> /dev/null || echo 200)" ;; esac
    ;;
esac
exit 0
EOF
  chmod +x "$fx/bin/$tool"
done
: > "$fx/calls"

# run <case> <want exit> <args...>: the script's exit, standard output and error in $code, $out
# and $err. Runs from the repository root, so a relative binding is read from the tree.
run() {
  name=$1 want=$2
  shift 2
  cases=$((cases + 1))
  (cd "$root" && PATH="$path" WEFT_LOCAL_DIR="$fx/state" WEFT_LOCAL_PORT="$port" \
    WEFT_LOCAL_PROVIDERS="$local_providers" \
    OLLAMA_MODELS="$store" "$script" "$@") > "$fx/out" 2> "$fx/err"
  code=$?
  out=$(cat "$fx/out")
  err=$(cat "$fx/err")
  if [ "$code" != "$want" ]; then
    echo "FAIL: $name: exit $code, want $want"
    echo "  stdout: $out"
    echo "  stderr: $err"
    fail=1
    return 1
  fi
}
# has <case> <text> <where>: <where> holds <text>.
has() {
  case $3 in
    *"$2"*) ;;
    *) echo "FAIL: $1: no '$2' in: $3"; fail=1 ;;
  esac
}
# lacks <case> <text> <where>: <where> does not hold <text>.
lacks() {
  case $3 in
    *"$2"*) echo "FAIL: $1: '$2' in: $3"; fail=1 ;;
  esac
}

if [ ! -x "$script" ]; then
  echo "FAIL: $script is missing or not executable"
  exit 1
fi

path=$fx/bin:$PATH
store=$fx/models
port=7480
run "no argument" 2 && has "no argument" "usage: tools/local-weft.sh up|down|status" "$err"
run "unknown argument" 2 frobnicate && {
  has "unknown argument" "usage:" "$err"
  has "unknown argument" "frobnicate" "$err"
}
run "a second argument" 2 status extra && has "a second argument" "usage:" "$err"
port=abc; run "a port that is no number" 2 status && has "a port that is no number" "WEFT_LOCAL_PORT" "$err"
port=70000; run "a port above 65535" 2 status && has "a port above 65535" "WEFT_LOCAL_PORT" "$err"
port=7480; run "help" 0 help && {
  has "help" "usage: tools/local-weft.sh up|down|status" "$out"
  has "help" "tools/local-weft.sh apply <architecture> <binding>" "$out"
}
port=7481; run "status with nothing running" 3 status && {
  for unit in weft-local-substrate weft-local-control weft-local-agent weft-local-provider; do
    has "status with nothing running" "$unit.service: inactive" "$out"
  done
  has "status with nothing running" "http://127.0.0.1:7481" "$out"
  has "status with nothing running" "does not answer" "$out"
  # The environment of a console that reads the control host, the gateway and the pool.
  has "status with nothing running" "WEFT_CONTROL_URL=http://127.0.0.1:7481 WEFT_GATEWAY_URL=http://127.0.0.1:8400 WEFT_POOL_URL=http://127.0.0.1:8401" "$out"
}

port=7480
run "secret without a name" 2 secret && has "secret without a name" "secret <name>" "$err"
run "secret with a name that is no DNS label" 2 secret MODEL_CREDENTIAL_A &&
  has "secret with a name that is no DNS label" "DNS label" "$err"
run "secret before apply" 1 secret model-credential-a &&
  has "secret before apply" "names no scope_id" "$err"
mkdir -p "$fx/state" && printf 'scope_id=s-1\n' > "$fx/state/tenant.env"
run "secret prints the command" 0 secret model-credential-a && {
  has "secret prints the command" \
    "$fx/state/bin/weft secret set model-credential-a --control http://127.0.0.1:7480 --scope s-1" "$out"
  lacks "secret prints the command" "secret set" "$(cat "$fx/calls")"
  lacks "secret prints the command" "--key" "$out"
}
# story secret-set-key: secret <name> <key> prints the command with --key <key>, the key a grant
# of the submission names (cloudspec 48a2311, MODEL_CREDENTIAL_A in the secrets golden); a key
# the control host does not admit and a third argument exit 2.
run "secret with a key prints the command with --key" 0 secret model-credential-a MODEL_CREDENTIAL_A && {
  has "secret with a key prints the command with --key" \
    "$fx/state/bin/weft secret set model-credential-a --key MODEL_CREDENTIAL_A --control http://127.0.0.1:7480 --scope s-1" "$out"
  lacks "secret with a key prints the command with --key" "secret set" "$(cat "$fx/calls")"
}
run "secret with a key that is not admitted" 2 secret model-credential-a 'a/key' &&
  has "secret with a key that is not admitted" "the key 'a/key'" "$err"
run "secret with the key .." 2 secret model-credential-a .. &&
  has "secret with the key .." "the key '..'" "$err"
run "secret with a third argument" 2 secret model-credential-a MODEL_CREDENTIAL_A extra &&
  has "secret with a third argument" "secret <name> [<key>]" "$err"
rm -rf "$fx/state"
run "apply without its arguments" 2 apply && {
  has "apply without its arguments" "apply <architecture> <binding>" "$err"
  has "apply without its arguments" "usage:" "$err"
}
run "apply with one argument" 2 apply "$architecture" && has "apply with one argument" "usage:" "$err"
run "apply with a third argument" 2 apply "$architecture" "$binding" extra &&
  has "apply with a third argument" "usage:" "$err"
run "apply with an absolute architecture" 2 apply "/$architecture" "$binding" && {
  has "apply with an absolute architecture" "a path in cloudspec's tree" "$err"
  has "apply with an absolute architecture" "usage:" "$err"
}
run "apply with an architecture that leaves the tree" 2 apply "architectures/../../x.yaml" "$binding" &&
  has "apply with an architecture that leaves the tree" "a path in cloudspec's tree" "$err"
run "apply with a binding that does not exist" 2 apply "$architecture" deploy/local/missing.binding.yaml && {
  has "apply with a binding that does not exist" "deploy/local/missing.binding.yaml" "$err"
  has "apply with a binding that does not exist" "usage:" "$err"
}
run "apply with nothing running" 1 apply "$architecture" "$binding" && {
  has "apply with nothing running" "tools/local-weft.sh up" "$err"
  lacks "apply with nothing running" "usage:" "$err"
}
path=$fx/bare
run "apply with no ollama on PATH" 1 apply "$architecture" "$binding" && {
  has "apply with no ollama on PATH" "no ollama is on PATH" "$err"
  lacks "apply with no ollama on PATH" "tools/local-weft.sh up" "$err"
  lacks "apply with no ollama on PATH" "usage:" "$err"
}
path=$fx/bin:$PATH
store=$fx/no-such-store
run "apply with no model store" 1 apply "$architecture" "$binding" && {
  has "apply with no model store" "$fx/no-such-store" "$err"
  has "apply with no model store" "pulls no model" "$err"
  lacks "apply with no model store" "tools/local-weft.sh up" "$err"
}
store=$fx/models

cases=$((cases + 1))
for tool in systemd-run slot cargo git ollama; do
  if grep -q "^$tool " "$fx/calls"; then
    echo "FAIL: a case called $tool: $(grep "^$tool " "$fx/calls" | head -n 1)"
    fail=1
  fi
done
grep -q "^systemctl --user show" "$fx/calls" || { echo "FAIL: status did not ask systemctl"; fail=1; }
if grep "^systemctl" "$fx/calls" | grep -qv "^systemctl --user show"; then
  echo "FAIL: a case changed a unit: $(grep "^systemctl" "$fx/calls" | grep -v "^systemctl --user show" | head -n 1)"
  fail=1
fi
if grep -q "^curl " "$fx/calls" && grep "^curl " "$fx/calls" | grep -qv "/weft/views/Nodes"; then
  echo "FAIL: a case sent a request: $(grep "^curl " "$fx/calls" | grep -v "/weft/views/Nodes" | head -n 1)"
  fail=1
fi
[ ! -e "$fx/state" ] || { echo "FAIL: a case made the state directory $fx/state"; fail=1; }

# answer <path?query> <body> [<status>]: what the curl stub answers for that URL.
answer() {
  key=$(printf '%s' "$1" | tr '/?=&' '____')
  printf '%s' "$2" > "$fx/answers/$key"
  [ -z "${3:-}" ] || printf '%s' "$3" > "$fx/answers/$key.status"
}
# sent <command>: how many times a case sent it, by the calls log.
sent() { grep -c "^curl .*/weft/commands/$1 " "$fx/calls"; }

# status with the control host answering: each provider of GET /weft/providers, sent as the
# cluster operator, with its state, reason and secret's name, and each member's.
answer /weft/views/Nodes '{"rows": [{"node_id": "n-1", "name": "workstation", "zone": "z1", "state": "Ready"}]}'
answer /weft/providers '{"rows": [{"name": "runpod", "adapter": "runpod", "contributes": ["machines", "offerings"], "secret": "runpod-api-key", "state": "Registered", "reason": "secret-missing", "machines": [], "offerings": [], "members": []}, {"name": "claude", "adapter": "claude", "contributes": ["credentials"], "secret": null, "state": "Registered", "reason": "secret-missing", "machines": [], "offerings": [], "members": [{"member_id": "claude-token-a", "secret": "claude-token-a", "model": "claude-sonnet-5-5", "cap": 4, "state": "Ready", "reason": null}, {"member_id": "claude-token-b", "secret": "claude-token-b", "model": "claude-sonnet-5-5", "cap": 4, "state": "Registered", "reason": "secret-missing"}]}]}'
: > "$fx/calls"
run "status prints the providers" 3 status && {
  has "status prints the providers" "provider runpod (runpod): Registered, secret-missing, secret runpod-api-key" "$out"
  has "status prints the providers" "provider claude (claude): Registered, secret-missing" "$out"
  has "status prints the providers" "member claude-token-a: Ready, secret claude-token-a" "$out"
  has "status prints the providers" "member claude-token-b: Registered, secret-missing, secret claude-token-b" "$out"
  has "status prints the providers" 'weft.actors.ClusterOperator' "$(grep '/weft/providers' "$fx/calls")"
}

# apply on a state directory whose operator and tenant steps ran, with the units active, the
# cloudspec CLI a stub that writes a submission of gateway, local-models and pool, and the
# control host's answers from answers/: the trust domain once, each secret the submission grants
# made once as a Platform secret, and no grant sent; a second apply sends neither again; a value
# entered since (an Enabled version) applies the same file again; an environment file of gateway
# that exists is refused before the apply. No network, nothing started.
state=$fx/state
rev=$(sed -n 's/^  CLOUDSPEC_REV: \([0-9a-f]\{40\}\)$/\1/p' "$root/Taskfile.yml")
printf '%s\n' "$rev" > "$fx/rev"
echo active > "$fx/unit-state"
mkdir -p "$state/cloudspec/src/.git" "$state/cloudspec/src/architectures" "$state/cloudspec/$rev" "$fx/home"
: > "$state/cloudspec/src/$architecture"
# A state file, so start_control keeps node.env and tenant.env when apply restarts the control host.
: > "$state/weft.db"
printf 'cloud_id=c-1\nnode_pool_id=np-1\nnode_id=n-1\njoin_token=t\n' > "$state/node.env"
printf '%s\n' cluster_id=k-1 tenant_id=t-1 account_id=a-1 scope_id=s-1 quota_id=q-1 principal_id=pr-1 \
  formation_id=f-1 pinned=k-1 environment_id=e-1 artifact=sha256:x runtime_id=rt-1 egress_class=egress > "$state/tenant.env"
submission='{"format": "cloudspec-weft-submission/1", "architecture": {"architecture": "model-gateway-host", "parts": {"workstation": {"kind": "scope"}, "gateway": {"kind": "process", "environment_files": [{"path": "${home}/.config/model-gateway/credentials.env"}], "grants": [{"secret": "model-credential-a", "key": "MODEL_CREDENTIAL_A", "mode": "EnvVar", "target": "MODEL_CREDENTIAL_A", "pin": "Latest"}, {"secret": "model-credential-b", "mode": "EnvVar", "target": "MODEL_CREDENTIAL_B", "pin": "Latest"}]}, "local-models": {"kind": "process"}, "pool": {"kind": "process"}}}, "binding": null, "coverage": {"steps": []}}'
# The digests cloudspec writes: "sha256:" and the SHA-256 of each member's canonical JSON (keys
# sorted, no white space: jq -S -c), as in its goldens under tests/fixtures/cloudspec/.
member_digest() { printf 'sha256:%s' "$(jq -S -c -j ".$1" "$2" | sha256sum | cut -d' ' -f1)"; }
printf '%s' "$submission" > "$fx/submission.json"
jq -c --arg a "$(member_digest architecture "$fx/submission.json")" --arg b "$(member_digest binding "$fx/submission.json")" \
  '.digests = {architecture: $a, binding: $b}' "$fx/submission.json" > "$fx/submission.new" &&
  mv -f "$fx/submission.new" "$fx/submission.json"
cat > "$state/cloudspec/$rev/cloudspec" << EOF
#!/bin/sh
while [ \$# -gt 0 ]; do [ "\$1" = --out ] && cp '$fx/submission.json' "\$2"; shift; done
EOF
chmod +x "$state/cloudspec/$rev/cloudspec"
digest=sha256:$(sha256sum "$fx/submission.json" | cut -d' ' -f1)
answer /weft/commands/CreateTrustDomain '{"outcome": "created", "published": [{"payload": {"trust_domain_id": "td-1"}}]}'
answer /weft/views/SecretBackends '{"rows": [{"backend_id": "b-1", "name": "cluster-store", "kind": "ClusterStore", "state": "Registered"}]}'
answer /weft/views/Secrets?scope_id=s-1 '{"rows": []}'
answer /weft/commands/CreateSecret '{"outcome": "created", "published": [{"payload": {"secret_id": "sec-1"}}]}'
answer /weft/views/SecretVersions?secret_id=sec-1 '{"rows": []}'
answer /weft/views/DeploymentSources?scope_id=s-1 "{\"rows\": [{\"source_id\": \"src-1\", \"source_digest\": \"$digest\", \"formation_id\": \"f-1\"}]}"
answer /weft/views/Plans?environment_id=e-1 '{"rows": [{"plan_id": "p-0", "source_id": "src-1"}]}'
answer /weft/views/Releases?environment_id=e-1 '{"rows": [{"release_id": "r-1", "formation_id": "f-1", "plan_id": "p-0", "state": "Live", "created_at": "2026-11-29T10:00:00Z"}]}'
answer /weft/views/ReleaseSteps?release_id=r-1 '{"rows": [{"component": "gateway", "workload_id": "w-g"}, {"component": "local-models", "workload_id": "w-l"}, {"component": "pool", "workload_id": "w-p"}]}'
for w in g l p; do
  answer "/weft/views/InstanceList?workload_id=w-$w" "{\"rows\": [{\"instance_id\": \"i-$w\"}]}"
done
answer /weft/views/Instances '{"rows": [{"instance_id": "i-g", "state": "Running", "node_id": "n-1", "health": "Healthy"}, {"instance_id": "i-l", "state": "Running", "node_id": "n-1", "health": "Healthy"}, {"instance_id": "i-p", "state": "Running", "node_id": "n-1", "health": "Healthy"}]}'
answer /weft/views/SchedulingRequests '{"rows": []}'
answer /openapi.json "{}"
answer /models '{"models": [{"name": "stub-model", "version": "1", "upstream": "hosted"}]}'
answer /invoke '{"output": "echo:hi", "input_tokens": 2, "output_tokens": 7, "session_id": "gw-1", "member_id": "a"}'
answer /cloudspec/submissions?formation_id=f-1 '{"published": [{"payload": {"source_id": "src-2"}}]}' 202
answer /weft/commands/PlanFromSource '{"outcome": "planned", "published": [{"payload": {"plan_id": "p-2"}}]}'
answer /weft/commands/RecordPlanResult '{"outcome": "passed"}'
answer /cloudspec/plans/p-2/apply '{"release_id": "r-2", "parts": [{"part": "gateway", "workload_id": "w-g"}, {"part": "local-models", "workload_id": "w-l"}, {"part": "pool", "workload_id": "w-p"}], "retired": []}' 202
home_saved=$HOME
HOME=$fx/home
export HOME
: > "$fx/calls"
run "apply makes the granted secrets" 0 apply "$architecture" "$binding" && {
  has "apply makes the granted secrets" "CreateTrustDomain: created" "$out"
  has "apply makes the granted secrets" "secret model-credential-a: the submission grants it to gateway as MODEL_CREDENTIAL_A" "$out"
  has "apply makes the granted secrets" "secret model-credential-b: the submission grants it to gateway as MODEL_CREDENTIAL_B" "$out"
  # story secret-set-key: each grant's line names the key it asks for and the command that enters
  # a value under it; a grant with no key (a submission of an older pin) asks for the key value.
  has "apply names the key each grant asks for" \
    "secret model-credential-a: the submission grants it to gateway as MODEL_CREDENTIAL_A, key MODEL_CREDENTIAL_A; enter its value with tools/local-weft.sh secret model-credential-a MODEL_CREDENTIAL_A" "$out"
  has "apply names the key each grant asks for" \
    "secret model-credential-b: the submission grants it to gateway as MODEL_CREDENTIAL_B, key value; enter its value with tools/local-weft.sh secret model-credential-b value" "$out"
  has "apply makes the granted secrets" "not submitted again" "$out"
  has "apply makes the granted secrets" "part gateway: started" "$out"
  # The credentials members of the providers file, added to the pool's members file; no grant of
  # the submission names their secrets.
  for t in a b; do
    has "apply adds the providers' members" "provider claude: member claude-token-$t (model claude-sonnet-5-5, cap 4) added to the members of the pool" "$out"
    has "apply adds the providers' members" "member secret claude-token-$t: not granted yet: the control host grants it to gateway" "$out"
  done
  # A member of two models: one member of the pool per model, its secret named once.
  for m in opus haiku; do
    has "apply adds a member of two models" "provider claude: member claude-token-c.claude-$m-5-5 (model claude-$m-5-5, cap 2) added to the members of the pool" "$out"
  done
  [ "$(printf '%s\n' "$out" | grep -c 'member secret claude-token-c: not granted yet')" = 1 ] ||
    { echo "FAIL: apply adds a member of two models: claude-token-c is not named once: $out"; fail=1; }
  # A member named by account: its secret is claude-<account>, which the control host makes and
  # grants; this script makes no secret and sends no grant of it.
  has "apply adds a member named by account" "provider claude: member claude-acct0 (model claude-sonnet-5-5, cap 1) added to the members of the pool" "$out"
  has "apply adds a member named by account" "member secret claude-acct0: not granted yet" "$out"
}
# provider_members <case>: the copied members file holds the two members of the file and the four
# of the provider claude (claude-token-c once per model), each once, with its provider_id.
provider_members() {
  cases=$((cases + 1))
  pm=$(jq -c '[.[] | [.member_id, .secret, .model, .cap, .provider_id]]' "$state/apply/model-gateway-host.members.json" 2> /dev/null)
  [ "$pm" = '[["a","model-credential-a","stub-model@1",100000,null],["b","model-credential-b","stub-model@1",100000,null],["claude-token-a","claude-token-a","claude-sonnet-5-5",4,"claude"],["claude-token-b","claude-token-b","claude-sonnet-5-5",4,"claude"],["claude-token-c.claude-opus-5-5","claude-token-c","claude-opus-5-5",2,"claude"],["claude-token-c.claude-haiku-5-5","claude-token-c","claude-haiku-5-5",2,"claude"],["claude-acct0","claude-acct0","claude-sonnet-5-5",1,"claude"]]' ] ||
    { echo "FAIL: $1: the copied members file holds $pm"; fail=1; }
}
provider_members "the first apply"
for command in CreateTrustDomain:1 CreateSecret:2 GrantSecret:0 PlanFromSource:0; do
  got=$(sent "${command%:*}")
  [ "$got" = "${command#*:}" ] || { echo "FAIL: the first apply sent ${command%:*} $got times, want ${command#*:}"; fail=1; }
done
made=$(grep '/weft/commands/CreateSecret ' "$fx/calls")
for want in '"scope": "Platform"' '"name": "model-credential-a"' '"name": "model-credential-b"' '"scope_id": "s-1"' '"backend_id": "b-1"'; do
  has "the secrets" "$want" "$made"
done
lacks "the secrets" "claude-token" "$made"
lacks "the secrets" "claude-acct0" "$made"
# The runpod entry names no pod: no grant of its key (story runpod-key-to-gateway).
lacks "the secrets" "runpod-api-key" "$made"
lacks "the first apply" "runpod-api-key" "$out"
lacks "the first apply" "RUNPOD_API_KEY" "$(cat "$state/apply/model-gateway-host.submission.json")"
has "the trust domain" '"cloud_id": "c-1"' "$(grep '/weft/commands/CreateTrustDomain ' "$fx/calls")"
for want in trust_domain_id=td-1 secret_model_credential_a=sec-1 secret_model_credential_b=sec-1; do
  grep -qx "$want" "$state/tenant.env" || { echo "FAIL: tenant.env has no line $want"; fail=1; }
done
lacks "the first apply" "grant_" "$(cat "$state/tenant.env")"
# The control host reads the platform's scope by its mark: no apply starts or stops a unit.
grep -q '^systemd-run \|^systemctl --user stop' "$fx/calls" &&
  { echo "FAIL: the first apply changed a unit: $(grep '^systemd-run \|^systemctl --user stop' "$fx/calls" | head -n 1)"; fail=1; }
lacks "the first apply" "secret-scope" "$(cat "$fx/calls")"

: > "$fx/calls"
run "a second apply" 0 apply "$architecture" "$binding" && {
  has "a second apply" "not submitted again" "$out"
}
provider_members "a second apply"
for command in CreateTrustDomain CreateSecret GrantSecret PlanFromSource; do
  got=$(sent "$command")
  [ "$got" = 0 ] || { echo "FAIL: the second apply sent $command $got times, want 0"; fail=1; }
done
grep -q '^systemd-run \|^systemctl --user stop' "$fx/calls" &&
  { echo "FAIL: the second apply changed a unit: $(grep '^systemd-run \|^systemctl --user stop' "$fx/calls" | head -n 1)"; fail=1; }

# A part of the release that runs this submission does not run (the node agent recorded its
# instance failed after down and up): the same file is applied again.
answer /weft/views/Instances '{"rows": [{"instance_id": "i-g", "state": "Failed", "node_id": "n-1", "health": "Unknown"}, {"instance_id": "i-l", "state": "Running", "node_id": "n-1", "health": "Healthy"}, {"instance_id": "i-p", "state": "Running", "node_id": "n-1", "health": "Healthy"}]}'
: > "$fx/calls"
run "an apply after a part stopped" 1 apply "$architecture" "$binding" && {
  has "an apply after a part stopped" "its parts gateway do not run: applied again" "$out"
  has "an apply after a part stopped" "applied: release r-2" "$out"
  lacks "an apply after a part stopped" "not submitted again" "$out"
}
[ "$(sent PlanFromSource)" = 1 ] || { echo "FAIL: the apply after a part stopped did not plan again"; fail=1; }
answer /weft/views/Instances '{"rows": [{"instance_id": "i-g", "state": "Running", "node_id": "n-1", "health": "Healthy"}, {"instance_id": "i-l", "state": "Running", "node_id": "n-1", "health": "Healthy"}, {"instance_id": "i-p", "state": "Running", "node_id": "n-1", "health": "Healthy"}]}'

answer /weft/views/SecretVersions?secret_id=sec-1 '{"rows": [{"version_id": "v-1", "secret_id": "sec-1", "state": "Enabled"}]}'
: > "$fx/calls"
run "an apply after a value was entered" 0 apply "$architecture" "$binding" && {
  has "an apply after a value was entered" "applied again, so the parts granted it (gateway) start again" "$out"
  has "an apply after a value was entered" "applied: release r-2" "$out"
}
[ "$(sent PlanFromSource)" = 1 ] || { echo "FAIL: the apply after a value was entered did not plan again"; fail=1; }
lacks "an apply after a value was entered" "v-1" "$out"
: > "$fx/calls"
run "an apply with the same value" 0 apply "$architecture" "$binding" && has "an apply with the same value" "not submitted again" "$out"

# A state upgraded from before the platform mark (weft-impl storage::upgrade): claude-token-a is a
# Platform secret with the grant an earlier local-weft.sh sent to the gateway, kept; claude-token-b
# has none. The Active grant is named (whoever wrote it: an earlier build, or the control host
# since story claude-member-secrets) and its secret's versions are read like a granted one's; the
# other is named as not granted yet. No grant is sent.
answer /weft/views/Secrets?scope_id=s-1 '{"rows": [{"secret_id": "sec-ca", "name": "claude-token-a", "scope": "Platform", "state": "Active"}]}'
answer /weft/views/SecretGrants?secret_id=sec-ca '{"rows": [{"grant_id": "g-ca", "secret_id": "sec-ca", "identity": "w/f/e/gateway", "mode": "EnvVar", "target": "CLAUDE_TOKEN_A", "state": "Active"}, {"grant_id": "g-old", "secret_id": "sec-ca", "identity": "w/f/e/old", "mode": "EnvVar", "target": "CLAUDE_TOKEN_A", "state": "Revoked"}]}'
answer /weft/views/SecretVersions?secret_id=sec-ca '{"rows": []}'
: > "$fx/calls"
run "an apply on an upgraded state" 0 apply "$architecture" "$binding" && {
  has "an apply on an upgraded state" "member secret claude-token-a: granted to w/f/e/gateway as CLAUDE_TOKEN_A" "$out"
  lacks "an apply on an upgraded state" "earlier build" "$out"
  has "an apply on an upgraded state" "member secret claude-token-b: not granted yet" "$out"
  lacks "an apply on an upgraded state" "w/f/e/old" "$out"
  has "an apply on an upgraded state" "not submitted again" "$out"
}
[ "$(sent GrantSecret)" = 0 ] || { echo "FAIL: the apply on an upgraded state sent GrantSecret"; fail=1; }
has "an apply on an upgraded state" "SecretVersions?secret_id=sec-ca" "$(cat "$fx/calls")"
answer /weft/views/Secrets?scope_id=s-1 '{"rows": []}'

# story runpod-key-to-gateway: a providers file whose runpod entry names a pod gives the gateway
# the grant of the entry's secret runpod-api-key as RUNPOD_API_KEY in the submission it applies,
# beside the grants cloudspec wrote; the secret is made once as a Platform secret and no grant is
# sent (the apply grants it), and the changed submission is applied, so the gateway starts again
# with it. One whose runpod entry names no pod (pods empty) gives none. Names only, never a value.
jq -c '(.[] | select(.adapter == "runpod")) += {"settings": {"pods": [{"id": "pod-a", "model": "m@1"}], "scale_down": {"enabled": true, "idle_seconds": 900}}}' \
  "$fx/providers.json" > "$fx/providers-pods.json"
jq -c '(.[] | select(.adapter == "runpod")) += {"settings": {"pods": []}}' \
  "$fx/providers.json" > "$fx/providers-no-pods.json"
local_providers=$fx/providers-pods.json
: > "$fx/calls"
run "an apply with a pod named" 0 apply "$architecture" "$binding" && {
  has "an apply with a pod named" "secret runpod-api-key: the submission grants it to gateway as RUNPOD_API_KEY" "$out"
  has "an apply with a pod named" "secret model-credential-a: the submission grants it to gateway as MODEL_CREDENTIAL_A" "$out"
  has "an apply with a pod named" "applied: release r-2" "$out"
  lacks "an apply with a pod named" "not submitted again" "$out"
}
pod_grants=$(jq -c -S '[.architecture.parts.gateway.grants[] | select(.target | startswith("RUNPOD") or startswith("MODEL"))]' \
  "$state/apply/model-gateway-host.submission.json" 2> /dev/null)
[ "$pod_grants" = '[{"key":"MODEL_CREDENTIAL_A","mode":"EnvVar","pin":"Latest","secret":"model-credential-a","target":"MODEL_CREDENTIAL_A"},{"mode":"EnvVar","pin":"Latest","secret":"model-credential-b","target":"MODEL_CREDENTIAL_B"},{"mode":"EnvVar","pin":"Latest","secret":"runpod-api-key","target":"RUNPOD_API_KEY"}]' ] ||
  { echo "FAIL: an apply with a pod named: the gateway's grants are $pod_grants"; fail=1; }
for command in CreateSecret:1 GrantSecret:0 PlanFromSource:1; do
  got=$(sent "${command%:*}")
  [ "$got" = "${command#*:}" ] || { echo "FAIL: the apply with a pod named sent ${command%:*} $got times, want ${command#*:}"; fail=1; }
done
has "an apply with a pod named" '"name": "runpod-api-key"' "$(grep '/weft/commands/CreateSecret ' "$fx/calls")"
grep -qx secret_runpod_api_key=sec-1 "$state/tenant.env" || { echo "FAIL: tenant.env has no line secret_runpod_api_key=sec-1"; fail=1; }
has "an apply with a pod named" "--data-binary @$state/apply/model-gateway-host.submission.json" "$(grep '/cloudspec/submissions' "$fx/calls")"
# story runpod-pod-command: a pod that names key_secret (its vLLM server's key) gives the gateway
# the grant of that secret as its variable (pod-a-vllm-key as POD_A_VLLM_KEY) beside the entry's
# runpod-api-key, which it holds already; the secret is made once and the changed submission is
# applied. Names only, never a value.
jq -c '(.[] | select(.adapter == "runpod")) += {"settings": {"pods": [{"id": "pod-a", "model": "m@1", "key_secret": "pod-a-vllm-key"}]}}' \
  "$fx/providers.json" > "$fx/providers-pod-key.json"
local_providers=$fx/providers-pod-key.json
: > "$fx/calls"
run "an apply with a pod naming key_secret" 0 apply "$architecture" "$binding" && {
  has "an apply with a pod naming key_secret" "provider runpod: pod pod-a names its key's secret pod-a-vllm-key: the gateway reads it as POD_A_VLLM_KEY" "$out"
  has "an apply with a pod naming key_secret" "secret pod-a-vllm-key: the submission grants it to gateway as POD_A_VLLM_KEY" "$out"
  has "an apply with a pod naming key_secret" "applied: release r-2" "$out"
}
key_grants=$(jq -c -S '[.architecture.parts.gateway.grants[] | select(.target | startswith("RUNPOD") or startswith("POD"))]' \
  "$state/apply/model-gateway-host.submission.json" 2> /dev/null)
[ "$key_grants" = '[{"mode":"EnvVar","pin":"Latest","secret":"runpod-api-key","target":"RUNPOD_API_KEY"},{"mode":"EnvVar","pin":"Latest","secret":"pod-a-vllm-key","target":"POD_A_VLLM_KEY"}]' ] ||
  { echo "FAIL: an apply with a pod naming key_secret: the gateway's grants are $key_grants"; fail=1; }
# The control host checks digests.architecture against the architecture's canonical JSON; a grant
# added after cloudspec wrote the submission writes the digest again (a live apply was refused
# with DigestMismatch before).
want_digest=sha256:$(jq -S -c -j '.architecture' "$state/apply/model-gateway-host.submission.json" | sha256sum | cut -d' ' -f1)
got_digest=$(jq -r '.digests.architecture' "$state/apply/model-gateway-host.submission.json")
[ "$got_digest" = "$want_digest" ] ||
  { echo "FAIL: an apply with a pod naming key_secret: digests.architecture is $got_digest, the architecture's is $want_digest"; fail=1; }
for command in CreateSecret:1 GrantSecret:0 PlanFromSource:1; do
  got=$(sent "${command%:*}")
  [ "$got" = "${command#*:}" ] || { echo "FAIL: the apply with a pod naming key_secret sent ${command%:*} $got times, want ${command#*:}"; fail=1; }
done
has "an apply with a pod naming key_secret" '"name": "pod-a-vllm-key"' "$(grep '/weft/commands/CreateSecret ' "$fx/calls")"
jq -c '(.[] | select(.adapter == "runpod")) += {"settings": {"pods": [{"id": "pod-a", "model": "m@1", "key_secret": "Pod_Key"}]}}' \
  "$fx/providers.json" > "$fx/providers-pod-bad-key.json"
local_providers=$fx/providers-pod-bad-key.json
: > "$fx/calls"
run "an apply with a pod whose key_secret is no DNS label" 1 apply "$architecture" "$binding" &&
  has "an apply with a pod whose key_secret is no DNS label" "pod pod-a names the secret 'Pod_Key' as key_secret, and it is not a DNS label" "$err"
[ "$(sent PlanFromSource)" = 0 ] || { echo "FAIL: an apply refused for a key_secret planned"; fail=1; }
local_providers=$fx/providers-no-pods.json
: > "$fx/calls"
run "an apply with no pod named" 0 apply "$architecture" "$binding" && lacks "an apply with no pod named" "runpod-api-key" "$out"
lacks "an apply with no pod named" "RUNPOD_API_KEY" "$(cat "$state/apply/model-gateway-host.submission.json")"
[ "$(sent CreateSecret)" = 0 ] || { echo "FAIL: the apply with no pod named sent CreateSecret"; fail=1; }
local_providers=$fx/providers.json

# story local-weft-providers-source: apply of a copy of the script in a fixture tree that has no
# deploy/local/providers.local.json, run without WEFT_LOCAL_PROVIDERS, keeps the state directory's
# providers.json (here one whose runpod entry names a pod) instead of copying the committed example
# over it, and says so; with WEFT_LOCAL_PROVIDERS set, that file is taken (over a local file) and
# named with the reason.
atree=$fx/tree-apply
mkdir -p "$atree/tools" "$atree/deploy/local"
cp "$script" "$atree/tools/local-weft.sh"
cp "$root/Taskfile.yml" "$atree/Taskfile.yml"
cp "$root/$binding" "$root/$members" "$atree/deploy/local/"
printf '%s\n' '[{"name": "the-committed-example"}]' > "$atree/deploy/local/providers.json"
# apply_tree <case> <want exit> [<providers file>]: apply of the copy, from the copy, with
# WEFT_LOCAL_PROVIDERS only when the third argument names it; the state's providers.json in $kept.
apply_tree() {
  name=$1 want=$2
  cases=$((cases + 1))
  (cd "$atree" && unset WEFT_LOCAL_PROVIDERS &&
    if [ $# -ge 3 ]; then WEFT_LOCAL_PROVIDERS=$3 && export WEFT_LOCAL_PROVIDERS; fi &&
    PATH="$path" WEFT_LOCAL_DIR="$state" WEFT_LOCAL_PORT="$port" OLLAMA_MODELS="$store" \
      "$atree/tools/local-weft.sh" apply "$architecture" "$binding") > "$fx/out" 2> "$fx/err"
  code=$?
  out=$(cat "$fx/out")
  err=$(cat "$fx/err")
  kept=$(jq -c . "$state/providers.json" 2> /dev/null)
  if [ "$code" != "$want" ]; then
    echo "FAIL: $name: exit $code, want $want"
    echo "  stdout: $out"
    echo "  stderr: $err"
    fail=1
    return 1
  fi
}
cp "$fx/providers-pods.json" "$state/providers.json"
: > "$fx/calls"
apply_tree "an apply with no providers source keeps the state's file" 0 && {
  has "an apply with no providers source keeps the state's file" \
    "providers: $state/providers.json kept: no WEFT_LOCAL_PROVIDERS and no $atree/deploy/local/providers.local.json" "$out"
  lacks "an apply with no providers source keeps the state's file" "$atree/deploy/local/providers.json" "$out"
  has "an apply with no providers source keeps the state's file" \
    "secret runpod-api-key: the submission grants it to gateway as RUNPOD_API_KEY" "$out"
}
[ "$kept" = "$(jq -c . "$fx/providers-pods.json")" ] ||
  { echo "FAIL: an apply with no providers source keeps the state's file: the state's providers.json is now $kept"; fail=1; }
printf '%s\n' '[{"name": "the-local-file"}]' > "$atree/deploy/local/providers.local.json"
: > "$fx/calls"
apply_tree "an apply with WEFT_LOCAL_PROVIDERS takes that file" 0 "$fx/providers-no-pods.json" &&
  has "an apply with WEFT_LOCAL_PROVIDERS takes that file" \
    "providers: $fx/providers-no-pods.json (WEFT_LOCAL_PROVIDERS) copied to $state/providers.json" "$out"
[ "$kept" = "$(jq -c . "$fx/providers-no-pods.json")" ] ||
  { echo "FAIL: an apply with WEFT_LOCAL_PROVIDERS takes that file: the state's providers.json is now $kept"; fail=1; }
rm -f "$atree/deploy/local/providers.local.json"

# story selftest-stub-checks-digests: the control host refuses a submission whose
# digests.architecture or digests.binding is not that member's digest, 422 DigestMismatch, and so
# does the stub. A member changed after cloudspec wrote the submission, its digest left as it was,
# is refused and the apply exits 1 before it plans.
cp "$fx/submission.json" "$fx/submission.good.json"
for change in architecture:'.architecture.parts.workstation.note = "changed"' binding:'.binding = {"changed": true}'; do
  member=${change%%:*}
  jq -c "${change#*:}" "$fx/submission.good.json" > "$fx/submission.json"
  : > "$fx/calls"
  run "an apply whose $member digest is stale" 1 apply "$architecture" "$binding" && {
    has "an apply whose $member digest is stale" "the submission was refused, 422" "$err"
    has "an apply whose $member digest is stale" "DigestMismatch" "$err"
  }
  [ "$(sent PlanFromSource)" = 0 ] || { echo "FAIL: an apply whose $member digest is stale planned"; fail=1; }
done
cp "$fx/submission.good.json" "$fx/submission.json"

mkdir -p "$fx/home/.config/model-gateway"
: > "$fx/home/.config/model-gateway/credentials.env"
: > "$fx/calls"
run "apply with gateway's environment file in place" 1 apply "$architecture" "$binding" &&
  has "apply with gateway's environment file in place" "$fx/home/.config/model-gateway/credentials.env exists" "$err"
[ "$(sent PlanFromSource)" = 0 ] || { echo "FAIL: an apply refused for the environment file planned"; fail=1; }
HOME=$home_saved
export HOME

# The providers file up gives the control host (story claude-provider-via-cli): the local
# deploy/local/providers.local.json when it exists, else the committed example; with the units
# active, so up copies it and goes on to the gpu class and the status. A copy of the script in a
# fixture tree, without WEFT_LOCAL_PROVIDERS, so no file of this checkout is read or written.
answer /weft/commands/DefineResourceClass '{"outcome": "exists"}'
# The catalog these ups find: cortex and knowledge from an earlier up (story managed-catalog-ai).
answer /weft/views/EngineList '{"rows": [{"engine_id": "eng-0", "name": "cortex", "version": "0.9.1", "kinds": ["knowledge"], "state": "Registered"}]}'
answer /weft/views/OfferingEngines '{"rows": [{"offering_id": "off-0", "name": "knowledge", "kind": "knowledge", "engine_id": "eng-0", "state": "Published"}]}'
answer /weft/views/OfferingCatalog '{"rows": [{"offering_id": "off-0", "name": "knowledge", "kind": "knowledge", "summary": "s", "category": "ai"}]}'
: > "$fx/calls"
tree=$fx/tree
mkdir -p "$tree/tools" "$tree/deploy/local"
cp "$script" "$tree/tools/local-weft.sh"
printf '%s\n' '[{"name": "the-committed-example"}]' > "$tree/deploy/local/providers.json"
# up_tree <case>: up of the copy; the providers file it copied in $copied.
up_tree() {
  cases=$((cases + 1))
  (cd "$tree" && unset WEFT_LOCAL_PROVIDERS && PATH="$path" WEFT_LOCAL_DIR="$state" \
    WEFT_LOCAL_PORT="$port" "$tree/tools/local-weft.sh" up) > "$fx/out" 2> "$fx/err" ||
    { echo "FAIL: $1: up exited $?: $(cat "$fx/err")"; fail=1; }
  copied=$(cat "$state/providers.json" 2> /dev/null)
}
# The committed example only into a state directory that has no providers.json yet (story
# local-weft-providers-source).
rm -f "$state/providers.json"
up_tree "up without a local providers file"
has "up without a local providers file" "the-committed-example" "$copied"
has "up without a local providers file" \
  "providers: $tree/deploy/local/providers.json (the committed example: no WEFT_LOCAL_PROVIDERS, no $tree/deploy/local/providers.local.json and no $state/providers.json yet) copied to $state/providers.json" "$(cat "$fx/out")"
printf '%s\n' '[{"name": "the-local-file"}]' > "$tree/deploy/local/providers.local.json"
up_tree "up with a local providers file"
has "up with a local providers file" "the-local-file" "$copied"
has "up with a local providers file" \
  "providers: $tree/deploy/local/providers.local.json (it exists) copied to $state/providers.json" "$(cat "$fx/out")"
rm -f "$tree/deploy/local/providers.local.json"
up_tree "up with no providers source keeps the state's file"
has "up with no providers source keeps the state's file" "the-local-file" "$copied"
has "up with no providers source keeps the state's file" "providers: $state/providers.json kept" "$(cat "$fx/out")"
grep -qx '/deploy/local/providers.local.json' "$root/.gitignore" ||
  { echo "FAIL: .gitignore does not name /deploy/local/providers.local.json"; fail=1; }
# Those two ups found the catalog seeded (the answers above the up cases): neither registered nor
# published anything.
for command in RegisterEngine PublishOffering; do
  [ "$(sent "$command")" = 0 ] || { echo "FAIL: an up on a seeded catalog sent $command"; fail=1; }
done

# The catalog of the local weft (story managed-catalog-ai): up, and catalog on a running control
# host, register the engine cortex for the kind knowledge and publish the offering knowledge on
# it, which the control host files under the category ai (outcome published-ai, cloudspec
# 9b2cd64); on a catalog that holds both they send neither. catalog with no control host
# answering exits 1 and says to run up first. The end-to-end run against a control host is the
# test catalog_seed of weft-testkit.
answer /weft/views/EngineList '{"rows": []}'
answer /weft/views/OfferingEngines '{"rows": []}'
answer /weft/commands/RegisterEngine '{"outcome": "registered", "published": [{"payload": {"engine_id": "eng-1"}}]}'
answer /weft/commands/PublishOffering '{"outcome": "published-ai", "published": [{"payload": {"offering_id": "off-1", "category": "ai"}}]}'
answer /weft/views/OfferingCatalog '{"rows": [{"offering_id": "off-1", "name": "knowledge", "kind": "knowledge", "summary": "s", "category": "ai"}]}'
: > "$fx/calls"
up_tree "up seeds the catalog"
has "up seeds the catalog" "RegisterEngine: registered" "$(cat "$fx/out")"
has "up seeds the catalog" "PublishOffering: published-ai" "$(cat "$fx/out")"
for command in RegisterEngine:1 PublishOffering:1; do
  got=$(sent "${command%:*}")
  [ "$got" = "${command#*:}" ] || { echo "FAIL: up seeds the catalog: sent ${command%:*} $got times, want ${command#*:}"; fail=1; }
done
engine_call=$(grep '/weft/commands/RegisterEngine ' "$fx/calls")
for want in '"name": "cortex"' '"kinds": ["knowledge"]' 'weft.actors.ClusterOperator'; do
  has "up registers cortex" "$want" "$engine_call"
done
offering_call=$(grep '/weft/commands/PublishOffering ' "$fx/calls")
for want in '"name": "knowledge"' '"kind": "knowledge"' '"engine_id": "eng-1"' 'weft.actors.ClusterOperator'; do
  has "up publishes knowledge" "$want" "$offering_call"
done
# The view is read after the seed: knowledge is listed with its category.
answer /weft/views/EngineList '{"rows": [{"engine_id": "eng-1", "name": "cortex", "version": "0.9.1", "kinds": ["knowledge"], "state": "Registered"}]}'
answer /weft/views/OfferingEngines '{"rows": [{"offering_id": "off-1", "name": "knowledge", "kind": "knowledge", "engine_id": "eng-1", "state": "Published"}]}'
: > "$fx/calls"
run "catalog on a seeded control host" 0 catalog && {
  has "catalog on a seeded control host" "engine cortex: registered before (eng-1)" "$out"
  has "catalog on a seeded control host" "offering knowledge: published before" "$out"
  has "catalog on a seeded control host" "offering knowledge (kind knowledge): category ai, engine cortex 0.9.1" "$out"
}
for command in RegisterEngine PublishOffering; do
  [ "$(sent "$command")" = 0 ] || { echo "FAIL: catalog on a seeded control host sent $command"; fail=1; }
done
grep -q '^systemd-run \|^systemctl --user stop\|^slot \|^cargo ' "$fx/calls" &&
  { echo "FAIL: catalog started, stopped or built something: $(grep '^systemd-run \|^systemctl --user stop\|^slot \|^cargo ' "$fx/calls" | head -n 1)"; fail=1; }
# An offering knowledge published before cloudspec 9b2cd64 has no category: named so.
answer /weft/views/OfferingCatalog '{"rows": [{"offering_id": "off-1", "name": "knowledge", "kind": "knowledge", "summary": "s"}]}'
run "catalog with an offering of no category" 0 catalog &&
  has "catalog with an offering of no category" "offering knowledge (kind knowledge): category none" "$out"
rm -f "$fx/answers/_openapi.json"
run "catalog with no control host" 1 catalog && has "catalog with no control host" "tools/local-weft.sh up" "$err"
run "catalog with an argument" 2 catalog extra && has "catalog with an argument" "usage:" "$err"
answer /openapi.json "{}"
rm -rf "$state" "$fx/unit-state"

# probe (story gateway-probe-and-counters): POST /probe of the gateway on 127.0.0.1:8400 for each
# model of its GET /models, or for the one model given; one line per model with its status, route,
# member and duration; exit 0 when every probe answered 2xx, 1 otherwise or when the gateway does
# not answer; a model that is not <name>@<version> or a second model exit 2.
run "probe with two models" 2 probe m@1 n@1 && has "probe with two models" "usage:" "$err"
run "probe of a model without a version" 2 probe qwen2.5 && has "probe of a model without a version" "<name>@<version>" "$err"
answer /models '{"models": [{"name": "stub-model", "version": "1", "upstream": "hosted"}, {"name": "qwen2.5", "version": "1.5b", "upstream": "local"}]}'
answer /probe '{"model": "stub-model@1", "route": "hosted", "status": 200, "ttfb_ms": 11, "member": "a", "attempts": 1, "duration_ms": 12}'
: > "$fx/calls"
run "probe of every model" 0 probe && {
  has "probe of every model" "probe stub-model@1: status 200, route hosted, member a, 12 ms" "$out"
  has "probe of every model" "probe qwen2.5@1.5b: status 200, route hosted, member a, 12 ms" "$out"
}
probes=$(grep '/probe' "$fx/calls")
has "probe of every model" '{"model": "stub-model", "version": "1"}' "$probes"
has "probe of every model" '{"model": "qwen2.5", "version": "1.5b"}' "$probes"
has "probe of every model" "http://127.0.0.1:8400/models" "$(cat "$fx/calls")"
: > "$fx/calls"
run "probe of one model" 0 probe qwen2.5@1.5b && has "probe of one model" "probe qwen2.5@1.5b: status 200" "$out"
[ "$(grep -c '/probe' "$fx/calls")" = 1 ] || { echo "FAIL: probe of one model sent $(grep -c '/probe' "$fx/calls") probes, want 1"; fail=1; }
lacks "probe of one model" "/models" "$(cat "$fx/calls")"
answer /probe '{"model": "gone@1", "status": 404, "refusal": "model_unknown", "attempts": 0, "ttfb_ms": 1, "duration_ms": 1}' 404
run "probe of a model nothing serves" 1 probe gone@1 &&
  has "probe of a model nothing serves" "probe gone@1: status 404, no route, 1 ms, model_unknown" "$out"
rm -f "$fx/answers/_models"
run "probe with the gateway down" 1 probe && has "probe with the gateway down" "does not answer" "$err"
rm -f "$fx/answers/_probe" "$fx/answers/_probe.status"

# The binding and the members file of model-gateway-host.
cases=$((cases + 1))
if [ ! -f "$root/$binding" ] || [ ! -f "$root/$members" ]; then
  echo "FAIL: $binding or $members is missing"
  fail=1
else
  b=$(cat "$root/$binding")
  m=$(cat "$root/$members")
  has "the binding" "architecture: model-gateway-host" "$b"
  has "the binding" "@WEFT_LOCAL_DIR@/bin/model-gateway" "$b"
  has "the binding" "@WEFT_LOCAL_DIR@/bin/credential-pool" "$b"
  has "the binding" "--members, '@WEFT_LOCAL_DIR@/apply/model-gateway-host.members.json', --providers, '@WEFT_LOCAL_DIR@/providers.json'" "$b"
  has "the binding" "--provider, 'http://127.0.0.1:8403', --providers, '@WEFT_LOCAL_DIR@/providers.json'" "$b"
  has "the binding" "--provider, 'http://127.0.0.1:8403'" "$b"
  has "the binding" "--local, 'http://127.0.0.1:8402', --local-models, 'qwen2.5@1.5b=qwen2.5:1.5b', --timeout-ms, '120000'" "$b"
  has "the binding" "--pool, 'http://127.0.0.1:8401'" "$b"
  has "the binding" "--listen, '127.0.0.1:8400'" "$b"
  has "the binding" "--listen, '127.0.0.1:8401'" "$b"
  has "the binding" "command: ['@OLLAMA@', serve]" "$b"
  has "the binding" "environment: {OLLAMA_HOST: '127.0.0.1:8402', OLLAMA_MODELS: '@OLLAMA_MODELS@', HOME: '@HOME@'}" "$b"
  lacks "the binding" "environment_files" "$b"
  lacks "the binding" "/home/" "$b"
  lacks "the binding" "/usr/bin/true" "$b"
  for f in "$root"/deploy/local/model-gateway-host.*.env; do
    [ ! -e "$f" ] || { echo "FAIL: an environment file template is beside the binding: ${f#"$root"/}"; fail=1; }
  done
  grep -q '^provider_port=8403$' "$script" ||
    { echo "FAIL: the stub provider's port: $script sets no provider_port=8403"; fail=1; }
  has "the members file" '"secret": "model-credential-a"' "$m"
  has "the members file" '"secret": "model-credential-b"' "$m"
  lacks "the members file" "MODEL_CREDENTIAL" "$m"
  lacks "the members file" "placeholder" "$m"
fi

# The providers file of the local weft: Runpod by its key's secret, Claude contributing credentials
# with two members by their secrets, each serving the three claude models; names only, no value.
cases=$((cases + 1))
providers=deploy/local/providers.json
if [ ! -f "$root/$providers" ]; then
  echo "FAIL: $providers is missing"
  fail=1
else
  pj=$(jq -c . "$root/$providers") || { echo "FAIL: $providers is no JSON"; fail=1; }
  has "the providers file" '{"name":"runpod","adapter":"runpod","contributes":["machines","offerings"],"secret":"runpod-api-key"}' "$pj"
  has "the providers file" '"name":"claude","adapter":"claude","contributes":["credentials"]' "$pj"
  has "the providers file" '{"secret":"claude-token-a","models":["claude-opus-5-5","claude-sonnet-5-5","claude-haiku-5-5"],"cap":4}' "$pj"
  has "the providers file" '{"secret":"claude-token-b","models":["claude-opus-5-5","claude-sonnet-5-5","claude-haiku-5-5"],"cap":4}' "$pj"
  grep -q -- '--providers "$dir/providers.json"' "$script" ||
    { echo "FAIL: up does not give the control host --providers \$dir/providers.json"; fail=1; }
fi

# The architecture is applied as it is: weft resolves a host placement by the node's name
# (story placement-host-by-name), up names the local node after the host cloudspec's
# architectures place a scope on, and apply writes no copy of the architecture placed elsewhere.
cases=$((cases + 1))
for want in '^node_name=workstation$' '\\"name\\": \\"$node_name\\"' 'generate weft --from "$arch"'; do
  grep -q -- "$want" "$script" || { echo "FAIL: the local node's name and the apply: $script has no line matching $want"; fail=1; }
done
for unwanted in 'weft-local\.yaml' 'place "$arch"'; do
  ! grep -q -- "$unwanted" "$script" || { echo "FAIL: the apply writes a copy of the architecture: $script matches $unwanted"; fail=1; }
done

# A second apply of the same file is skipped only while the newest release of the environment
# runs it; a changed submission is applied and replaces the release, and the apply prints each
# workload weft retired (story define-workload-duplicate).
cases=$((cases + 1))
for want in 'sort_by(.created_at) | last // empty' '\.retired\[\]? | "replaced: workload'; do
  grep -q -- "$want" "$script" || { echo "FAIL: the replacing apply: $script has no line matching $want"; fail=1; }
done

[ "$fail" = 0 ] && echo "local-weft: $cases cases pass"
exit "$fail"
