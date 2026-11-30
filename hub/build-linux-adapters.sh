#!/usr/bin/env bash
# Build every official adapter for Linux in a pinned Debian 12 container.
#
#   hub/build-linux-adapters.sh [--source DIR] OUTPUT_DIR [aarch64|x86_64 ...]
#
# Needs Docker. With no architecture it builds both. Each architecture runs
# natively when the host matches and under emulation otherwise. Executables
# are written to OUTPUT_DIR/linux-<arch>/ as timneh-adapter-<id>-<target>;
# the script prints their SHA-256 digests and writes no checksum files.
# The build stages the executables with hub/stage-assets.py, which also runs
# each one's describe command, and then rejects any that needs a newer glibc
# than 2.36.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
source_dir=$(cd "$here/.." && pwd)
if [ "${1:-}" = --source ]; then source_dir=$(cd "$2" && pwd); shift 2; fi
[ $# -ge 1 ] || { echo "usage: $0 [--source DIR] OUTPUT_DIR [aarch64|x86_64 ...]" >&2; exit 2; }
mkdir -p "$1"; out=$(cd "$1" && pwd); shift
archs=("$@"); [ ${#archs[@]} -gt 0 ] || archs=(aarch64 x86_64)
max_glibc=2.36

for arch in "${archs[@]}"; do
  case $arch in
    aarch64) platform=linux/arm64; target=aarch64-unknown-linux-gnu ;;
    x86_64) platform=linux/amd64; target=x86_64-unknown-linux-gnu ;;
    *) echo "unknown architecture: $arch" >&2; exit 2 ;;
  esac
  image=timneh-adapter-build:$arch
  dest=$out/linux-$arch
  [ ! -e "$dest" ] || { echo "$dest exists; remove it first" >&2; exit 1; }
  docker build --platform "$platform" -t "$image" -f "$here/adapter-build.Dockerfile" "$here"
  stage=$(mktemp -d "$out/.stage.XXXXXX")
  docker run --rm --platform "$platform" --pull never \
    --mount "type=bind,src=$source_dir,dst=/source,readonly" \
    --mount "type=bind,src=$here/stage-assets.py,dst=/tools/stage-assets.py,readonly" \
    --mount "type=bind,src=$stage,dst=/out" \
    --tmpfs /home/builder/.cargo:exec,uid=1100 \
    -e CARGO_HOME=/home/builder/.cargo \
    "$image" python3 /tools/stage-assets.py "$target" /out/assets --source /source
  worst=$(python3 - "$stage/assets" <<'P'
import re, sys, pathlib
rx = re.compile(rb"GLIBC_([0-9]+)\.([0-9]+)(?:\.([0-9]+))?\x00")
best = (0, 0, 0)
for path in pathlib.Path(sys.argv[1]).iterdir():
    for m in rx.finditer(path.read_bytes()):
        best = max(best, (int(m[1]), int(m[2]), int(m[3] or 0)))
print("%d.%d" % best[:2])
P
)
  if [ "$(printf '%s\n%s\n' "$worst" "$max_glibc" | sort -V | tail -1)" != "$max_glibc" ]; then
    echo "an executable needs GLIBC_$worst, newer than $max_glibc" >&2; exit 1
  fi
  mv "$stage/assets" "$dest"; rmdir "$stage"
  echo "built for $target (highest GLIBC $worst):"
  (cd "$dest" && shasum -a 256 timneh-adapter-*)
done
