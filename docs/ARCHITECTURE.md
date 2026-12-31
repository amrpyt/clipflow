# ClipFlow: خريطة المشروع

هدف الملف: تعرف أي ميزة أو bug مكانها فين، وإزاي تضيف حاجة من غير ما تأثر على غيرها.

الحالة: قسم "دلوقتي" هو الكود الحالي. قسم "الهدف" **خطة لسه ما اتنفذتش**.

## دلوقتي

```
backend/src/
  domain/              قواعد بحتة (ما تعرفش حاجة عن الملفات أو الشبكة)
  ports/               العقود (traits)
  services/pipeline/   رحلة المهمة، ملف لكل خطوة
    execute.rs           ترتيب الخطوات
    acquire.rs           1. تجهيز المصدر (ملف محلي أو تحميل)
    silence.rs           2. تحليل السكتات
    render.rs            3. رندر القالب
    hook_step.rs         4. انترو الهوك
    finish.rs            5. حفظ الناتج وتعليم المهمة "جاهز"
    publish.rs           6. الرفع
    queue.rs / run.rs / recovery.rs / activity.rs / limits.rs / progress.rs
  adapters/
    yt_dlp/              تحميل، ترانسكريبت (transcript.rs)، waveform، cookies
    hook_compiler/       رندر الهوك: render، silence، badge، probe
    speech_detector.rs   فين الكلام في الصوت (earshot)
    *.rs                 ffmpeg_compositor، sqlite_store، youtube_api، self_update ...
  api/                 ملف لكل موضوع: jobs, enqueue, publish, accounts, media, templates, system

frontend/src/
  app/                 الهيكل العام: الهيدر، لوحة الأوامر، التحديث
  features/
    studio/              كروت المقاطع (clip/)، انترو الهوك (hook/)، المسودة، الإرسال
    queue/               قائمة الإنتاج: كارت المهمة، نافذة النشر، المعاينة
    editor/              محرر القوالب (inspector/ تبويب لكل ملف)
    profiles/  settings/
  shared/              ui/ مكونات عامة، lib/ دوال مشتركة، api.ts، types.ts
```

## القواعد (يحرسها اختبار)

`backend/src/architecture_tests.rs` و`frontend/src/__tests__/architecture.test.ts`:

1. `domain/` ما يستوردش من أي طبقة تانية.
2. `ports/` تعرف `domain/` بس.
3. `adapters/` ما تستوردش من `services/` ولا `api/`، و`services/` ما تستوردش من `api/`.
4. ميزة في `features/` ما تستوردش من ميزة تانية ولا من `app/`.
5. `shared/` ما تعرفش حاجة عن `app/` ولا `features/`.

قواعد بالمراجعة (مفيش اختبار): ملف عدّى 300 سطر تقريباً يتراجع هل فيه موضوعين،
وما نضيفش abstraction غير لما يبقى فيه استخدامين فعليين (YAGNI).

## أضيف ميزة فين؟

| الميزة | الأماكن |
|---|---|
| خطوة معالجة جديدة (مثلاً ترجمة تلقائية) | ملف في `services/pipeline/` + سطر في `execute.rs` + حقل في `domain/` + اختيار في `features/studio/` |
| منصة نشر جديدة (مثلاً TikTok) | عقد في `ports/` + adapter + `api/accounts.rs` |
| تحسين الهوك | `domain/hook_intro.rs` (الاختيار)، `sentences.rs` (الجمل)، `speech.rs` (فين يقص) + `adapters/hook_compiler/` (الرندر) + `features/studio/hook/` |
| فلتر أو تأثير فيديو | `adapters/ffmpeg_compositor.rs` + `features/editor/` |
| إعداد جديد | `domain/auth.rs` + `api/system.rs` + `features/settings/` |

**ملفات لسه كبيرة:** `EditorCanvas.tsx`، `TemplateStudioPage.tsx`، `ffmpeg_compositor.rs`،

**التنقل:** القائمة الجانبية `app/AppSidebar.tsx`، وصفحة «مكتبتي» `features/queue/LibraryPage.tsx`،
والقوالب الجاهزة `domain/starter_templates.rs`.
`sqlite_store.rs`، `self_update.rs`، `workspace.rs`. كل واحد موضوع واحد، فيتقسم لما نشتغل فيه.

خطة الميزات الجاية في [ROADMAP.md](ROADMAP.md).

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

1. ~~إعادة تنظيم: نقل وتقسيم من غير تغيير سلوك، واختبار قواعد الاستيراد.~~ اتعمل.
2. CI يشغل الاختبارات.
3. تخفيف المحركات (quickjs، silencedetect، FFmpeg shared)، كل واحدة لوحدها بقياس قبل وبعد.
