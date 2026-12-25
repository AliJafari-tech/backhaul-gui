#!/usr/bin/env bash
set -Eeuo pipefail

REPOSITORY="AliJafari-tech/backhaul-gui"
INSTALL_DIR="/usr/local/bin"
TARGET="${INSTALL_DIR}/jafar-tunnel"
TEMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/jafar-tunnel-install.XXXXXX")"
trap 'rm -rf -- "$TEMP_DIR"' EXIT

fail() {
    printf '[!] %s\n' "$*" >&2
    exit 1
}

[[ "$(uname -s)" == Linux ]] || fail "Jafar Tunnel quick install currently supports Linux only."
[[ "$(uname -m)" == x86_64 || "$(uname -m)" == amd64 ]] ||
    fail "The latest GitHub release currently provides Linux x86_64 only."
[[ "$(id -u)" -eq 0 ]] || fail "Run this installer as root: curl ... | sudo bash"

if [[ "${1:-}" == "--local" && $# == 2 ]]; then
    [[ -f "$2" && ! -L "$2" && -x "$2" ]] || fail "Expected a regular executable built from this checkout."
    install -m 755 -- "$2" "${TEMP_DIR}/jafar-tunnel"
    VERSION="local build"
elif [[ $# == 0 || ( $# == 2 && "${1:-}" == "--version" ) ]]; then
    for command_name in curl tar sha256sum install mv sed head wc grep cat uname id; do
        command -v "$command_name" >/dev/null 2>&1 || fail "Required command is missing: ${command_name}"
    done

    selector=latest
    if [[ $# == 2 ]]; then
        [[ "$2" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Expected --version vMAJOR.MINOR.PATCH"
        selector="tags/$2"
    fi
    API_URL="https://api.github.com/repos/${REPOSITORY}/releases/${selector}"
    curl -fsSL --retry 3 "$API_URL" -o "${TEMP_DIR}/release.json"
    VERSION="$(sed -n 's/^[[:space:]]*"tag_name":[[:space:]]*"\(v[0-9][^"]*\)".*/\1/p' "${TEMP_DIR}/release.json" | head -n 1)"
    [[ "$VERSION" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Could not read a valid Jafar Tunnel version."
    [[ $# == 0 || "$VERSION" == "${2:-}" ]] || fail "Release tag does not match the requested version."

    ASSET="jafar-tunnel-${VERSION}-linux-x86_64"
    if grep -Fq "\"${ASSET}.tar.gz\"" "${TEMP_DIR}/release.json"; then
        ASSET+=".tar.gz"
    elif ! grep -Fq "\"$ASSET\"" "${TEMP_DIR}/release.json"; then
        fail "No compatible Linux x86_64 manager in $VERSION."
    fi
    BASE_URL="https://github.com/${REPOSITORY}/releases/download/${VERSION}"
    curl -fL --retry 3 "${BASE_URL}/${ASSET}" -o "${TEMP_DIR}/${ASSET}"
    curl -fL --retry 3 "${BASE_URL}/${ASSET}.sha256" -o "${TEMP_DIR}/${ASSET}.sha256"
    read -r expected filename < "${TEMP_DIR}/${ASSET}.sha256"
    [[ "$expected" =~ ^[[:xdigit:]]{64}$ && "$filename" == "$ASSET" ]] || fail "Invalid checksum record."
    (cd "$TEMP_DIR" && printf '%s  %s\n' "$expected" "$ASSET" | sha256sum -c -) || fail "Release checksum verification failed."

    if [[ "$ASSET" == *.tar.gz ]]; then
        tar -tzf "${TEMP_DIR}/${ASSET}" > "${TEMP_DIR}/archive-files"
        [[ "$(wc -l < "${TEMP_DIR}/archive-files")" -eq 3 ]] || fail "Unexpected files in release archive."
        for required_file in README.txt VERSION jafar-tunnel; do
            grep -Fxq "$required_file" "${TEMP_DIR}/archive-files" || fail "Release archive is missing ${required_file}."
        done
        tar -xzf "${TEMP_DIR}/${ASSET}" -C "$TEMP_DIR" --no-same-owner --no-same-permissions
        [[ "$(cat "${TEMP_DIR}/VERSION")" == "${VERSION#v}" ]] || fail "Release archive version does not match its tag."
        [[ -x "${TEMP_DIR}/jafar-tunnel" ]] || fail "Release manager binary is missing or not executable."
        [[ ! -L "${TEMP_DIR}/jafar-tunnel" && -f "${TEMP_DIR}/jafar-tunnel" ]] || fail "Expected a regular executable."
    else
        install -m 755 "${TEMP_DIR}/${ASSET}" "${TEMP_DIR}/jafar-tunnel"
    fi

else
    fail "Usage: quick-install.sh [--version vMAJOR.MINOR.PATCH | --local PATH]"
fi

install -d -m 755 "$INSTALL_DIR"
if [[ -f "$TARGET" ]]; then
    install -m 755 "$TARGET" "${TARGET}.previous"
fi
STAGED="${TARGET}.tmp.$$"
install -m 755 "${TEMP_DIR}/jafar-tunnel" "$STAGED"
mv -f -- "$STAGED" "$TARGET"

printf '[+] Jafar Tunnel %s installed at %s\n' "$VERSION" "$TARGET"
printf '    Run it with: sudo jafar-tunnel\n'
printf '    Install the Backhaul core from the manager Update menu.\n'
