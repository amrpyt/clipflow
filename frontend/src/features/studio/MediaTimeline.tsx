import { useEffect, useRef, useState, type ComponentProps } from "react";
import { api } from "@/shared/api";
import { Button } from "@/shared/ui/base/buttons/button";
import { parseYouTubeVideoId } from "@/shared/lib/hookPreview";
import { fmtClipTime } from "@/shared/types";
import { Timeline } from "./Timeline";

const origin = "https://www.youtube-nocookie.com";
type AudioData = Awaited<ReturnType<typeof api.waveform>>;
const cache = new Map<string, { expires: number; result: Promise<AudioData> }>();

function loadAudio(id: string, url: string) {
  const hit = cache.get(id);
  if (hit && hit.expires > Date.now()) return hit.result;
  if (cache.size >= 12) cache.delete(cache.keys().next().value!);
  const result = api
    .waveform(url)
    .then((data) => {
      if (!data.peaks.length || !(data.durationSec > 0)) throw new Error();
      return data;
    })
    .catch((error) => {
      if (cache.get(id)?.result === result) cache.delete(id);
      throw error;
    });
  cache.set(id, { expires: Date.now() + 900000, result });
  return result;
}

type Props = Omit<ComponentProps<typeof Timeline>, "position" | "onSeek" | "peaks"> & {
  url?: string;
  previewId?: string;
  peaks?: number[];
  live?: boolean;
  onDuration?: (duration: number, live: boolean) => void;
  onPick?: () => void;
};

export function MediaTimeline({
  url,
  previewId,
  peaks,
  live = false,
  onDuration,
  onPick,
  ...range
}: Props) {
  const id = url && parseYouTubeVideoId(url);
  const frame = useRef<HTMLIFrameElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const [position, setPosition] = useState(0);
  const [audio, setAudio] = useState<AudioData | null>();
  const [retry, setRetry] = useState(0);
  const [failed, setFailed] = useState(false);
  const [playerDuration, setPlayerDuration] = useState(0);
  const [broadcast, setBroadcast] = useState(live);
  const { durationSec: duration, startSec, endSec, onChangeRange } = range;
  const measured = playerDuration || duration || audio?.durationSec || 0;

  useEffect(() => {
    if (measured > 0 && (measured !== duration || broadcast !== live)) {
      onDuration?.(measured, broadcast);
    }
  }, [measured, duration, broadcast, live, onDuration]);

  useEffect(() => {
    if (!url || !id || broadcast) return;
    let active = true;
    setAudio(undefined);
    loadAudio(id, url).then(
      (data) => {
        if (active) setAudio(data);
      },
      () => {
        if (active) setAudio(null);
      },
    );
    return () => {
      active = false;
    };
  }, [url, id, retry, broadcast]);

  function send(message: object) {
    frame.current?.contentWindow?.postMessage(JSON.stringify(message), origin);
  }

  useEffect(() => {
    if (!id) return;
    function receive(event: MessageEvent) {
      if (event.origin !== origin || event.source !== frame.current?.contentWindow) return;
      let message;
      try {
        message = JSON.parse(event.data);
      } catch {
        return;
      }
      if (message?.event === "onError") setFailed(true);
      if (!["initialDelivery", "infoDelivery"].includes(message?.event)) return;
      const info = message.info;
      if (!info || (info.videoData?.video_id && info.videoData.video_id !== id)) return;
      if (typeof info.videoData?.isLive === "boolean") setBroadcast(info.videoData.isLive);
      if (Number.isFinite(info.duration) && info.duration > 0) setPlayerDuration(info.duration);
      if (Number.isFinite(info.currentTime)) setPosition(info.currentTime);
    }
    window.addEventListener("message", receive);
    return () => window.removeEventListener("message", receive);
  }, [id]);

  function seek(sec: number) {
    setPosition(sec);
    if (video.current) video.current.currentTime = sec;
    if (id) send({ event: "command", func: "seekTo", args: [sec, true] });
  }

  const player = "mx-auto aspect-video w-full max-w-lg rounded-xl bg-black";

  return (
    <div className="space-y-3 text-caption-1-medium text-text-secondary">
      {id && (
        <iframe
          ref={frame}
          title="معاينة الفيديو"
          className={player}
          allowFullScreen
          src={
            origin +
            "/embed/" +
            id +
            "?enablejsapi=1&playsinline=1&origin=" +
            encodeURIComponent(location.origin)
          }
          onLoad={() => {
            send({ event: "listening", id: 12, channel: "widget" });
            send({ event: "command", func: "addEventListener", args: ["onError"] });
          }}
        />
      )}
      {previewId && (
        <video
          ref={video}
          className={player}
          controls
          preload="metadata"
          src={api.localPreviewUrl(previewId)}
          onError={() => setFailed(true)}
          onTimeUpdate={(e) => setPosition(e.currentTarget.currentTime)}
        />
      )}
      {duration > 0 && (
        <>
          <div className="flex flex-wrap items-center justify-center gap-2">
            <Button type="button" variant="secondary" size="xs" onClick={() => seek(startSec)}>
              روح للبداية
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="xs"
              data-testid="trim-start-here"
              disabled={position >= duration}
              onClick={() =>
                onChangeRange(position, endSec > position ? endSec : Math.min(duration, position + 120))
              }
            >
              ابدأ من هنا
            </Button>
            <b dir="ltr" className="font-mono text-status-rose-text tabular-nums">
              {fmtClipTime(position)}
            </b>
            <Button
              type="button"
              variant="secondary"
              size="xs"
              disabled={position <= startSec}
              onClick={() => onChangeRange(startSec, Math.min(position, duration))}
            >
              انتهي هنا
            </Button>
            <Button type="button" variant="secondary" size="xs" onClick={() => seek(endSec)}>
              روح للنهاية
            </Button>
          </div>
          <Timeline
            {...range}
            position={position}
            onSeek={seek}
            peaks={peaks ?? (broadcast ? [] : audio?.peaks) ?? []}
          />
        </>
      )}
      <div role="status" className="flex flex-wrap items-center justify-center gap-2">
        {!duration && "مدة الفيديو غير متاحة حالياً."}
        {failed && "تعذّر التشغيل هنا."}
        {broadcast ? (
          "بث مباشر • الرجوع حسب المتاح في المشغّل. الموجة الصوتية تظهر بعد انتهاء البث."
        ) : url && audio === undefined ? (
          "جاري تحليل الصوت… يمكنك تحديد التوقيت الآن إذا ظهرت المدة."
        ) : (
          (audio === null || peaks?.length === 0) && (
            <>
              <span>الموجة الصوتية غير متاحة حالياً.</span>
              {url && (
                <Button
                  type="button"
                  variant="secondary"
                  size="xs"
                  data-testid="retry-audio"
                  onClick={() => setRetry((n) => n + 1)}
                >
                  إعادة تحميل الصوت
                </Button>
              )}
            </>
          )
        )}
        {(failed || audio === null || !duration) && onPick && (
          <Button type="button" variant="secondary" size="xs" onClick={onPick}>
            استخدم ملف من جهازك
          </Button>
        )}
      </div>
    </div>
  );
}
