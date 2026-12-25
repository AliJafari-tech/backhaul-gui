# ساخت، نصب و انتشار · Builds and releases

[فارسی](../README.md) · [English](../README_EN.md) · [Changelog](../CHANGELOG.md)

<div dir="rtl">

## نصب نسخهٔ مشخص

برای نصب همان نسخه روی چند سرور، تگ را هم در آدرس نصب‌کننده و هم در گزینهٔ `--version` مشخص کنید. در مثال زیر نسخهٔ مدیر `v0.7.0` است. این کار هستهٔ Backhaul یا تنظیمات تونل‌ها را تغییر نمی‌دهد.

</div>

```bash
tag=v0.7.0
curl -fsSL "https://raw.githubusercontent.com/AliJafari-tech/backhaul-gui/$tag/quick-install.sh" -o quick-install.sh
sudo bash quick-install.sh --version "$tag"
jafar-tunnel --version
```

<div dir="rtl">

## دریافت و بررسی دستی

برای نصب دستی Linux x86_64، فایل اجرایی و فایل SHA-256 همان نسخه را دریافت کنید. فقط اگر بررسی موفق بود، نصب را ادامه دهید.

</div>

```bash
tag=v0.7.0
asset="jafar-tunnel-$tag-linux-x86_64"
base="https://github.com/AliJafari-tech/backhaul-gui/releases/download/$tag"
curl -fLO "$base/$asset" &&
curl -fLO "$base/$asset.sha256" &&
sha256sum -c "$asset.sha256" &&
sudo install -m 755 "$asset" /usr/local/bin/jafar-tunnel
```

<div dir="rtl">

<a id="build-main"></a>

## ساخت از سورس

اسکریپت ساخت را با کاربر عادی اجرا کنید. در صورت نبود Rust، اسکریپت از Rustup برای نصب ابزارهای کاربر فعلی استفاده می‌کند. ساخت از مخزن فایل اجرایی را در `target/release/jafar-tunnel` قرار می‌دهد.

</div>

```bash
git clone https://github.com/AliJafari-tech/backhaul-gui.git
cd backhaul-gui
./quick-build.sh
./target/release/jafar-tunnel --version
./target/release/jafar-tunnel --help --json
sudo ./quick-install.sh --local target/release/jafar-tunnel
```

### English installation notes

Use the tagged installer above to pin a manager release. Without `--version`, it fetches the latest stable manager. The checksum is published alongside its asset. The installer preserves an existing manager as `/usr/local/bin/jafar-tunnel.previous`. Install only trusted files with `--local`.

To build the current main branch from outside a checkout, run the following command as a regular user. It saves the result as `./jafar-tunnel` in the current directory.

```bash
curl -fsSL https://raw.githubusercontent.com/AliJafari-tech/backhaul-gui/main/quick-build.sh | bash
```

### Manager rollback

<div dir="rtl">

نصب‌کنندهٔ شاخهٔ `main` هنگام جایگزینی مدیر، نسخهٔ قبلی و مقدار SHA-256 آن را نگه می‌دارد. پس از یک ارتقا، با همان اسکریپت ذخیره‌شده می‌توانید بدون اینترنت به نسخهٔ قبلی برگردید. اجرای دوباره، دو نسخه را دوباره جابه‌جا می‌کند. نصب مجدد فایل یکسان نسخهٔ پشتیبان را حفظ می‌کند.

اگر پشتیبان یا فایل بررسی آن موجود نیست، از روش نصب نسخهٔ مشخص استفاده کنید. اسکریپت قدیمی تگ `v0.7.0` این گزینه را ندارد. برای بازگرداندن هستهٔ مشترک از منوی **Update → Roll back core** استفاده کنید.

</div>

```bash
sudo bash quick-install.sh --rollback
jafar-tunnel --version
```

Use a saved copy of the installer from `main` for both the upgrade and rollback. The tagged v0.7.0 script predates this option. After a distinct upgrade, the installer keeps the outgoing executable as `/usr/local/bin/jafar-tunnel.previous` with a sibling `.sha256` file. Reinstalling identical bytes preserves that pair.

Rollback checks the staged backup against the local checksum before replacing the manager. It makes no network requests and leaves the Backhaul binary, configs and services alone. Running it again swaps the builds back when both are present. If the backup or checksum is missing or damaged, install a trusted pinned release instead. The local checksum detects accidental damage and cannot authenticate a file if both it and its checksum were replaced.

### Maintainer checklist

1. Set the manager version in `Cargo.toml`, refresh `Cargo.lock`, and update the changelog, version index and bilingual guides. Use a new version for every public release.
2. Run the checks below. Commit the intended files and run `./release.sh` from the Git checkout. It tests and builds an archive of HEAD and refuses to replace an existing source snapshot.
3. Verify the SHA-256 files in `release/vX.Y.Z/` and inspect the source snapshot in `versions/vX.Y.Z/source/`. Keep generated outputs out of commits.
4. Push the tested commit to `main` and check Rust CI. Create a matching annotated tag on that commit. The tag workflow verifies the version, reruns tests and publishes the standalone Linux x86_64 manager and checksum.
5. For the optional three-file archive, download and verify that standalone release binary. Run `scripts/package-linux.sh 0.7.0 x86_64 PATH_TO_VERIFIED_BINARY OUTPUT_DIR` with the actual version. Attach the archive, its checksum and the source package with its checksum. Verify the published downloads and test the installer in isolation.

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
bash tests/installer.sh
```

| File | Purpose |
| --- | --- |
| `jafar-tunnel-vX.Y.Z-linux-x86_64` | Standalone Linux manager |
| `jafar-tunnel-vX.Y.Z-linux-x86_64.tar.gz` | Manager with VERSION and README.txt |
| `jafar-tunnel-vX.Y.Z-source.tar.gz` | Source tree for the tagged commit |
| `*.sha256` | Checksum for the file with the same base name |

The local packaging script also supports a native Linux aarch64 build. Published manager binaries currently target x86_64. The manager and the Backhaul core have independent versions.
