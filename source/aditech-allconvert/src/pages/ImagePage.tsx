import { GitCompare } from "lucide-react";
import { useState } from "react";
import { Button, Card } from "../components/ui";
import { Check, EngineGate, FileList, JobResults, Num, Opt, OutputDir, reportQueued, Sel, Slider, StartBar, Txt, useApp, useFiles } from "../components/tool";
import { useI18n } from "../i18n";
import { api } from "../services/api";
import type { Comparison, JobInfo } from "../types";

const READ = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "tiff", "tif", "ico", "tga", "dds", "exr", "hdr", "qoi", "pnm", "svg", "heic", "heif", "avif", "psd", "raw", "cr2", "nef", "arw", "dng"];
const WRITE = ["jpg", "png", "webp", "avif", "gif", "bmp", "tiff", "ico", "tga", "dds", "exr", "hdr", "qoi"];

export function ImagePage() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [o, setO] = useState({
    format: "webp", quality: 85, resizeMode: "none", width: 1920, height: 1080, percent: 50, noUpscale: true,
    crop: "", rotate: 0, flipH: false, flipV: false, dpi: 0, keepExif: false, background: "#ffffff",
    wmText: "", wmPos: "br", wmSize: 5, wmOpacity: 60, wmColor: "#ffffff", dds: "bc3", pngLevel: 2, outputDir: "", suffix: "",
  });
  const set = (p: Partial<typeof o>) => setO((v) => ({ ...v, ...p }));
  const [cmp, setCmp] = useState<{ job: JobInfo; r: Comparison } | null>(null);
  const lossy = ["jpg", "webp", "avif"].includes(o.format);

  const start = async () => {
    const options = {
      format: o.format, quality: lossy ? o.quality : 0,
      resize: { mode: o.resizeMode, width: o.width, height: o.height, percent: o.percent, no_upscale: o.noUpscale },
      crop: o.crop, rotate: o.rotate, flip_h: o.flipH, flip_v: o.flipV, dpi: o.dpi, keep_exif: o.keepExif, background: o.background,
      watermark: o.wmText.trim() ? { text: o.wmText, image: "", size: o.wmSize, opacity: o.wmOpacity / 100, position: o.wmPos, color: o.wmColor } : null,
      dds_format: o.dds, png_level: o.pngLevel, output_dir: o.outputDir, suffix: o.suffix,
    };
    reportQueued(t, toast, await api.convertImages(f.files, options));
  };

  const compare = async (j: JobInfo) => {
    try {
      setCmp({ job: j, r: await api.compareImages(j.input, j.output) });
    } catch (e) {
      toast(false, String(e));
    }
  };

  return (
    <div className="space-y-5">
      <EngineGate ids={["imagemagick"]} note="engine.im_note" />
      <FileList files={f.files} onAdd={f.add} onRemove={f.remove} onClear={f.clear} exts={READ} folders thumbs />
      <Card title={t("tool.options")}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <Opt label={t("opt.format")}>
            <Sel value={o.format} onChange={(v) => set({ format: v })} options={[["same", t("opt.same_format")], ...WRITE.map((w) => [w, w.toUpperCase()] as [string, string])]} />
          </Opt>
          {lossy && <Opt label={t("opt.quality")}><Slider value={o.quality} onChange={(v) => set({ quality: v })} min={1} max={100} /></Opt>}
          {o.format === "png" && <Opt label={t("img.png_level")}><Slider value={o.pngLevel} onChange={(v) => set({ pngLevel: v })} min={0} max={6} /></Opt>}
          {o.format === "dds" && (
            <Opt label={t("img.dds")}>
              <Sel value={o.dds} onChange={(v) => set({ dds: v })} options={[["bc1", "BC1 / DXT1"], ["bc3", "BC3 / DXT5"], ["bc5", "BC5 (normal maps)"], ["rgba", "RGBA"]]} />
            </Opt>
          )}
          <Opt label={t("img.resize")}>
            <Sel value={o.resizeMode} onChange={(v) => set({ resizeMode: v })} options={[["none", t("img.resize_none")], ["percent", t("img.resize_percent")], ["fit", t("img.resize_fit")], ["exact", t("img.resize_exact")], ["width", t("img.resize_width")], ["height", t("img.resize_height")]]} />
          </Opt>
          {o.resizeMode === "percent" && <Opt label="%"><Num value={o.percent} onChange={(v) => set({ percent: v })} min={1} max={1000} /></Opt>}
          {["fit", "exact", "width"].includes(o.resizeMode) && <Opt label={t("img.width")}><Num value={o.width} onChange={(v) => set({ width: v })} min={1} max={40000} /></Opt>}
          {["fit", "exact", "height"].includes(o.resizeMode) && <Opt label={t("img.height")}><Num value={o.height} onChange={(v) => set({ height: v })} min={1} max={40000} /></Opt>}
          {o.resizeMode !== "none" && <Check value={o.noUpscale} onChange={(v) => set({ noUpscale: v })} label={t("img.no_upscale")} />}
          <Opt label={t("img.crop")}>
            <Sel value={o.crop} onChange={(v) => set({ crop: v })} options={[["", t("img.crop_none")], ["1:1", "1:1"], ["4:3", "4:3"], ["3:2", "3:2"], ["16:9", "16:9"], ["9:16", "9:16"], ["4:5", "4:5"]]} />
          </Opt>
          <Opt label={t("img.rotate")}>
            <Sel value={o.rotate} onChange={(v) => set({ rotate: v })} options={[[0, "0°"], [90, "90°"], [180, "180°"], [270, "270°"]]} />
          </Opt>
          <Opt label={t("img.dpi")}><Num value={o.dpi} onChange={(v) => set({ dpi: v })} min={0} max={2400} placeholder="0" /></Opt>
          <Opt label={t("img.background")} hint={t("img.background_hint")}>
            <input type="color" className="h-9 w-full cursor-pointer rounded-lg border border-ink-600 bg-ink-850" value={o.background} onChange={(e) => set({ background: e.target.value })} />
          </Opt>
          <Check value={o.flipH} onChange={(v) => set({ flipH: v })} label={t("img.flip_h")} />
          <Check value={o.flipV} onChange={(v) => set({ flipV: v })} label={t("img.flip_v")} />
          <Check value={o.keepExif} onChange={(v) => set({ keepExif: v })} label={t("img.keep_exif")} />
        </div>
        <details className="mt-5 rounded-xl border border-ink-800 px-4 py-3">
          <summary className="cursor-pointer text-sm text-ink-200">{t("img.watermark")}</summary>
          <div className="mt-4 grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
            <Opt label={t("img.wm_text")} wide><Txt value={o.wmText} onChange={(v) => set({ wmText: v })} placeholder="© Aditech" /></Opt>
            <Opt label={t("img.wm_pos")}>
              <Sel value={o.wmPos} onChange={(v) => set({ wmPos: v })} options={[["br", t("pos.br")], ["bl", t("pos.bl")], ["tr", t("pos.tr")], ["tl", t("pos.tl")], ["center", t("pos.center")], ["tile", t("pos.tile")]]} />
            </Opt>
            <Opt label={t("img.wm_color")}><input type="color" className="h-9 w-full cursor-pointer rounded-lg border border-ink-600 bg-ink-850" value={o.wmColor} onChange={(e) => set({ wmColor: e.target.value })} /></Opt>
            <Opt label={t("img.wm_size")}><Slider value={o.wmSize} onChange={(v) => set({ wmSize: v })} min={1} max={30} suffix="%" /></Opt>
            <Opt label={t("img.wm_opacity")}><Slider value={o.wmOpacity} onChange={(v) => set({ wmOpacity: v })} min={5} max={100} suffix="%" /></Opt>
          </div>
        </details>
        <div className="mt-5 grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <OutputDir value={o.outputDir} onChange={(v) => set({ outputDir: v })} />
          <Opt label={t("opt.suffix")}><Txt value={o.suffix} onChange={(v) => set({ suffix: v })} placeholder="-small" /></Opt>
        </div>
      </Card>
      <StartBar count={f.files.length} onStart={start} />
      <JobResults tools={["image"]} render={(j) => j.output && <Button className="mt-2 px-2.5 py-1 text-xs" onClick={() => compare(j)}><GitCompare size={13} />{t("img.compare")}</Button>} />
      {cmp && (
        <Card title={t("img.compare_title")} action={<Button variant="ghost" onClick={() => setCmp(null)}>{t("common.close")}</Button>}>
          <div className="grid grid-cols-2 gap-3 text-sm sm:grid-cols-4">
            <Stat k={t("img.before")} v={`${cmp.r.a[0]}×${cmp.r.a[1]}`} />
            <Stat k={t("img.after")} v={`${cmp.r.b[0]}×${cmp.r.b[1]}`} />
            <Stat k="PSNR" v={Number.isFinite(cmp.r.psnr) ? `${cmp.r.psnr.toFixed(1)} dB` : "∞"} />
            <Stat k="SSIM" v={cmp.r.ssim.toFixed(4)} />
          </div>
          <p className="mt-3 text-sm text-ink-300">{cmp.r.identical ? t("img.identical") : t("img.changed", { p: (cmp.r.changed * 100).toFixed(2) })}</p>
          {cmp.r.diff && <img src={cmp.r.diff} alt="" className="mt-3 max-h-[420px] rounded-lg border border-ink-700" />}
        </Card>
      )}
    </div>
  );
}

export function Stat({ k, v }: { k: string; v: string }) {
  return (
    <div className="rounded-lg bg-ink-850 px-3 py-2">
      <div className="text-[11px] uppercase tracking-wide text-ink-400">{k}</div>
      <div className="mt-0.5 font-semibold tabular-nums">{v}</div>
    </div>
  );
}
