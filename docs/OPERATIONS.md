# راهنمای مدیریت · Operations

[فارسی](../README.md) · [English](../README_EN.md) · [Releases](RELEASING.md)

| کار · Task | راهنما · Guide |
| --- | --- |
| راه‌اندازی · Setup | [Ports](#server-port-selection) · [Forwarding](#forwarding-rules) · [Export link](#export-a-kharej-link) · [Import link](#inspect-and-import-a-link-file) |
| مدیریت · Manage | [Commands](#command-discovery) · [Bash](#bash-completion) · [Search](#find-a-tunnel) · [Service actions](#verified-service-actions) |
| پایش · Monitor | [Live status](#live-status) · [Journal](#journal-filters) · [Running core](#running-core) · [Core rollback checks](#offline-core-status) |
| عیب‌یابی · Diagnose | [Config](#configuration-checks) · [Peers](#offline-peer-checks) · [Port conflicts](#managed-port-conflicts) · [Services](#service-diagnostics) |
| پشتیبان · Backup | [Snapshots](#snapshot-automation) · [All tunnels](#portable-configuration-backups) · [Verify](#verify-a-portable-backup) |
| بازیابی · Recover | [Preview](#json-previews) · [Apply TOML](#apply-a-local-configuration) · [Restore](#restore-one-tunnel-from-an-archive) · [Recreate](#recreate-a-missing-tunnel) |

<div dir="rtl">

## تنظیم آدرس و انتقال

با `jafar-tunnel addresses --json` آدرس‌های محلی را از iproute2 ببینید. ساخت تونل ایران و دستور `addresses --public` برای پیدا کردن IPv4 عمومی با ipify و در صورت شکست با icanhazip تماس می‌گیرند. برای ورود دستی و جلوگیری از این درخواست‌ها، برنامه را با `sudo env JFR_NO_PUBLIC_IP=1 jafar-tunnel` اجرا کنید.

نشانی شنود را سرور ایران استفاده می‌کند. نشانی عمومی را کلاینت خارج استفاده می‌کند. اگر این دو متفاوت‌اند، دسترسی به پورت و نگاشت NAT را بررسی کنید. برای IPv6 همراه پورت از قالب `[2001:db8::1]:31460` استفاده کنید.

چهار تنظیم آمادهٔ `eco`، `fast`، `aggressive` و `ultraspeed` در دسترس‌اند. تنظیم‌های سریع‌تر ممکن است حافظه و سوکت بیشتری مصرف کنند. برای شروع، وضعیت حافظه را قبل و بعد از تغییر مقایسه کنید.

## راه‌اندازی آفلاین خارج

بستهٔ کلاینت را از مسیر زیر در سرور ایران، از یک کانال خصوصی به سرور خارج منتقل کنید. مثال برای تونل `iran-edge` است. پیش از نصب، هسته را از منوی Update نصب کنید. فایل را در پوشه‌ای خصوصی باز کنید.

</div>

```bash
umask 077
mkdir kharej-client
tar -xzf iran-edge-client.tar.gz -C kharej-client
cd kharej-client
sudo ./install.sh
sudo jafar-tunnel doctor iran-edge
```

<div dir="rtl">

## عیب‌یابی

**روی شاخهٔ اصلی پس از ۰٫۷٫۰** — اگر `doctor` پیام انتظار برای راه‌اندازی مجدد خودکار نشان داد، نتیجهٔ آخرین اجرای سرویس را در `service.result` و وضعیت دقیق را در `service.sub_state` ببینید. برای نمونه اگر نتیجه `exit-code` است، قبل از راه‌اندازی دوباره، با `sudo jafar-tunnel logs iran-edge --boot -n 80` خطای هسته را پیدا کنید. نام تونل خودتان را جایگزین کنید.

| نشانه | بررسی |
| --- | --- |
| سرویس فعال است ولی داده عبور نمی‌کند | انتقال، توکن، آدرس و پورت هر دو سمت و قانون‌های انتقال را تطبیق دهید. |
| تعداد ری‌استارت‌ها بالا می‌رود | لاگ سرویس، پورت اشغال‌شده و مسیر گواهی و کلید TLS را بررسی کنید. |
| بازیابی در دسترس نیست | برای تنظیمات، نقش تونل و شناسهٔ پشتیبان را بررسی کنید. برای هسته، فایل `version.previous` لازم است. |
| آدرس عمومی تشخیص داده نمی‌شود | IPv4، IPv6 یا دامنهٔ قابل دسترس را دستی وارد کنید. |

</div>

## Files and services

| Purpose | Location |
| --- | --- |
| Manager and previous manager | `/usr/local/bin/jafar-tunnel` and `/usr/local/bin/jafar-tunnel.previous` |
| Manager rollback checksum (installer from main) | `/usr/local/bin/jafar-tunnel.previous.sha256` · [offline rollback](RELEASING.md#manager-rollback) |
| Shared core | `/opt/jafar-tunnel/bin/jafar-tunnel` |
| Tunnel configuration | `/opt/jafar-tunnel/configs/iran-edge.toml` |
| Service | `jafar-tunnel-iran-edge.service` |
| Private client bundle | `/opt/jafar-tunnel/bundles/iran-edge-client.tar.gz` |
| Private backups | `/opt/jafar-tunnel/data/tunnels/iran-edge/backups/` |
| Core version and rollback metadata | `/opt/jafar-tunnel/version` and `/opt/jafar-tunnel/version.previous` |

### Working with a live tunnel

Use `start`, `stop` and `restart` to change the current service. Use `enable` and `disable` to change startup at boot. Run `sudo jafar-tunnel logs iran-edge -n 100 -f` to follow the journal. Press Ctrl+C to leave the log viewer.

The default core repository is [Musixal/Backhaul](https://github.com/Musixal/Backhaul). **Update → Change repository** accepts a public GitHub URL or `OWNER/REPOSITORY`. The manager checks for compatible release assets before saving the setting. Use only a source you trust.

**Backups** lists config snapshots newest first. The JSON `id` is a string to preserve precision. `current` means the file matches the current config byte for byte. `compatible` means the snapshot passed local validation and matches the current role. Check peer settings before restoring. Old setup links and offline bundles contain the credentials and endpoint from creation time.

For an offline Kharej install, transfer the private client bundle listed above and follow the shell commands on this page. Install the shared core first. The bundle contains the original client config and a systemd installer.

### Export a Kharej link

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — برای بازیابی لینک گم‌شده یا ساخت لینک پس از تغییر توکن، روی سرور ایران در **Manage Tunnels** تونل را انتخاب کنید و گزینهٔ **۱۲** را بزنید. نشانی و پورتی را بنویسید که سرور خارج به آن دسترسی دارد. اگر از NAT استفاده می‌کنید، این پورت ممکن است با پورت شنود فرق کند. سپس تنظیم آمادهٔ کلاینت و مسیر کامل یک فایل جدید در پوشهٔ خصوصی را وارد کنید.

دستور زیر همین کار را انجام می‌دهد. نام تونل و آدرس نمونه را جایگزین کنید. فایل حاوی توکن است و رمزگذاری نشده. آن را از مسیر امن منتقل کنید و محتوایش را در **Create Kharej** وارد کنید. ساخت لینک توکن قبلی را باطل نمی‌کند و تنظیمات کلاینت‌های موجود را تغییر نمی‌دهد.

</div>

```bash
sudo jafar-tunnel export-link iran-edge iran.example.org:31460 fast /root/iran-edge.link
```

**On main after v0.7.0.** Run on the Iran server or choose **Manage Tunnels → server → 12**. Replace the sample name and endpoint with the address reachable from Kharej, including the external port. Use `[2001:db8::1]:31460` for IPv6. Choose `eco`, `fast`, `aggressive` or `ultraspeed` for the client. Check custom settings separately.

The command reads the server TOML on disk, including its explicit token and transport. It creates a new file with mode `0600` in an existing private directory. Use an absolute path. Existing files are never replaced. Export leaves services, clients and offline bundles unchanged and does not revoke earlier links.

Transfer the file privately. Paste its contents into **Create Kharej** on the second host. The link contains a recoverable token. Keep it out of shell history, screenshots and logs.

### Inspect and import a link file

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — روی سرور خارج، فایل لینک را در پوشه‌ای خصوصی با دسترسی `0600` نگه دارید. دستور زیر نام تونل، مقصد، نوع انتقال و تنظیم آمادهٔ کلاینت را بررسی می‌کند. توکن نمایش داده نمی‌شود. نتیجهٔ موفق به معنی تأیید هویت فرستنده یا برقراری اتصال نیست.

در **Create Kharej** عدد **۳** و سپس مسیر فایل را وارد کنید. پیش از تأیید نصب، نام تونل و مقصد را با اطلاعات سرور ایران تطبیق دهید. فایل پس از نصب باقی می‌ماند.

</div>

```bash
sudo jafar-tunnel inspect-link /root/iran-edge.link --json
```

**On main after v0.7.0.** Supply the file path only. Inspection requires read access and works offline without systemd or the core. It accepts a single UTF-8 link, including wrapped output, up to 64 KiB with a maximum encoded payload of 16,384 characters. The file must be regular, with no group or other permissions. Symlinks are rejected.

Success returns `valid`, `version`, `name`, `endpoint`, `transport` and `preset`. Invalid input returns `valid: false`, an error and exit code 1. Omit `--json` for text. Inspection checks the format only. Verify the source and endpoint before installing.

To install, run `sudo jafar-tunnel`, select **Create Kharej → 3. Private link file**, enter the path and review the confirmation. The original file stays in place. Keep it private.

### Portable configuration backups

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — برای ذخیرهٔ همهٔ تنظیمات فعلی، مسیر کامل یک فایل جدید با پسوند `.tar.gz` را در یک پوشهٔ خصوصی وارد کنید. دستور دوم فقط فهرست فایل‌ها را نشان می‌دهد. فایل پشتیبان شامل توکن‌هاست و رمزگذاری نشده است. هنگام جابه‌جایی از مسیر امن استفاده کنید.

در خروجی JSON، مقدار `count` تعداد فایل‌ها و `invalid` نام تونل‌هایی است که تنظیماتشان اعتبارسنجی نشده یا خطا دارد. این فایل‌ها برای بازیابی در آرشیو می‌مانند. هسته، سرویس‌های systemd، پشتیبان‌های قدیمی و فایل‌های جداگانهٔ گواهی و کلید TLS را باید جداگانه نگه دارید.

</div>

```bash
sudo jafar-tunnel backup-all /root/tunnels.tar.gz --json
sudo tar -tzf /root/tunnels.tar.gz
```

**On main after v0.7.0.** Choose a new absolute path in an existing private directory. The archive and its entries have mode `0600`. It includes the current `configs/NAME.toml` files and a `manifest.json` with format version, manager version, creation time, file sizes, validation flags and individual SHA-256 digests. The digests help detect accidental damage. Protect the unencrypted archive like a credential.

The command does not query systemd or restart tunnels. It excludes executables, unit files, client bundles, older snapshots and external TLS files. A successful JSON receipt includes `count`, `created_unix` and `invalid`. Invalid TOML is preserved byte for byte. Empty inventories, unreadable files, unexpected TOML names, symlinks or an existing destination prevent publication.

For recovery, [preview one tunnel directly from the archive](#restore-one-tunnel-from-an-archive). For a missing service, use [import-archive](#recreate-a-missing-tunnel).

### Verify a portable backup

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — پس از انتقال پشتیبان، دستور زیر را اجرا کنید. برنامه بدون استخراج فایل‌ها، ساختار آرشیو، اندازه و SHA-256 هر فایل را با فهرست داخلی تطبیق می‌دهد و تنظیمات را با نسخهٔ فعلی مدیر دوباره بررسی می‌کند.

اگر `verified` برابر `true` است ولی فهرست `invalid` خالی نیست، خود آرشیو سالم است ولی برخی تنظیمات نیاز به اصلاح دارند. بررسی موفق اصالت فرستنده را تأیید نمی‌کند. فقط از پشتیبان مورد اعتماد استفاده کنید.

</div>

```bash
sudo jafar-tunnel verify-backup /root/tunnels.tar.gz --json
```

**On main after v0.7.0.** Use a regular file created by `backup-all`. Read access suffices. The check runs offline, writes no files and does not contact systemd. Omit `--json` for text. Both commands support up to 10,000 configurations, 16 MiB per file and 256 MiB of configuration data in total.

| Exit | Result |
| --- | --- |
| 0 | Integrity checks passed and all configs passed current validation. |
| 1 | Verification failed. Check the error and obtain a fresh copy before recovery. |
| 2 | Integrity checks passed. Review the tunnel names in `invalid` before applying any settings. |

The manager checks the gzip trailer, expected archive members, private file modes, byte counts and per-file SHA-256 values. A matching manifest cannot authenticate an archive because anyone who can replace the archive can also replace its manifest.

### Restore one tunnel from an archive

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — یک تونل موجود را در **Manage Tunnels** انتخاب کنید، به **Backups → 4. Restore from archive** بروید و مسیر آرشیو مورد اعتماد را وارد کنید. مدیر ابتدا سلامت تمام آرشیو را بررسی می‌کند. نام و نقش تنظیمات انتخابی باید با تونل فعلی یکی باشد. تنظیمات تونل‌های دیگر روی دیسک استخراج نمی‌شوند.

دستور اول فقط پیش‌نمایش می‌دهد. دستور دوم پس از تأیید، از تنظیمات فعلی نسخه می‌گیرد و تنظیمات همان تونل را جایگزین می‌کند. سرویس فعال دوباره راه‌اندازی می‌شود و ممکن است ارتباط کوتاهی قطع شود. اگر راه‌اندازی شکست بخورد، مدیر فایل قبلی را برمی‌گرداند و دوباره تلاش می‌کند.

</div>

```bash
sudo jafar-tunnel restore-archive iran-edge /root/tunnels.tar.gz --dry-run --json
sudo jafar-tunnel restore-archive iran-edge /root/tunnels.tar.gz
```

**On main after v0.7.0.** Use a trusted `backup-all` archive. The manager reads it once per command, checks every member and retains only the selected TOML for review. A checksum failure anywhere blocks recovery. An unrelated configuration that was already invalid at backup time can remain in an intact archive. The selected configuration must pass validation and match the existing tunnel name and role.

Preview mode does not contact systemd or write files. Omit `--json` for text. Actual replacement requires confirmation and saves the previous configuration as a private snapshot. An active tunnel restarts with recovery on startup failure. Inactive tunnels remain stopped. Identical configurations cause no changes. The command leaves the archive and other tunnels untouched and does not recreate deleted services.

### Recreate a missing tunnel

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — برای انتقال یک تونل به میزبان جدید یا بازسازی تونل حذف‌شده، نام دقیق آن را از خروجی `verify-backup` بردارید. دستور دوم فقط پیش‌نمایش می‌دهد. دستور سوم پس از وارد کردن نام دقیق، تنظیمات را بازیابی و فایل سرویس جدید را ایجاد می‌کند. اگر تنظیمات، سرویس یا بستهٔ کلاینت با همان نام وجود داشته باشد، وارد کردن متوقف می‌شود.

سرویس پس از وارد کردن متوقف است و هنگام بوت اجرا نمی‌شود. ابتدا هسته، پورت‌ها، نشانی‌ها، توکن دو سمت و فایل‌های TLS را بررسی کنید. گزارش غیرفعال بودن سرویس در این مرحله طبیعی است.

</div>

```bash
sudo jafar-tunnel verify-backup /root/tunnels.tar.gz --json
sudo jafar-tunnel import-archive iran-edge /root/tunnels.tar.gz --dry-run --json
sudo jafar-tunnel import-archive iran-edge /root/tunnels.tar.gz
sudo jafar-tunnel doctor iran-edge
```

**On main after v0.7.0.** Choose an exact name from `names` in the verification report. Use only a trusted archive. A new tunnel needs a valid configuration with an explicit nonempty token. The preview checks the archive and local paths without writing files or querying systemd. The actual import requires typing the name and checks that systemd has no existing unit before proceeding.

The manager writes the private TOML and generates its own unit file. It reloads systemd and verifies that the new service is **inactive and disabled**. It does not import executable files, client bundles or external TLS files. A failed reload or status check triggers cleanup of the newly created files.

Doctor will report an inactive service at this point. Check local addresses, port conflicts, the shared core, TLS paths and peer settings. When ready, use `sudo jafar-tunnel start iran-edge` and optionally `sudo jafar-tunnel enable iran-edge`. For an existing tunnel, use [restore-archive](#restore-one-tunnel-from-an-archive).

### Apply a local configuration

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — برای جایگزینی تنظیمات یک تونل موجود، از منوی **Manage Tunnels → Backups → 3. Apply local TOML** یا دستورهای زیر استفاده کنید. فایل پیشنهادی باید هم‌نقش با تونل باشد. فقط فایل مورد اعتماد را انتخاب کنید. کل فایل، از جمله تنظیماتی که در پیش‌نمایش مخفی‌اند، جایگزین می‌شود.

دستور اول فقط تفاوت‌ها را نشان می‌دهد. دستور دوم پس از تأیید، از فایل فعلی نسخهٔ پشتیبان می‌گیرد و اگر سرویس فعال باشد، آن را دوباره راه‌اندازی می‌کند. این کار ممکن است ارتباط را موقتاً قطع کند. اگر راه‌اندازی شکست بخورد، مدیر تنظیمات قبلی را برمی‌گرداند و دوباره تلاش می‌کند.

</div>

```bash
sudo jafar-tunnel apply iran-edge /root/server.toml --dry-run --json
sudo jafar-tunnel apply iran-edge /root/server.toml
```

**On main after v0.7.0.** Use a trusted, complete TOML for an existing tunnel of the same role. The manager rejects symlinks, non-regular files and files writable by group or others. Keep the candidate private, preferably mode `0600`. Review the original file yourself because the preview hides credentials, paths and custom values.

The first command validates and compares without writing files or contacting systemd. Omit `--json` for text. The second asks for confirmation and applies the exact bytes reviewed in that invocation. If the managed file changed during review, the manager stops. Identical files cause no backup or restart.

After confirmation the manager saves a snapshot and atomically installs the replacement with mode `0600`. An active service restarts and may briefly interrupt traffic. If startup fails, the manager restores the prior file and retries the service. Inactive tunnels stay inactive. Verify both peers after any endpoint, transport or token changes.

### JSON previews

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — برای چهار دستور زیر، نام تونل و ورودی را قبل از `--dry-run --json` بنویسید. در صورت موفقیت، `ok` برابر `true` است. پیش از هر تغییر، هشدارها را هم بخوانید. اگر پیش‌نمایش شکست بخورد، برنامه با کد ۱ خارج می‌شود و دلیل خطا را در فیلد `error` می‌گذارد. برای فایلی که نامش با خط تیره شروع می‌شود، از مسیر نسبی مانند `./-server.toml` استفاده کنید.

</div>

```bash
sudo jafar-tunnel apply iran-edge server.toml --dry-run --json
sudo jafar-tunnel restore iran-edge BACKUP_ID --dry-run --json
sudo jafar-tunnel restore-archive iran-edge /root/tunnels.tar.gz --dry-run --json
sudo jafar-tunnel import-archive new-edge /root/tunnels.tar.gz --dry-run --json
```

**On main after v0.7.0.** Each command prints one JSON object to stdout. Capture stdout separately from stderr, including on failure. Use an existing tunnel for the first three commands. For import, choose a name present in the archive and absent locally. Prefix filenames beginning with a dash with `./`.

| Exit | Result | What to check |
| --- | --- | --- |
| 0 | `ok: true` | Read `warnings` and review the plan. No changes were made. |
| 1 | `ok: false` | Read `error`. For example, an unknown snapshot returns `{"ok":false,"error":"Unknown configuration backup ID"}`. |

### Snapshot automation

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — دستور اول یک پشتیبان خصوصی می‌سازد و شناسهٔ دقیق همان فایل را برمی‌گرداند. شناسه را به‌صورت رشته نگه دارید. برای بررسی تفاوت‌ها بعد از ویرایش، به‌جای `BACKUP_ID` همان شناسه را وارد کنید. دستور دوم فایل‌ها و سرویس را تغییر نمی‌دهد. اگر `changed` برابر `false` باشد، فایل فعلی و نسخهٔ ذخیره‌شده یکسان‌اند.

</div>

```bash
sudo jafar-tunnel backup iran-edge --json
sudo jafar-tunnel restore iran-edge BACKUP_ID --dry-run --json
```

**On main after v0.7.0.** The first command saves a private snapshot and returns `name`, a string `id` and `created_unix` in seconds. Use that exact ID in place of `BACKUP_ID` to compare against the live config later. A concurrent manager update can block snapshot creation. Retry when it finishes.

The preview reports the target role, transport, endpoint, warnings and redacted changes. `changed` compares file bytes, so formatting alone counts. Identical files return `changed: false` and an empty `changes` array. The preview does not contact systemd or write files. An invalid ID or incompatible backup returns exit code 1 with an error on stderr. Actual restoration still requires interactive confirmation.

### Running core

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — پس از ارتقا یا بازگشت هسته، دستور `sudo jafar-tunnel status` را اجرا کنید. در ستون `CORE`، مقدار `current` یعنی سرویس از فایل نصب‌شده استفاده می‌کند. مقدار `replaced` یعنی سرویس هنوز فایل قبلی را اجرا می‌کند. ابتدا سازگاری تنظیمات را بررسی کنید و در زمان مناسب فقط همان تونل را دوباره راه‌اندازی کنید. این کار ممکن است ارتباط را قطع کند.

اگر `different` دیدید، مسیر اجرای سرویس را در فایل systemd بررسی کنید. خط تیره یعنی اطلاعات کافی در دسترس نیست.

</div>

**On main after v0.7.0.** Run `sudo jafar-tunnel status` to see which active services still use a replaced executable. For scripts, read `tunnels[].running_core` and `tunnels[].service.main_pid` from `status --json`. A missing service has no PID.

| CORE | JSON | Meaning |
| --- | --- | --- |
| current | `current` | Linux reports the same device and inode for the running executable and installed core. |
| replaced | `replaced` | The process still holds a deleted executable at the managed path. Review compatibility and schedule a restart. |
| different | `different` | The process uses another executable. Review the unit and update history. |
| - | `unknown` | The unit is inactive, the PID is missing or the executable cannot be inspected. |

Doctor flags `replaced` and `different` as findings. The check compares file identity at inspection time. It cannot determine the running version number. After a planned restart, run `sudo jafar-tunnel doctor iran-edge` again, substituting your tunnel name.

### Offline core status

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — برای بررسی فایل هستهٔ Backhaul روی دیسک و امکان بازگشت به نسخهٔ قبلی، دستور زیر را اجرا کنید. بررسی به اینترنت نیاز ندارد و سرویس‌ها را تغییر نمی‌دهد. برای خواندن اطلاعات خصوصی پشتیبان از دسترسی ریشه استفاده کنید.

اگر اولین نصب است، مقدار `rollback_ready` برابر `false` طبیعی است. اگر پشتیبان وجود دارد ولی تأیید نمی‌شود، علت را در `issues` بخوانید. مقدار `sha256` از فایل فعلی روی دیسک محاسبه می‌شود. سرویس‌هایی که پیش از ارتقا اجرا شده‌اند ممکن است هنوز از نسخهٔ قدیمی استفاده کنند.

</div>

```bash
sudo jafar-tunnel core-status --json
```

**On main after v0.7.0.** Omit `--json` for text. This command checks the shared Backhaul core on disk without executing it, contacting GitHub or restarting tunnels. It reads recorded release and repository information, checks file permissions and the ELF architecture, and computes the installed file’s SHA-256. The digest is a local measurement. It does not authenticate the installed binary or identify the version loaded by running services.

`rollback_ready` is true when the previous core has valid metadata, a compatible ELF header and a matching local checksum. With no backup, a healthy first installation returns 0. Missing or damaged files, unreadable backup metadata and other findings return 2. A lock conflict returns 1. Use **Update → Roll back core** to review and confirm a restore. Manager rollback is a [separate installer operation](RELEASING.md#manager-rollback).

### Offline peer checks

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — اگر دو سرویس فعال‌اند ولی ارتباط برقرار نمی‌شود، تنظیمات ایران و خارج را با دستور اول مقایسه کنید. اگر فقط فایل لینک را دارید، دستور دوم تنظیماتی را که از لینک ساخته می‌شوند با فایل فعلی ایران تطبیق می‌دهد. هر دو فایل باید روی همان دستگاه و در مسیر خصوصی باشند. برای بررسی لینک لازم نیست فایل سرور را به خارج بفرستید.

نبود توکن صریح، ناهماهنگی توکن، نوع انتقال یا نسخهٔ مؤثر `mux_version` در انتقال‌های مالتی‌پلکس خطا محسوب می‌شود. اختلاف پورت فقط هشدار می‌دهد چون ممکن است پورت بیرونی با پورت شنود فرق کند. دستورها فایل یا سرویس را تغییر نمی‌دهند.

</div>

```bash
jafar-tunnel check-pair server.toml client.toml
sudo jafar-tunnel check-pair /opt/jafar-tunnel/configs/iran-edge.toml --link /root/iran-edge.link --json
```

**On main after v0.7.0.** Supply the server TOML first. Compare it with a local client TOML or use `--link` to check the client settings the wizard would generate. The latter is useful after a server edit or restore. Keep both inputs private. The report omits token values, endpoints and raw file contents.

Checks cover the role and validity of each configuration, exact agreement of explicit nonempty tokens, matching transports and effective mux versions for TCPMUX, WSMUX and WSSMUX. A port difference triggers a warning because an external mapping can be intentional. The command does not test reachability, DNS, TLS handshakes or forwarding destinations.

Use `--json` with either form. Exit code `0` means no issues, possibly with warnings. Code `2` means invalid TOML settings or a peer mismatch. Both return `ok`, `issues` and `warnings`. Code `1` indicates a command error such as an unreadable file or invalid setup link.

### Verified service actions

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — منو و خط فرمان پیش از اجرای `start`، `restart` و `enable` تنظیمات را بررسی می‌کنند. اگر فایل خراب است، از خط فرمان می‌توانید سرویس را با `stop` متوقف و اجرای آن در بوت را با `disable` غیرفعال کنید.

دستور زیر واقعاً سرویس را دوباره راه‌اندازی می‌کند و ممکن است ارتباط کوتاهی قطع شود. اگر نتیجه تأیید نشد، قبل از تکرار دستور وضعیت تونل و لاگ را بررسی کنید. ممکن است systemd دستور را اجرا کرده باشد.

</div>

```bash
sudo jafar-tunnel restart iran-edge --json
```

**On main after v0.7.0.** The example restarts the service and can interrupt traffic. All five service commands accept `--json`. A verified result includes `ok: true`, `name`, `action` and the observed `service` state. On failure the command exits with code 1 and returns `ok: false`, `action` and `error`.

| Action | Check after systemctl returns |
| --- | --- |
| `start`, `restart` | After one second the unit is loaded, active and running when the substate is available. |
| `stop` | The unit is inactive. |
| `enable`, `disable` | Persistent boot state is enabled or disabled, independently of current activity. |

A failed check can mean the command ran but the resulting state could not be confirmed. Inspect `sudo jafar-tunnel status iran-edge` and recent logs before retrying. These checks cover local systemd state only. They do not verify traffic through the tunnel.

### Find a tunnel

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — در منوی **Manage Tunnels** برای جست‌وجوی بخشی از نام، مثلاً `/edge` را وارد کنید. با `!` فقط تونل‌هایی را ببینید که Doctor برایشان مشکلی گزارش کرده است. این دو فیلتر هم‌زمان کار می‌کنند. با `*` هر دو را پاک کنید. در فهرست‌های بیش از ده مورد، `n` صفحهٔ بعد و `p` صفحهٔ قبل را نشان می‌دهد. بعد از هر ورودی Enter بزنید.

شمارهٔ کنار نام تونل را در همان صفحه انتخاب کنید. آمار کلی و Doctor همیشه همهٔ تونل‌ها را پوشش می‌دهند. برای دریافت وضعیت تازه، Refresh را انتخاب کنید و شماره‌ها را دوباره بررسی کنید.

</div>

**On main after v0.7.0.** Open **Manage Tunnels**, type a shortcut and press Enter.

| Input | Effect |
| --- | --- |
| `/edge` | Find names containing `edge`, ignoring case. Use `/` alone to remove the name filter. |
| `!` | Toggle tunnels with Doctor findings only. Combine with a name search to narrow results. |
| `*` | Clear both filters and return to page one. |
| `n` or `p` | Move forward or back ten results. |

Choose a number shown on the current page. Searching and paging reuse the same inventory and keep its original numbers. **Doctor** and totals cover all tunnels. **Refresh** reloads service state and retains your filters. Check numbers again after a reload if tunnels were added or deleted.

### Command discovery

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — برای بررسی پشتیبانی یک دستور در اسکریپت، نام آن را در `commands` جست‌وجو کنید. شمارهٔ نسخهٔ مدیر به‌تنهایی مشخص نمی‌کند که کدام تغییرات شاخهٔ اصلی در فایل اجرایی وجود دارد. این دستور به دسترسی ریشه، سرویس فعال یا اینترنت نیاز ندارد.

</div>

```bash
jafar-tunnel --help --json
```

**On main after v0.7.0.** The offline catalog contains `schema` (currently 1), `manager`, the manager package `version` and a `commands` object keyed by command name. The version belongs to the manager, independently of the Backhaul core. Use key presence for feature detection. The `usage`, `summary` and `details` fields are display text.

For example, with Python 3 installed, check for `watch` without starting a monitor. This exits with status 1 if the manager cannot return a catalog or the command is missing. On the v0.7.0 release, use plain `--help` to inspect commands manually.

```bash
catalog=$(jafar-tunnel --help --json) &&
  printf '%s\n' "$catalog" | python3 -c 'import json,sys; sys.exit("watch" not in json.load(sys.stdin)["commands"])'
```

### Bash completion

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — با دو دستور اول، راهنمای هر فرمان را بدون اجرای آن ببینید. دستور سوم تکمیل خودکار را فقط در نشست فعلی Bash فعال می‌کند. سپس `jafar-tunnel log` را بنویسید و Tab بزنید. نام تونل‌ها فقط وقتی پیشنهاد می‌شود که کاربر فعلی بتواند پوشهٔ تنظیمات را فهرست کند. نیازی به تغییر مجوز پوشه نیست.

</div>

```bash
jafar-tunnel help logs
jafar-tunnel restore-archive --help
source <(jafar-tunnel completion bash)
```

**On main after v0.7.0.** Use `--help` for the grouped command list or append `-h` to a command for details. Help runs without reading a configuration or contacting systemd.

The last line enables completion in this Bash session only. Type `jafar-tunnel log` and press Tab. Completion suggests commands, options, paths and tunnel names visible to your shell. It reads filenames without opening configs or invoking sudo. Leave private directory permissions in place. To unload, run `complete -r jafar-tunnel`.

### Live status

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — دستور اول وضعیت همهٔ تونل‌ها را هر پنج ثانیه به‌روز می‌کند. برای توقف `Ctrl+C` را بزنید. دستور دوم شش گزارش از تونل `iran-edge` با فاصلهٔ دو ثانیه می‌گیرد و سپس خارج می‌شود. در هر گزارش، تغییر وضعیت سرویس، شناسهٔ پردازش و شمارندهٔ راه‌اندازی مجدد را نسبت به نمونهٔ قبلی می‌بینید. این دستور سرویس‌ها را تغییر نمی‌دهد.

</div>

```bash
sudo jafar-tunnel watch
sudo jafar-tunnel watch iran-edge --interval 2 --count 6 --json
```

**On main after v0.7.0.** The first sample appears immediately. Choose a delay of 1–3600 seconds between reports with `--interval` (default 5). Set `--count` to a positive number or leave it out to monitor until Ctrl+C. A terminal refreshes in place. Redirected output keeps every report.

With `--json`, each line is a separate status object with `sample`, `observed_unix` in seconds and a `changes` list. The first list is empty. Later samples report changes in activity, restart counters and available PIDs. Watching all tunnels also reports additions and removals. A named watch exits with an error if its config disappears.

Inspect `healthy` and individual tunnel issues for each sample. A completed watch can include unhealthy samples. Brief changes between samples can be missed. Use the journal for a detailed history.

### Service diagnostics

**On main after v0.7.0.** The menu, `list`, `status` and `doctor` read systemd in groups of up to 64 services. A missing service can still leave usable results for the others. If systemd is unavailable, the manager continues checking local files.

Run `sudo jafar-tunnel doctor iran-edge --json` and inspect `tunnels[0].service`. A null service means no status was available. The optional `sub_state` and `result` fields show systemd’s detailed state and last service result. For example, `auto-restart` with `exit-code` means the process exited unsuccessfully and systemd is waiting to retry. Check `sudo jafar-tunnel logs iran-edge --boot -n 80` for the cause. Replace `iran-edge` with your tunnel name.

### Managed port conflicts

<div dir="rtl">

**شاخهٔ اصلی پس از نسخهٔ ۰٫۷٫۰** — اگر یک تونل هنگام شروع با خطای اشغال پورت روبه‌رو می‌شود، از `sudo jafar-tunnel doctor iran-edge` استفاده کنید. نام تونل خودتان را جایگزین کنید. برنامه تنظیمات آن را با دیگر تونل‌های همان میزبان، حتی سرویس‌های خاموش، مقایسه می‌کند.

هنگام ویرایش یا بازیابی، مدیر پیش از تأیید، پورت‌های پیشنهادی را با تنظیمات تونل‌های دیگر مقایسه می‌کند. در خروجی `--dry-run --json` بخش `warnings` را بخوانید. هشدار مانع ذخیره نمی‌شود. اگر بررسی ناقص بود، ابتدا با `doctor` فایل‌های خوانده‌نشده یا نامعتبر را پیدا کنید.

برای نمونه، پیام `TCP port 31460: bind_addr overlaps forwarding in tunnel west` یعنی پورت شنود این تونل با یکی از قانون‌های انتقال تونل `west` تداخل دارد. پورت محلی را در یکی از دو تنظیم تغییر دهید. اگر پورت شنود سرور عوض می‌شود، نشانی کلاینت و نگاشت NAT را هم بررسی کنید. سپس دوباره عیب‌یابی را اجرا کنید.

</div>

**On main after v0.7.0.** Run `sudo jafar-tunnel doctor --json` for all tunnels or add a name before `--json` to investigate one. Doctor reports one representative conflict per affected tunnel in `issues`. Rerun after each correction. It compares valid, readable configurations on this host, even for stopped services.

The settings editor, `apply`, `restore`, `restore-archive` and `import-archive` compare proposed listeners with other managed configs before confirmation. The current tunnel’s previous bindings are excluded. Review `warnings` in a `--dry-run --json` response even on exit code 0. If another config could not be checked, run Doctor to identify it. Warnings are advisory because some tunnels may intentionally run at different times. The preview does not reserve ports.

The check includes server binds, local forwarding ranges and enabled monitoring ports on either role. UDP servers also need TCP control. TCP forwarding with `accept_udp = true` uses both protocols. Separate explicit interface addresses can share a number. Wildcard binds conservatively overlap all interfaces. Client destinations and forwarding targets are excluded. This comparison does not resolve DNS aliases or inspect unrelated processes.

### Server port selection

<div dir="rtl">

**شاخهٔ اصلی، پس از نسخهٔ ۰٫۷٫۰** — برای انتخاب پورت شنود ایران از دستورهای زیر استفاده کنید. برای همهٔ انتقال‌ها به‌جز UDP گزینهٔ `tcp` را بزنید. حالت `udp` هم‌زمان به پورت TCP برای کانال کنترل نیاز دارد. جست‌وجو از ۳۱۴۶۰ شروع می‌شود و پورت‌های شنود، پایش و بازه‌های انتقال تونل‌های متوقف‌شده را هم در نظر می‌گیرد. دستور پورت را رزرو نمی‌کند. هنگام ساخت تونل، برنامه پیش از نوشتن فایل‌ها دوباره پورت را بررسی می‌کند.

</div>

```bash
sudo jafar-tunnel suggest-port tcp
sudo jafar-tunnel suggest-port udp --json
```

**On main after v0.7.0.** Use `tcp` for all non-UDP transports. Plain output is a number. JSON includes `protocol` and numeric `port`. If no candidate remains in 31460–65535, the command exits with code 1. The wizard still accepts a lower port manually.

Selection checks Linux listener tables and readable managed configurations across all interfaces. It skips malformed TOML and symbolic links. Server binds, local forwarding ranges and enabled monitoring ports count even for stopped tunnels. Remote destinations do not count. UDP requires both TCP control and UDP sockets. The check neither reserves a socket nor verifies the firewall or NAT.

### Forwarding rules

<div dir="rtl">

**شاخهٔ اصلی، پس از نسخهٔ ۰٫۷٫۰** — در ساخت تونل ایران یا ویرایش تنظیمات، قانون‌ها را با ویرگول انگلیسی جدا کنید. برنامه شمارهٔ قانون اشتباه یا پورت مشترک را مشخص می‌کند. در مرحلهٔ ساخت، می‌توانید همان ورودی را اصلاح کنید و نیازی به تکرار مراحل قبلی نیست. برای مثال، این سه قانون در فایل TOML سرور به این شکل نوشته می‌شوند.

</div>

```toml
[server]
bind_addr = "[::]:31460"
transport = "tcp"
ports = ["443", "4000=5000", "8000-8010=127.0.0.1:9000"]
```

This example illustrates forwarding syntax. Set a private shared token before deployment. A single port maps to itself, `4000=5000` changes the destination port, and the range directs each listener to the same target. Use `=` before a target. To restrict a single listener to a local IP, use a rule such as `127.0.0.1:8080=80`.

On main after v0.7.0, `validate` rejects malformed ranges, duplicate listeners, wildcard overlaps and collisions with the server bind address within the same config. Distinct specific addresses can reuse a port. These checks do not resolve DNS names or probe live sockets. Warnings cover [Backhaul v0.7.2 listener parsing](https://github.com/Musixal/Backhaul/blob/v0.7.2/internal/server/transport/tcp.go) for mapped ports 1 and 65535, and [IPv6 forwarding destinations](https://github.com/Musixal/Backhaul/blob/v0.7.2/internal/utils/network/resolver.go). The latter limitation concerns the rule destination, independently of the server endpoint.

### Configuration checks

<div dir="rtl">

**شاخهٔ اصلی، پس از نسخهٔ ۰٫۷٫۰** — دستور `jafar-tunnel validate ./client.toml --json` فایل را بدون نصب یا تماس با systemd بررسی می‌کند. اگر مقدار عددی مثل `connection_pool` داخل گیومه باشد، نوع داده اشتباه است. در **Edit settings** مقدار را دوباره به صورت عدد وارد کنید. اگر فیلدی به نقش دیگر تعلق داشته باشد یا هسته از مقدار پیش‌فرض استفاده کند، برنامه هشدار می‌دهد.

</div>

On main after v0.7.0, `validate FILE --json` checks known field types against the [Backhaul v0.7.2 schema](https://github.com/Musixal/Backhaul/blob/v0.7.2/config/config.go). Exit 1 and `valid: false` indicate invalid or unreadable input. Warnings about misplaced fields and [upstream defaults](https://github.com/Musixal/Backhaul/blob/v0.7.2/cmd/defaults.go) keep validation at exit 0. Doctor includes these warnings in its findings. Unknown extension fields are preserved. In the numbered editor, enter 0 for `web_port` to turn it off.

### Journal filters

<div dir="rtl">

**شاخهٔ اصلی، پس از نسخهٔ ۰٫۷٫۰** — در منوی هر تونل، گزینهٔ **View logs** آخرین ۵۰ پیام را نمایش می‌دهد. گزینهٔ **Filter logs** همین تعداد پیام را از بوت فعلی، هشدارها، خطاها یا ۱۵ دقیقهٔ اخیر انتخاب می‌کند. در خط فرمان می‌توانید فیلترها را با هم ترکیب کنید. سطح اهمیت را از فیلدهای ژورنال می‌خوانیم و ممکن است متن خطا در پیامی با سطح عادی ثبت شده باشد. در این صورت فیلتر اهمیت را بردارید.

</div>

Available on main after v0.7.0. Select **Manage Tunnels → your tunnel → Filter logs** or combine filters on the command line.

```bash
sudo jafar-tunnel logs iran-edge --boot --priority warning --lines 100
sudo jafar-tunnel logs iran-edge --since-minutes 15 --follow
```

Priority uses journal metadata. Each level includes more severe entries. Choose `error`, `warning` or `info`. If an application writes error text with ordinary priority, omit this filter to see those messages. The time window accepts 1–525600 minutes and sets the start of the query. Follow mode continues until Ctrl+C.

### Network privacy

`addresses` lists local candidates via iproute2. The Iran wizard and `addresses --public` use ipify with icanhazip as fallback. Run `sudo env JFR_NO_PUBLIC_IP=1 jafar-tunnel` for manual entry without those lookups.
