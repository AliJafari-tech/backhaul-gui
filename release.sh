#!/usr/bin/env bash
set -Eeuo pipefail
cd "$(dirname -- "${BASH_SOURCE[0]}")"
version="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid Cargo version." >&2; exit 1; }
case "$(uname -s)-$(uname -m)" in
    Linux-x86_64|Linux-amd64) arch=x86_64 ;;
    Linux-aarch64|Linux-arm64) arch=aarch64 ;;
    *) echo "Release builds require Linux x86_64 or aarch64." >&2; exit 1 ;;
esac
tag="v$version"
snapshot="versions/$tag/source"
out="release/$tag"
[[ ! -e "$snapshot" ]] || { echo "Keeping existing snapshot $snapshot. Bump the version first." >&2; exit 1; }

# Build the archived commit, never a working tree containing local files or secrets.
git rev-parse --verify HEAD >/dev/null
git diff --quiet HEAD -- . || { echo "Commit tracked changes before packaging." >&2; exit 1; }
stage="$(mktemp -d "${TMPDIR:-/tmp}/jafar-release.XXXXXX")"
trap 'rm -rf -- "$stage"' EXIT
prefix="jafar-tunnel-$tag"
source_asset="$prefix-source.tar.gz"
git archive --prefix="$prefix/" --format=tar.gz -o "$stage/$source_asset" HEAD
tar -xzf "$stage/$source_asset" -C "$stage"
src="$stage/$prefix"
[[ ! -e "$src/target" ]] && ! compgen -G "$src/versions/v[0-9]*" >/dev/null && ! compgen -G "$src/release/v[0-9]*" >/dev/null || { echo "Unexpected snapshot content." >&2; exit 1; }
export CARGO_TARGET_DIR="$PWD/target/release-check"
(
    cd "$src"
    cargo fmt --all -- --check
    cargo test --locked --all-targets
    bash tests/installer.sh
    cargo build --locked --release
)
binary="$CARGO_TARGET_DIR/release/jafar-tunnel"
[[ "$("$binary" --version)" == "jafar-tunnel $version" ]] || { echo "Manager version mismatch." >&2; exit 1; }
mkdir -p "$out" "versions/$tag"
"$src/scripts/package-linux.sh" "$version" "$arch" "$binary" "$out"
mv "$stage/$source_asset" "$out/"
(cd "$out" && sha256sum "$source_asset" > "$source_asset.sha256" && sha256sum -c "$source_asset.sha256" "jafar-tunnel-$tag-linux-$arch.tar.gz.sha256")
mv -T "$src" "$snapshot"
printf 'Packages in %s\nSource snapshot in %s\n' "$out" "$snapshot"
