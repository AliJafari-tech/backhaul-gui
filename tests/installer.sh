#!/usr/bin/env bash
# Isolate installation and simulate both GitHub asset formats without network or root.
set -euo pipefail
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
export FIXTURE="$work"
export PATH="$work:$PATH"
sed 's|^INSTALL_DIR=.*|INSTALL_DIR="$FIXTURE/bin"|' quick-install.sh > "$work/installer"
grep -Fqx 'INSTALL_DIR="$FIXTURE/bin"' "$work/installer"
printf '#!/bin/sh\necho 0\n' > "$work/id"
cat > "$work/curl" <<'MOCK'
#!/bin/bash
set -eu
printf '%s\n' "$*" >>"$FIXTURE/requests"
cp "$FIXTURE/$(basename "${!#}")" "${!#}"
MOCK
chmod +x "$work/id" "$work/curl"
cd "$work"
printf '#!/bin/sh\nexit 0\n' > jafar-tunnel
chmod +x jafar-tunnel
bash installer --local ./jafar-tunnel
cmp jafar-tunnel bin/jafar-tunnel
if bash installer --rollback >failure.log 2>&1; then exit 1; fi
grep -Fq 'No previous manager' failure.log
: > empty
chmod +x empty
if bash installer --local ./empty >failure.log 2>&1; then exit 1; fi
grep -Fq 'empty manager' failure.log
cmp jafar-tunnel bin/jafar-tunnel
cp jafar-tunnel original
printf '#!/bin/sh\nexit 1\n' > jafar-tunnel
printf '1.2.3\n' > VERSION
printf 'Test package\n' > README.txt
asset=jafar-tunnel-v1.2.3-linux-x86_64
cp jafar-tunnel "$asset"
tar -czf "$asset.tar.gz" README.txt VERSION jafar-tunnel
for format in "$asset" "$asset.tar.gz"; do
    printf '{\n"tag_name":"v1.2.3",\n"name":"%s"\n}\n' "$format" >release.json
    sha256sum "$format" > "$format.sha256"
    bash installer
    grep -Fq 'releases/latest' requests
    bash installer --version v1.2.3
    grep -Fq 'releases/tags/v1.2.3' requests
    if bash installer --version v1.2.4 > failure.log 2>&1; then exit 1; fi
    grep -q 'does not match' failure.log
    if bash installer --version '../invalid' > failure.log 2>&1; then exit 1; fi
    grep -q 'Expected --version' failure.log
    cmp jafar-tunnel bin/jafar-tunnel
    cmp original bin/jafar-tunnel.previous
    echo corrupted >> "$format"
    if bash installer > failure.log 2>&1; then exit 1; fi
    grep -q 'checksum verification failed' failure.log
    cmp jafar-tunnel bin/jafar-tunnel
done

# Repeated installs kept the original, and rollback swaps builds without curl.
cp requests requests.before
bash installer --rollback
cmp original bin/jafar-tunnel
cmp jafar-tunnel bin/jafar-tunnel.previous
bash installer --rollback
cmp jafar-tunnel bin/jafar-tunnel
cmp original bin/jafar-tunnel.previous
cmp requests.before requests

reject_rollback() {
    if bash installer --rollback >failure.log 2>&1; then exit 1; fi
    grep -Fq "$1" failure.log
    cmp jafar-tunnel bin/jafar-tunnel
}
mv bin/jafar-tunnel.previous.sha256 record
reject_rollback 'No previous manager'
printf 'garbage\n' > bin/jafar-tunnel.previous.sha256
reject_rollback 'Invalid previous manager'
cat record record > bin/jafar-tunnel.previous.sha256
reject_rollback 'Invalid previous manager'
mv record bin/jafar-tunnel.previous.sha256
echo corrupted >>bin/jafar-tunnel.previous
reject_rollback 'checksum verification failed'
mv bin/jafar-tunnel.previous corrupt
ln -s ../original bin/jafar-tunnel.previous
reject_rollback 'regular file'
unlink bin/jafar-tunnel.previous
cp original bin/jafar-tunnel.previous
(
    exec 8< bin
    flock -n 8
    reject_rollback 'in progress'
)

# A failed final rename must preserve both versions and the checksum.
export REAL_MV="$(command -v mv)"
cat > "$work/mv" <<'MOCK'
#!/bin/bash
if [[ "${!#}" == "$FIXTURE/bin/jafar-tunnel" ]]; then exit 1; fi
exec "$REAL_MV" "$@"
MOCK
chmod +x "$work/mv"
reject_rollback 'Existing installation preserved'
cmp original bin/jafar-tunnel.previous
(cd bin && sha256sum -c jafar-tunnel.previous.sha256)
if compgen -G 'bin/.jafar-install.*' >/dev/null; then exit 1; fi
cmp requests.before requests
