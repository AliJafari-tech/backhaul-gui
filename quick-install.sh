#!/usr/bin/env bash
set -Eeuo pipefail

REPOSITORY="AliJafari-tech/backhaul-gui"
INSTALL_DIR="/usr/local/bin"
TARGET="${INSTALL_DIR}/jafar-tunnel"
TEMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/jafar-tunnel-install.XXXXXX")"
STAGE_DIR=""
cleanup() {
    rm -rf -- "$TEMP_DIR"
    if [[ -n "$STAGE_DIR" ]]; then
        rm -rf -- "$STAGE_DIR"
    fi
}
trap cleanup EXIT

fail() {
    printf '[!] %s\n' "$*" >&2
    exit 1
}

[[ "$(uname -s)" == Linux ]] || fail "Jafar Tunnel quick install currently supports Linux only."
[[ "$(uname -m)" == x86_64 || "$(uname -m)" == amd64 ]] ||
    fail "The latest GitHub release currently provides Linux x86_64 only."
[[ "$(id -u)" -eq 0 ]] || fail "Run this installer as root: curl ... | sudo bash"

for command_name in install mv sha256sum flock cmp ln; do
    command -v "$command_name" >/dev/null 2>&1 || fail "Required command is missing: ${command_name}"
done

if [[ "${1:-}" == "--rollback" && $# == 1 ]]; then
    VERSION="previous build"
elif [[ "${1:-}" == "--local" && $# == 2 ]]; then
    [[ -f "$2" && ! -L "$2" && -x "$2" ]] || fail "Expected a regular executable built from this checkout."
    install -m 755 -- "$2" "${TEMP_DIR}/jafar-tunnel"
    VERSION="local build"
elif [[ $# == 0 || ( $# == 2 && "${1:-}" == "--version" ) ]]; then
    for command_name in curl tar sed head wc grep cat uname id; do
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
    fail "Usage: quick-install.sh [--version vMAJOR.MINOR.PATCH | --local PATH | --rollback]"
fi

PREVIOUS="${TARGET}.previous"
RECORD="${PREVIOUS}.sha256"
if [[ ! -d "$INSTALL_DIR" ]]; then
    [[ "${1:-}" != "--rollback" ]] || fail "No manager installation found."
    install -d -m 755 "$INSTALL_DIR"
fi
exec 9< "$INSTALL_DIR"
flock -n 9 || fail "Another manager installation is in progress."
for path in "$TARGET" "$PREVIOUS" "$RECORD"; do
    [[ ! -L "$path" && ( ! -e "$path" || -f "$path" ) ]] ||
        fail "Expected a regular file at $path"
done

STAGE_DIR="$(mktemp -d "$INSTALL_DIR/.jafar-install.XXXXXX")"
if [[ "${1:-}" == "--rollback" ]]; then
    [[ -s "$PREVIOUS" && -x "$PREVIOUS" && -s "$RECORD" ]] ||
        fail "No previous manager with checksum metadata. Reinstall a trusted pinned release."
    mapfile -t -n 2 records < "$RECORD"
    [[ ${#records[@]} == 1 ]] || fail "Invalid previous manager checksum record."
    read -r expected filename <<< "${records[0]}"
    [[ "$expected" =~ ^[[:xdigit:]]{64}$ && "$filename" == "jafar-tunnel.previous" ]] ||
        fail "Invalid previous manager checksum record."
    install -m 755 -- "$PREVIOUS" "$STAGE_DIR/manager"
    (cd "$STAGE_DIR" && printf '%s  manager\n' "$expected" | sha256sum -c -) ||
        fail "Previous manager checksum verification failed."
else
    install -m 755 -- "$TEMP_DIR/jafar-tunnel" "$STAGE_DIR/manager"
fi

[[ -s "$STAGE_DIR/manager" ]] || fail "Refusing to install an empty manager."

# Reinstalling identical bytes must not destroy the last distinct rollback copy.
if [[ -s "$TARGET" && -x "$TARGET" ]]; then
    if cmp -s -- "$TARGET" "$STAGE_DIR/manager"; then
        mv -fT -- "$STAGE_DIR/manager" "$TARGET"
        printf '[+] Same manager reinstalled. Previous build preserved.\n'
        exit 0
    else
        [[ $? == 1 ]] || fail "Could not compare installed manager."
    fi
    install -m 755 -- "$TARGET" "$STAGE_DIR/jafar-tunnel.previous"
    (cd "$STAGE_DIR" && sha256sum jafar-tunnel.previous > previous.sha256)
    # Retain the old pair until the final rename succeeds.
    for path in "$PREVIOUS" "$RECORD"; do
        if [[ -f "$path" ]]; then
            ln -- "$path" "$STAGE_DIR/old-${path##*/}"
        fi
    done
    if ! mv -fT -- "$STAGE_DIR/jafar-tunnel.previous" "$PREVIOUS" ||
       ! mv -fT -- "$STAGE_DIR/previous.sha256" "$RECORD" ||
       ! mv -fT -- "$STAGE_DIR/manager" "$TARGET"; then
        for path in "$PREVIOUS" "$RECORD"; do
            old="$STAGE_DIR/old-${path##*/}"
            if [[ -f "$old" ]]; then
                if [[ ! "$old" -ef "$path" ]]; then
                    mv -fT -- "$old" "$path" || {
                        recovery="$STAGE_DIR"
                        STAGE_DIR=""
                        fail "Could not restore the previous backup. Recovery files: $recovery"
                    }
                fi
            else
                rm -f -- "$path"
            fi
        done
        fail "Could not replace the manager. Existing installation preserved."
    fi
else
    mv -fT -- "$STAGE_DIR/manager" "$TARGET"
fi

printf '[+] Jafar Tunnel %s installed at %s\n' "$VERSION" "$TARGET"
printf '    Run it with: sudo jafar-tunnel\n'
printf '    Install the Backhaul core from the manager Update menu.\n'
