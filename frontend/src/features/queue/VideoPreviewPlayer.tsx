import React, { useEffect, useRef, useState } from "react";
import {
  RiForward5Line,
  RiFullscreenLine,
  RiPauseFill,
  RiPlayFill,
  RiReplay5Line,
  RiVolumeMuteLine,
  RiVolumeUpLine,
} from "@remixicon/react";
import { fmtTime } from "@/shared/types";

interface Props {
  src: string;
  title?: string;
  onError?: () => void;
}

const SPEEDS = [1, 1.25, 1.5, 2] as const;

/**
 * Production-grade custom HTML5 Video Preview Player:
 * - Clean cinema frame (supports 16:9 and 9:16 Shorts automatically)
 * - Play/Pause, ±5s skip, smooth scrub bar, playback speed (1x–2x), volume, fullscreen
 * - Keyboard shortcuts: Space (Play/Pause), Left/Right (±5s), M (Mute), F (Fullscreen)
 */
export const VideoPreviewPlayer: React.FC<Props> = ({ src, title, onError }) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);

  const [playing, setPlaying] = useState(true);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [muted, setMuted] = useState(false);
  const [volume, setVolume] = useState(1);
  const [speedIdx, setSpeedIdx] = useState(0);

  function togglePlay() {
    const v = videoRef.current;
    if (!v) return;
    if (v.paused) {
      void v.play();
    } else {
      v.pause();
    }
  }

  function skip(delta: number) {
    const v = videoRef.current;
    if (!v) return;
    v.currentTime = Math.max(0, Math.min(v.duration || 0, v.currentTime + delta));
  }

  function cycleSpeed() {
    const next = (speedIdx + 1) % SPEEDS.length;
    setSpeedIdx(next);
    if (videoRef.current) {
      videoRef.current.playbackRate = SPEEDS[next];
    }
  }

  function toggleMute() {
    const v = videoRef.current;
    if (!v) return;
    v.muted = !v.muted;
    setMuted(v.muted);
  }

  function toggleFullscreen() {
    const el = containerRef.current;
    if (!el) return;
    if (document.fullscreenElement) {
      void document.exitFullscreen();
    } else {
      void el.requestFullscreen();
    }
  }

  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || tag === "BUTTON"
        || target?.isContentEditable) return;
      if (e.code === "Space") {
        e.preventDefault();
        togglePlay();
      } else if (e.code === "ArrowRight") {
        e.preventDefault();
        skip(5);
      } else if (e.code === "ArrowLeft") {
        e.preventDefault();
        skip(-5);
      } else if (e.code === "KeyM") {
        e.preventDefault();
        toggleMute();
      } else if (e.code === "KeyF") {
        e.preventDefault();
        toggleFullscreen();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const progressPct = duration > 0 ? Math.min(100, (currentTime / duration) * 100) : 0;

  return (
    <div
      ref={containerRef}
      dir="ltr"
      className="group relative overflow-hidden rounded-2xl bg-slate-950 shadow-inner select-none"
    >
      <video
        ref={videoRef}
        src={src}
        autoPlay
        playsInline
        onClick={togglePlay}
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime)}
        onLoadedMetadata={(e) => setDuration(e.currentTarget.duration || 0)}
        onError={onError}
        aria-label={title || "Video preview"}
        className="mx-auto max-h-[70vh] w-full cursor-pointer bg-black object-contain"
      />
      {!playing && (
        <button
          type="button"
          onClick={togglePlay}
          aria-label="تشغيل"
          className="absolute inset-0 flex items-center justify-center bg-black/25 transition"
        >
          <span className="flex h-16 w-16 items-center justify-center rounded-full bg-violet-600/95 text-white shadow-xl backdrop-blur-xs transition hover:scale-105">
            <RiPlayFill className="ml-1 h-7 w-7" />
          </span>
        </button>
      )}
      <div className="space-y-2 bg-gradient-to-t from-black/90 via-black/70 to-transparent px-4 pt-6 pb-3 text-white">
        <div
          className="relative h-2 w-full cursor-pointer rounded-full bg-white/20"
        >
          <div
            className="h-full rounded-full bg-gradient-to-r from-violet-500 to-indigo-400"
            style={{ width: `${progressPct}%` }}
          />
          <div
            className="absolute top-1/2 h-3.5 w-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white bg-violet-600 shadow"
            style={{ left: `${progressPct}%` }}
          />
          <input
            type="range"
            aria-label="موضع تشغيل الفيديو"
            aria-valuetext={fmtTime(currentTime)}
            min={0}
            max={Math.max(duration, 1)}
            step={0.1}
            value={Math.min(currentTime, Math.max(duration, 1))}
            disabled={duration <= 0}
            onChange={(e) => {
              if (videoRef.current) videoRef.current.currentTime = Number(e.target.value);
            }}
            className="absolute inset-0 z-10 h-full w-full cursor-pointer opacity-0 focus-visible:opacity-100 focus-visible:accent-violet-500 disabled:cursor-default"
          />
        </div>
        <div className="flex items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={togglePlay}
              className="rounded-lg p-1.5 hover:bg-white/15"
              title="تشغيل / إيقاف (Space)"
            >
              {playing ? <RiPauseFill className="h-4 w-4" /> : <RiPlayFill className="h-4 w-4" />}
            </button>
            <button
              type="button"
              onClick={() => skip(-5)}
              className="rounded-lg p-1.5 hover:bg-white/15"
              title="رجوع 5 ثوانٍ"
            >
              <RiReplay5Line className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => skip(5)}
              className="rounded-lg p-1.5 hover:bg-white/15"
              title="تقديم 5 ثوانٍ"
            >
              <RiForward5Line className="h-3.5 w-3.5" />
            </button>
            <span className="ml-1 font-mono text-[14px] text-white/85">
              {fmtTime(currentTime)} / {fmtTime(duration)}
            </span>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={cycleSpeed}
              className="rounded-lg bg-white/15 px-2 py-1 font-mono text-[14px] font-bold hover:bg-white/25"
              title="سرعة التشغيل"
            >
              {SPEEDS[speedIdx]}x
            </button>

            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={toggleMute}
                className="rounded-lg p-1.5 hover:bg-white/15"
                title="كتم الصوت (M)"
              >
                {muted || volume === 0 ? <RiVolumeMuteLine className="h-4 w-4" /> : <RiVolumeUpLine className="h-4 w-4" />}
              </button>
              <input
                type="range"
                min={0}
                max={1}
                step={0.05}
                value={muted ? 0 : volume}
                onChange={(e) => {
                  const val = Number(e.target.value);
                  setVolume(val);
                  setMuted(val === 0);
                  if (videoRef.current) {
                    videoRef.current.volume = val;
                    videoRef.current.muted = val === 0;
                  }
                }}
                className="w-16 accent-violet-500"
              />
            </div>

            <button
              type="button"
              onClick={toggleFullscreen}
              className="rounded-lg p-1.5 hover:bg-white/15"
              title="ملء الشاشة (F)"
            >
              <RiFullscreenLine className="h-4 w-4" />
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
