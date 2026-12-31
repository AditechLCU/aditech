import { open } from "@tauri-apps/plugin-dialog";
import { FileText } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, Card } from "../components/ui";
import { baseName, Check, EngineGate, explain, FileList, JobResults, Num, Opt, OutputDir, reportQueued, Sel, Slider, StartBar, Txt, useApp, useFiles } from "../components/tool";
import { useI18n } from "../i18n";
import { api, formatBytes } from "../services/api";
import type { MediaInfo } from "../types";
import { Stat } from "./ImagePage";

const VIDEO_IN = ["mp4", "mkv", "avi", "mov", "wmv", "webm", "flv", "mpeg", "mpg", "m4v", "3gp", "ts", "mts", "m2ts", "vob", "ogv", "gif"];
const AUDIO_IN = ["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aiff", "aif", "amr", "ac3", "ape", "wv", "mka"];
const VIDEO_OUT = ["mp4", "mkv", "webm", "mov", "avi", "wmv", "flv", "mpeg", "3gp", "ts"];
const AUDIO_OUT = ["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aiff", "amr"];

type Op = "convert" | "extract_audio" | "merge" | "gif" | "subtitles_burn" | "subtitles_add" | "subtitles_extract";

export function MediaPage({ kind }: { kind: "audio" | "video" }) {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const video = kind === "video";
  const [op, setOp] = useState<Op>("convert");
  const [o, setO] = useState({
    format: video ? "mp4" : "mp3", video_codec: "auto", audio_codec: "auto", resolution: "source", fps: 0, quality: 70,
    video_bitrate: 0, audio_bitrate: 0, sample_rate: 0, channels: 0, start: "", end: "", volume_db: 0, normalize: false, denoise: false,
    aspect: "source", aspect_mode: "pad", subtitle_file: "", remove_audio: false, strip_metadata: false,
    title: "", artist: "", album: "", year: "", comment: "", gif_fps: 12, gif_width: 480, output_dir: "", suffix: "",
  });
  const set = (p: Partial<typeof o>) => setO((v) => ({ ...v, ...p }));
  const [info, setInfo] = useState<MediaInfo | null>(null);
  const [frame, setFrame] = useState("");
  const first = f.files[0];

  useEffect(() => {
    setInfo(null);
    setFrame("");
    if (!first) return;
    let alive = true;
    api.probeMedia(first).then((i) => alive && setInfo(i)).catch(() => {});
    if (video) api.mediaFrame(first, 1, 480).then((d) => alive && setFrame(d)).catch(() => {});
    return () => { alive = false; };
  }, [first, video]);

  const ops: [Op, string][] = video
    ? [["convert", t("media.convert")], ["extract_audio", t("media.extract_audio")], ["merge", t("media.merge")], ["gif", t("media.gif")], ["subtitles_burn", t("media.sub_burn")], ["subtitles_add", t("media.sub_add")], ["subtitles_extract", t("media.sub_extract")]]
    : [["convert", t("media.convert")], ["merge", t("media.merge")]];
  const audioOnly = !video || op === "extract_audio";
  const outFormats = op === "gif" ? ["gif"] : op === "subtitles_extract" ? ["srt"] : audioOnly ? AUDIO_OUT : VIDEO_OUT;
  useEffect(() => {
    if (!outFormats.includes(o.format)) set({ format: outFormats[0] });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [op]);

  const start = async () => {
    const options = { ...o, op };
    try {
      if (op === "merge") {
        const q = await api.mergeMedia(f.files, options);
        reportQueued(t, toast, [q]);
      } else reportQueued(t, toast, await api.convertMedia(f.files, options));
    } catch (e) {
      toast(false, explain(t, String(e)).text);
    }
  };
  const pickSub = async () => {
    const r = await open({ filters: [{ name: "Subtitles", extensions: ["srt", "ass", "ssa", "vtt"] }] });
    if (typeof r === "string") set({ subtitle_file: r });
  };
  const vstream = info?.streams.find((s) => s.kind === "video");
  const astream = info?.streams.find((s) => s.kind === "audio");

  return (
    <div className="space-y-5">
      <EngineGate ids={["ffmpeg"]} />
      <Card title={t("pdf.what")}>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          {ops.map(([v, l]) => (
            <button key={v} onClick={() => setOp(v)} className={`rounded-xl border px-3 py-3 text-left text-sm transition-colors ${v === op ? "border-gold-500 bg-gold-500/10 text-gold-200" : "border-ink-700 hover:border-ink-500"}`}>{l}</button>
          ))}
        </div>
      </Card>
      <FileList files={f.files} onAdd={f.add} onRemove={f.remove} onClear={f.clear} exts={video ? VIDEO_IN : [...AUDIO_IN, ...VIDEO_IN]} folders title={op === "merge" ? t("pdf.order_hint", { n: f.files.length }) : undefined} />
      {info && (
        <Card title={baseName(first)}>
          <div className="flex flex-wrap gap-4">
            {frame && <img src={frame} alt="" className="h-28 rounded-lg border border-ink-700" />}
            <div className="grid flex-1 grid-cols-2 gap-2 text-sm sm:grid-cols-4">
              <Stat k={t("media.duration")} v={fmtTime(info.duration)} />
              <Stat k={t("media.size")} v={formatBytes(info.size)} />
              {vstream && <Stat k={t("media.video")} v={`${vstream.codec} ${vstream.width}×${vstream.height} ${vstream.fps ? vstream.fps.toFixed(2) + "fps" : ""}`} />}
              {astream && <Stat k={t("media.audio")} v={`${astream.codec} ${astream.sample_rate / 1000}kHz ${astream.channels}ch`} />}
            </div>
          </div>
        </Card>
      )}
      <Card title={t("tool.options")}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <Opt label={t("opt.format")}><Sel value={o.format} onChange={(v) => set({ format: v })} options={outFormats.map((x) => [x, x.toUpperCase()] as [string, string])} /></Opt>
          {op === "gif" && <>
            <Opt label="FPS"><Num value={o.gif_fps} onChange={(v) => set({ gif_fps: v })} min={1} max={50} /></Opt>
            <Opt label={t("img.width")}><Num value={o.gif_width} onChange={(v) => set({ gif_width: v })} min={32} max={1920} /></Opt>
          </>}
          {!audioOnly && op !== "gif" && op !== "subtitles_extract" && <>
            <Opt label={t("media.vcodec")}><Sel value={o.video_codec} onChange={(v) => set({ video_codec: v })} options={[["auto", t("opt.auto")], ["copy", t("media.copy")], ["h264", "H.264"], ["h265", "H.265 / HEVC"], ["vp9", "VP9"], ["av1", "AV1"], ["mpeg4", "MPEG-4"]]} /></Opt>
            <Opt label={t("media.resolution")}><Sel value={o.resolution} onChange={(v) => set({ resolution: v })} options={[["source", t("media.source")], ["2160", "4K 2160p"], ["1440", "1440p"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["360", "360p"]]} /></Opt>
            <Opt label="FPS" hint={t("media.fps_hint")}><Num value={o.fps} onChange={(v) => set({ fps: v })} min={0} max={240} /></Opt>
            <Opt label={t("media.aspect")}><Sel value={o.aspect} onChange={(v) => set({ aspect: v })} options={[["source", t("media.source")], ["16:9", "16:9"], ["4:3", "4:3"], ["1:1", "1:1"], ["9:16", "9:16"]]} /></Opt>
            {o.aspect !== "source" && <Opt label={t("media.aspect_mode")}><Sel value={o.aspect_mode} onChange={(v) => set({ aspect_mode: v })} options={[["pad", t("media.pad")], ["crop", t("media.crop")]]} /></Opt>}
            <Opt label={t("opt.quality")} hint={t("media.quality_hint")}><Slider value={o.quality} onChange={(v) => set({ quality: v })} min={1} max={100} /></Opt>
            <Opt label={t("media.vbitrate")} hint={t("media.bitrate_hint")}><Num value={o.video_bitrate} onChange={(v) => set({ video_bitrate: v })} min={0} max={200000} /></Opt>
          </>}
          {op !== "gif" && op !== "subtitles_extract" && <>
            <Opt label={t("media.acodec")}><Sel value={o.audio_codec} onChange={(v) => set({ audio_codec: v })} options={[["auto", t("opt.auto")], ["copy", t("media.copy")], ["aac", "AAC"], ["mp3", "MP3"], ["opus", "Opus"], ["vorbis", "Vorbis"], ["flac", "FLAC"], ["pcm", "PCM"]]} /></Opt>
            <Opt label={t("media.abitrate")}><Sel value={o.audio_bitrate} onChange={(v) => set({ audio_bitrate: v })} options={[[0, t("opt.auto")], [64, "64k"], [96, "96k"], [128, "128k"], [192, "192k"], [256, "256k"], [320, "320k"]]} /></Opt>
            <Opt label={t("media.sample_rate")}><Sel value={o.sample_rate} onChange={(v) => set({ sample_rate: v })} options={[[0, t("media.source")], [22050, "22.05 kHz"], [44100, "44.1 kHz"], [48000, "48 kHz"], [96000, "96 kHz"]]} /></Opt>
            <Opt label={t("media.channels")}><Sel value={o.channels} onChange={(v) => set({ channels: v })} options={[[0, t("media.source")], [1, "Mono"], [2, "Stereo"]]} /></Opt>
          </>}
          {op !== "merge" && op !== "subtitles_extract" && <>
            <Opt label={t("media.start")} hint="00:01:30 / 90"><Txt value={o.start} onChange={(v) => set({ start: v })} placeholder="0" /></Opt>
            <Opt label={t("media.end")}><Txt value={o.end} onChange={(v) => set({ end: v })} placeholder={info ? fmtTime(info.duration) : ""} /></Opt>
          </>}
          {op !== "gif" && op !== "subtitles_extract" && <Opt label={t("media.volume")}><Slider value={o.volume_db} onChange={(v) => set({ volume_db: v })} min={-20} max={20} suffix=" dB" /></Opt>}
          {(op === "subtitles_burn" || op === "subtitles_add") && (
            <Opt label={t("media.sub_file")} wide>
              <div className="flex gap-2">
                <Button onClick={pickSub}><FileText size={14} />{t("files.add")}</Button>
                <span className="min-w-0 flex-1 truncate self-center text-sm text-ink-300">{o.subtitle_file ? baseName(o.subtitle_file) : "—"}</span>
              </div>
            </Opt>
          )}
        </div>
        {op !== "gif" && op !== "subtitles_extract" && (
          <div className="mt-4 grid grid-cols-1 gap-2 sm:grid-cols-2 xl:grid-cols-4">
            <Check value={o.normalize} onChange={(v) => set({ normalize: v })} label={t("media.normalize")} />
            <Check value={o.denoise} onChange={(v) => set({ denoise: v })} label={t("media.denoise")} />
            {!audioOnly && <Check value={o.remove_audio} onChange={(v) => set({ remove_audio: v })} label={t("media.remove_audio")} />}
            <Check value={o.strip_metadata} onChange={(v) => set({ strip_metadata: v })} label={t("media.strip_meta")} />
          </div>
        )}
        {op !== "gif" && op !== "subtitles_extract" && (
          <details className="mt-5 rounded-xl border border-ink-800 px-4 py-3">
            <summary className="cursor-pointer text-sm text-ink-200">{t("media.tags")}</summary>
            <div className="mt-4 grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-5">
              <Opt label={t("media.title")}><Txt value={o.title} onChange={(v) => set({ title: v })} /></Opt>
              <Opt label={t("media.artist")}><Txt value={o.artist} onChange={(v) => set({ artist: v })} /></Opt>
              <Opt label={t("media.album")}><Txt value={o.album} onChange={(v) => set({ album: v })} /></Opt>
              <Opt label={t("media.year")}><Txt value={o.year} onChange={(v) => set({ year: v })} /></Opt>
              <Opt label={t("media.comment")}><Txt value={o.comment} onChange={(v) => set({ comment: v })} /></Opt>
            </div>
          </details>
        )}
        <div className="mt-5 grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <OutputDir value={o.output_dir} onChange={(v) => set({ output_dir: v })} />
          <Opt label={t("opt.suffix")}><Txt value={o.suffix} onChange={(v) => set({ suffix: v })} placeholder="-converted" /></Opt>
        </div>
        <p className="mt-4 text-xs text-ink-400">{t("media.hw_note")}</p>
      </Card>
      <StartBar count={f.files.length} onStart={start} disabled={(op === "merge" && f.files.length < 2) || ((op === "subtitles_burn" || op === "subtitles_add") && !o.subtitle_file)} />
      <JobResults tools={[kind]} />
    </div>
  );
}

export function fmtTime(s: number) {
  if (!Number.isFinite(s)) return "—";
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = Math.floor(s % 60);
  return `${h > 0 ? `${h}:` : ""}${String(m).padStart(h ? 2 : 1, "0")}:${String(sec).padStart(2, "0")}`;
}
