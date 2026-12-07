#!/bin/sh
# Runs Zig ($COZZLE_ZIG) pinned to one CPU. Zig names anonymous constants (`__anon_<n>`) in the order
# its worker threads create them, so with several CPUs the symbol names in libghostty-vt.a, and with
# them the linked cozzle binary, change from build to build. scripts/build-release.sh points the
# ghostty-vt-sys build script at this wrapper through ZIG on Linux.
set -eu
cpu=$(sed -n 's/^Cpus_allowed_list:[[:space:]]*\([0-9]*\).*/\1/p' /proc/self/status)
exec taskset -c "$cpu" "$COZZLE_ZIG" "$@"
