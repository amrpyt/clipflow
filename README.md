# ClipFlow 2.0 — YouTube Clipping & Template Studio

تطبيق محلي خفيف وسريع لقص مقاطع يوتيوب، حذف السكتات تلقائياً، تصميم قوالب احترافية (لوجو بشفافية 0–100%، استدارة زوايا، خلفيات، ترجمة عربية RTL)، والرفع المباشر على يوتيوب — يعمل بالكامل على جهازك بدون سيرفرات.

A fast, local, portable YouTube clipping & automation studio built with **Rust + Axum + SQLite + React/Tailwind + FFmpeg + Auto-Editor + yt-dlp**.

---

## التشغيل السريع (Quick Start — Windows)

1. افتح صفحة [**Releases**](../../releases/latest) وحمّل ملف **`ClipFlow.exe`** (ملف واحد فقط ~10 MB — بدون ZIP وبدون فك ضغط!).
2. اضغط دبل كليك على **`ClipFlow.exe`** — هيفتح البرنامج مباشرة في المتصفح بدون نافذة تيرمنال!
3. في أول تشغيل فقط، البرنامج بيجهّز تلقائياً محرك الفيديو المضغوط (`FFmpeg Essentials` + `yt-dlp` + `auto-editor`) في الخلفية لمرة واحدة، وبعدها بيفتح في أقل من ثانية.

---

## أبرز المميزات (Features)
- **تحميل سريع للأجزاء فقط:** محلّل HLS متوازي محكوم + قص دقيق بالـ timestamp بدون تحميل الفيديو كامل.
- **قص السكتات التلقائي (Auto-Editor + FFmpeg):** معالجة Single-Pass بـ GPU (Intel QSV / NVIDIA NVENC / AMD AMF) وتوحيد مستوى الصوت (`dynaudnorm`).
- **Template Studio بصري تفاعلي:** سحب وتكبير وتصغير اللوجوهات، شفافية دقيقة **0%–100%** مع حفظ شفافية PNG، استدارة زوايا، قص إطار، Undo/Redo، ومعاينة FFmpeg فعلية.
- **تايم لاين تفاعلي + Waveform + ترجمة عربية RTL:** تحديد البداية والنهاية بالماوس، تصدير SRT، ودمج ترجمة عربية سليمة عبر FFmpeg/libass.
- **ربط القنوات والنشر:** ربط تلقائي لكل قناة بقالبها، وعزل نسخ القوالب (Immutable Snapshots) لكل مهمة.

---

## البناء من الكود المصدري (Build from Source)

```powershell
# 1. Build frontend
cd frontend
bun install
bun run build

# 2. Build silent Windows release executable (optional OAuth env vars)
cd ../backend
# $env:CLIPFLOW_GOOGLE_CLIENT_ID = "..."
# $env:CLIPFLOW_GOOGLE_CLIENT_SECRET = "..."
cargo build --release
```

## Signed Windows updates

Install v2.4.1 manually once if you use v2.4.0 or earlier. Close ClipFlow after jobs finish and replace ClipFlow.exe from the official GitHub release. Later releases can be installed from the update button. The app verifies the GitHub digest and the publisher signature before installation. This signature is specific to ClipFlow updates and is independent of Windows Authenticode.

### Publisher only

From a clean, trusted main branch on the publisher Windows account with GitHub CLI access, Node, Bun, Rust, Chrome and the test tools in `staging/tools`, run the following command with the next version number.

```powershell
node scripts/release.mjs 2.4.2
```

The command builds, signs, tests, pushes main and the tag, then publishes and checks the GitHub assets. Supply a Markdown notes file as the second argument to replace generated notes. If publication fails after a tag is pushed, inspect the GitHub draft and use the exact verified files in `staging/release-vX.Y.Z`. Never replace an already published version.

The public key lives in `backend/release-public-key.hex`. The private key is protected with Windows DPAPI for the current user outside the repository. Keep the original Windows profile and machine backed up. Losing access to this key requires another manual installation to establish a new key. Never send or commit the private key.
