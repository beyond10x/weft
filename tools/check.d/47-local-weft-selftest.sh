#!/bin/sh
# Check hook: the argument handling of tools/local-weft.sh and weft's binding of the local weft,
# without starting anything. Stubs of systemctl, systemd-run, slot, cargo, curl, ss and git stand
# first on PATH and log every call to target/test-local-weft/calls; the state directory is a
# fixture path under target/. Cases: no argument, an unknown argument, a second argument and a
# port that is no number exit 2 with the usage; help exits 0 with it; status with no unit running
# exits 3, names the four units as inactive, the control host's address and that it does not
# answer. apply: without its two arguments, with one, with a third, with an architecture that is
# no path in cloudspec's tree (absolute, or leaving it by ..), and with a binding that does not
# exist exit 2 with the usage; with both arguments and no unit running it exits 1 and says to run
# up first. No case calls systemd-run, slot, cargo or git, sends a request or makes the state
# directory. deploy/local/: the binding of model-gateway-host names its architecture, gives
# gateway and pool their programs under the placeholder of the state directory, the pool its
# members file and the gateway the stub provider on loopback, and holds no home directory; the
# members file names the secrets MODEL_CREDENTIAL_A and MODEL_CREDENTIAL_B and no value. No
# network, under a second.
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
mkdir -p "$fx/bin"
for tool in systemctl systemd-run slot cargo curl ss git; do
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
  (cd "$root" && PATH="$fx/bin:$PATH" WEFT_LOCAL_DIR="$fx/state" WEFT_LOCAL_PORT="$port" \
    "$script" "$@") > "$fx/out" 2> "$fx/err"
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
}

port=7480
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

cases=$((cases + 1))
for tool in systemd-run slot cargo git; do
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
  has "the binding" "--provider, 'http://127.0.0.1:8402'" "$b"
  has "the binding" "--pool, 'http://127.0.0.1:8401'" "$b"
  has "the binding" "--listen, '127.0.0.1:8400'" "$b"
  has "the binding" "--listen, '127.0.0.1:8401'" "$b"
  lacks "the binding" "/home/" "$b"
  lacks "the binding" "/usr/bin/true" "$b"
  has "the members file" '"secret": "MODEL_CREDENTIAL_A"' "$m"
  has "the members file" '"secret": "MODEL_CREDENTIAL_B"' "$m"
  lacks "the members file" "placeholder" "$m"
fi

[ "$fail" = 0 ] && echo "local-weft: $cases cases pass"
exit "$fail"
