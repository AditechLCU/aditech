import { useEffect, useState } from "react";
import { Card } from "../components/ui";
import { EngineGate, extOf, FileList, JobResults, Num, Opt, OutputDir, reportQueued, Sel, Slider, StartBar, Tabs, Txt, useApp, useFiles } from "../components/tool";
import { useI18n } from "../i18n";
import { api } from "../services/api";

type Tab = "pdf" | "convert" | "ocr";
type PdfOp = "to_images" | "merge" | "split" | "extract" | "rotate" | "compress" | "images_to_pdf" | "text";

const DOC_IN = ["doc", "docx", "odt", "rtf", "txt", "html", "htm", "xml", "xls", "xlsx", "ods", "csv", "tsv", "ppt", "pptx", "odp", "json", "md", "markdown", "epub"];
const IMG_IN = ["jpg", "jpeg", "png", "webp", "bmp", "gif", "tiff", "tif"];
const OCR_LANGS: [string, string][] = [["eng", "English"], ["tha", "ไทย"], ["tha+eng", "ไทย + English"], ["chi_sim", "简体中文"], ["chi_tra", "繁體中文"], ["jpn", "日本語"], ["kor", "한국어"], ["vie", "Tiếng Việt"], ["ind", "Indonesia"], ["spa", "Español"], ["por", "Português"], ["fra", "Français"], ["deu", "Deutsch"], ["rus", "Русский"]];

export function DocumentPage() {
  const { t } = useI18n();
  const [tab, setTab] = useState<Tab>("pdf");
  return (
    <div className="space-y-5">
      <Tabs value={tab} onChange={setTab} items={[["pdf", t("doc.tab_pdf")], ["convert", t("doc.tab_convert")], ["ocr", t("doc.tab_ocr")]]} />
      {tab === "pdf" && <PdfTools />}
      {tab === "convert" && <Convert />}
      {tab === "ocr" && <Ocr />}
      <JobResults tools={["pdf", "office", "text"]} />
    </div>
  );
}

function PdfTools() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [op, setOp] = useState<PdfOp>("to_images");
  const [o, setO] = useState({ pages: "", password: "", format: "png", dpi: 150, degrees: 90, split_mode: "each", every: 1, quality: 70, max_side: 2000, page_size: "a4", margin_mm: 10, output_dir: "" });
  const set = (p: Partial<typeof o>) => setO((v) => ({ ...v, ...p }));
  const multi = op === "merge" || op === "images_to_pdf";
  const exts = op === "images_to_pdf" ? IMG_IN : op === "merge" ? ["pdf", ...IMG_IN] : ["pdf"];
  const start = async () => reportQueued(t, toast, await api.convertPdf(f.files, { ...o, op }));
  const ops: [PdfOp, string][] = [["to_images", t("pdf.to_images")], ["merge", t("pdf.merge")], ["split", t("pdf.split")], ["extract", t("pdf.extract")], ["rotate", t("pdf.rotate")], ["compress", t("pdf.compress")], ["images_to_pdf", t("pdf.images_to_pdf")], ["text", t("pdf.text")]];
  const showPages = ["to_images", "extract", "rotate", "text"].includes(op) || (op === "split" && o.split_mode === "ranges");
  return (
    <>
      <Card title={t("pdf.what")}>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          {ops.map(([v, l]) => (
            <button key={v} onClick={() => setOp(v)} className={`rounded-xl border px-3 py-3 text-left text-sm transition-colors ${v === op ? "border-gold-500 bg-gold-500/10 text-gold-200" : "border-ink-700 hover:border-ink-500"}`}>{l}</button>
          ))}
        </div>
      </Card>
      <FileList files={f.files} onAdd={f.add} onRemove={f.remove} onClear={f.clear} exts={exts} thumbs title={multi ? t("pdf.order_hint", { n: f.files.length }) : undefined} />
      <Card title={t("tool.options")}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          {showPages && <Opt label={t("pdf.pages")} hint={t("pdf.pages_hint")}><Txt value={o.pages} onChange={(v) => set({ pages: v })} placeholder="1-3,5,8-" /></Opt>}
          {op === "to_images" && <>
            <Opt label={t("opt.format")}><Sel value={o.format} onChange={(v) => set({ format: v })} options={[["png", "PNG"], ["jpg", "JPG"], ["webp", "WEBP"], ["tiff", "TIFF"]]} /></Opt>
            <Opt label="DPI"><Sel value={o.dpi} onChange={(v) => set({ dpi: v })} options={[[72, "72"], [150, "150"], [200, "200"], [300, "300"], [600, "600"]]} /></Opt>
          </>}
          {op === "split" && <>
            <Opt label={t("pdf.split_mode")}><Sel value={o.split_mode} onChange={(v) => set({ split_mode: v })} options={[["each", t("pdf.split_each")], ["every", t("pdf.split_every")], ["ranges", t("pdf.split_ranges")]]} /></Opt>
            {o.split_mode === "every" && <Opt label={t("pdf.every")}><Num value={o.every} onChange={(v) => set({ every: v })} min={1} /></Opt>}
          </>}
          {op === "rotate" && <Opt label={t("img.rotate")}><Sel value={o.degrees} onChange={(v) => set({ degrees: v })} options={[[90, "90°"], [180, "180°"], [270, "270°"]]} /></Opt>}
          {(op === "compress" || op === "images_to_pdf") && <>
            <Opt label={t("opt.quality")}><Slider value={o.quality} onChange={(v) => set({ quality: v })} min={10} max={100} /></Opt>
            <Opt label={t("pdf.max_side")}><Num value={o.max_side} onChange={(v) => set({ max_side: v })} min={0} max={20000} /></Opt>
          </>}
          {op === "images_to_pdf" && <>
            <Opt label={t("pdf.page_size")}><Sel value={o.page_size} onChange={(v) => set({ page_size: v })} options={[["a4", "A4"], ["letter", "Letter"], ["fit", t("pdf.page_fit")]]} /></Opt>
            <Opt label={t("pdf.margin")}><Num value={o.margin_mm} onChange={(v) => set({ margin_mm: v })} min={0} max={50} /></Opt>
          </>}
          {op !== "images_to_pdf" && <Opt label={t("pdf.password")} hint={t("pdf.password_hint")}><Txt type="password" value={o.password} onChange={(v) => set({ password: v })} /></Opt>}
          <OutputDir value={o.output_dir} onChange={(v) => set({ output_dir: v })} />
        </div>
      </Card>
      <StartBar count={f.files.length} onStart={start} disabled={multi && f.files.length < (op === "merge" ? 2 : 1)} />
    </>
  );
}

function Convert() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [targets, setTargets] = useState<{ office: string[]; text: string[] }>({ office: [], text: [] });
  const [to, setTo] = useState("");
  const [out, setOut] = useState("");
  useEffect(() => {
    let alive = true;
    const exts = [...new Set(f.files.map(extOf))];
    Promise.all(f.files.filter((p, i) => f.files.findIndex((q) => extOf(q) === extOf(p)) === i).map((p) => api.documentTargets(p))).then((rs) => {
      if (!alive) return;
      // targets every selected type supports
      const inter = (k: "office" | "text") => (rs.length ? rs.map((r) => r[k]).reduce((a, b) => a.filter((x) => b.includes(x))) : []);
      const tg = { office: inter("office"), text: inter("text") };
      setTargets(tg);
      const all = [...tg.text, ...tg.office];
      setTo((cur) => (all.includes(cur) ? cur : all[0] ?? ""));
      void exts;
    });
    return () => { alive = false; };
  }, [f.files]);
  const all = [...new Set([...targets.text, ...targets.office])];
  const needsOffice = to !== "" && !targets.text.includes(to);
  const start = async () => {
    const r = needsOffice ? await api.convertOffice(f.files, to, out) : await api.convertText(f.files, to, out);
    reportQueued(t, toast, r);
  };
  return (
    <>
      {needsOffice && <EngineGate ids={["libreoffice"]} />}
      <FileList files={f.files} onAdd={f.add} onRemove={f.remove} onClear={f.clear} exts={DOC_IN} folders />
      <Card title={t("tool.options")}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <Opt label={t("opt.convert_to")} hint={f.files.length && !all.length ? t("doc.no_common") : undefined}>
            <Sel value={to} onChange={setTo} options={all.length ? all.map((x) => [x, x.toUpperCase()] as [string, string]) : [["", "—"]]} />
          </Opt>
          <OutputDir value={out} onChange={setOut} />
        </div>
        <p className="mt-4 text-xs text-ink-400">{needsOffice ? t("doc.via_office") : t("doc.via_builtin")}</p>
      </Card>
      <StartBar count={to ? f.files.length : 0} onStart={start} />
    </>
  );
}

function Ocr() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [o, setO] = useState({ ocr_lang: "tha+eng", format: "pdf", dpi: 300, pages: "", password: "", output_dir: "" });
  const set = (p: Partial<typeof o>) => setO((v) => ({ ...v, ...p }));
  const start = async () => reportQueued(t, toast, await api.convertPdf(f.files, { ...o, op: "ocr" }));
  return (
    <>
      <EngineGate ids={["tesseract"]} />
      <FileList files={f.files} onAdd={f.add} onRemove={f.remove} onClear={f.clear} exts={["pdf", ...IMG_IN]} thumbs />
      <Card title={t("tool.options")}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <Opt label={t("ocr.lang")} hint={t("ocr.lang_hint")}><Sel value={o.ocr_lang} onChange={(v) => set({ ocr_lang: v })} options={OCR_LANGS} /></Opt>
          <Opt label={t("ocr.output")}><Sel value={o.format} onChange={(v) => set({ format: v })} options={[["pdf", t("ocr.searchable_pdf")], ["txt", t("ocr.text_file")]]} /></Opt>
          <Opt label="DPI"><Sel value={o.dpi} onChange={(v) => set({ dpi: v })} options={[[200, "200"], [300, "300"], [400, "400"]]} /></Opt>
          <Opt label={t("pdf.pages")} hint={t("pdf.pages_hint")}><Txt value={o.pages} onChange={(v) => set({ pages: v })} placeholder="1-3,5" /></Opt>
          <OutputDir value={o.output_dir} onChange={(v) => set({ output_dir: v })} />
        </div>
      </Card>
      <StartBar count={f.files.length} onStart={start} />
    </>
  );
}
