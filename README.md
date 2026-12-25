<div align="center">

# Jafar Tunnel

**مدیر خط فرمان Backhaul برای لینوکس**

[![Release](https://img.shields.io/github/v/release/AliJafari-tech/backhaul-gui?label=release&color=087f73)](https://github.com/AliJafari-tech/backhaul-gui/releases/latest)
[![Rust CI](https://github.com/AliJafari-tech/backhaul-gui/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/AliJafari-tech/backhaul-gui/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-42526e)](LICENSE)

**فارسی** · [English](README_EN.md) · [دریافت نسخهٔ پایدار](https://github.com/AliJafari-tech/backhaul-gui/releases/latest) · [تاریخچهٔ تغییرات](CHANGELOG.md)

</div>

<div dir="rtl">

با یک هستهٔ مشترک [Backhaul](https://github.com/Musixal/Backhaul) چند تونل مستقل بسازید، وضعیت سرویس‌ها را از طریق SSH ببینید و پیش از بازیابی تنظیمات، تغییرات را بررسی کنید. هر تونل فایل TOML و سرویس systemd خودش را دارد.

**پشتیبانی فعلی** — لینوکس با systemd، حالت Reverse در لایهٔ ۴ و هفت انتقال `tcp`، `tcpmux`، `ws`، `wss`، `wsmux`، `wssmux` و `udp`. گزینه‌های Direct و سایر خانواده‌های نمایش‌داده‌شده در منو هنوز عملیاتی نیستند.

## نصب روی هر دو سرور

برای Linux x86_64 به `curl`، `tar`، `sha256sum`، `flock` و `cmp` نیاز دارید. نصب‌کننده آخرین نسخهٔ پایدار **مدیر** را می‌گیرد و SHA-256 آن را بررسی می‌کند.

</div>

```bash
curl -fsSL https://raw.githubusercontent.com/AliJafari-tech/backhaul-gui/main/quick-install.sh -o quick-install.sh
sudo bash quick-install.sh
jafar-tunnel --version
sudo jafar-tunnel
```

<div dir="rtl">

پس از ارتقا با نصب‌کنندهٔ `main`، برای [بازگشت آفلاین به مدیر قبلی](docs/RELEASING.md#manager-rollback) از `sudo bash quick-install.sh --rollback` استفاده کنید. این کار هستهٔ Backhaul و سرویس‌ها را تغییر نمی‌دهد.

در اولین اجرا، از منوی **Update** گزینهٔ **Update now** را روی هر دو سرور بزنید تا هسته نصب شود. برای ارتقای خود مدیر، نصب‌کننده را دوباره اجرا کنید. در [راهنمای انتشار](docs/RELEASING.md) روش نصب نسخه‌ای مشخص، بررسی فایل دانلودی و ساخت از سورس آمده است.

## راه‌اندازی اولین تونل

1. **ایران** — مسیر `Create Iran → Reverse → Layer 4` را انتخاب کنید. انتقال، نام تونل و آدرس شنود را تعیین کنید. اولین پورت آزاد از ۳۱۴۶۰ پیشنهاد می‌شود. برای ساخت توکن تصادفی، ورودی توکن را خالی بگذارید.
2. **آدرس و پورت‌ها** — آدرسی را وارد کنید که سرور خارج می‌تواند به آن وصل شود. در صورت وجود NAT، هدایت پورت را بررسی کنید. قانون‌های انتقال پورت مثل `443` یا `4000=5000` اختیاری‌اند. برای WSS و WSSMUX مسیر گواهی و کلید TLS لازم است.
3. **خارج** — پس از فعال شدن سرویس ایران، لینک `jfr-tunnel://` را کپی و در اولین صفحهٔ **Create Kharej** وارد کنید. اگر لینک چندخطی است، در پایان یک Enter خالی بزنید. برای تنظیم دستی، همان ابتدا Enter بزنید.
4. **بررسی** — دستورهای زیر را روی دو سرور اجرا کنید. در مثال‌ها نام تونل `iran-edge` است. فعال بودن سرویس به‌تنهایی ارتباط دو سر تونل را تأیید نمی‌کند.

اگر لینک را گم کرده‌اید یا توکن سرور عوض شده، در شاخهٔ `main` از **Manage Tunnels → سرور ایران → Export Kharej link** یک [فایل لینک جدید](docs/OPERATIONS.md#export-a-kharej-link) بسازید.

روی سرور خارج با نسخهٔ `main`، [فایل لینک را بررسی کنید](docs/OPERATIONS.md#inspect-and-import-a-link-file) و در **Create Kharej → ۳** مسیر فایل را بدهید تا نیازی به کپی توکن در ترمینال نباشد.

**لینک و بستهٔ کلاینت محرمانه‌اند.** هر دو توکن مشترک را دارند. لینک با Base64URL کدگذاری شده و رمزگذاری نشده است. آن‌ها را در گزارش خطا منتشر نکنید.

</div>

```bash
sudo jafar-tunnel list
sudo jafar-tunnel doctor iran-edge
sudo jafar-tunnel logs iran-edge --lines 100 --follow
```

<div dir="rtl">

## مدیریت روزمره

برای ورود به منوی شماره‌دار، `sudo jafar-tunnel` را اجرا کنید. برای استفاده در اسکریپت یا SSH، دستورهای مستقیم هم در دسترس‌اند.

### نسخهٔ پایدار v0.7.0

| کار | دستور |
| --- | --- |
| راهنمای همهٔ دستورها | `jafar-tunnel --help` |
| دیدن آدرس‌های محلی | `jafar-tunnel addresses --json` |
| وضعیت، حافظه و ری‌استارت‌های خودکار | `sudo jafar-tunnel status iran-edge --json` |
| بررسی همهٔ تونل‌ها | `sudo jafar-tunnel doctor --json` |
| بررسی فایل بدون نصب | `jafar-tunnel validate ./client.toml` |
| راه‌اندازی مجدد یک تونل | `sudo jafar-tunnel restart iran-edge` |
| اجرای خودکار در بوت | `sudo jafar-tunnel enable iran-edge` |

### امکانات جدید شاخهٔ `main`

نصاب سریع نسخهٔ پایدار را دریافت می‌کند. برای امتحان این دستورها، [نسخهٔ شاخهٔ اصلی را از سورس بسازید](docs/RELEASING.md#build-main). با `jafar-tunnel --help` ببینید فایل اجرایی فعلی از چه دستورهایی پشتیبانی می‌کند.

| کار | دستور |
| --- | --- |
| [فهرست فرمان‌ها برای اسکریپت‌ها](docs/OPERATIONS.md#command-discovery) | `jafar-tunnel --help --json` |
| [جست‌وجو در فهرست تونل‌ها](docs/OPERATIONS.md#find-a-tunnel) | در Manage Tunnels عبارت `/edge` را وارد کنید |
| [راهنمای یک دستور و تکمیل خودکار در Bash](docs/OPERATIONS.md#bash-completion) | `jafar-tunnel help logs` |
| [پیشنهاد پورت سرور](docs/OPERATIONS.md#server-port-selection) | `sudo jafar-tunnel suggest-port udp --json` |
| [بررسی هسته و امکان بازگشت](docs/OPERATIONS.md#offline-core-status) | `sudo jafar-tunnel core-status --json` |
| [پایش زندهٔ تونل‌ها](docs/OPERATIONS.md#live-status) | `sudo jafar-tunnel watch --interval 5` |
| [تطبیق دو سمت تونل](docs/OPERATIONS.md#offline-peer-checks) | `jafar-tunnel check-pair server.toml client.toml` |
| [پیش‌نمایش جایگزینی تنظیمات](docs/OPERATIONS.md#apply-a-local-configuration) | `sudo jafar-tunnel apply iran-edge server.toml --dry-run` |

در شاخهٔ `main`، منو و خط فرمان نتیجهٔ عملیات سرویس را از systemd بررسی می‌کنند. برای [دریافت نتیجه در اسکریپت](docs/OPERATIONS.md#verified-service-actions)، در انتهای دستور سرویس `--json` بگذارید.

بعد از ارتقای هسته در شاخهٔ `main`، با `sudo jafar-tunnel status` [ستون CORE](docs/OPERATIONS.md#running-core) را بررسی کنید. اگر `replaced` می‌بینید، سرویس هنوز از فایل اجرایی پیش از جایگزینی استفاده می‌کند.

دستور `doctor` وضعیت هسته، سرویس، ساختار تنظیمات، مجوز فایل، وجود توکن و فایل‌های TLS را بررسی می‌کند. در شاخهٔ `main` این دستور [تداخل پورت بین تونل‌ها](docs/OPERATIONS.md#managed-port-conflicts) را هم گزارش می‌کند. پیش‌نمایش ویرایش و بازیابی نیز پورت‌های پیشنهادی را پیش از تأیید بررسی می‌کند. کد خروج `0` یعنی موفقیت، `1` یعنی خطای اجرا و `2` یعنی عیب‌یابی مشکلی پیدا کرده است. گزارش JSON توکن را نشان نمی‌دهد. پیش از اشتراک‌گذاری، آدرس‌ها و لاگ خام را بررسی کنید.

## پشتیبان‌گیری و بازیابی

در شاخهٔ `main` با دستور `sudo jafar-tunnel backup-all /root/tunnels.tar.gz` می‌توانید [تنظیمات همهٔ تونل‌ها](docs/OPERATIONS.md#portable-configuration-backups) را در یک فایل خصوصی ذخیره کنید. این فایل توکن‌ها را دارد و رمزگذاری نشده است.

پیش از بازیابی، با `sudo jafar-tunnel verify-backup /root/tunnels.tar.gz` [سلامت فایل‌ها و اعتبار تنظیمات](docs/OPERATIONS.md#verify-a-portable-backup) را بدون استخراج بررسی کنید.

برای [بازیابی یک تونل از آرشیو](docs/OPERATIONS.md#restore-one-tunnel-from-an-archive)، در **Backups → ۴** فایل پشتیبان را انتخاب کنید. ابتدا پیش‌نمایش را بررسی کنید. فقط تنظیمات همان تونل جایگزین می‌شود.

اگر تونل حذف شده یا به میزبان تازه منتقل می‌شود، از [`import-archive`](docs/OPERATIONS.md#recreate-a-missing-tunnel) استفاده کنید. سرویس جدید تا زمان بررسی تنظیمات، متوقف و در بوت غیرفعال می‌ماند.

در **Manage Tunnels** تونل را انتخاب کنید و وارد **Backups** شوید. در خط فرمان، مقدار کامل `id` را از فهرست پشتیبان‌ها به‌جای `BACKUP_ID` قرار دهید. ابتدا تغییرات را با `--dry-run` ببینید.

</div>

```bash
sudo jafar-tunnel backup iran-edge
sudo jafar-tunnel backups iran-edge --json
sudo jafar-tunnel restore iran-edge BACKUP_ID --dry-run
sudo jafar-tunnel restore iran-edge BACKUP_ID
```

<div dir="rtl">

در شاخهٔ `main` می‌توانید [شناسهٔ پشتیبان و پیش‌نمایش بازیابی](docs/OPERATIONS.md#snapshot-automation) را با فرمت JSON بگیرید. برای بازیابی، گزینهٔ `--json` فقط همراه `--dry-run` پذیرفته می‌شود. در [خروجی پیش‌نمایش](docs/OPERATIONS.md#json-previews) ابتدا `ok` و سپس `warnings` یا `error` را بررسی کنید.

پس از تأیید، مدیر از تنظیمات فعلی نسخه می‌گیرد و فقط سرویس فعال را دوباره راه‌اندازی می‌کند. اگر راه‌اندازی شکست بخورد، فایل قبلی را برمی‌گرداند و دوباره تلاش می‌کند. برای حذف باید نام دقیق تونل را وارد کنید.

**بازگشت هسته** از مسیر `Update → Roll back core` انجام می‌شود و روی هستهٔ مشترک همهٔ تونل‌ها اثر دارد. پشتیبان باید اطلاعات نسخه و SHA-256 داشته باشد. سرویس‌های فعال را پس از بررسی سازگاری تنظیمات، جداگانه ری‌استارت کنید.

## راهنماها

- [تنظیم آدرس، بستهٔ آفلاین، مسیر فایل‌ها و رفع اشکال](docs/OPERATIONS.md)
- [نسخه‌ها و تغییرات](CHANGELOG.md) · [آرشیو سورس](versions/README.md)
- [ساخت و انتشار](docs/RELEASING.md) · [معماری و توسعه](PROJECT_ARCHITECTURE.md) · [مجوز MIT](LICENSE)

</div>
