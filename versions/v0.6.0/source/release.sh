#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)"
[[ -n "$VERSION" ]] || { echo "Could not read package version from Cargo.toml." >&2; exit 1; }
SOURCE_DIR="versions/v${VERSION}/source"
if [[ -e "$SOURCE_DIR" ]]; then
    echo "Source snapshot already exists at ${SOURCE_DIR}; increment Cargo.toml version before making another release." >&2
    exit 1
fi

case "$(uname -s)" in
    Linux) ;;
    *) echo "Release builds currently target Linux only." >&2; exit 1 ;;
esac

case "$(uname -m)" in
    x86_64|amd64) ARCH="x86_64" ;;
    aarch64|arm64) ARCH="aarch64" ;;
    *) echo "Unsupported release architecture: $(uname -m)" >&2; exit 1 ;;
esac

echo "Checking formatting..."
cargo fmt --all -- --check
echo "Running tests..."
cargo test --all-targets
echo "Building Jafar Tunnel v${VERSION}..."
cargo build --release

OUT_DIR="release/v${VERSION}"
ASSET="${OUT_DIR}/jafar-tunnel-v${VERSION}-linux-${ARCH}"

mkdir -p "$OUT_DIR"
cp -- target/release/jafar-tunnel "${ASSET}.tmp"
chmod 755 "${ASSET}.tmp"
mv -f -- "${ASSET}.tmp" "$ASSET"
(cd "$OUT_DIR" && sha256sum "$(basename -- "$ASSET")" > "$(basename -- "$ASSET").sha256")
mkdir -p "$SOURCE_DIR"
tar -C "$ROOT" --exclude='./.git' --exclude='./target' --exclude='./release' --exclude='./versions' -cf - . \
    | tar -xf - -C "$SOURCE_DIR"

echo "Release build ready: ${ASSET}"
echo "Checksum: ${ASSET}.sha256"
echo "Source snapshot: ${SOURCE_DIR}"
