# ClipFlow: خريطة المشروع

هدف الملف: تعرف أي ميزة أو bug مكانها فين، وإزاي تضيف حاجة من غير ما تأثر على غيرها.

الحالة: قسم "دلوقتي" هو الكود الحالي. قسم "الهدف" **خطة لسه ما اتنفذتش**.

## دلوقتي

| المكان | المسؤولية |
|---|---|
| `backend/src/domain/` | قواعد المشروع بدون أي اتصال بالملفات أو الشبكة |
| `backend/src/ports/` | العقود (traits) بين المنطق والعالم الخارجي |
| `backend/src/adapters/` | التنفيذ: FFmpeg، yt-dlp، SQLite، يوتيوب، التحديث |
| `backend/src/services/` | الـ pipeline (`worker_pool.rs`) وخطوة الهوك (`hook_step.rs`) |
| `backend/src/api/` | الـ endpoints |
| `frontend/src/app/` | الهيكل العام: الهيدر، لوحة الأوامر، التحديث، تجهيز المحرك |
| `frontend/src/features/studio/` | كروت المقاطع (`clip/`)، المسودة، الاستيراد، إرسال المهام |
| `frontend/src/features/queue/` | قائمة الإنتاج وحالة المهام (`useJobs.ts`) |
| `frontend/src/features/editor/` | محرر القوالب |
| `frontend/src/features/profiles/`، `settings/` | البروفايلات والإعدادات |
| `frontend/src/shared/` | `ui/` مكونات عامة، `lib/` دوال مشتركة، `api.ts`، `types.ts` |

**اتعمل:** الواجهة اترتبت حسب الميزة، و`App.tsx` و`DiscoverPage.tsx` اتقسموا من غير تغيير سلوك.

**لسه:** ملفات كبيرة (`QueuePage.tsx`، ملفات المحرر، `HookIntroPanel.tsx`)، وترتيب الـ backend
(`worker_pool.rs`، `yt_dlp.rs`)، واختبار قواعد الاستيراد.

خطة الميزات الجاية في [ROADMAP.md](ROADMAP.md).

## الهدف

نحافظ على طبقات الـ backend (سليمة) ونقسم الملفات. والـ frontend يتقسم حسب الميزة.

```
backend/src/
  domain/        قواعد بحتة
  ports/         العقود
  pipeline/      ملف لكل خطوة: queue, acquire, silence, render, hook, publish
  adapters/      فولدر لكل أداة خارجية: ffmpeg/, ytdlp/, youtube/, storage/, system/, update/
  api/           ملف لكل ميزة: jobs, media, templates, accounts, settings, system

frontend/src/
  app/           الهيكل العام والتنقل
  features/
    studio/      كروت المقاطع، المسودة، إرسال المهام
    queue/       قائمة الإنتاج، كارت المهمة، نافذة النشر
    editor/      محرر القوالب
    channels/  profiles/  settings/  update/
  shared/
    ui/          مكونات عامة بدون منطق
    api/         الاتصال بالـ backend + الأنواع المتولدة
```

## القواعد (يحرسها اختبار، مش الذاكرة)

1. `domain/` ما يستوردش من `adapters/` ولا `api/`.
2. ميزة في `features/` ما تستوردش من ميزة تانية، بس من `shared/`.
3. الأنواع المشتركة بين Rust وTypeScript تتولد من Rust، ما تتكتبش مرتين.
4. ملف عدّى 300 سطر تقريباً يتقسم.
5. ما نضيفش abstraction غير لما يبقى فيه استخدامين فعليين (YAGNI).

## أضيف ميزة فين؟

| الميزة | الأماكن |
|---|---|
| خطوة معالجة جديدة (مثلاً ترجمة تلقائية) | ملف في `pipeline/` + حقل في `domain/` + اختيار في `features/studio/` |
| منصة نشر جديدة (مثلاً TikTok) | عقد في `ports/` + فولدر في `adapters/` + `features/channels/` |
| فلتر أو تأثير فيديو | `adapters/ffmpeg/` + `features/editor/` |
| إعداد جديد | `domain/` + `api/settings` + `features/settings/` |

## مكتبات GitHub (فحص 2026-12-31)

| المكتبة | هتعمل إيه | القرار |
|---|---|---|
| [quickjs-ng](https://github.com/quickjs-ng/quickjs) (MIT) | بديل `deno.exe` لـ yt-dlp: حوالي 1MB بدل 101MB. محتاج إصدار 0.12 فأعلى ([توثيق yt-dlp](https://github.com/yt-dlp/yt-dlp/wiki/EJS)) | تجربة على فيديوهات حقيقية وقياس السرعة |
| FFmpeg `silencedetect` (عندنا أصلاً) | بديل `auto-editor.exe` (43MB). مستخدم بالفعل في `hook_compiler.rs` | تجربة ومقارنة القص |
| [FFmpeg-Builds shared](https://github.com/BtbN/FFmpeg-Builds) | `ffmpeg` و`ffprobe` يشتركوا في نفس الـ DLLs. النسخة المضغوطة 90MB بدل 198MB، والموجود دلوقتي 380MB مفكوك | تجربة وقياس |
| [ts-rs](https://github.com/Aleph-Alpha/ts-rs) (MIT) | يولّد أنواع TypeScript من Rust | ناخدها مع إعادة التنظيم |
| [rusqlite_migration](https://github.com/cljoly/rusqlite_migration) (Apache-2.0) | ترقيم تغييرات الـ database | ناخدها مع أعمدة المهام |
| [zustand](https://github.com/pmndrs/zustand) (MIT) | حالة مشتركة صغيرة بدون إعادة رسم التطبيق كله | ناخدها مع تقسيم الـ frontend |
| [knip](https://github.com/webpro-nl/knip) و[cargo-machete](https://github.com/bnjbvr/cargo-machete) | يكتشفوا الملفات والمكتبات غير المستخدمة | في CI |
| [velopack](https://github.com/velopack/velopack) (MIT) | تحديث ومثبّت جاهز بدل `self_update.rs` | مش دلوقتي: الحالي شغال، والنقل محتاج تثبيت يدوي من المستخدمين |
| [TanStack Query](https://github.com/TanStack/query)، [oauth2-rs](https://github.com/ramosbugs/oauth2-rs)، [Tauri](https://github.com/tauri-apps/tauri) | بدائل لكود صغير أو شغال | لأ (KISS) |

## ترتيب التنفيذ

1. إعادة تنظيم: **نقل وتقسيم بس، من غير تغيير سلوك**، والاختبارات تعدي بعد كل خطوة.
2. CI + اختبار قواعد الاستيراد.
3. تخفيف المحركات (quickjs، silencedetect، FFmpeg shared)، كل واحدة لوحدها بقياس قبل وبعد.
