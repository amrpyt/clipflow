/**
 * Detect YouTube anti-bot / sign-in / cookie verification errors.
 */
export function isBotCheckError(raw: string | null | undefined): boolean {
  if (!raw) return false;
  const low = raw.toLowerCase();
  return (
    low.includes("sign in to confirm") ||
    low.includes("not a bot") ||
    low.includes("cookies") ||
    low.includes("confirm you") ||
    low.includes("http error 403")
  );
}

/**
 * Translate common raw backend / yt-dlp / FFmpeg errors into clean, actionable Arabic.
 */
export function localizeError(raw: string | null | undefined): {
  friendly: string;
  technical: string | null;
  isBotCheck: boolean;
} {
  if (!raw || !raw.trim()) {
    return { friendly: "حدث خطأ غير متوقع.", technical: null, isBotCheck: false };
  }
  const clean = raw.trim();
  if (isBotCheckError(clean)) {
    return {
      friendly:
        "يوتيوب طلب تأكيد إنك مش روبوت على الفيديو ده. فعّل الكوكيز بضغطة واحدة تحت وهنكمل تلقائياً.",
      technical: clean,
      isBotCheck: true,
    };
  }
  const low = clean.toLowerCase();
  if (low.includes("cancelled by user") || low.includes("ملغي")) {
    return { friendly: "تم إلغاء المهمة.", technical: null, isBotCheck: false };
  }
  if (low.includes("ffmpeg exited with code")) {
    return {
      friendly:
        "انقطع الاتصال المؤقت من يوتيوب أثناء التحميل — اضغط «إعادة المحاولة»، ولو بتحمّل عدة فيديوهات معاً قلّل العدد من الإعدادات.",
      technical: clean,
      isBotCheck: false,
    };
  }
  if (low.includes("requested format is not available")) {
    return {
      friendly: "الجودة المطلوبة غير متوفرة حالياً لهذا الفيديو — جرّب جودة أقل أو إعادة المحاولة.",
      technical: clean,
      isBotCheck: false,
    };
  }
  if (low.includes("private video") || low.includes("video unavailable")) {
    return {
      friendly: "الفيديو غير متاح أو خاص على يوتيوب.",
      technical: clean,
      isBotCheck: false,
    };
  }
  if (low.includes("not found yet — wait for first-run setup")) {
    return {
      friendly: "الأدوات لسه بتتحمل لأول مرة — استنى ثواني وجرب تاني.",
      technical: clean,
      isBotCheck: false,
    };
  }
  if (
    low.includes("error splitting the argument list") ||
    low.includes("option not found") ||
    low.includes("unrecognized option")
  ) {
    return {
      friendly: "نسخة FFmpeg على الجهاز لم تقبل أحد خيارات المعالجة — حدّث ClipFlow لآخر إصدار وجرب تاني.",
      technical: clean,
      isBotCheck: false,
    };
  }
  if (low.includes("no such file") || low.includes("not found")) {
    return {
      friendly: "تعذر العثور على الملف المطلوب — تأكد إنه لسه موجود على الجهاز.",
      technical: clean,
      isBotCheck: false,
    };
  }
  // If already predominantly Arabic, show as-is without duplicating technical box
  const hasArabic = /[\u0600-\u06FF]/.test(clean);
  if (hasArabic && !low.includes("external tool error:") && !low.includes("error:")) {
    return { friendly: clean, technical: null, isBotCheck: false };
  }
  return {
    friendly: "حصلت مشكلة أثناء المعالجة — تقدر تعيد المحاولة أو تشوف التفاصيل التقنية.",
    technical: clean,
    isBotCheck: false,
  };
}
