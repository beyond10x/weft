#!/bin/sh
# Check hook: the argument handling of tools/local-weft.sh, without starting anything. Stubs of
# systemctl, systemd-run, slot, cargo, curl and ss stand first on PATH and log every call to
# target/test-local-weft/calls; the state directory is a fixture path under target/. Cases: no
# argument, an unknown argument, a second argument and a port that is no number exit 2 with the
# usage; help exits 0 with it; status with no unit running exits 3, names the three units as
# inactive, the control host's address and that it does not answer. No case calls systemd-run,
# slot or cargo, sends a request or makes the state directory. No network, under a second.
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
script=$root/tools/local-weft.sh
fx=$root/target/test-local-weft
fail=0
cases=0

rm -rf "$fx"
mkdir -p "$fx/bin"
for tool in systemctl systemd-run slot cargo curl ss; do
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
# and $err.
run() {
  name=$1 want=$2
  shift 2
  cases=$((cases + 1))
  PATH="$fx/bin:$PATH" WEFT_LOCAL_DIR="$fx/state" WEFT_LOCAL_PORT="$port" \
    "$script" "$@" > "$fx/out" 2> "$fx/err"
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
port=7480; run "help" 0 help && has "help" "usage: tools/local-weft.sh up|down|status" "$out"
port=7481; run "status with nothing running" 3 status && {
  for unit in weft-local-substrate weft-local-control weft-local-agent; do
    has "status with nothing running" "$unit.service: inactive" "$out"
  done
  has "status with nothing running" "http://127.0.0.1:7481" "$out"
  has "status with nothing running" "does not answer" "$out"
}

cases=$((cases + 1))
for tool in systemd-run slot cargo; do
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
[ ! -e "$fx/state" ] || { echo "FAIL: a case made the state directory $fx/state"; fail=1; }

[ "$fail" = 0 ] && echo "local-weft: $cases cases pass"
exit "$fail"
