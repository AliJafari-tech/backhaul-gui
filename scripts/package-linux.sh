#!/usr/bin/env bash
# Package the exact same executable shipped as a standalone release asset.
set -Eeuo pipefail
[[ $# == 4 ]] || { echo "Usage: package-linux.sh VERSION ARCH BINARY OUTPUT_DIR" >&2; exit 1; }
version="$1"
arch="$2"
binary="$3"
out="$4"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$arch" =~ ^(x86_64|aarch64)$ ]] ||
    { echo "Invalid version or architecture." >&2; exit 1; }
[[ -f "$binary" && ! -L "$binary" && -s "$binary" ]] || { echo "Invalid manager file." >&2; exit 1; }

mkdir -p "$out"
asset="jafar-tunnel-v${version}-linux-${arch}"
stage="$(mktemp -d "$out/.package.XXXXXX")"
trap 'rm -rf -- "$stage"' EXIT
install -m 755 -- "$binary" "$stage/jafar-tunnel"
printf '%s\n' "$version" > "$stage/VERSION"
cat > "$stage/README.txt" <<INFO
Jafar Tunnel v${version} | Linux ${arch}

Install the manager from this directory
  sudo install -m 755 jafar-tunnel /usr/local/bin/jafar-tunnel
  jafar-tunnel --version
  sudo jafar-tunnel

Choose Update, then Update now, to install the shared Backhaul core.
Documentation: https://github.com/AliJafari-tech/backhaul-gui/tree/v${version}
INFO
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
    -czf "$stage/$asset.tar.gz" -C "$stage" jafar-tunnel VERSION README.txt
(cd "$stage" && sha256sum "$asset.tar.gz" > "$asset.tar.gz.sha256")
mv -- "$stage/$asset.tar.gz" "$stage/$asset.tar.gz.sha256" "$out/"
