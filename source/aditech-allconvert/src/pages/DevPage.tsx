import { open, save } from "@tauri-apps/plugin-dialog";
import { Copy, FileUp, RefreshCw, Save } from "lucide-react";
import QRCode from "qrcode";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Button, Card, cx, inputCls } from "../components/ui";
import { Num, Opt, Sel, Txt, useApp } from "../components/tool";
import { useI18n, type Key } from "../i18n";
import { api } from "../services/api";
import * as d from "../services/devtools";

type ToolId = "json" | "yaml" | "base64" | "url" | "hash" | "uuid" | "qr" | "regex" | "time" | "color" | "jwt" | "diff" | "case";
const TOOLS: ToolId[] = ["json", "yaml", "base64", "url", "hash", "uuid", "qr", "regex", "time", "color", "jwt", "diff", "case"];

export function DevPage() {
  const { t } = useI18n();
  const [tool, setTool] = useState<ToolId>("json");
  return (
    <div className="flex gap-5">
      <nav className="w-48 shrink-0 space-y-1">
        {TOOLS.map((x) => (
          <button key={x} onClick={() => setTool(x)} className={cx("block w-full rounded-lg px-3 py-2 text-left text-sm", x === tool ? "bg-gold-500 font-semibold text-ink-950" : "text-ink-300 hover:bg-ink-800")}>{t(`dev.${x}` as Key)}</button>
        ))}
      </nav>
      <div className="min-w-0 flex-1">
        <Card title={t(`dev.${tool}` as Key)}>
          {tool === "json" && <JsonTool />}
          {tool === "yaml" && <YamlTool />}
          {tool === "base64" && <Base64Tool />}
          {tool === "url" && <UrlTool />}
          {tool === "hash" && <HashTool />}
          {tool === "uuid" && <UuidTool />}
          {tool === "qr" && <QrTool />}
          {tool === "regex" && <RegexTool />}
          {tool === "time" && <TimeTool />}
          {tool === "color" && <ColorTool />}
          {tool === "jwt" && <JwtTool />}
          {tool === "diff" && <DiffTool />}
          {tool === "case" && <CaseTool />}
        </Card>
        <p className="mt-3 text-xs text-ink-500">{t("dev.local")}</p>
      </div>
    </div>
  );
}

const area = cx(inputCls, "selectable h-56 w-full resize-y font-mono text-[13px] leading-relaxed");

function Area({ value, onChange, placeholder, readOnly, className }: { value: string; onChange?: (v: string) => void; placeholder?: string; readOnly?: boolean; className?: string }) {
  return <textarea className={cx(area, className)} value={value} readOnly={readOnly} placeholder={placeholder} spellCheck={false} onChange={(e) => onChange?.(e.target.value)} />;
}

function useCopy() {
  const { toast } = useApp();
  const { t } = useI18n();
  return (s: string) => navigator.clipboard.writeText(s).then(() => toast(true, t("dev.copied")));
}

function Out({ value, error }: { value: string; error?: string }) {
  const copy = useCopy();
  const { t } = useI18n();
  return (
    <div className="mt-3">
      {error ? <div className="selectable rounded-lg bg-red-500/10 px-3 py-2 font-mono text-xs text-red-300">{error}</div> : (
        <div className="relative">
          <Area value={value} readOnly />
          {value && <Button variant="ghost" className="absolute right-2 top-2 px-2 py-1 text-xs" onClick={() => copy(value)}><Copy size={13} />{t("common.copy")}</Button>}
        </div>
      )}
    </div>
  );
}

function Row({ children }: { children: ReactNode }) {
  return <div className="mt-3 flex flex-wrap items-center gap-2">{children}</div>;
}

function attempt(f: () => string): [string, string] {
  try {
    return [f(), ""];
  } catch (e) {
    return ["", String((e as Error).message ?? e)];
  }
}

function JsonTool() {
  const { t } = useI18n();
  const [s, setS] = useState("");
  const [mode, setMode] = useState<"format" | "minify">("format");
  const [indent, setIndent] = useState(2);
  const [out, err] = useMemo(() => (s.trim() ? attempt(() => (mode === "format" ? d.jsonFormat(s, indent) : d.jsonMinify(s))) : ["", ""]), [s, mode, indent]);
  return (
    <>
      <Area value={s} onChange={setS} placeholder='{"hello": "world"}' />
      <Row>
        <Button variant={mode === "format" ? "gold" : "outline"} onClick={() => setMode("format")}>{t("dev.format")}</Button>
        <Button variant={mode === "minify" ? "gold" : "outline"} onClick={() => setMode("minify")}>{t("dev.minify")}</Button>
        {mode === "format" && <div className="w-28"><Sel value={indent} onChange={setIndent} options={[[2, "2"], [4, "4"], [1, "Tab"]]} /></div>}
        {s.trim() && <span className={cx("text-sm", err ? "text-red-300" : "text-emerald-300")}>{err ? t("dev.invalid") : t("dev.valid")}</span>}
      </Row>
      <Out value={indent === 1 && mode === "format" ? out.replace(/^( )+/gm, (m) => "\t".repeat(m.length)) : out} error={err && d.jsonError(s)} />
    </>
  );
}

function YamlTool() {
  const { t } = useI18n();
  const [s, setS] = useState("");
  const [dir, setDir] = useState<"j2y" | "y2j">("j2y");
  const [out, err] = useMemo(() => (s.trim() ? attempt(() => (dir === "j2y" ? d.jsonToYaml(s) : d.yamlToJson(s))) : ["", ""]), [s, dir]);
  return (
    <>
      <Area value={s} onChange={setS} placeholder={dir === "j2y" ? '{"name": "AllConvert"}' : "name: AllConvert"} />
      <Row>
        <Button variant={dir === "j2y" ? "gold" : "outline"} onClick={() => setDir("j2y")}>JSON → YAML</Button>
        <Button variant={dir === "y2j" ? "gold" : "outline"} onClick={() => setDir("y2j")}>YAML → JSON</Button>
        <span className="text-xs text-ink-500">{t("dev.yaml_hint")}</span>
      </Row>
      <Out value={out} error={err} />
    </>
  );
}

function Base64Tool() {
  const { t } = useI18n();
  const { toast } = useApp();
  const [s, setS] = useState("");
  const [dir, setDir] = useState<"enc" | "dec">("enc");
  const [out, err] = useMemo(() => (s ? attempt(() => (dir === "enc" ? d.b64encode(s) : d.b64decode(s))) : ["", ""]), [s, dir]);
  const fromFile = async () => {
    const p = await open({});
    if (typeof p !== "string") return;
    try {
      const b = await api.readFileBase64(p);
      setDir("enc");
      setS("");
      setFileOut(b);
    } catch (e) {
      toast(false, String(e));
    }
  };
  const [fileOut, setFileOut] = useState("");
  const toFile = async () => {
    const p = await save({});
    if (!p) return;
    try {
      await api.writeOutputFile(p, s, true);
      toast(true, t("dev.saved"));
    } catch (e) {
      toast(false, String(e));
    }
  };
  return (
    <>
      <Area value={s} onChange={(v) => { setS(v); setFileOut(""); }} placeholder={dir === "enc" ? t("dev.text_here") : "SGVsbG8="} />
      <Row>
        <Button variant={dir === "enc" ? "gold" : "outline"} onClick={() => setDir("enc")}>{t("dev.encode")}</Button>
        <Button variant={dir === "dec" ? "gold" : "outline"} onClick={() => setDir("dec")}>{t("dev.decode")}</Button>
        <Button onClick={fromFile}><FileUp size={14} />{t("dev.file_to_b64")}</Button>
        {dir === "dec" && s && <Button onClick={toFile}><Save size={14} />{t("dev.b64_to_file")}</Button>}
      </Row>
      <Out value={fileOut || out} error={err} />
    </>
  );
}

function UrlTool() {
  const { t } = useI18n();
  const [s, setS] = useState("");
  const [dir, setDir] = useState<"enc" | "dec">("enc");
  const [out, err] = useMemo(() => (s ? attempt(() => (dir === "enc" ? encodeURIComponent(s) : decodeURIComponent(s.replace(/\+/g, " ")))) : ["", ""]), [s, dir]);
  return (
    <>
      <Area value={s} onChange={setS} placeholder="https://example.com/?q=สวัสดี" className="h-32" />
      <Row>
        <Button variant={dir === "enc" ? "gold" : "outline"} onClick={() => setDir("enc")}>{t("dev.encode")}</Button>
        <Button variant={dir === "dec" ? "gold" : "outline"} onClick={() => setDir("dec")}>{t("dev.decode")}</Button>
      </Row>
      <Out value={out} error={err} />
    </>
  );
}

function HashTool() {
  const { t } = useI18n();
  const copy = useCopy();
  const [s, setS] = useState("");
  const [h, setH] = useState<[string, string][]>([]);
  useEffect(() => {
    let alive = true;
    Promise.all([d.sha("SHA-1", s), d.sha("SHA-256", s), d.sha("SHA-512", s)]).then(([a, b, c]) => alive && setH([["MD5", d.md5(s)], ["SHA-1", a], ["SHA-256", b], ["SHA-512", c]]));
    return () => { alive = false; };
  }, [s]);
  return (
    <>
      <Area value={s} onChange={setS} placeholder={t("dev.text_here")} className="h-32" />
      <div className="mt-3 space-y-2">
        {h.map(([k, v]) => (
          <div key={k} className="flex items-center gap-3 rounded-lg bg-ink-850 px-3 py-2">
            <span className="w-20 shrink-0 text-xs text-ink-400">{k}</span>
            <code className="selectable min-w-0 flex-1 break-all text-xs">{v}</code>
            <button className="text-ink-400 hover:text-gold-300" onClick={() => copy(v)} aria-label={t("common.copy")}><Copy size={14} /></button>
          </div>
        ))}
      </div>
      <p className="mt-3 text-xs text-ink-500">{t("dev.hash_file_hint")}</p>
    </>
  );
}

function UuidTool() {
  const { t } = useI18n();
  const [n, setN] = useState(5);
  const [upper, setUpper] = useState(false);
  const [seed, setSeed] = useState(0);
  const list = useMemo(() => Array.from({ length: Math.max(1, Math.min(1000, n)) }, () => d.uuid()), [n, seed]); // eslint-disable-line react-hooks/exhaustive-deps
  const text = list.map((u) => (upper ? u.toUpperCase() : u)).join("\n");
  return (
    <>
      <Row>
        <div className="w-28"><Num value={n} onChange={setN} min={1} max={1000} /></div>
        <Button variant={upper ? "gold" : "outline"} onClick={() => setUpper(!upper)}>ABC</Button>
        <Button onClick={() => setSeed(seed + 1)}><RefreshCw size={14} />{t("dev.generate")}</Button>
      </Row>
      <Out value={text} />
    </>
  );
}

function QrTool() {
  const { t } = useI18n();
  const { toast } = useApp();
  const [s, setS] = useState("https://aditech-free.pages.dev");
  const [ec, setEc] = useState<"L" | "M" | "Q" | "H">("M");
  const [size, setSize] = useState(512);
  const [url, setUrl] = useState("");
  useEffect(() => {
    if (!s) return setUrl("");
    QRCode.toDataURL(s, { errorCorrectionLevel: ec, width: size, margin: 2 }).then(setUrl).catch(() => setUrl(""));
  }, [s, ec, size]);
  const saveIt = async () => {
    const p = await save({ defaultPath: "qrcode.png", filters: [{ name: "PNG", extensions: ["png"] }] });
    if (!p) return;
    await api.writeOutputFile(p, url.split(",")[1], true);
    toast(true, t("dev.saved"));
  };
  return (
    <div className="flex flex-wrap gap-5">
      <div className="min-w-[280px] flex-1 space-y-3">
        <Area value={s} onChange={setS} className="h-28" />
        <div className="grid grid-cols-2 gap-3">
          <Opt label={t("dev.qr_ec")}><Sel value={ec} onChange={setEc} options={[["L", "L 7%"], ["M", "M 15%"], ["Q", "Q 25%"], ["H", "H 30%"]]} /></Opt>
          <Opt label={t("dev.qr_size")}><Sel value={size} onChange={setSize} options={[[256, "256"], [512, "512"], [1024, "1024"], [2048, "2048"]]} /></Opt>
        </div>
        {url && <Button variant="gold" onClick={saveIt}><Save size={14} />{t("dev.save_png")}</Button>}
      </div>
      {url && <img src={url} alt="QR" className="h-56 w-56 rounded-xl bg-white p-2" />}
    </div>
  );
}

function RegexTool() {
  const { t } = useI18n();
  const [p, setP] = useState("(\\d{3})-(\\d{4})");
  const [flags, setFlags] = useState("g");
  const [s, setS] = useState("call 555-1234 or 555-9876");
  const [res, err] = useMemo(() => {
    if (!p) return [[], ""] as const;
    try {
      return [d.regexMatches(p, flags, s), ""] as const;
    } catch (e) {
      return [[], String((e as Error).message)] as const;
    }
  }, [p, flags, s]);
  return (
    <>
      <div className="flex gap-2">
        <span className="self-center text-ink-500">/</span>
        <input className={cx(inputCls, "min-w-0 flex-1 font-mono")} value={p} onChange={(e) => setP(e.target.value)} spellCheck={false} />
        <span className="self-center text-ink-500">/</span>
        <input className={cx(inputCls, "w-20 font-mono")} value={flags} onChange={(e) => setFlags(e.target.value.replace(/[^gimsuy]/g, ""))} />
      </div>
      <Area value={s} onChange={setS} className="mt-3 h-32" />
      {err ? <div className="mt-3 rounded-lg bg-red-500/10 px-3 py-2 text-xs text-red-300">{err}</div> : (
        <div className="mt-3 text-sm">
          <div className="mb-2 text-ink-300">{t("dev.matches", { n: res.length })}</div>
          <ul className="max-h-60 space-y-1 overflow-y-auto">
            {res.map((m, i) => (
              <li key={i} className="selectable rounded bg-ink-850 px-3 py-1.5 font-mono text-xs">
                <span className="text-ink-500">@{m.index}</span> <span className="text-gold-300">{m.match}</span>
                {m.groups.map((g, k) => <span key={k} className="ml-3 text-ink-300">${k + 1}={g}</span>)}
              </li>
            ))}
          </ul>
        </div>
      )}
    </>
  );
}

function TimeTool() {
  const { t, locale } = useI18n();
  const [s, setS] = useState(String(Math.floor(Date.now() / 1000)));
  const date = useMemo(() => {
    const v = s.trim();
    if (/^-?\d+(\.\d+)?$/.test(v)) {
      const n = Number(v);
      return new Date(Math.abs(n) > 1e11 ? n : n * 1000);
    }
    return new Date(v);
  }, [s]);
  const ok = !Number.isNaN(date.getTime());
  const rows: [string, string][] = ok ? [
    [t("dev.local_time"), date.toLocaleString(locale, { dateStyle: "full", timeStyle: "long" })],
    ["UTC", date.toUTCString()],
    ["ISO 8601", date.toISOString()],
    ["Unix (s)", String(Math.floor(date.getTime() / 1000))],
    ["Unix (ms)", String(date.getTime())],
  ] : [];
  return (
    <>
      <div className="flex gap-2">
        <div className="flex-1"><Txt value={s} onChange={setS} placeholder="1700000000 / 2026-12-19T10:00:00" /></div>
        <Button onClick={() => setS(String(Math.floor(Date.now() / 1000)))}>{t("dev.now")}</Button>
      </div>
      {!ok && <div className="mt-3 text-sm text-red-300">{t("dev.invalid")}</div>}
      <KV rows={rows} />
    </>
  );
}

function KV({ rows }: { rows: [string, string][] }) {
  const copy = useCopy();
  return (
    <div className="mt-3 space-y-1.5">
      {rows.map(([k, v]) => (
        <div key={k} className="flex items-center gap-3 rounded-lg bg-ink-850 px-3 py-2 text-sm">
          <span className="w-28 shrink-0 text-xs text-ink-400">{k}</span>
          <span className="selectable min-w-0 flex-1 break-all font-mono text-xs">{v}</span>
          <button className="text-ink-400 hover:text-gold-300" onClick={() => copy(v)}><Copy size={13} /></button>
        </div>
      ))}
    </div>
  );
}

function ColorTool() {
  const [hex, setHex] = useState("#d4a72c");
  const rgb = d.hexToRgb(hex);
  const hsl = rgb ? d.rgbToHsl(...rgb) : null;
  return (
    <>
      <div className="flex items-center gap-3">
        <input type="color" value={rgb ? d.rgbToHex(...rgb) : "#000000"} onChange={(e) => setHex(e.target.value)} className="h-12 w-16 cursor-pointer rounded-lg border border-ink-600 bg-transparent" />
        <div className="w-40"><Txt value={hex} onChange={setHex} /></div>
        {rgb && <div className="h-12 flex-1 rounded-lg border border-ink-700" style={{ background: d.rgbToHex(...rgb) }} />}
      </div>
      {rgb && hsl && <KV rows={[["HEX", d.rgbToHex(...rgb)], ["RGB", `rgb(${rgb.join(", ")})`], ["HSL", `hsl(${hsl[0]}, ${hsl[1]}%, ${hsl[2]}%)`], ["CSS vec", `${(rgb[0] / 255).toFixed(3)}, ${(rgb[1] / 255).toFixed(3)}, ${(rgb[2] / 255).toFixed(3)}`]]} />}
    </>
  );
}

function JwtTool() {
  const { t } = useI18n();
  const [s, setS] = useState("");
  const [res, err] = useMemo(() => {
    if (!s.trim()) return [null, ""] as const;
    try {
      return [d.jwtDecode(s), ""] as const;
    } catch (e) {
      return [null, String((e as Error).message)] as const;
    }
  }, [s]);
  return (
    <>
      <Area value={s} onChange={setS} placeholder="eyJhbGciOi..." className="h-28" />
      {err && <div className="mt-3 text-sm text-red-300">{err}</div>}
      {res && <>
        <Out value={`// header\n${JSON.stringify(res.header, null, 2)}\n\n// payload\n${JSON.stringify(res.payload, null, 2)}`} />
        {res.expires && <p className="mt-2 text-sm text-ink-300">{t("dev.jwt_expires", { d: res.expires })} {new Date(res.expires) < new Date() && <span className="text-red-300">({t("dev.expired")})</span>}</p>}
        <p className="mt-2 text-xs text-ink-500">{t("dev.jwt_note")}</p>
      </>}
    </>
  );
}

function DiffTool() {
  const { t } = useI18n();
  const [a, setA] = useState("");
  const [b, setB] = useState("");
  const [res, err] = useMemo(() => {
    if (!a && !b) return [[], ""] as const;
    try {
      return [d.diffLines(a, b), ""] as const;
    } catch (e) {
      return [[], String((e as Error).message)] as const;
    }
  }, [a, b]);
  const add = res.filter((x) => x.kind === "add").length;
  const del = res.filter((x) => x.kind === "del").length;
  return (
    <>
      <div className="grid grid-cols-2 gap-3">
        <Area value={a} onChange={setA} placeholder={t("dev.original")} className="h-40" />
        <Area value={b} onChange={setB} placeholder={t("dev.changed")} className="h-40" />
      </div>
      {err && <div className="mt-3 text-sm text-red-300">{err}</div>}
      {res.length > 0 && (
        <>
          <div className="mt-3 text-sm"><span className="text-emerald-300">+{add}</span> <span className="ml-2 text-red-300">−{del}</span></div>
          <pre className="selectable mt-2 max-h-80 overflow-auto rounded-lg bg-ink-850 p-3 text-xs leading-relaxed">
            {res.map((x, i) => <div key={i} className={x.kind === "add" ? "bg-emerald-500/10 text-emerald-200" : x.kind === "del" ? "bg-red-500/10 text-red-200" : "text-ink-300"}>{x.kind === "add" ? "+ " : x.kind === "del" ? "- " : "  "}{x.text}</div>)}
          </pre>
        </>
      )}
    </>
  );
}

function CaseTool() {
  const { t } = useI18n();
  const [s, setS] = useState("");
  const [mode, setMode] = useState("upper");
  const out = s ? d.caseFns[mode](s) : "";
  const stats = { chars: [...s].length, words: s.trim() ? s.trim().split(/\s+/).length : 0, lines: s ? s.split("\n").length : 0 };
  return (
    <>
      <Area value={s} onChange={setS} placeholder={t("dev.text_here")} className="h-32" />
      <Row>
        {Object.keys(d.caseFns).map((k) => <Button key={k} variant={k === mode ? "gold" : "outline"} className="px-2.5 py-1.5 text-xs" onClick={() => setMode(k)}>{k}</Button>)}
      </Row>
      <p className="mt-2 text-xs text-ink-400">{t("dev.counts", stats)}</p>
      <Out value={out} />
    </>
  );
}
