#!/bin/sh
# Teardown hook: stops the substrate-daemon of tools/test-setup.d/20-substrate.sh by the PID it
# recorded in target/substrate/daemon.pid: SIGTERM, then SIGKILL after 10 s. The PID is signalled
# only while its command line names the daemon's socket, so a PID the kernel gave to another
# process since is left alone. Its transient systemd unit ends with it, and the execs in its
# cgroup with the unit. The daemon's log stays at target/substrate/daemon.log. Then it removes the
# socket, the daemon's state file beside it, their directory outside the checkout and the link the
# tests are told
# ($WEFT_SUBSTRATE_SOCKET, else target/substrate/sock), also when no daemon was left to stop.
# Succeeds when there is nothing to stop.
set -eu

root=$(pwd)
dir=$root/target/substrate
link=${WEFT_SUBSTRATE_SOCKET:-$dir/sock}
case $link in /*) ;; *) link=$root/$link ;; esac
pidfile=$dir/daemon.pid
socket=
if [ -L "$link" ]; then
  socket=$(readlink "$link")
elif [ -S "$link" ]; then
  socket=$link
fi

if [ -n "$socket" ] && [ -f "$pidfile" ]; then
  pid=$(cat "$pidfile")
  ours() {
    kill -0 "$pid" 2>/dev/null &&
      tr '\0' '\n' < "/proc/$pid/cmdline" 2>/dev/null | grep -qx -- "$socket"
  }
  if [ -n "$pid" ] && ours; then
    kill -TERM "$pid" 2>/dev/null || true
    i=0
    while ours; do
      i=$((i + 1))
      if [ "$i" -gt 100 ]; then
        kill -KILL "$pid" 2>/dev/null || true
        break
      fi
      sleep 0.1
    done
    echo "20-substrate: stopped substrate-daemon $pid"
  fi
fi
rm -f "$pidfile"
if [ -n "$socket" ]; then
  # The setup hook names the socket sock in a directory weft-<key> of its own, beside the
  # daemon's state file state.db.
  case $socket in
    */weft-*/sock)
      short=$(dirname "$socket")
      rm -f "$socket" "$short/state.db" "$short/state.db-wal" "$short/state.db-shm"
      rmdir "$short" 2>/dev/null || true
      ;;
  esac
fi
if [ -L "$link" ] || [ -S "$link" ]; then rm -f "$link"; fi
