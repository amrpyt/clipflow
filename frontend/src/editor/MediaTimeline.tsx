import { useEffect, useRef, useState, type ComponentProps } from "react";
import { Timeline } from "./Timeline";
import { api } from "../api";
import { fmtClipTime } from "../types";
import { parseYouTubeVideoId } from "../components/hookPreview";

const origin = "https://www.youtube-nocookie.com";
type AudioData = Awaited<ReturnType<typeof api.waveform>>;
const cache = new Map<string, { expires: number; result: Promise<AudioData> }>();

function loadAudio(id: string, url: string) {
  const hit = cache.get(id);
  if (hit && hit.expires > Date.now()) return hit.result;
  if (cache.size >= 12) cache.delete(cache.keys().next().value!);
  const result = api.waveform(url).then(data => {
    if (!data.peaks.length || !(data.durationSec > 0)) throw new Error();
    return data;
  }).catch(error => {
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

export function MediaTimeline({url, previewId, peaks, live = false, onDuration, onPick, ...range}: Props) {
  const id = url && parseYouTubeVideoId(url);
  const frame = useRef<HTMLIFrameElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const [position, setPosition] = useState(0);
  const [audio, setAudio] = useState<AudioData | null>();
  const [retry, setRetry] = useState(0);
  const [failed, setFailed] = useState(false);
  const [playerDuration, setPlayerDuration] = useState(0);
  const [broadcast, setBroadcast] = useState(live);
  const {durationSec: duration, startSec, endSec, onChangeRange} = range;
  const measured = playerDuration || duration || audio?.durationSec || 0;
  useEffect(() => {
    if (measured > 0 && (measured !== duration || broadcast !== live)) onDuration?.(measured, broadcast);
  }, [measured, duration, broadcast, live, onDuration]);

  useEffect(() => {
    if (!url || !id || broadcast) return;
    let active = true;
    setAudio(undefined);
    loadAudio(id, url).then(data => { if (active) setAudio(data); },
      () => { if (active) setAudio(null); });
    return () => { active = false; };
  }, [url, id, retry, broadcast]);

  function send(message: object) {
    frame.current?.contentWindow?.postMessage(JSON.stringify(message), origin);
  }
  useEffect(() => {
    if (!id) return;
    function receive(event: MessageEvent) {
      if (event.origin !== origin || event.source !== frame.current?.contentWindow) return;
      let message;
      try { message = JSON.parse(event.data); } catch { return; }
      if (message?.event === "onError") setFailed(true);
      if (!["initialDelivery","infoDelivery"].includes(message?.event)) return;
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
    if (id) send({event:"command",func:"seekTo",args:[sec,true]});
  }
  const button = "rounded-lg border border-slate-200 bg-white px-3 py-2 text-indigo-700 hover:bg-indigo-50 disabled:opacity-40";
  const player = "mx-auto aspect-video w-full max-w-lg rounded-xl bg-black";
  return <div className="space-y-3 text-xs font-medium text-slate-600">
    {id && <iframe ref={frame} title="معاينة الفيديو" className={player} allowFullScreen
      src={origin+"/embed/"+id+"?enablejsapi=1&playsinline=1&origin="+encodeURIComponent(location.origin)}
      onLoad={() => {
        send({event:"listening", id:12, channel:"widget"});
        send({event:"command",func:"addEventListener",args:["onError"]});
      }} />}
    {previewId && <video ref={video} className={player} controls preload="metadata"
      src={"/api/local/preview/"+previewId} onError={() => setFailed(true)}
      onTimeUpdate={e => setPosition(e.currentTarget.currentTime)} />}
    {duration > 0 && <>
      <div className="flex flex-wrap items-center justify-center gap-2">
        <button type="button" className={button} onClick={() => seek(startSec)}>روح للبداية</button>
        <button type="button" className={button} data-testid="trim-start-here" disabled={position >= duration}
          onClick={() => onChangeRange(position, endSec > position ? endSec : Math.min(duration, position+120))}>ابدأ من هنا</button>
        <b dir="ltr" className="font-mono text-rose-600">{fmtClipTime(position)}</b>
        <button type="button" className={button} disabled={position <= startSec}
          onClick={() => onChangeRange(startSec, Math.min(position,duration))}>انتهي هنا</button>
        <button type="button" className={button} onClick={() => seek(endSec)}>روح للنهاية</button>
      </div>
      <Timeline {...range} position={position} onSeek={seek} peaks={peaks ?? (broadcast ? [] : audio?.peaks) ?? []}/>
    </>}
    <div role="status" className="flex flex-wrap items-center justify-center gap-2">
      {!duration && "مدة الفيديو مش متاحة حاليًا."}
      {failed && "تعذّر التشغيل هنا."}
      {broadcast ? "بث مباشر • الرجوع حسب المتاح في المشغّل. الموجة الصوتية بعد انتهاء البث." :
        url && audio === undefined ? "جاري تحليل الصوت… تقدر تحدد التوقيت دلوقتي لو المدة ظهرت." :
        (audio === null || peaks?.length === 0) && <>الموجة الصوتية مش متاحة.
          {url && <button type="button" data-testid="retry-audio" className={button} onClick={() => setRetry(n => n+1)}>إعادة تحميل الصوت</button>}</>}
      {(failed || audio === null || !duration) && onPick && <button type="button" className={button} onClick={onPick}>استخدم ملف من جهازك</button>}
    </div>
  </div>;
}
