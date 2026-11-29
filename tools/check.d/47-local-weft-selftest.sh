#!/bin/sh
# Check hook: the argument handling of tools/local-weft.sh and weft's binding of the local weft,
# without starting anything. Stubs of systemctl, systemd-run, slot, cargo, curl, ss and git stand
# first on PATH and log every call to target/test-local-weft/calls; the state directory is a
# fixture path under target/. Cases: no argument, an unknown argument, a second argument and a
# port that is no number exit 2 with the usage; help exits 0 with it; status with no unit running
# exits 3, names the four units as inactive, the control host's address, the console's environment
# for the control host, the gateway and the pool, and that the control host does not
# answer. apply: without its two arguments, with one, with a third, with an architecture that is
# no path in cloudspec's tree (absolute, or leaving it by ..), and with a binding that does not
# exist exit 2 with the usage; with both arguments and no unit running it exits 1 and says to run
# up first; with no ollama on PATH, or a model store that is no directory, it exits 1 before it
# looks at a unit and names what is missing. No case calls systemd-run, slot, cargo, git or
# ollama, sends a request or makes the state directory. deploy/local/: the binding of
# model-gateway-host names its architecture, gives gateway and pool their programs under the
# placeholder of the state directory, the pool its members file, the gateway the stub provider on
# 8403 and the local model runtime on 8402 with the local model qwen2.5, and local-models Ollama
# by placeholder with its environment in the binding's map (programs.local-models.environment):
# Ollama's listen address on loopback 8402, its model store and HOME by placeholder, no
# environment file; no environment file template is beside it, and it holds no home directory; the
# members file names the secrets MODEL_CREDENTIAL_A and MODEL_CREDENTIAL_B and no value. The
# script names the local node workstation and applies the architecture as it is, writing no copy
# placed on another node; it skips a second apply of the same file only while the environment's
# newest release runs it, and prints each workload a replacing apply retired. No network, under a
# second.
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
# A PATH with no ollama: the tools the script runs before step 0 of apply, and nothing else.
for tool in dirname basename id grep cat sed; do
  ln -s "$(command -v "$tool")" "$fx/bare/$tool"
done
for tool in systemctl systemd-run slot cargo curl ss git ollama; do
  cat > "$fx/bin/$tool" << EOF
#!/bin/sh
echo "$tool \$*" >> '$fx/calls'
case "$tool \$*" in
  "systemctl --user show"*) echo inactive ;;
  curl*) exit 7 ;;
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
}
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
  has "the binding" "--members, '@WEFT_LOCAL_DIR@/apply/model-gateway-host.members.json'" "$b"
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
  has "the members file" '"secret": "MODEL_CREDENTIAL_A"' "$m"
  has "the members file" '"secret": "MODEL_CREDENTIAL_B"' "$m"
  lacks "the members file" "placeholder" "$m"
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
