/**
 * Detect YouTube anti-bot / sign-in / cookie verification errors.
 * Avoids false positives on GitHub 403 rate limits or local cookies.txt upload errors.
 */
export function isBotCheckError(raw: string | null | undefined): boolean {
  if (!raw) return false;
  const low = raw.toLowerCase();
  if (low.includes("github")) return false;
  return (
    low.includes("sign in to confirm") ||
    low.includes("not a bot") ||
    low.includes("confirm you") ||
    low.includes("use --cookies") ||
    (low.includes("http error 403") && (low.includes("youtube") || low.includes("yt-dlp") || low.includes("googlevideo")))
  );
}

const DOMAIN_PREFIX_RE =
  /^(?:not found|invalid input|external tool error|storage error|youtube api error|io error):\s*/i;

/**
 * Translate raw backend / yt-dlp / FFmpeg / network / updater errors into clear, actionable Arabic.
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

  // DNS / offline / transient network drops (e.g. Windows [Errno 11001] getaddrinfo failed)
  if (
    low.includes("getaddrinfo failed") ||
    low.includes("failed to resolve") ||
    low.includes("temporary failure in name resolution") ||
    low.includes("name or service not known") ||
    low.includes("network is unreachable") ||
    low.includes("failed to fetch") ||
    low.includes("transporterror") ||
    low.includes("connection reset") ||
    low.includes("connection aborted") ||
    low.includes("connection refused") ||
    low.includes("remote end closed") ||
    low.includes("unable to download api page") ||
    low.includes("unable to download webpage")
  ) {
    return {
      friendly: "انقطع الاتصال بالإنترنت أو الـ DNS مؤقتاً — تأكد من الواي فاي واضغط «إعادة المحاولة».",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (low.includes("timed out") || low.includes("timeout")) {
    return {
      friendly: "انتهت مهلة الاتصال بالخادم — تأكد من استقرار الإنترنت وحاول تاني.",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (
    low.includes("http error 429") ||
    low.includes("too many requests") ||
    (low.includes("github") && (low.includes("403") || low.includes("rate limit")))
  ) {
    return {
      friendly: "الخادم حدّ الطلبات مؤقتاً (Rate Limit) — استنى دقيقة وحاول تاني.",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (low.includes("http 503") || low.includes("http error 503") || low.includes("service unavailable")) {
    return {
      friendly: "السيرفر مشغول مؤقتاً (503) — اضغط «إعادة المحاولة» بعد لحظات.",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (
    low.includes("no arabic or english transcript") ||
    (low.includes("transcript") && low.includes("not found"))
  ) {
    return {
      friendly: "مفيش ترانسكريبت عربي أو إنجليزي متاح على يوتيوب للفيديو ده حالياً.",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (low.includes("access is denied") || low.includes("os error 5") || low.includes("permission denied")) {
    return {
      friendly: "مفيش صلاحية كتابة في المجلد ده — جرّب مجلد تاني أو شغّل المثبّت الرسمي.",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (low.includes("no space left") || low.includes("os error 112") || low.includes("not enough space")) {
    return {
      friendly: "مساحة القرص ممتلئة — فضّي مساحة على الجهاز وحاول تاني.",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (low.includes("invalid_grant") || low.includes("authorization expired") || low.includes("no refresh token")) {
    return {
      friendly: "انتهت جلسة ربط قناة يوتيوب — أعد ربط القناة من الإعدادات.",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (low.includes("previous update backup still exists")) {
    return {
      friendly: "يوجد ملف نسخة احتياطية من تحديث سابق — أعد تشغيل ClipFlow أو حمّل آخر نسخة من GitHub.",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (low.includes("missing verified release signature") || low.includes("unverifiable update")) {
    return {
      friendly: "تعذر التحقق من توقيع التحديث تلقائياً — تقدر تحمّل آخر إصدار مباشرة من GitHub.",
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

  if (low.includes("ffmpeg exited with code")) {
    const isDownload = low.includes("hls") || low.includes("youtube") || low.includes("yt-dlp") || low.includes("http");
    return {
      friendly: isDownload
        ? "انقطع الاتصال المؤقت من يوتيوب أثناء التحميل — اضغط «إعادة المحاولة»، ولو بتحمّل عدة فيديوهات معاً قلّل العدد من الإعدادات."
        : "تعذر إتمام معالجة الفيديو عبر FFmpeg — اضغط «إعادة المحاولة» أو راجع التفاصيل التقنية.",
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
      friendly: "الأدوات الأساسية (FFmpeg / yt-dlp) غير جاهزة بعد — راجع شريط تجهيز الأدوات بالأعلى واضغط «إعادة المحاولة».",
      technical: clean,
      isBotCheck: false,
    };
  }

  if (
    low.includes("no such file") ||
    low.includes("cannot find the file") ||
    low.includes("does not exist") ||
    low.includes("os error 2") ||
    low.includes("الملف غير موجود")
  ) {
    return {
      friendly: "تعذر العثور على الملف المطلوب — تأكد إنه لسه موجود على الجهاز.",
      technical: clean,
      isBotCheck: false,
    };
  }

  // Strip backend DomainError prefixes so Arabic backend errors surface directly.
  const stripped = clean.replace(DOMAIN_PREFIX_RE, "").trim();
  const hasArabic = /[\u0600-\u06FF]/.test(stripped);
  if (hasArabic) {
    return { friendly: stripped, technical: stripped !== clean ? clean : null, isBotCheck: false };
  }

  return {
    friendly: "حصلت مشكلة أثناء المعالجة — تقدر تعيد المحاولة أو تشوف التفاصيل التقنية.",
    technical: clean,
    isBotCheck: false,
  };
}
