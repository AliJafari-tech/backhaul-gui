# تغییرات Jafar Tunnel · Changelog

[دریافت نسخهٔ پایدار · Latest stable](https://github.com/AliJafari-tech/backhaul-gui/releases/latest) · [آرشیو · Archive](versions/README.md)

## Unreleased · تغییرات منتشرنشده

- اعتبارسنجی پیش از راه‌اندازی و فعال‌سازی در بوت، بررسی نتیجهٔ عملیات سرویس در منو و خط فرمان و خروجی JSON برای اسکریپت‌ها.
- Added [verified service actions](docs/OPERATIONS.md#verified-service-actions) with JSON results and locking against concurrent configuration changes.

- فهرست فرمان‌های فایل اجرایی در قالب JSON برای اسکریپت‌ها و تفکیک قابلیت‌های پایدار و در حال توسعه در راهنما.
- Added an offline [command catalog](docs/OPERATIONS.md#command-discovery) with `--help --json`. Both READMEs now separate stable usage from commands available on main.

- گزارش موفقیت یا خطای پیش‌نمایش در JSON و تشخیص ورودی جاافتاده پیش از تأیید تغییرات.
- Added [JSON preview results](docs/OPERATIONS.md#json-previews) with `ok` and structured errors. A missing input can no longer make a preview flag act as a filename.

- هشدار تداخل پورت با تونل‌های دیگر پیش از تأیید ویرایش، جایگزینی یا بازیابی تنظیمات.
- Added [port conflict warnings](docs/OPERATIONS.md#managed-port-conflicts) to the settings editor, apply, restore and archive previews, including JSON dry runs.

- جست‌وجو در نام تونل، صفحه‌بندی و نمایش موارد نیازمند بررسی در منوی مدیریت.
- Added [inventory search and paging](docs/OPERATIONS.md#find-a-tunnel) with a toggle for Doctor findings and stable selection numbers within each snapshot.

- گروه‌بندی دستورها در راهنما، نمایش گزینه‌های هر دستور و تکمیل خودکار با کلید Tab در Bash.
- Added per-command help and [Bash completion](docs/OPERATIONS.md#bash-completion) for commands, options, paths and locally visible tunnel names.

- پایش زندهٔ وضعیت، حافظه، تغییر شناسهٔ پردازش و شمارندهٔ راه‌اندازی مجدد با فاصله و تعداد نمونهٔ قابل تنظیم.
- Added [`watch`](docs/OPERATIONS.md#live-status) for live terminal monitoring or timestamped JSON Lines with changes since the previous sample.

- بازسازی تونل حذف‌شده یا انتقال به میزبان جدید از آرشیو، با پیش‌نمایش و بدون اجرای خودکار سرویس.
- Added [`import-archive`](docs/OPERATIONS.md#recreate-a-missing-tunnel) for absent tunnels. Verified archive reports now list available tunnel names.

- بازیابی انتخابی یک تونل موجود از آرشیو پس از بررسی کامل فایل، با پیش‌نمایش و پشتیبان‌گیری قبل از جایگزینی.
- Added [`restore-archive`](docs/OPERATIONS.md#restore-one-tunnel-from-an-archive) and Backups option 4 for selective recovery without unpacking other credentials.

- بررسی سلامت آرشیو و اعتبارسنجی دوبارهٔ تنظیمات بدون استخراج یا تغییر سرویس‌ها.
- Added [`verify-backup`](docs/OPERATIONS.md#verify-a-portable-backup) to distinguish damaged archives from intact backups containing invalid configurations.

- پشتیبان‌گیری از تنظیمات همهٔ تونل‌ها در یک فایل خصوصی، همراه با فهرست فایل‌ها، نتیجهٔ اعتبارسنجی و SHA-256 هر فایل.
- Added [`backup-all`](docs/OPERATIONS.md#portable-configuration-backups) for portable configuration archives, including damaged files for recovery.

- جایگزینی تنظیمات تونل با فایل محلی، همراه با پیش‌نمایش، تأیید، پشتیبان‌گیری و بازیابی خودکار در صورت شکست راه‌اندازی مجدد.
- Added [`apply NAME FILE`](docs/OPERATIONS.md#apply-a-local-configuration) and a corresponding Backups menu action. Apply and restore previews now flag missing explicit tokens.

- تشخیص تداخل پورت شنود، پایش و بازه‌های انتقال بین تونل‌های یک میزبان، حتی برای سرویس‌های متوقف‌شده.
- Doctor now reports [conflicting local ports](docs/OPERATIONS.md#managed-port-conflicts) across managed configurations, including TCP control sockets for UDP tunnels.

- تشخیص تونل‌هایی که پس از ارتقا یا بازگشت هسته هنوز فایل اجرایی قبلی را اجرا می‌کنند.
- Added [running core checks](docs/OPERATIONS.md#running-core) to the tunnel inventory, status and Doctor reports. No automatic restarts.

- بررسی آفلاین نسخه و معماری هسته و سلامت نسخهٔ پشتیبان پیش از درخواست تأیید بازگشت.
- Added [`core-status`](docs/OPERATIONS.md#offline-core-status) and preflight checks for the previous Backhaul binary before rollback confirmation.

- بازگشت آفلاین به نسخهٔ قبلی مدیر با بررسی SHA-256 و حفظ پشتیبان هنگام نصب تکراری همان فایل.
- Added [manager rollback](docs/RELEASING.md#manager-rollback) to the installer on main, with directory locking and recovery if a replacement fails.

- مقایسهٔ آفلاین تنظیمات ایران با تنظیمات خارج یا فایل لینک برای تشخیص اختلاف توکن، نوع انتقال و نسخهٔ مالتی‌پلکس.
- Added [`check-pair`](docs/OPERATIONS.md#offline-peer-checks) for two TOML files or a server TOML and a private setup link. Reports omit credentials and endpoints.

- بررسی فایل خصوصی لینک با `inspect-link` و ورود مستقیم از فایل در گزینهٔ ۳ ساخت تونل خارج، بدون نمایش توکن.
- Added [private link inspection and import](docs/OPERATIONS.md#inspect-and-import-a-link-file), including JSON summaries and redacted errors for malformed payloads.

- ساخت مجدد لینک خارج از تنظیمات فعلی سرور ایران در منو و خط فرمان، با ذخیره در فایل خصوصی جدید.
- Added [`export-link`](docs/OPERATIONS.md#export-a-kharej-link) and server menu option 12. Exports use the current server token and transport without printing credentials or replacing existing files.

- دریافت مستقیم شناسهٔ پشتیبان جدید و پیش‌نمایش تغییرات بازیابی با خروجی JSON برای اسکریپت‌ها.
- Added [JSON backup receipts and restore previews](docs/OPERATIONS.md#snapshot-automation). Manual snapshots now share the configuration update lock.

- دریافت گروهی وضعیت سرویس‌ها و نمایش علت آخرین خطا هنگام انتظار برای راه‌اندازی مجدد خودکار.
- Batched systemd inventory queries and added [restart diagnostics](docs/OPERATIONS.md#service-diagnostics) to Doctor and JSON reports.

- پیشنهاد پورت برای سرور ایران با در نظر گرفتن بازه‌های انتقال، پنل پایش و کانال کنترل TCP در حالت UDP، حتی برای تونل‌های متوقف‌شده.
- Added [`suggest-port tcp|udp`](docs/OPERATIONS.md#server-port-selection) with plain and JSON output. The wizard rechecks the port before creating files.

- بررسی پورت‌های نامعتبر، بازه‌های هم‌پوشان و تداخل با پورت شنود در تنظیمات سرور.
- Added [forwarding rule checks](docs/OPERATIONS.md#forwarding-rules) to the wizard, editor, validator, doctor and restore flow.

- اعتبارسنجی نوع تنظیمات هر نقش، خروجی JSON و امکان اصلاح مقادیر با نوع اشتباه در ویرایشگر.
- Added role-aware Backhaul field validation, default-value warnings and `validate FILE --json`.
- فیلتر لاگ‌ها بر اساس بوت فعلی، سطح اهمیت یا بازهٔ زمانی از منوی هر تونل و خط فرمان.
- Added journal filters for the current boot, severity and recent minutes. See [log filters](docs/OPERATIONS.md#journal-filters).

## [0.7.0](https://github.com/AliJafari-tech/backhaul-gui/releases/tag/v0.7.0) · 2026-12-25

<div dir="rtl">

### مدیریت تونل از طریق SSH

- وضعیت، حافظه و تعداد ری‌استارت‌های خودکار را با `status` ببینید و با `doctor` اشکال‌های محلی را پیدا کنید. خروجی JSON برای اسکریپت‌ها در دسترس است.
- از تنظیمات نسخه بگیرید، پشتیبان‌ها را بر اساس زمان و سازگاری نقش مرور کنید و با `restore --dry-run` تغییرات را قبل از اعمال ببینید.
- در ساخت تونل ایران آدرس محلی را انتخاب کنید. اگر IPv4 عمومی با آدرس‌های محلی تفاوت داشته باشد، برنامه دربارهٔ NAT هشدار می‌دهد.
- بازگردانی هسته از منوی Update با بررسی SHA-256 و معماری فایل امکان‌پذیر است. پشتیبان‌های قدیمی فاقد `version.previous` قابل تأیید نیستند.
- در صورت شکست ساخت تونل، فایل‌های موجود حفظ می‌شوند. هنگام حذف تونل ایران، بستهٔ کلاینت هم بایگانی می‌شود.

**ارتقا از ۰٫۵٫۹** — نصب‌کننده را دوباره اجرا کنید. در نصب‌های قدیمیِ `/opt/backhaul-manager`، مهاجرت پس از تأیید انجام می‌شود و ممکن است سرویس‌های فعال برای مدت کوتاهی متوقف شوند. پیش از تأیید، از تنظیمات نسخه بگیرید.

</div>

### English

- Added SSH-friendly service commands, JSON inventory, local health checks, bounded journal queries and live logs.
- Added private configuration backups, masked edit and restore previews, and a read-only restore check.
- Added address selection, NAT hints and optional public IPv4 discovery.
- Added verified core rollback and installation of a specific manager release.
- Fixed directory locking, preserved existing files on creation failure and archived the server-side client bundle on deletion.

Upgrading the manager leaves the shared core in place. Legacy directory migration requires confirmation and can briefly interrupt active services. Review [operations](docs/OPERATIONS.md) before upgrading.

[Compare v0.5.9 with v0.7.0](https://github.com/AliJafari-tech/backhaul-gui/compare/v0.5.9...v0.7.0)

## 0.6.0 – 0.6.6 · Archived snapshots

These builds were imported into this repository as [source snapshots](versions/README.md). They include the numbered settings editor and the setup-link prompt at the start of Create Kharej. They have no matching GitHub Releases in this repository.

## [0.5.9](https://github.com/AliJafari-tech/backhaul-gui/releases/tag/v0.5.9)

The previous published release in this repository distributed a standalone Linux x86_64 manager and SHA-256 checksum. [Earlier releases](https://github.com/AliJafari-tech/backhaul-gui/releases) remain available.
