#!/usr/bin/env bash
set -Eeuo pipefail

APP_NAME="Jafar Tunnel"
REPOSITORY="AliJafari-tech/backhaul-gui"
BRANCH="main"
CALLER_DIR="$PWD"
PROJECT_DIR=""
TEMP_DIR=""
REMOTE_BUILD=0
CARGO_HOME="${CARGO_HOME:-${HOME}/.cargo}"
export CARGO_HOME

cleanup() {
    if [[ -n "$TEMP_DIR" && -d "$TEMP_DIR" ]]; then
        rm -rf -- "$TEMP_DIR"
    fi
}
trap cleanup EXIT

load_cargo_environment() {
    export PATH="${CARGO_HOME}/bin:${PATH}"
    if [[ -f "${CARGO_HOME}/env" ]]; then
        # shellcheck disable=SC1091
        source "${CARGO_HOME}/env"
    fi
    export PATH="${CARGO_HOME}/bin:${PATH}"
}

is_color_enabled() {
    [[ -t 1 && -z "${NO_COLOR:-}" ]]
}

paint() {
    local code="$1"
    shift
    if is_color_enabled; then
        printf '\033[%sm%s\033[0m\n' "$code" "$*"
    else
        printf '%s\n' "$*"
    fi
}

info()    { paint '36' "[*] $*"; }
success() { paint '32' "[+] $*"; }
warning() { paint '33' "[!] $*"; }
error()   { paint '31' "[-] $*" >&2; }

fail() {
    error "$*"
    exit 1
}

is_project_root() {
    local dir="$1"
    [[ -f "${dir}/Cargo.toml" ]] &&
        grep -Eq '^name[[:space:]]*=[[:space:]]*"jafar-tunnel"' "${dir}/Cargo.toml"
}

resolve_project_source() {
    local script_source="${BASH_SOURCE[0]:-}"
    local script_dir=""

    # Local execution: use the directory containing this script when it is
    # a real file inside the Jafar Tunnel repository.
    if [[ -n "$script_source" && -f "$script_source" ]]; then
        script_dir="$(cd -- "$(dirname -- "$script_source")" && pwd)"
        if is_project_root "$script_dir"; then
            PROJECT_DIR="$script_dir"
            return
        fi
    fi

    # Piped execution from inside an existing checkout.
    if is_project_root "$CALLER_DIR"; then
        PROJECT_DIR="$CALLER_DIR"
        return
    fi

    # Piped execution from any other directory: fetch the main source archive.
    command -v tar >/dev/null 2>&1 || fail "The tar command is required to extract the source archive."
    TEMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/jafar-tunnel-build.XXXXXX")"
    local archive="${TEMP_DIR}/source.tar.gz"
    local archive_url="https://codeload.github.com/${REPOSITORY}/tar.gz/refs/heads/${BRANCH}"

    info "Downloading ${REPOSITORY} (${BRANCH}) source..."

    if command -v curl >/dev/null 2>&1; then
        curl -fL --retry 3 "$archive_url" -o "$archive"
    elif command -v wget >/dev/null 2>&1; then
        wget -O "$archive" "$archive_url"
    else
        fail "curl or wget is required to download the project source."
    fi

    tar -xzf "$archive" -C "$TEMP_DIR"
    PROJECT_DIR="${TEMP_DIR}/${REPOSITORY##*/}-${BRANCH}"

    is_project_root "$PROJECT_DIR" ||
        fail "Downloaded source archive is invalid or does not contain Cargo.toml."
    REMOTE_BUILD=1
}

install_rust_toolchain() {
    info "Rust/Cargo was not found. Installing the official stable Rust toolchain for this user..."

    if command -v rustup >/dev/null 2>&1; then
        rustup toolchain install stable --profile minimal
        rustup default stable
    elif command -v curl >/dev/null 2>&1; then
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
            | sh -s -- -y --profile minimal --default-toolchain stable
    elif command -v wget >/dev/null 2>&1; then
        wget -qO- https://sh.rustup.rs \
            | sh -s -- -y --profile minimal --default-toolchain stable
    else
        fail "Neither curl nor wget is installed. Install curl or wget, then retry."
    fi

    load_cargo_environment
    command -v cargo >/dev/null 2>&1 || fail "Cargo is unavailable after Rust installation. Open a new terminal and retry."
    command -v rustc >/dev/null 2>&1 || fail "rustc is unavailable after Rust installation. Open a new terminal and retry."
}

main() {
    local os machine arch binary output_path

    os="$(uname -s 2>/dev/null || printf 'unknown')"
    case "$os" in
        Linux)
            ;;
        MINGW*|MSYS*|CYGWIN*|Windows_NT)
            fail "Windows support is in development. Quick Build currently targets Linux only."
            ;;
        *)
            fail "Unsupported operating system: ${os}. Jafar Tunnel is currently developed for Linux only."
            ;;
    esac

    machine="$(uname -m 2>/dev/null || printf 'unknown')"
    case "$machine" in
        x86_64|amd64) arch="x86_64" ;;
        aarch64|arm64) arch="aarch64" ;;
        armv7l) arch="armv7l" ;;
        i386|i486|i586|i686) arch="x86" ;;
        *) arch="$machine" ;;
    esac

    info "${APP_NAME} Quick Build"
    info "Operating system: Linux"
    info "Architecture: ${arch}"

    if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
        warning "You are building as root. This is not required; prefer your normal user."
    fi

    resolve_project_source
    load_cargo_environment

    if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
        install_rust_toolchain
    fi

    info "Rust: $(rustc --version)"
    info "Cargo: $(cargo --version)"

    cd "$PROJECT_DIR"

    if ! command -v rustfmt >/dev/null 2>&1 && command -v rustup >/dev/null 2>&1; then
        info "Installing rustfmt component..."
        rustup component add rustfmt
    fi

    if command -v rustfmt >/dev/null 2>&1; then
        info "Checking Rust formatting..."
        cargo fmt --all -- --check
    else
        warning "rustfmt is unavailable; skipping formatting check."
    fi

    info "Running tests..."
    cargo test --all-targets

    info "Building optimized release binary..."
    cargo build --release

    binary="${PROJECT_DIR}/target/release/jafar-tunnel"
    [[ -x "$binary" ]] || fail "Expected release binary was not found: ${binary}"

    if [[ "$REMOTE_BUILD" -eq 1 ]]; then
        output_path="${CALLER_DIR}/jafar-tunnel"
        cp -- "$binary" "${output_path}.tmp.$$"
        chmod 755 "${output_path}.tmp.$$"
        mv -f -- "${output_path}.tmp.$$" "$output_path"
    else
        output_path="$binary"
    fi

    success "Build completed successfully."
    printf '\nBinary: %s\n' "$output_path"
}

main "$@"
