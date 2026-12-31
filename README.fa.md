<div align="center" dir="rtl">

<img src="./assets/logo_icon.png" alt="WeWill VBAN Logo" width="82" />

# WeWill VBAN

### صدا هارو به یه دستگاه دیگه منتقل کن!

<br />

[![Release](https://img.shields.io/github/v/release/WeWillClub/WeWill-VBAN?color=10B981&label=Release&style=flat-square)](https://github.com/WeWillClub/WeWill-VBAN/releases)
[![CI Build](https://img.shields.io/github/actions/workflow/status/WeWillClub/WeWill-VBAN/build.yml?label=CI%20Build&style=flat-square)](https://github.com/WeWillClub/WeWill-VBAN/actions)
[![License: MPL-2.0](https://img.shields.io/badge/License-MPL--2.0-38BDF8?style=flat-square)](./LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0F172A?style=flat-square)](https://github.com/WeWillClub/WeWill-VBAN/releases)
[![Built with Rust](https://img.shields.io/badge/Built%20with-100%25%20Pure%20Rust-F74C00?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)

[![Downloads](https://img.shields.io/github/downloads/WeWillClub/WeWill-VBAN/total?style=for-the-badge&label=DOWNLOADS&labelColor=555555&color=2563eb)](https://github.com/WeWillClub/WeWill-VBAN/releases)
[![Stars](https://img.shields.io/github/stars/WeWillClub/WeWill-VBAN?style=for-the-badge&label=STARS&labelColor=555555&color=2563eb)](https://github.com/WeWillClub/WeWill-VBAN/stargazers)
[![Forks](https://img.shields.io/github/forks/WeWillClub/WeWill-VBAN?style=for-the-badge&label=FORKS&labelColor=555555&color=2563eb)](https://github.com/WeWillClub/WeWill-VBAN/forks)
[![Repo Views](https://komarev.com/ghpvc/?username=WeWillClub-WeWill-VBAN&label=REPO+VIEWS&style=for-the-badge&color=2563eb&labelColor=555555)](https://github.com/WeWillClub/WeWill-VBAN)

[English](./README.md) &nbsp;•&nbsp; **فارسی (Persian)**

<br />

<img src="./docs/assets/hero-banner.jpg" alt="بنر WeWill VBAN و استریم‌دک" width="100%" />

</div>

<br />

<div dir="rtl" align="right">

<p dir="rtl" align="right">برنامه <strong>WeWill VBAN</strong> یک ابزار فوق‌سبک، سریع و اوپن‌سورس ویندوز برای مسیریابی صدای برنامه‌ها و ارسال با پروتکل <strong>VBAN</strong> روی شبکه محلی (<span dir="ltr">LAN</span>) است که <strong>۱۰۰٪ با زبان <span dir="ltr"><code>Rust</code></span></strong> (رابط شتاب‌یافته <span dir="ltr"><code>eframe / egui</code></span> و ارتباط بومی <span dir="ltr"><code>WASAPI / DWM</code></span>) نوشته شده و همراه با پلاگین تمام‌راست <span dir="ltr"><strong>Elgato Stream Deck</strong></span> و <span dir="ltr"><strong>HotSpot / Redragon StreamDock</strong></span> (رندر بومی <span dir="ltr"><code>tiny-skia</code></span> و <span dir="ltr"><code>ab_glyph</code></span>) ارائه می‌شود.</p>

<p dir="rtl" align="right">صدای برنامه‌های مشخص (بازی، مرورگر، Discord، تلگرام، موزیک و...) را بدون نیاز به کابل صوتی مجازی و بدون تغییر دستگاه خروجی پیش‌فرض ویندوز مستقیماً کپچر کنید، آن‌ها را در <strong>گروه‌های صوتی</strong> دسته‌بندی نمایید و با کیفیت غیرفشرده استودیویی (<span dir="ltr"><code>48 kHz / 16-bit Stereo PCM</code></span>) و مصرف منابع بسیار ناچیز روی شبکه داخلی به <span dir="ltr"><strong>OBS Studio</strong></span>، <span dir="ltr"><strong>Voicemeeter</strong></span> یا هر گیرنده سازگار با VBAN بفرستید.</p>

### طراحی‌شده برای استریم — مصرف منابع حداقلی

| بخش | حجم فایل | مصرف CPU در پس‌زمینه | رم در حالت باز | رم در Tray |
| :--- | :---: | :---: | :---: | :---: |
| **اپلیکیشن دسکتاپ (<span dir="ltr">`WeWillVBAN.exe`</span>)** | **~8.6 MB** | **~0.15–0.3%** | **~30–47 MB** | **~12–16 MB** |
| **پلاگین استریم‌دک (<span dir="ltr">`WeWillVbanPlugin.exe`</span>)** | **~2.9 MB** | **~0.07%** | **~12 MB** | **~12 MB** |

<p dir="rtl" align="right"><em>(اندازه‌گیری‌شده روی ویندوز ۱۰/۱۱ با ۴ گروه فعال VBAN و حدود ۱۴ سورس صوتی همزمان — کاملاً مستقل و بدون نیاز به نصب هیچ runtime اضافه‌ای.)</em></p>

---

## پیش‌نمایش

</div>

<p align="center" dir="rtl">
  <img src="./docs/assets/desktop-ui-real.png" alt="اپلیکیشن WeWill VBAN" width="96%" /><br />
  <sub dir="rtl"><strong>اپلیکیشن دسکتاپ (تمام‌راست)</strong> — رنگ هماهنگ با تم ویندوز، میترهای زنده dBFS، آیکون کپی IP و تفکیک زنده پهنای باند <span dir="ltr"><code>VBAN / Sys / Free</code></span></sub>
</p>

<br />

<p align="center" dir="rtl">
  <img src="./docs/assets/streamdeck-real-gallery.png" alt="دکمه‌ها و ناب‌های پلاگین WeWill VBAN" width="96%" /><br />
  <sub dir="rtl"><strong>پلاگین Stream Deck / StreamDock (تمام‌راست)</strong> — ۶ چیدمان کلید و ۳ نمایشگر ناب رندرشده بومی با <span dir="ltr"><code>tiny-skia</code></span> و <span dir="ltr"><code>ab_glyph</code></span></sub>
</p>

<div dir="rtl" align="right">

---

## دانلود

جدیدترین نسخه تمام‌راست (بدون نیاز به نصب `.NET` یا هیچ پیش‌نیازی) را از صفحه **[GitHub Releases](https://github.com/WeWillClub/WeWill-VBAN/releases)** دریافت کنید:

| فایل | کاربرد |
| :--- | :--- |
| <span dir="ltr">`WeWillVBAN-Setup-vX.Y.Z.exe`</span> | پیشنهاد اصلی — نصاب بدون نیاز به Admin؛ نصب داخل <span dir="ltr">`&lt;مسیر&gt;\WeWill\wewill-vban`</span>؛ تشخیص خودکار پوشه پلاگین استریم‌دک (و در صورت پیدا نشدن، دریافت مسیر دستی از کاربر) + Uninstall تمیز |
| <span dir="ltr">`WeWillVBAN-Portable-vX.Y.Z.zip`</span> | نسخه پرتابل — بدون نیاز به نصب (شامل <span dir="ltr">`WeWillVBAN.exe`</span> و پوشه <span dir="ltr">`plugin\`</span>) |
| <span dir="ltr">`com.wewill.vban.streamDeckPlugin`</span> | پکیج مستقل پلاگین — برای ایمپورت با دابل‌کلیک در Elgato Stream Deck یا StreamDock |

همراه هر Release فایل `SHA256SUMS.txt` برای بررسی صحت فایل‌ها قرار می‌گیرد.

<blockquote dir="rtl">
<p dir="rtl" align="right"><strong>نکته درباره هشدار Windows SmartScreen:</strong> چون نسخه‌های اولیه امضای دیجیتال پولی ندارند، ممکن است ویندوز در اولین اجرا هشدار <em>Unknown publisher</em> نمایش دهد. می‌توانید هش فایل را با <code>SHA256SUMS.txt</code> تطبیق دهید یا روند بیلد شفاف در GitHub Actions را بررسی کنید.</p>
</blockquote>

---

## قابلیت‌های کلیدی

### اپلیکیشن ویندوز (<span dir="ltr">`src/`</span>)

<ul dir="rtl">
  <li><strong>موتور بومی ۱۰۰٪ Rust:</strong> بافر حلقه‌ای صوتی بدون قفل (<span dir="ltr">Lock-Free SPSC</span>)، تردهای اختصاصی کپچر <span dir="ltr">WASAPI</span>، نوار عنوان بومی ویندوز ۱۰/۱۱ (<span dir="ltr">DWM</span>)، مصرف حدود <span dir="ltr"><code>0.15–0.3%</code></span> CPU در Tray و خروج سریع و تمیز (زیر ۲۰۰ میلی‌ثانیه).</li>
  <li><strong>کپچر بومی صدای هر برنامه (<span dir="ltr">WASAPI Process Loopback</span>):</strong> گرفتن صدای هر برنامه به‌صورت مستقل (شامل بازی‌ها، مرورگر، تلگرام، Discord و...) روی ویندوز ۱۰/۱۱، به‌همراه پشتیبانی از <strong>System Audio Loopback</strong> و <strong>میکروفون / Line-In</strong>.</li>
  <li><strong>گروه‌های صوتی، ارسال VBAN و کپی سریع IP:</strong> تعریف نامحدود گروه صوتی، ارسال روی شبکه داخلی بدون مصرف اینترنت (حدود <span dir="ltr"><code>1.6 Mbps</code></span> برای هر گروه فعال)، قابلیت <strong>Bypass VPN</strong> با انتخاب کارت شبکه (Ethernet و Wi-Fi) و آیکون کپی مستقیم کنار آدرس IP در نوار بالا.</li>
  <li><strong>تفکیک شفاف پهنای باند (<span dir="ltr"><code>VBAN / Sys / Free</code></span>):</strong> نوار بالای برنامه به‌طور جداگانه مصرف واقعی خود <strong>WeWill VBAN</strong>، کل ترافیک شبکه سیستم و پهنای باند آزاد را نمایش می‌دهد؛ با کلیک روی آن، کارت تفکیک زنده ۴‌تایی در بخش <code>Technical &amp; Network</code> باز می‌شود.</li>
  <li><strong>هماهنگ با تم و رنگ ویندوز + دوزبانه (EN / FA):</strong> پشتیبانی از <span dir="ltr"><code>System / Dark / Light</code></span>، همگام‌سازی زنده با رنگ Accent ویندوز (به‌همراه ۶ رنگ آماده) و ترجمه فارسی با فونت <span dir="ltr"><code>Vazirmatn</code></span> در حالی که چیدمان برنامه کاملاً چپ‌به‌راست (<span dir="ltr"><code>LTR</code></span>) و مرتب می‌ماند.</li>
  <li><strong>منحنی ولوم ادراکی و میتر dBFS شبیه OBS:</strong> انتخاب بین <span dir="ltr"><code>Balanced (x²)</code></span>، <span dir="ltr"><code>OBS Studio (x³)</code></span> و <span dir="ltr"><code>Linear (x)</code></span> در <span dir="ltr"><code>Settings → General</code></span> به‌همراه اکولایزر سه‌رنگ <span dir="ltr"><code>-60 تا 0 dB</code></span> با Peak Hold دقیق.</li>
  <li><strong>پشتیبان‌گیری (Import / Export):</strong> ذخیره تمام تنظیمات در فایل <span dir="ltr"><code>.json</code></span> و بازیابی روی سیستم فعلی یا دیگر (سازگار با نسخه‌های قبلی و همراه با بکاپ امنیتی خودکار <span dir="ltr"><code>config.json.pre-import.bak</code></span>).</li>
  <li><strong>بررسی سبک آپدیت، شورتکات‌ها و System Tray:</strong> چک خودکار آپدیت از GitHub هنگام اجرا (بدون Polling)، دکمه دستی در <span dir="ltr"><code>Settings → About</code></span>، چرخش خودکار لاگ با سقف ۱MB و اجرای خودکار با ویندوز (<span dir="ltr"><code>--tray</code></span>).</li>
</ul>

### پلاگین استریم‌دک و StreamDock (<span dir="ltr">`plugin/`</span>)

<p dir="rtl" align="right">سازگار با <strong>Elgato Stream Deck</strong> و <strong>HotSpot / Redragon StreamDock</strong> (فرمت <span dir="ltr"><code>.sdPlugin</code></span>) از طریق Named Pipe داخلی (<span dir="ltr"><code>\\.\pipe\WeWillVBAN_IPC</code></span> — مصرف شبکه <span dir="ltr"><code>0 Mbps</code></span>):</p>

<ul dir="rtl">
  <li><strong>رندر تمام‌راست فوق‌سریع (<span dir="ltr"><code>tiny-skia</code> + <code>ab_glyph</code></span>):</strong> حجم فقط <span dir="ltr"><code>~2.9 MB</code></span>، مصرف <span dir="ltr"><code>~0.07%</code></span> CPU، نمایش شارپ برداری و پشتیبانی از نام‌های فارسی.</li>
  <li><strong>ابزار <span dir="ltr">Multi Volume Meter</span> (دکمه و ناب):</strong> نمایش کامپکت نوارهای صدا شبیه OBS به‌صورت افقی یا عمودی، حالت <strong>Stacked</strong> یا <strong>Compact</strong>، تراز و کوتاه‌سازی اسم (<span dir="ltr"><code>M</code>, <code>Mic.</code>, <code>Micr.</code>, <code>Micr</code></span>)، تغییر اندازه فونت اسم و فونت درصد ولوم، نمایش قابل تنظیم <strong>درصد ولوم</strong> در ۶ موقعیت، خط سقف فیدر (dBFS)، انتخاب چندتایی برای میوت، ورود به ساب‌فولدر و شخصی‌سازی ژست‌های <span dir="ltr"><code>1× / 2× / 3× Click</code></span> و <span dir="ltr"><code>Scroll</code></span>.</li>
  <li><strong>ابزار <span dir="ltr">Navigator Pair</span> (ناب مرورگر + ناب/دکمه همراه):</strong> جابه‌جایی بین گروه‌ها و سورس‌ها با نمایش زنده روی دکمه/ناب دوم، حالت Volume &amp; Mute درون‌خطی و گروه‌بندی همگام داخل ادیتور.</li>
  <li><strong>ابزار <span dir="ltr">Capture Active Window Audio</span>:</strong> با یک فشار روی دکمه، صدای پنجره‌ای که الان روش فوکوس دارید به گروه دلخواه اضافه یا حذف می‌شود (<span dir="ltr"><code>Per-Window Toggle</code></span> و <span dir="ltr"><code>Single-Slot Latch</code></span>، با پشتیبانی از اپ‌های UWP/Store).</li>
  <li><strong>سایر اکشن‌ها:</strong> <span dir="ltr"><code>Smart Selector &amp; Edit Knob</code></span>، <span dir="ltr"><code>Mute Toggle</code></span> و <span dir="ltr"><code>Master Mute All</code></span>.</li>
  <li><strong>ادیتور کامل تحت مرورگر (<span dir="ltr">Full Browser Editor</span>):</strong> ادیتور محلی بدون پرش و چشمک (<span dir="ltr"><code>127.0.0.1</code></span> با توکن تصادفی) همراه با پیش‌نمایش زنده، مرتب‌سازی Drag &amp; Drop نوارها و سوییچ سریع بین تمام دکمه‌های فعال در یک تب ثابت.</li>
</ul>

---

## آموزش دریافت صدا (VBAN Receiver) روی سیستم هدف

<p dir="rtl" align="right">اپلیکیشن <strong>WeWill VBAN فرستنده (Sender) است.</strong> برای شنیدن یا ضبط صدا در سیستم مقصد (یا همان سیستم خودتان با آی‌پی <span dir="ltr"><code>127.0.0.1</code></span>)، باید یکی از برنامه‌های گیرنده سازگار با VBAN نصب باشد:</p>

<details dir="rtl">
<summary><strong>روش ۱: OBS Studio (با پلاگین <code>obs-vban</code>)</strong></summary>

<ol dir="rtl">
  <li>برنامه <a href="https://obsproject.com/download"><strong>OBS Studio</strong></a> را دانلود و پلاگین <strong>obs-vban</strong> (<a href="https://github.com/norihiro/obs-vban/releases">صفحه دانلود GitHub</a> · <a href="https://obsproject.com/forum/resources/vban-audio-plugin.1623/">انجمن OBS</a>) را روی سیستم مقصد نصب کنید.</li>
  <li>یک سورس صوتی جدید از نوع <strong>VBAN Receptor</strong> اضافه کنید.</li>
  <li>تنظیمات را دقیقاً مطابق گروه ساخته‌شده در WeWill VBAN وارد کنید:
    <ul dir="rtl">
      <li><strong>IP Address:</strong> آی‌پی محلی سیستم فرستنده (در نوار بالای برنامه نمایش داده می‌شود) یا <span dir="ltr"><code>127.0.0.1</code></span> برای همان سیستم</li>
      <li><strong>Port:</strong> <span dir="ltr"><code>6980</code></span> (پیش‌فرض)</li>
      <li><strong>Stream Name:</strong> دقیقاً برابر نام استریم گروه (مثل <span dir="ltr"><code>game</code></span>، <span dir="ltr"><code>voice</code></span>، <span dir="ltr"><code>music</code></span>)</li>
      <li><strong>Sample Rate:</strong> <span dir="ltr"><code>48000 Hz</code></span></li>
      <li><strong>Channels:</strong> <span dir="ltr"><code>2</code></span> (استریو)</li>
    </ul>
  </li>
  <li>مطمئن شوید فایروال ویندوز سیستم مقصد پورت ورودی <span dir="ltr"><strong>UDP 6980</strong></span> را مسدود نکرده باشد.</li>
</ol>

</details>

<details dir="rtl">
<summary><strong>روش ۲: Voicemeeter یا VB-Audio VBAN Receptor</strong></summary>

<ol dir="rtl">
  <li>برنامه <a href="https://vb-audio.com/Voicemeeter/"><strong>Voicemeeter</strong></a> (ویندوز) یا <a href="https://vb-audio.com/Voicemeeter/vban.htm"><strong>VB-Audio VBAN Receptor</strong></a> (ویندوز / مک / iOS / اندروید) را دانلود و نصب کنید.</li>
  <li>بخش <strong>VBAN</strong> را روشن کرده و یک <strong>Incoming Stream</strong> با همان IP، پورت <span dir="ltr"><code>6980</code></span> و <strong>Stream Name</strong> بسازید.</li>
  <li>خروجی آن را به هدفون/اسپیکر یا یک کابل مجازی مثل <a href="https://vb-audio.com/Cable/"><strong>VB-CABLE</strong></a> هدایت کنید تا بتوانید صدا را به‌عنوان میکروفون مجازی در Discord یا برنامه‌های دیگر استفاده کنید.</li>
</ol>

</details>

<blockquote dir="rtl">
<p dir="rtl" align="right"><strong>نکته:</strong> برای ارتباط بین دو سیستم، روی Wi-Fi از باند <span dir="ltr"><code>5 GHz</code></span> یا ترجیحاً از کابل شبکه (Ethernet) استفاده کنید تا تأخیر و نوسان صدا به صفر برسد.</p>
</blockquote>

---

## بیلد از سورس

<p dir="rtl" align="right">پیش‌نیازها: ویندوز ۱۰/۱۱ (<span dir="ltr"><code>x64</code></span>)، <a href="https://rustup.rs/">Rust (stable MSVC)</a> و (اختیاری) <a href="https://jrsoftware.org/isinfo.php">Inno Setup 6</a>.</p>

</div>

```powershell
# اجرای تمام تست‌های واحد و یکپارچه (اپ اصلی + پلاگین)
cargo test --workspace --no-fail-fast

# بیلد باینری‌های release (WeWillVBAN.exe و WeWillVbanPlugin.exe)
cargo build --release --workspace

# ساخت کامل فایل‌های انتشار (Setup.exe + Portable ZIP + .streamDeckPlugin + SHA256SUMS.txt)
.\scripts\package-release.ps1 -Version "1.0.0"
```

<div dir="rtl" align="right">

---

## لایسنس و علامت تجاری

<ul dir="rtl">
  <li>منتشرشده تحت لایسنس <a href="./LICENSE"><strong>Mozilla Public License Version 2.0 (MPL-2.0)</strong></a>:
    <ul dir="rtl">
      <li>هر تغییری روی فایل‌های اصلی این مخزن باید تحت <span dir="ltr"><code>MPL-2.0</code></span> اوپن‌سورس باقی بماند و نام <strong>WeWill</strong> حفظ شود.</li>
      <li>فایل‌های کاملاً جدیدی که توسعه‌دهندگان دیگر مستقل اضافه می‌کنند می‌توانند لایسنس متفاوتی داشته باشند.</li>
    </ul>
  </li>
  <li>لیست لایسنس کتابخانه‌های Rust و فونت استفاده‌شده در <a href="./THIRD_PARTY_NOTICES.md">THIRD_PARTY_NOTICES.md</a> قرار دارد.</li>
  <li><strong>سلب مسئولیت علامت تجاری:</strong> نام‌های <span dir="ltr"><code>VBAN</code></span>، <span dir="ltr"><code>VB-Audio</code></span> و <span dir="ltr"><code>Voicemeeter</code></span> متعلق به <strong>VB-Audio Software (Vincent Burel)</strong> هستند. پروژه <strong>WeWill VBAN</strong> مستقل و اوپن‌سورس و سازگار با مشخصات عمومی پروتکل VBAN است و وابستگی رسمی به VB-Audio Software ندارد.</li>
</ul>

</div>
