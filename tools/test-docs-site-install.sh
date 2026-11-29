#!/bin/sh
# Both sides of the npm ci skip of tools/docs-site.sh (--install), on a fixture tree under
# target/test-docs-site-install/ with stubs of node and npm on PATH. A slot build node keeps the
# job's target directory between jobs and removes every other ignored path of the checkout
# (website/node_modules among them) before the next job; so the install lives under target/website/
# and website/node_modules only points there. Cases: a first install runs npm ci; an unchanged
# second run skips it; a removed website/node_modules (the build node's sync) still skips it; a
# changed package-lock.json, .npmrc or npm version runs it again; a removed target/ runs it again;
# a website/node_modules directory of the old layout is replaced; the link is ignored by git (so the
# gate's change filter and the build node's return sync do not see it).
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
fx=$root/target/test-docs-site-install
fail=0
cases=0

rm -rf "$fx"
mkdir -p "$fx/tree/tools" "$fx/tree/website" "$fx/bin"
cp "$here/docs-site.sh" "$fx/tree/tools/docs-site.sh"
cp "$root/.gitignore" "$fx/tree/.gitignore"
echo '{"name":"website"}' > "$fx/tree/website/package.json"
echo '{"lockfileVersion":3}' > "$fx/tree/website/package-lock.json"
echo 'allow-git=root' > "$fx/tree/website/.npmrc"
echo 10.0.0 > "$fx/npm-version"

cat > "$fx/bin/node" << 'EOF'
#!/bin/sh
case "$1" in
  --version) echo v22.0.0 ;;
  -p) echo 22 ;;
  *) echo "node stub: unexpected $*" >&2; exit 2 ;;
esac
EOF
cat > "$fx/bin/npm" << EOF
#!/bin/sh
case "\$1" in
  --version) cat '$fx/npm-version'; exit 0 ;;
esac
[ "\$1 \$2 \$3" = "--prefix website ci" ] || { echo "npm stub: unexpected \$*" >&2; exit 2; }
echo ci >> '$fx/npm.log'
mkdir -p website/node_modules/pkg && echo installed > website/node_modules/pkg/index.js
EOF
chmod +x "$fx/bin/node" "$fx/bin/npm"
: > "$fx/npm.log"

ci_count() { wc -l < "$fx/npm.log" | tr -d ' '; }

# run <case> <want npm ci count after the run>
run() {
  cases=$((cases + 1))
  out=$( cd "$fx/tree" && PATH="$fx/bin:$PATH" tools/docs-site.sh --install 2>&1 ) || {
    echo "FAIL: $1: exit $?: $out"; fail=1; return; }
  got=$(ci_count)
  if [ "$got" != "$2" ]; then echo "FAIL: $1: npm ci ran $got times, want $2"; echo "$out"; fail=1; return; fi
  if [ "$(cat "$fx/tree/website/node_modules/pkg/index.js" 2> /dev/null)" != installed ]; then
    echo "FAIL: $1: website/node_modules/pkg is not reachable after the run"; fail=1; return; fi
  if [ ! -d "$fx/tree/target/website/node_modules/pkg" ]; then
    echo "FAIL: $1: the install is not under target/website/node_modules"; fail=1; return; fi
}

run "first install" 1
run "unchanged" 1
case "$out" in *"npm ci skipped"*) ;; *) echo "FAIL: unchanged: no 'npm ci skipped' line"; fail=1 ;; esac
rm -rf "$fx/tree/website/node_modules"
run "website/node_modules removed, target/ kept (build node)" 1
echo '{"lockfileVersion":3,"packages":{}}' > "$fx/tree/website/package-lock.json"
run "changed package-lock.json" 2
run "unchanged after the lockfile change" 2
echo 'allow-git=all' > "$fx/tree/website/.npmrc"
run "changed .npmrc" 3
echo 10.1.0 > "$fx/npm-version"
run "changed npm version" 4
rm -rf "$fx/tree/target"
run "target/ removed (dangling link)" 5
rm -rf "$fx/tree/website/node_modules" "$fx/tree/target/website/node_modules"
mkdir -p "$fx/tree/website/node_modules/old"
run "old layout: a directory website/node_modules, the stamp matching" 6
[ -L "$fx/tree/website/node_modules" ] || { echo "FAIL: website/node_modules is not a link after the old layout"; fail=1; }

cases=$((cases + 1))
git -C "$fx/tree" init -q > /dev/null 2>&1
others=$(git -C "$fx/tree" ls-files --others --exclude-standard -- website/node_modules)
if [ -n "$others" ]; then echo "FAIL: git does not ignore the link website/node_modules: $others"; fail=1; fi

[ "$fail" = 0 ] && echo "docs-site install: $cases cases pass"
exit "$fail"
