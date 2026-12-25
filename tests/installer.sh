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
    cmp jafar-tunnel bin/jafar-tunnel.previous
    echo corrupted >> "$format"
    if bash installer > failure.log 2>&1; then exit 1; fi
    grep -q 'checksum verification failed' failure.log
    cmp jafar-tunnel bin/jafar-tunnel
done
